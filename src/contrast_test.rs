// Copyright © Corsica project authors. All rights reserved.
// SPDX-License-Identifier: MIT OR Apache-2.0

use super::*;

fn gray(byte: u8) -> Rgb {
    Rgb(byte, byte, byte)
}

#[test]
fn wcag_uses_linear_luminance_of_displayed_bytes() {
    assert_eq!(Rgb::BLACK.ratio(Rgb::WHITE), 21.);
    assert!((gray(119).ratio(Rgb::WHITE) - 4.47809).abs() < 0.00001);
    assert!((Rgb(255, 0, 0).ratio(Rgb::WHITE) - 3.99848).abs() < 0.00001);
}

#[test]
fn compositing_precedes_contrast_correction() {
    let surface = Rgb(0, 255, 100);
    assert_eq!(Rgb::over([255, 0, 100, 128], surface), Rgb(128, 127, 100));
    assert_eq!(Rgb::over([12, 34, 56, 0], surface), surface);
    assert_eq!(Rgb::over([12, 34, 56, 255], surface), Rgb(12, 34, 56));
    let ink = Rgb::over([0, 0, 0, 128], Rgb::WHITE);
    assert_eq!(Rgb::pair(ink, Rgb::WHITE, 7.), (gray(89), Rgb::WHITE));
}

#[test]
fn already_passing_colors_remain_bit_exact() {
    let ink = Rgb(15, 33, 57);
    let paper = Rgb(251, 238, 207);
    assert_eq!(Rgb::pair(ink, paper, 7.), (ink, paper));
    assert_eq!(ink.against(&[paper, Rgb::WHITE], 7.), Some(ink));
    assert_eq!(paper.readable_surface(7.), paper);
}

#[test]
fn gray_on_gray_chooses_the_closest_passing_lightness_on_either_side() {
    let paper = gray(119);
    // Both polarities can meet 3:1 here. Independently enumerate all possible
    // hue-preserving outputs for a neutral source, including for identical colors.
    for ink in [gray(82), paper, gray(160)] {
        let reference = Oklab::from(ink);
        let cost = |color: &Rgb| reference.distance_squared(Oklab::from(*color));
        let nearest = (0..=255)
            .map(gray)
            .filter(|color| color.ratio(paper) >= 3.)
            .min_by(|a, b| cost(a).total_cmp(&cost(b)))
            .unwrap();
        assert_eq!(Rgb::pair(ink, paper, 3.), (nearest, paper));
    }
}

#[test]
fn saturated_inks_keep_hue_and_only_lose_chroma_at_the_gamut_boundary() {
    for (ink, paper) in [(Rgb(255, 255, 0), Rgb::WHITE), (Rgb(0, 0, 255), Rgb::BLACK)] {
        let adjusted = ink.against(&[paper], 7.).unwrap();
        assert!(adjusted.ratio(paper) >= 7.);
        let before = Oklab::from(ink);
        let after = Oklab::from(adjusted);
        let chroma = before.a.hypot(before.b);
        let mapped_chroma = after.a.hypot(after.b);
        assert!(mapped_chroma > 0.05 && mapped_chroma < chroma);
        let hue_alignment = (before.a * after.a + before.b * after.b) / (chroma * mapped_chroma);
        assert!(hue_alignment > 0.999, "{ink:?} → {adjusted:?} rotated hue");
    }
    // Desaturated ink can change lightness without running out of gamut.
    let ink = Rgb(135, 117, 110);
    let result = Oklab::from(ink.against(&[Rgb::WHITE], 7.).unwrap());
    let source = Oklab::from(ink);
    assert!((source.a - result.a).hypot(source.b - result.b) < 0.003);
}

#[test]
fn impossible_foreground_moves_the_background_minimally_for_an_endpoint() {
    for (paper, endpoint, adjusted) in [(gray(128), Rgb::BLACK, gray(149)), (gray(110), Rgb::WHITE, gray(89))] {
        assert_eq!(paper.against(&[paper], 7.), None);
        assert_eq!(Rgb::pair(paper, paper, 7.), (endpoint, adjusted));
        assert_eq!(paper.readable_surface(7.), adjusted);
    }
}

#[test]
fn selection_fill_can_use_different_text_and_indicator_ratios() {
    let surface = gray(33);
    let text = Rgb::BLACK;
    let selected = gray(100).against_all(&[(surface, 3.), (text, 7.)]).unwrap();
    assert_eq!(selected, gray(149));
    assert!(selected.ratio(text) >= 7.);
    assert!((3.0..7.0).contains(&selected.ratio(surface)));
    assert!(gray(148).ratio(text) < 7.);
}

#[test]
fn multiple_backgrounds_can_require_a_quantized_middle_tone_or_have_no_solution() {
    let backdrops = [Rgb::BLACK, Rgb::WHITE];
    // Rounding the continuous 3:1 boundaries to 89 and 149 would miss the target.
    assert!(gray(89).ratio(Rgb::BLACK) < 3.);
    assert!(gray(149).ratio(Rgb::WHITE) < 3.);
    assert_eq!(Rgb::BLACK.against(&backdrops, 3.), Some(gray(90)));
    assert_eq!(Rgb::WHITE.against(&backdrops, 3.), Some(gray(148)));
    assert_eq!(gray(128).against(&backdrops, 7.), None);
}
