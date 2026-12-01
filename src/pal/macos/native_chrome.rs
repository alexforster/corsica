// Copyright © Corsica project authors. All rights reserved.
// SPDX-License-Identifier: MIT OR Apache-2.0

use std::f32::consts;

use skia_safe as skia;

use crate::ControlFrameStyle;
use crate::Padding;
use crate::Theme;
use crate::contrast;
use crate::form;

/// Stationary decoration on the canvas. Only the inset content rectangle is occupied
/// by the AppKit view; the selection and the field editor never have to track canvas paint.
pub enum NativeChrome {
    Textbox,
    List,
}

impl NativeChrome {
    fn inset(&self, theme: &Theme, layers: FrameLayers, max_inner_radius: f32) -> Padding {
        let edge = layers.edge();
        match self {
            Self::Textbox => {
                Padding::new(edge + theme.textbox.padding.horizontal, edge + theme.textbox.padding.vertical)
            }
            Self::List => {
                // Keep the opaque square corners of the scroll view inside the rounded surface.
                // On the diagonal of a quarter circle its edge is r - r/√2 from each side.
                let radius = (layers.radius - edge).clamp(0., max_inner_radius);
                let corner = radius * (1. - consts::FRAC_1_SQRT_2);
                Padding::new(edge + corner, edge + corner)
            }
        }
    }

    /// Whether a theme change alters the content insets in logical points, requiring re-layout
    /// or content repositioning.
    pub fn insets_changed(&self, old: &Theme, new: &Theme) -> bool {
        let old_frame = FrameLayers::new(&old.control_frame);
        let new_frame = FrameLayers::new(&new.control_frame);
        self.inset(old, old_frame, f32::MAX) != self.inset(new, new_frame, f32::MAX)
            // On a small allocation the corner term is capped independently of the edge.
            || (matches!(self, Self::List) && old_frame.edge() != new_frame.edge())
    }

    /// Expand a content `[width, height]` in logical points to its outer frame size including chrome.
    /// Caps list corner inset at the pill limit so an oversized corner radius does not inflate natural size.
    pub fn outer_size(&self, [width, height]: [f32; 2], theme: &Theme) -> [f32; 2] {
        // At the pill limit the inner circle circumscribes a square of the viewport's
        // shorter dimension. A larger requested radius need not inflate the natural size.
        let inset =
            self.inset(theme, FrameLayers::new(&theme.control_frame), width.min(height) * consts::FRAC_1_SQRT_2);
        [width + 2. * inset.horizontal, height + 2. * inset.vertical]
    }

    /// Inset an outer control frame in logical points to its AppKit content rectangle, clamping
    /// insets to half the outer extent so the returned dimensions are never negative.
    pub fn content_frame(&self, outer: form::Frame, theme: &Theme) -> form::Frame {
        let layers = FrameLayers::new(&theme.control_frame);
        let radius_limit = (outer.width.min(outer.height) * 0.5 - layers.edge()).max(0.);
        let inset = self.inset(theme, layers, radius_limit);
        let x = inset.horizontal.min(outer.width * 0.5);
        let y = inset.vertical.min(outer.height * 0.5);
        form::Frame { x: outer.x + x, y: outer.y + y, width: outer.width - 2. * x, height: outer.height - 2. * y }
    }
}

/// One- or two-tone stroked ring band used for borders and focus indicators.
#[derive(Clone, Copy, PartialEq)]
pub struct Band {
    outer: skia::Color,
    inner: Option<skia::Color>,
}

impl Band {
    pub const INDICATOR_CONTRAST_RATIO: f64 = 3.;

    pub fn solid(color: skia::Color) -> Self {
        Self { outer: color, inner: None }
    }

    pub fn outer(&self) -> skia::Color {
        self.outer
    }

    #[cfg(test)]
    pub fn inner(&self) -> Option<skia::Color> {
        self.inner
    }

    /// Produce a band whose outer edge contrasts at least 3:1 with `outside` and whose inner edge
    /// contrasts at least 3:1 with `inside`. Splits into a two-tone band when no single luminance
    /// satisfies both neighbors.
    pub fn contrasting(ink: contrast::Rgb, outside: contrast::Rgb, inside: contrast::Rgb) -> (Self, contrast::Rgb) {
        if let Some(single) = ink.against(&[outside, inside], Self::INDICATOR_CONTRAST_RATIO) {
            return (Self::solid(skia::Color::from_rgb(single.0, single.1, single.2)), single);
        }
        // The luminance intervals for these two neighbors do not intersect. Keep each
        // exposed edge legible; the two tones must also contrast where they touch.
        let outer = ink
            .against(&[outside], Self::INDICATOR_CONTRAST_RATIO)
            .expect("black or white always clears 3:1 against any backdrop");
        let inner = ink
            .against(&[inside, outer], Self::INDICATOR_CONTRAST_RATIO)
            .expect("opposite 3:1 intervals admit black or white on the inside");
        (
            Self {
                outer: skia::Color::from_rgb(outer.0, outer.1, outer.2),
                inner: Some(skia::Color::from_rgb(inner.0, inner.1, inner.2)),
            },
            outer,
        )
    }

    pub fn paint(
        &self,
        canvas: &skia::Canvas,
        outside: &skia::RRect,
        inside: &skia::RRect,
        width: f32,
        paint: &mut skia::Paint,
    ) {
        if width <= 0. || outside.is_empty() {
            return;
        }
        let mut draw_ring = |outer: &skia::RRect, inner: &skia::RRect, color| {
            paint.set_color(color);
            if inner.is_empty() {
                canvas.draw_rrect(outer, paint);
            } else {
                canvas.draw_drrect(outer, inner, paint);
            }
        };
        if let Some(inner) = self.inner {
            let middle = outside.with_inset((width * 0.5, width * 0.5));
            draw_ring(outside, &middle, self.outer);
            if !middle.is_empty() {
                draw_ring(&middle, inside, inner);
            }
        } else {
            draw_ring(outside, inside, self.outer);
        }
    }
}

/// A focus band, followed inward by a gap or by the next painted layer.
#[derive(Clone, Copy, PartialEq)]
pub struct FocusLayer {
    width: f32,
    gap: f32,
}

impl FocusLayer {
    pub const CHOICE: Self = {
        let layer = Self { width: 2., gap: 1.5 };
        // One choice ring color serves all states only while a gap isolates it from their fills.
        assert!(layer.gap > 0.);
        layer
    };

    pub const fn new(width: f32, gap: f32) -> Self {
        Self { width, gap }
    }

    /// Total radial space reserved by this focus band plus its inner gap, in logical points.
    pub const fn extent(self) -> f32 {
        self.width + self.gap
    }

    pub fn contrasting(
        self,
        ink: contrast::Rgb,
        window: contrast::Rgb,
        inner_layer: contrast::Rgb,
    ) -> (Band, contrast::Rgb) {
        let inner_neighbor = if self.gap > 0. { window } else { inner_layer };
        Band::contrasting(ink, window, inner_neighbor)
    }

    /// Paint this focus band using `shape`, where `shape(0.0)` is the outer boundary and
    /// positive `inset` shrinks inward in logical points.
    pub fn paint(
        self,
        canvas: &skia::Canvas,
        colors: Band,
        shape: impl Fn(f32) -> skia::RRect,
        paint: &mut skia::Paint,
    ) {
        if self.width > 0. {
            colors.paint(canvas, &shape(0.), &shape(self.width), self.width, paint);
        }
    }
}

#[derive(PartialEq)]
pub struct FrameColors {
    surface: skia::Color,
    border: Band,
    focus: Band,
}

impl FrameColors {
    pub fn new(surface: skia::Color, border: Band, focus: Band) -> Self {
        Self { surface, border, focus }
    }

    pub fn surface(&self) -> skia::Color {
        self.surface
    }

    pub fn set_surface(&mut self, surface: skia::Color) {
        self.surface = surface;
    }

    pub fn border(&self) -> Band {
        self.border
    }

    pub fn focus(&self) -> Band {
        self.focus
    }
}

#[derive(Clone, Copy, PartialEq)]
pub struct FrameLayers {
    radius: f32,
    focus: FocusLayer,
    border: f32,
}

impl FrameLayers {
    pub fn new(style: &ControlFrameStyle) -> Self {
        Self {
            radius: style.corner_radius,
            focus: FocusLayer::new(style.focus_ring.width, 0.),
            border: style.border.width,
        }
    }

    fn edge(self) -> f32 {
        self.focus.extent() + self.border
    }

    /// Update `colors` for increased contrast and return the resolved opaque border and focus colors.
    pub fn apply_increased_contrast(
        self,
        colors: &mut FrameColors,
        window: contrast::Rgb,
        surface: contrast::Rgb,
    ) -> (contrast::Rgb, contrast::Rgb) {
        // Neither band overlaps a fill: their translucent inks start on the window.
        let border_ink = contrast::Rgb::over(
            [colors.border.outer.r(), colors.border.outer.g(), colors.border.outer.b(), colors.border.outer.a()],
            window,
        );
        let (border_band, border_outer) = Band::contrasting(border_ink, window, surface);
        colors.border = border_band;
        let rim = if self.border > 0. { border_outer } else { surface };
        let focus_ink = contrast::Rgb::over(
            [colors.focus.outer.r(), colors.focus.outer.g(), colors.focus.outer.b(), colors.focus.outer.a()],
            window,
        );
        let (focus_band, focus_outer) = self.focus.contrasting(focus_ink, window, rim);
        colors.focus = focus_band;
        (border_outer, focus_outer)
    }

    pub fn paint(self, canvas: &skia::Canvas, bounds: skia::Rect, colors: &FrameColors, focused: bool) {
        let radius = self.radius.min(bounds.width().min(bounds.height()) * 0.5);
        let outer = skia::RRect::new_rect_xy(bounds, radius, radius);
        let shape = |inset| outer.with_inset((inset, inset));
        let border = shape(self.focus.extent());
        let surface = border.with_inset((self.border, self.border));
        let mut paint = skia::Paint::default();
        paint.set_anti_alias(true);
        // Paint bands, not nested fills: translucent system colors must not bleed into the surface.
        if focused {
            self.focus.paint(canvas, colors.focus, shape, &mut paint);
        }
        colors.border.paint(canvas, &border, &surface, self.border, &mut paint);
        if !surface.is_empty() {
            canvas.draw_rrect(surface, paint.set_color(colors.surface));
        }
    }
}
