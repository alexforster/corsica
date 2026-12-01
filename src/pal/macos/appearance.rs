// Copyright © Corsica project authors. All rights reserved.
// SPDX-License-Identifier: MIT OR Apache-2.0

use std::cell;

use block2::StackBlock;
use objc2::rc;
use objc2_app_kit as app;
use skia_safe as skia;

use super::native_chrome;
use crate::Color;
use crate::ColorPair;
use crate::SystemColor;
use crate::Theme;
use crate::contrast;

/// Active and inactive list selection outlines; an already readable selection needs no outline.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SelectionOutlines {
    pub emphasized: Option<Color>,
    pub inactive: Option<Color>,
}

/// Resolved presentation values for one window appearance and contrast preference.
/// Native views consume `theme()`; the canvas consumes the same resolved surface and `palette()`.
/// Recreate only when the authored theme, effective appearance, or accessibility preference changes.
pub struct ResolvedTheme {
    theme: Theme,
    selection_outlines: SelectionOutlines,
    frame_layers: native_chrome::FrameLayers,
    palette: Palette,
}

#[derive(Clone, Copy, PartialEq)]
struct ControlStates<T> {
    normal: T,
    pressed: T,
    disabled: T,
}

impl<T> ControlStates<T> {
    fn get(&self, enabled: bool, pressed: bool) -> &T {
        if !enabled {
            &self.disabled
        } else if pressed {
            &self.pressed
        } else {
            &self.normal
        }
    }

    fn map<U>(self, mut map: impl FnMut(T) -> U) -> ControlStates<U> {
        ControlStates { normal: map(self.normal), pressed: map(self.pressed), disabled: map(self.disabled) }
    }

    fn iter_mut(&mut self) -> [&mut T; 3] {
        [&mut self.normal, &mut self.pressed, &mut self.disabled]
    }
}

#[derive(PartialEq)]
pub struct Palette {
    pub window: skia::Color,
    text: skia::Color,
    secondary_text: skia::Color,
    controls: ControlStates<Bezel>,
    choices: ControlStates<Bezel>,
    checked: ControlStates<Face>,
    pub choice_focus: native_chrome::Band,
    pub frame: native_chrome::FrameColors,
}

#[derive(PartialEq)]
pub struct Face {
    pub fill: skia::Color,
    /// Button text on the plain face, checkmark or dot on the checked face.
    pub ink: skia::Color,
}

#[derive(PartialEq)]
pub struct Bezel {
    pub face: Face,
    border: native_chrome::Band,
    border_width: f32,
    focus: native_chrome::Band,
    focus_width: f32,
    corner_radius: f32,
}

impl Bezel {
    fn apply_increased_contrast(&mut self, window: contrast::Rgb, focus: contrast::Rgb) {
        let fill = self.face.fill.composite_over(window).readable_surface(ResolvedTheme::TEXT_CONTRAST_RATIO);
        self.face.fill = fill.to_skia();
        self.face.ink =
            self.face.ink.composite_over(fill).on_readable(fill, ResolvedTheme::TEXT_CONTRAST_RATIO).to_skia();
        // Because paint_face fills first, translucent border ink starts on the face.
        let (border_band, border_outer) =
            native_chrome::Band::contrasting(self.border.outer().composite_over(fill), window, fill);
        self.border = border_band;
        let rim = if self.border_width > 0. { border_outer } else { fill };
        let focus_layer = native_chrome::FocusLayer::new(self.focus_width, 0.);
        let (focus_band, _) = focus_layer.contrasting(focus, window, rim);
        self.focus = focus_band;
    }

    pub fn paint_button(&self, canvas: &skia::Canvas, bounds: skia::Rect, focused: bool) {
        let outer = skia::RRect::new_rect_xy(bounds, self.corner_radius, self.corner_radius);
        let shape = |inset| outer.with_inset((inset, inset));
        let mut paint = skia::Paint::default();
        paint.set_anti_alias(true);
        let focus_layer = native_chrome::FocusLayer::new(self.focus_width, 0.);
        if focused {
            focus_layer.paint(canvas, self.focus, shape, &mut paint);
        }
        self.paint_face(canvas, shape(focus_layer.extent()), &mut paint);
    }

    pub fn paint_face(&self, canvas: &skia::Canvas, face: skia::RRect, paint: &mut skia::Paint) {
        if !face.is_empty() {
            canvas.draw_rrect(face, paint.set_color(self.face.fill));
            let inside = face.with_inset((self.border_width, self.border_width));
            self.border.paint(canvas, &face, &inside, self.border_width, paint);
        }
    }
}

impl Palette {
    pub fn label(&self, enabled: bool) -> skia::Color {
        if enabled { self.text } else { self.secondary_text }
    }

    pub fn button(&self, enabled: bool, pressed: bool) -> &Bezel {
        self.controls.get(enabled, pressed)
    }

    pub fn choice(&self, enabled: bool, pressed: bool) -> &Bezel {
        self.choices.get(enabled, pressed)
    }

    pub fn checked(&self, enabled: bool, pressed: bool) -> &Face {
        self.checked.get(enabled, pressed)
    }
}

// Read semantic roles and control-state effects once under the window's own drawing appearance.
struct Swatches {
    window: skia::Color,
    text: skia::Color,
    secondary_text: skia::Color,
    border: skia::Color,
    focus: skia::Color,
    surface: ControlStates<skia::Color>,
    accent: ControlStates<skia::Color>,
    selection_text: skia::Color,
    selection_background: skia::Color,
    inactive_text: skia::Color,
    inactive_background: skia::Color,
}

impl Swatches {
    fn read(srgb: &Srgb<'_>) -> Self {
        let role = |role| srgb.native(&ResolvedTheme::native_color(Color::System(role)));
        Self {
            window: role(SystemColor::WindowBackground),
            text: role(SystemColor::Text),
            secondary_text: role(SystemColor::SecondaryText),
            border: role(SystemColor::Border),
            focus: role(SystemColor::Focus),
            surface: Self::color_states(srgb, Color::System(SystemColor::Surface)),
            accent: Self::color_states(srgb, Color::System(SystemColor::Accent)),
            selection_text: role(SystemColor::SelectionText),
            selection_background: role(SystemColor::SelectionBackground),
            inactive_text: role(SystemColor::InactiveSelectionText),
            inactive_background: role(SystemColor::InactiveSelectionBackground),
        }
    }

    fn color_states(srgb: &Srgb<'_>, color: Color) -> ControlStates<skia::Color> {
        let native = ResolvedTheme::native_color(color);
        ControlStates {
            normal: srgb.native(&native),
            pressed: srgb.native(&native.colorWithSystemEffect(app::NSColorSystemEffect::Pressed)),
            disabled: srgb.native(&native.colorWithSystemEffect(app::NSColorSystemEffect::Disabled)),
        }
    }

    fn color(&self, color: Color) -> skia::Color {
        match color {
            Color::Rgb(r, g, b) => skia::Color::from_rgb(r, g, b),
            Color::System(role) => match role {
                SystemColor::WindowBackground => self.window,
                SystemColor::Surface => self.surface.normal,
                SystemColor::Text => self.text,
                SystemColor::SecondaryText => self.secondary_text,
                SystemColor::Border => self.border,
                SystemColor::Focus => self.focus,
                SystemColor::Accent => self.accent.normal,
                SystemColor::SelectionBackground => self.selection_background,
                SystemColor::SelectionText => self.selection_text,
                SystemColor::InactiveSelectionBackground => self.inactive_background,
                SystemColor::InactiveSelectionText => self.inactive_text,
            },
        }
    }
}

trait SkiaColorExt {
    fn composite_over(self, backdrop: contrast::Rgb) -> contrast::Rgb;
}

impl SkiaColorExt for skia::Color {
    fn composite_over(self, backdrop: contrast::Rgb) -> contrast::Rgb {
        contrast::Rgb::over([self.r(), self.g(), self.b(), self.a()], backdrop)
    }
}

trait RgbContrastExt {
    fn to_skia(self) -> skia::Color;

    /// Resolve a foreground against `backdrop` when `backdrop` is already guaranteed to admit `ratio`
    /// (either produced by `readable_surface(ratio)` or `ratio <= 3.0` where black/white always clears).
    fn on_readable(self, backdrop: contrast::Rgb, ratio: f64) -> contrast::Rgb;
}

impl RgbContrastExt for contrast::Rgb {
    fn to_skia(self) -> skia::Color {
        skia::Color::from_rgb(self.0, self.1, self.2)
    }

    fn on_readable(self, backdrop: contrast::Rgb, ratio: f64) -> contrast::Rgb {
        self.against(&[backdrop], ratio)
            .expect("backdrop was made readable for this ratio or ratio is achievable against black/white")
    }
}

impl ResolvedTheme {
    const TEXT_CONTRAST_RATIO: f64 = 7.;
    const INDICATOR_CONTRAST_RATIO: f64 = native_chrome::Band::INDICATOR_CONTRAST_RATIO;

    /// Resolve `authored` synchronously under `appearance`. When `increased_contrast` is `true`,
    /// text pairs are adjusted to at least 7:1 WCAG contrast and indicators/borders to at least 3:1.
    pub fn new(authored: &Theme, appearance: &app::NSAppearance, increased_contrast: bool) -> Self {
        Srgb::with_appearance(appearance, |srgb| {
            let colors = Swatches::read(srgb);
            Self::resolve_with(authored, Some(srgb), &colors, increased_contrast)
        })
    }

    pub fn theme(&self) -> &Theme {
        &self.theme
    }

    pub fn selection_outlines(&self) -> SelectionOutlines {
        self.selection_outlines
    }

    pub fn frame_layers(&self) -> native_chrome::FrameLayers {
        self.frame_layers
    }

    pub fn palette(&self) -> &Palette {
        &self.palette
    }

    /// Whether switching from `self` to `other` alters any canvas-painted color or frame layer.
    pub fn affects_paint(&self, other: &Self) -> bool {
        self.palette != other.palette || self.frame_layers != other.frame_layers
    }

    /// Retain semantic `NSColor`s as such on native views: AppKit resolves them at draw time.
    pub fn native_color(color: Color) -> rc::Retained<app::NSColor> {
        match color {
            Color::Rgb(r, g, b) => app::NSColor::colorWithSRGBRed_green_blue_alpha(
                f64::from(r) / 255.,
                f64::from(g) / 255.,
                f64::from(b) / 255.,
                1.,
            ),
            Color::System(role) => match role {
                SystemColor::WindowBackground => app::NSColor::windowBackgroundColor(),
                SystemColor::Surface => app::NSColor::controlBackgroundColor(),
                SystemColor::Text => app::NSColor::controlTextColor(),
                SystemColor::SecondaryText => app::NSColor::secondaryLabelColor(),
                SystemColor::Border => app::NSColor::separatorColor(),
                SystemColor::Focus => app::NSColor::keyboardFocusIndicatorColor(),
                SystemColor::Accent => app::NSColor::controlAccentColor(),
                SystemColor::SelectionBackground => app::NSColor::selectedContentBackgroundColor(),
                SystemColor::SelectionText => app::NSColor::alternateSelectedControlTextColor(),
                SystemColor::InactiveSelectionBackground => app::NSColor::unemphasizedSelectedContentBackgroundColor(),
                SystemColor::InactiveSelectionText => app::NSColor::unemphasizedSelectedTextColor(),
            },
        }
    }

    #[cfg(test)]
    fn resolve(authored: &Theme, colors: &Swatches, increased_contrast: bool) -> Self {
        Self::resolve_with(authored, None, colors, increased_contrast)
    }

    fn resolve_with(authored: &Theme, srgb: Option<&Srgb<'_>>, colors: &Swatches, increased_contrast: bool) -> Self {
        let frame = &authored.control_frame;
        let button = &authored.button;
        let choice = &authored.choice;
        let states = |color| match color {
            Color::System(SystemColor::Surface) => colors.surface,
            Color::System(SystemColor::Accent) => colors.accent,
            other => match srgb {
                Some(srgb) => Swatches::color_states(srgb, other),
                None => {
                    let normal = colors.color(other);
                    ControlStates { normal, pressed: normal, disabled: normal }
                }
            },
        };
        let button_surface = states(button.surface);
        let button_text = colors.color(button.text);
        let button_border = native_chrome::Band::solid(colors.color(button.border.color));
        let button_focus = native_chrome::Band::solid(colors.color(button.focus_ring.color));
        let button_bezel = |fill, ink| Bezel {
            face: Face { fill, ink },
            border: button_border,
            border_width: button.border.width,
            focus: button_focus,
            focus_width: button.focus_ring.width,
            corner_radius: button.corner_radius,
        };
        let choice_surface = states(choice.surface);
        let choice_border = native_chrome::Band::solid(colors.color(choice.border.color));
        let choice_focus = native_chrome::Band::solid(colors.color(choice.focus_ring));
        let choice_bezel = |fill, ink| Bezel {
            face: Face { fill, ink },
            border: choice_border,
            border_width: choice.border.width,
            focus: choice_focus,
            focus_width: 0.,
            corner_radius: 0.,
        };
        let window_text = colors.color(authored.window.text);
        let secondary_text = colors.color(authored.window.secondary_text);
        let check_mark = colors.color(choice.check_mark);
        let mut resolved = Self {
            theme: *authored,
            selection_outlines: SelectionOutlines::default(),
            frame_layers: native_chrome::FrameLayers::new(frame),
            palette: Palette {
                window: colors.color(authored.window.background),
                text: window_text,
                secondary_text,
                controls: ControlStates {
                    normal: button_bezel(button_surface.normal, button_text),
                    pressed: button_bezel(button_surface.pressed, button_text),
                    disabled: button_bezel(button_surface.disabled, secondary_text),
                },
                choices: ControlStates {
                    normal: choice_bezel(choice_surface.normal, window_text),
                    pressed: choice_bezel(choice_surface.pressed, window_text),
                    disabled: choice_bezel(choice_surface.disabled, secondary_text),
                },
                checked: states(choice.accent).map(|fill| Face { fill, ink: check_mark }),
                choice_focus,
                frame: native_chrome::FrameColors::new(
                    colors.color(frame.surface),
                    native_chrome::Band::solid(colors.color(frame.border.color)),
                    native_chrome::Band::solid(colors.color(frame.focus_ring.color)),
                ),
            },
        };
        if increased_contrast {
            resolved.apply_increased_contrast(colors);
        }
        resolved
    }

    fn apply_increased_contrast(&mut self, colors: &Swatches) {
        let palette = &mut self.palette;
        // This opaque Metal layer is cleared, not drawn over a previous frame. The
        // base for a translucent clear color is zero RGB, never another control.
        let window = palette.window.composite_over(contrast::Rgb::BLACK).readable_surface(Self::TEXT_CONTRAST_RATIO);
        palette.window = window.to_skia();
        palette.text = palette.text.composite_over(window).on_readable(window, Self::TEXT_CONTRAST_RATIO).to_skia();
        palette.secondary_text =
            palette.secondary_text.composite_over(window).on_readable(window, Self::TEXT_CONTRAST_RATIO).to_skia();
        let choice_focus = colors.color(self.theme.choice.focus_ring).composite_over(window);
        let (choice_focus_band, _) = native_chrome::FocusLayer::CHOICE.contrasting(choice_focus, window, window);
        palette.choice_focus = choice_focus_band;
        let button_focus = colors.color(self.theme.button.focus_ring.color).composite_over(window);
        let theme = &mut self.theme;
        let frame = &mut palette.frame;
        // The field, table, unselected rows, and stationary Skia chrome share one surface. Correct
        // that surface once before compositing either foreground; do not let two repairs diverge.
        let surface = frame.surface().composite_over(window).readable_surface(Self::TEXT_CONTRAST_RATIO);
        frame.set_surface(surface.to_skia());
        theme.control_frame.surface = surface.into();
        let contrast_text =
            |ink| colors.color(ink).composite_over(surface).on_readable(surface, Self::TEXT_CONTRAST_RATIO).into();
        theme.textbox.text = contrast_text(theme.textbox.text);
        theme.textbox.placeholder = contrast_text(theme.textbox.placeholder);
        theme.list.text = contrast_text(theme.list.text);
        let (emphasized, emphasized_outline) =
            Self::contrast_selection(theme.list.selection.emphasized, colors, surface);
        let (inactive, inactive_outline) = Self::contrast_selection(theme.list.selection.inactive, colors, surface);
        theme.list.selection.emphasized = emphasized;
        theme.list.selection.inactive = inactive;
        self.selection_outlines = SelectionOutlines { emphasized: emphasized_outline, inactive: inactive_outline };

        let (border_outer, focus_outer) = self.frame_layers.apply_increased_contrast(frame, window, surface);
        theme.control_frame.border.color = border_outer.into();
        theme.control_frame.focus_ring.color = focus_outer.into();

        for bezel in palette.controls.iter_mut() {
            bezel.apply_increased_contrast(window, button_focus);
        }
        for bezel in palette.choices.iter_mut() {
            bezel.apply_increased_contrast(window, choice_focus);
        }
        for face in palette.checked.iter_mut() {
            // Checked faces have no border: the accent itself separates the shape from the window.
            let fill = face.fill.composite_over(window).on_readable(window, Self::INDICATOR_CONTRAST_RATIO);
            face.fill = fill.to_skia();
            face.ink = face.ink.composite_over(fill).on_readable(fill, Self::INDICATOR_CONTRAST_RATIO).to_skia();
        }
    }

    fn contrast_selection(pair: ColorPair, colors: &Swatches, surface: contrast::Rgb) -> (ColorPair, Option<Color>) {
        let source = colors.color(pair.foreground);
        let background = colors.color(pair.background).composite_over(surface);
        let (mut ink, mut fill) =
            contrast::Rgb::pair(source.composite_over(background), background, Self::TEXT_CONTRAST_RATIO);
        if source.a() != 255 && fill != background {
            ink = source.composite_over(fill).on_readable(fill, Self::TEXT_CONTRAST_RATIO);
        }
        let outline = if fill.ratio(surface) >= Self::INDICATOR_CONTRAST_RATIO {
            None
        } else if let Some(stroke) = ink.against(&[fill, surface], Self::INDICATOR_CONTRAST_RATIO) {
            // Do not throw away a passing pair just because its highlight blends into the row.
            Some(stroke.into())
        } else {
            // Opposite text-readable poles, too close for 3:1 and too far apart for a shared
            // outline. Move the fill farther from the row on its own side, preserving its ink.
            fill = fill
                .against_all(&[(surface, Self::INDICATOR_CONTRAST_RATIO), (ink, Self::TEXT_CONTRAST_RATIO)])
                .expect("the farther black or white pole passes both neighbors");
            ink = source.composite_over(fill).on_readable(fill, Self::TEXT_CONTRAST_RATIO);
            None
        };
        (ColorPair::new(ink.into(), fill.into()), outline)
    }
}

/// One color space and drawing appearance for an entire palette resolution.
struct Srgb<'a>(&'a app::NSColorSpace);

impl Srgb<'_> {
    fn with_appearance<T>(appearance: &app::NSAppearance, resolve: impl Fn(&Srgb<'_>) -> T) -> T {
        let result = cell::Cell::new(None);
        appearance.performAsCurrentDrawingAppearance(&StackBlock::new(|| {
            result.set(Some(resolve(&Srgb(&app::NSColorSpace::sRGBColorSpace()))));
        }));
        result.into_inner().expect("AppKit performs the drawing appearance block synchronously")
    }

    fn native(&self, color: &app::NSColor) -> skia::Color {
        let srgb = color.colorUsingColorSpace(self.0).expect("Corsica's AppKit color roles have sRGB components");
        let channel = |value: f64| (value * 255.).round() as u8;
        skia::Color::from_argb(
            channel(srgb.alphaComponent()),
            channel(srgb.redComponent()),
            channel(srgb.greenComponent()),
            channel(srgb.blueComponent()),
        )
    }
}

#[cfg(test)]
#[path = "native_chrome_test.rs"]
mod tests;
