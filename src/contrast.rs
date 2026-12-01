// Copyright © Corsica project authors. All rights reserved.
// SPDX-License-Identifier: MIT OR Apache-2.0

use std::array;
use std::sync;

/// An opaque paint color, in the same 8-bit sRGB encoding as the renderer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    pub const BLACK: Self = Self(0, 0, 0);
    pub const WHITE: Self = Self(255, 255, 255);

    /// Straight-alpha RGBA source-over an opaque backdrop. The BGRA8Unorm canvas blends
    /// encoded sRGB components, not linear light. Round once, before measuring contrast.
    pub fn over([r, g, b, a]: [u8; 4], background: Self) -> Self {
        let alpha = u16::from(a);
        let blend = |ink, backdrop| ((u16::from(ink) * alpha + u16::from(backdrop) * (255 - alpha) + 127) / 255) as u8;
        Self(blend(r, background.0), blend(g, background.1), blend(b, background.2))
    }

    /// WCAG contrast ratio of the two displayed colors (1:1 through 21:1).
    pub fn ratio(self, other: Self) -> f64 {
        Self::contrast(self.luminance(), other.luminance())
    }

    fn contrast(left: f64, right: f64) -> f64 {
        (left.max(right) + 0.05) / (left.min(right) + 0.05)
    }

    fn luminance(self) -> f64 {
        let [r, g, b] = self.linear();
        0.2126 * r + 0.7152 * g + 0.0722 * b
    }

    fn linearize(encoded: f64) -> f64 {
        if encoded <= 0.04045 { encoded / 12.92 } else { ((encoded + 0.055) / 1.055).powf(2.4) }
    }

    fn linear(self) -> [f64; 3] {
        static LINEAR: sync::LazyLock<[f64; 256]> =
            sync::LazyLock::new(|| array::from_fn(|i| Rgb::linearize(i as f64 / 255.)));
        let table = &*LINEAR;
        [table[usize::from(self.0)], table[usize::from(self.1)], table[usize::from(self.2)]]
    }

    fn quantize(linear: f64) -> u8 {
        // Boundaries for rounding to the nearest encoded byte, expressed in linear light.
        static MIDPOINTS: sync::LazyLock<[f64; 255]> =
            sync::LazyLock::new(|| array::from_fn(|i| Rgb::linearize((i as f64 + 0.5) / 255.)));
        MIDPOINTS.partition_point(|&cut| cut <= linear) as u8
    }

    /// Keep a passing foreground bit-exact. Otherwise choose the perceptually nearest of the
    /// darker and lighter hue-preserving candidates that clear *every* fixed background. An empty
    /// `backgrounds` slice returns `Some(self)`. If no single candidate works, the caller can use
    /// separate inner and outer indicator inks.
    pub fn against(self, backgrounds: &[Self], ratio: f64) -> Option<Self> {
        self.closest(backgrounds.iter().map(|&background| (background, ratio)))
    }

    /// As `against`, but each adjacent color has its own threshold, e.g. a selection fill
    /// must contrast 7:1 with its text and 3:1 with the surrounding list surface. An empty
    /// `constraints` slice returns `Some(self)`.
    pub fn against_all(self, constraints: &[(Self, f64)]) -> Option<Self> {
        self.closest(constraints.iter().copied())
    }

    fn closest(self, constraints: impl Iterator<Item = (Self, f64)> + Clone) -> Option<Self> {
        let clears_all = |luminance| {
            constraints.clone().all(|(background, ratio)| Self::contrast(luminance, background.luminance()) >= ratio)
        };
        let initial = self.luminance();
        if clears_all(initial) {
            return Some(self);
        }

        let authored = Oklab::from(self);
        let mut nearest = None;
        let mut distance = f64::INFINITY;
        let mut consider = |color: Self, luminance| {
            if clears_all(luminance) {
                let change = authored.distance_squared(Oklab::from(color));
                if change < distance {
                    nearest = Some(color);
                    distance = change;
                }
            }
        };
        // A backdrop excludes an open interval of luminances around its own. The nearest
        // admissible interval must start or end at a bound of some backdrop. Search each
        // bound independently: a middle tone can clear black AND white even if neither
        // endpoint does. Test the actual quantized color, not a continuous solution.
        for (endpoint, end) in [(Self::BLACK, 0.), (Self::WHITE, 1.)] {
            consider(endpoint, end);
            for (background, ratio) in constraints.clone() {
                let surface = background.luminance();
                let clears_bound = |luminance: f64| {
                    if endpoint == Self::BLACK {
                        (surface + 0.05) / (luminance + 0.05) >= ratio
                    } else {
                        (luminance + 0.05) / (surface + 0.05) >= ratio
                    }
                };
                if clears_bound(initial) || !clears_bound(end) {
                    continue;
                }
                let mut miss = authored.lightness;
                let mut hit = end;
                let mut last_hit = endpoint;
                for _ in 0..24 {
                    let middle = (miss + hit) * 0.5;
                    let color = authored.at_lightness(middle);
                    let luminance = color.luminance();
                    if clears_bound(luminance) {
                        hit = middle;
                        if color != last_hit {
                            consider(color, luminance);
                            last_hit = color;
                        }
                    } else {
                        miss = middle;
                    }
                }
            }
        }
        nearest
    }

    /// Preserve the background when any ink can meet `ratio` (inclusive `1.0..=21.0`). Otherwise
    /// move it the least perceptual distance that permits black or white. The resulting surface
    /// can be shared by independently corrected text colors. Panics if `ratio` is greater than
    /// `21.0` or `NaN`.
    pub fn readable_surface(self, ratio: f64) -> Self {
        if self.ratio(Self::BLACK) >= ratio || self.ratio(Self::WHITE) >= ratio {
            return self;
        }
        let darker = self.against(&[Self::WHITE], ratio).expect("black contrasts with white at 21:1");
        let lighter = self.against(&[Self::BLACK], ratio).expect("white contrasts with black at 21:1");
        let authored = Oklab::from(self);
        if authored.distance_squared(Oklab::from(darker)) <= authored.distance_squared(Oklab::from(lighter)) {
            darker
        } else {
            lighter
        }
    }

    /// Return `(foreground, background)` meeting `ratio` (inclusive `1.0..=21.0`). Corrects the
    /// ink first; only when no foreground can meet `ratio` on the original surface may the
    /// surface itself change. Panics if `ratio` is greater than `21.0` or `NaN`.
    pub fn pair(foreground: Self, background: Self, ratio: f64) -> (Self, Self) {
        if let Some(ink) = foreground.against(&[background], ratio) {
            return (ink, background);
        }
        let surface = background.readable_surface(ratio);
        let ink = if Self::BLACK.ratio(surface) >= ratio { Self::BLACK } else { Self::WHITE };
        (ink, surface)
    }
}

impl From<Rgb> for crate::Color {
    fn from(rgb: Rgb) -> Self {
        Self::Rgb(rgb.0, rgb.1, rgb.2)
    }
}

/// OKLab (D65). Keeping the direction of (a, b) fixed is constant OKLCH hue, without
/// an angle conversion or a special angle at the neutral axis.
#[derive(Clone, Copy)]
struct Oklab {
    lightness: f64,
    a: f64,
    b: f64,
}

impl From<Rgb> for Oklab {
    fn from(rgb: Rgb) -> Self {
        let [r, g, b] = rgb.linear();
        if rgb.0 == rgb.1 && rgb.1 == rgb.2 {
            return Self { lightness: r.cbrt(), a: 0., b: 0. };
        }
        // Björn Ottosson's linear sRGB → LMS → OKLab matrices.
        let l = (0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b).cbrt();
        let m = (0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b).cbrt();
        let s = (0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b).cbrt();
        Self {
            lightness: 0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s,
            a: 1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s,
            b: 0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s,
        }
    }
}

impl Oklab {
    fn distance_squared(self, other: Self) -> f64 {
        (self.lightness - other.lightness).powi(2) + (self.a - other.a).powi(2) + (self.b - other.b).powi(2)
    }

    fn at_lightness(self, lightness: f64) -> Rgb {
        let neutral = lightness.powi(3);
        if self.a == 0. && self.b == 0. {
            let byte = Rgb::quantize(neutral);
            return Rgb(byte, byte, byte);
        }
        let dl = 0.3963377774 * self.a + 0.2158037573 * self.b;
        let dm = -0.1055613458 * self.a - 0.0638541728 * self.b;
        let ds = -0.0894841775 * self.a - 1.2914855480 * self.b;
        let linear = |chroma: f64| {
            let l = (lightness + dl * chroma).powi(3);
            let m = (lightness + dm * chroma).powi(3);
            let s = (lightness + ds * chroma).powi(3);
            [
                4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
                -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
                -0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s,
            ]
        };
        let in_gamut = |rgb: [f64; 3]| rgb.into_iter().all(|channel| (0.0..=1.0).contains(&channel));
        let mut rgb = linear(1.);
        if !in_gamut(rgb) {
            // Clipping RGB channels individually would turn a saturated ink toward a
            // different hue. Reduce only OKLCH chroma to reach the sRGB boundary.
            let mut low = 0.;
            let mut high = 1.;
            rgb = [neutral; 3];
            for _ in 0..20 {
                let middle = (low + high) * 0.5;
                let trial = linear(middle);
                if in_gamut(trial) {
                    low = middle;
                    rgb = trial;
                } else {
                    high = middle;
                }
            }
        }
        let [r, g, b] = rgb.map(Rgb::quantize);
        Rgb(r, g, b)
    }
}

#[cfg(test)]
#[path = "contrast_test.rs"]
mod tests;
