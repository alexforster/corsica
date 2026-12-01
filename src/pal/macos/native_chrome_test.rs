// Copyright © Corsica project authors. All rights reserved.
// SPDX-License-Identifier: MIT OR Apache-2.0

use super::*;
use crate::contrast::Rgb;

fn swatches() -> Swatches {
    Swatches {
        window: skia::Color::WHITE,
        text: skia::Color::BLACK,
        secondary_text: skia::Color::from_argb(80, 0, 0, 0),
        border: skia::Color::from_argb(30, 2, 8, 14),
        focus: skia::Color::from_argb(90, 135, 140, 190),
        surface: ControlStates {
            normal: skia::Color::WHITE,
            pressed: skia::Color::BLACK,
            disabled: Rgb(128, 128, 128).to_skia(),
        },
        accent: ControlStates {
            normal: Rgb(245, 228, 126).to_skia(),
            pressed: Rgb(40, 30, 18).to_skia(),
            disabled: skia::Color::from_argb(70, 80, 80, 80),
        },
        selection_text: skia::Color::WHITE,
        selection_background: Rgb(31, 51, 85).to_skia(),
        inactive_text: skia::Color::BLACK,
        inactive_background: Rgb(240, 240, 240).to_skia(),
    }
}

fn rgb(color: Color) -> Rgb {
    let Color::Rgb(r, g, b) = color else { panic!("increased-contrast native colors must be opaque sRGB") };
    Rgb(r, g, b)
}

fn opaque(color: skia::Color) -> Rgb {
    assert_eq!(color.a(), 255);
    Rgb(color.r(), color.g(), color.b())
}

fn assert_band(band: native_chrome::Band, outside: Rgb, inside: Rgb) {
    let outer = opaque(band.outer());
    let inner = opaque(band.inner().unwrap_or(band.outer()));
    assert!(outer.ratio(outside) >= 3.);
    assert!(inner.ratio(inside) >= 3.);
    if band.inner().is_some() {
        assert!(outer.ratio(inner) >= 3.);
    }
}

#[test]
fn transparent_roles_composite_on_the_actual_surface_and_passing_inks_survive() {
    let mut colors = swatches();
    colors.window = Rgb(176, 190, 205).to_skia();
    colors.surface.normal = skia::Color::from_argb(120, 255, 255, 255);
    colors.text = skia::Color::from_argb(238, 2, 8, 20);
    let mut theme = Theme::default();
    theme.list.text = Color::rgb(18, 22, 63);
    let resolved = ResolvedTheme::resolve(&theme, &colors, true);
    let window = opaque(colors.window);
    let surface = Rgb::over([255, 255, 255, 120], window);
    assert_eq!(resolved.palette().frame.surface(), surface.to_skia());
    assert_eq!(rgb(resolved.theme().control_frame.surface), surface);
    assert_eq!(rgb(resolved.theme().textbox.text), Rgb::over([2, 8, 20, 238], surface));
    assert_eq!(resolved.palette().label(true), Rgb::over([2, 8, 20, 238], window).to_skia());
    assert_eq!(resolved.theme().list.text, theme.list.text);
}

#[test]
fn unreadable_shared_surface_is_adjusted_for_both_native_controls() {
    let mut theme = Theme::compact();
    let gray = Rgb(128, 128, 128);
    theme.control_frame.surface = gray.into();
    theme.textbox.text = gray.into();
    theme.list.text = Color::rgb(203, 214, 199);
    let resolved = ResolvedTheme::resolve(&theme, &swatches(), true);
    let surface = rgb(resolved.theme().control_frame.surface);
    assert_ne!(surface, gray);
    assert_eq!(resolved.palette().frame.surface(), surface.to_skia());
    assert!(rgb(resolved.theme().textbox.text).ratio(surface) >= 7.);
    assert!(rgb(resolved.theme().list.text).ratio(surface) >= 7.);
}

#[test]
fn selection_outline_preserves_pairs_and_unoutlineable_selection_preserves_ink() {
    let mut theme = Theme::default();
    let surface = Rgb(158, 158, 158);
    theme.control_frame.surface = surface.into();
    theme.list.selection.emphasized = ColorPair::new(Rgb::BLACK.into(), surface.into());
    theme.list.selection.inactive = ColorPair::new(Rgb::WHITE.into(), Color::rgb(85, 85, 85));
    let resolved = ResolvedTheme::resolve(&theme, &swatches(), true);
    let selection = resolved.theme().list.selection;
    assert_eq!(selection.emphasized, theme.list.selection.emphasized);
    assert!(rgb(resolved.selection_outlines().emphasized.unwrap()).ratio(surface) >= 3.);
    assert_eq!(resolved.selection_outlines().inactive, None);
    assert_eq!(selection.inactive.foreground, theme.list.selection.inactive.foreground);
    let fill = rgb(selection.inactive.background);
    assert!(fill.ratio(surface) >= 3.);
    assert!(fill.ratio(rgb(selection.inactive.foreground)) >= 7.);
}

#[test]
fn labels_faces_marks_and_indicators_meet_their_own_state_backdrops() {
    let resolved = ResolvedTheme::resolve(&Theme::default(), &swatches(), true);
    let palette = resolved.palette();
    let window = opaque(palette.window);
    assert_band(palette.choice_focus, window, window);
    for enabled in [true, false] {
        assert!(opaque(palette.label(enabled)).ratio(window) >= 7.);
    }
    for (enabled, pressed) in [(true, false), (true, true), (false, false)] {
        let bezel = palette.button(enabled, pressed);
        let fill = opaque(bezel.face.fill);
        assert!(opaque(bezel.face.ink).ratio(fill) >= 7.);
        assert_band(bezel.border, window, fill);
        assert_band(bezel.focus, window, opaque(bezel.border.outer()));
        let checked = palette.checked(enabled, pressed);
        let fill = opaque(checked.fill);
        assert!(fill.ratio(window) >= 3.);
        assert!(opaque(checked.ink).ratio(fill) >= 3.);
    }
}

#[test]
fn focus_fallback_paints_two_distinct_bands_against_their_actual_neighbors() {
    let mut colors = swatches();
    colors.window = Rgb(85, 85, 85).to_skia();
    let mut theme = Theme::default();
    theme.control_frame.surface = Color::rgb(158, 158, 158);
    theme.control_frame.focus_ring.width = 4.;
    theme.control_frame.border.width = 0.;
    theme.control_frame.corner_radius = 0.;
    let resolved = ResolvedTheme::resolve(&theme, &colors, true);
    let palette = resolved.palette();
    let frame = &palette.frame;
    assert_band(frame.focus(), opaque(palette.window), opaque(frame.surface()));
    let inner = frame.focus().inner().expect("no single luminance can clear these two surfaces");

    let mut raster = skia::surfaces::raster_n32_premul((40, 32)).unwrap();
    let canvas = raster.canvas();
    canvas.clear(palette.window);
    resolved.frame_layers().paint(canvas, skia::Rect::from_xywh(4., 4., 32., 24.), frame, true);
    let pixels = raster.peek_pixels().unwrap();
    assert_eq!(pixels.get_color((2, 16)), palette.window);
    assert_eq!(pixels.get_color((5, 16)), frame.focus().outer());
    assert_eq!(pixels.get_color((7, 16)), inner);
    assert_eq!(pixels.get_color((9, 16)), frame.surface());
}
