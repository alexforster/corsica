// Copyright © Corsica project authors. All rights reserved.
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Named theme presets and contrast overrides for live window restyling.

use corsica::*;

/// Selectable visual presets demonstrating adaptive roles and authored palettes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ThemePreset {
    /// Platform semantic color roles with default metrics.
    #[default]
    System,
    /// Warm ivory surfaces with editorial ink and terracotta selection.
    Paper,
    /// Crisp borders, dark slate surfaces, and cyan selection highlights.
    Blueprint,
}

impl ThemePreset {
    /// Ordered radio choices for selecting a preset in a form.
    pub fn choices() -> [Choice<Self>; 3] {
        [
            Choice::new(Self::System, "System"),
            Choice::new(Self::Paper, "Paper"),
            Choice::new(Self::Blueprint, "Blueprint"),
        ]
    }

    /// Short display label for status reporting.
    pub fn name(self) -> &'static str {
        match self {
            Self::System => "System",
            Self::Paper => "Paper",
            Self::Blueprint => "Blueprint",
        }
    }

    /// Build the `corsica::Theme` for this preset with optional `compact` density and `contrast` policy.
    pub fn resolve(self, compact: bool, contrast: Contrast) -> Theme {
        let mut theme = match self {
            Self::System => Theme::default(),
            Self::Paper => Self::paper(),
            Self::Blueprint => Self::blueprint(),
        };
        if compact {
            let metrics = Theme::compact();
            theme.spacing = metrics.spacing;
            theme.window.font_size = metrics.window.font_size;
            theme.button.padding = metrics.button.padding;
            theme.button.font_size = metrics.button.font_size;
            theme.choice.row_height = metrics.choice.row_height;
            theme.choice.header_height = metrics.choice.header_height;
            theme.choice.font_size = metrics.choice.font_size;
            theme.textbox.padding = metrics.textbox.padding;
            theme.textbox.font_size = metrics.textbox.font_size;
            theme.list.font_size = metrics.list.font_size;
            theme.list.row_height = metrics.list.row_height;
            theme.list.row_padding = metrics.list.row_padding;
        }
        theme.contrast = contrast;
        theme
    }

    fn paper() -> Theme {
        let background = Color::rgb(244, 237, 224);
        let surface = Color::rgb(251, 247, 238);
        let ink = Color::rgb(46, 36, 28);
        let muted = Color::rgb(112, 96, 80);
        let border = Color::rgb(189, 173, 150);
        let accent = Color::rgb(156, 71, 34);
        let accent_ink = Color::rgb(255, 250, 244);
        Theme {
            contrast: Contrast::System,
            spacing: Spacing { small: 6., medium: 12., large: 18. },
            window: WindowStyle { background, text: ink, secondary_text: muted, font_size: 14. },
            button: ButtonStyle {
                surface,
                text: ink,
                border: Stroke { width: 1.5, color: border },
                focus_ring: Stroke { width: 2.5, color: accent },
                corner_radius: 10.,
                padding: Padding::new(16., 7.),
                font_size: 14.,
            },
            choice: ChoiceStyle {
                surface,
                border: Stroke { width: 1.5, color: border },
                accent,
                check_mark: accent_ink,
                focus_ring: accent,
                row_height: 26.,
                header_height: 24.,
                font_size: 14.,
            },
            control_frame: ControlFrameStyle {
                surface,
                border: Stroke { width: 1.5, color: border },
                focus_ring: Stroke { width: 2.5, color: accent },
                corner_radius: 10.,
            },
            textbox: TextboxStyle { text: ink, placeholder: muted, padding: Padding::new(8., 5.), font_size: 14. },
            list: ListStyle {
                text: ink,
                font_size: 14.,
                row_height: 28.,
                row_padding: Padding::new(10., 4.),
                selection: SelectionStyle {
                    emphasized: ColorPair::new(accent_ink, accent),
                    inactive: ColorPair::new(ink, Color::rgb(230, 219, 201)),
                    inset: Padding::new(4., 2.),
                    corner_radius: 6.,
                },
            },
        }
    }

    fn blueprint() -> Theme {
        let background = Color::rgb(14, 22, 33);
        let surface = Color::rgb(20, 31, 46);
        let ink = Color::rgb(226, 238, 250);
        let muted = Color::rgb(132, 160, 190);
        let border = Color::rgb(66, 103, 145);
        let accent = Color::rgb(82, 196, 247);
        let accent_ink = Color::rgb(12, 22, 34);
        Theme {
            contrast: Contrast::System,
            spacing: Spacing { small: 4., medium: 8., large: 14. },
            window: WindowStyle { background, text: ink, secondary_text: muted, font_size: 13. },
            button: ButtonStyle {
                surface: Color::rgb(28, 44, 65),
                text: ink,
                border: Stroke { width: 1., color: border },
                focus_ring: Stroke { width: 2., color: accent },
                corner_radius: 3.,
                padding: Padding::new(14., 6.),
                font_size: 13.,
            },
            choice: ChoiceStyle {
                surface,
                border: Stroke { width: 1., color: border },
                accent,
                check_mark: accent_ink,
                focus_ring: accent,
                row_height: 24.,
                header_height: 22.,
                font_size: 13.,
            },
            control_frame: ControlFrameStyle {
                surface,
                border: Stroke { width: 1., color: border },
                focus_ring: Stroke { width: 2., color: accent },
                corner_radius: 3.,
            },
            textbox: TextboxStyle { text: ink, placeholder: muted, padding: Padding::new(6., 3.), font_size: 13. },
            list: ListStyle {
                text: ink,
                font_size: 13.,
                row_height: 24.,
                row_padding: Padding::new(8., 3.),
                selection: SelectionStyle {
                    emphasized: ColorPair::new(accent_ink, accent),
                    inactive: ColorPair::new(ink, Color::rgb(39, 59, 86)),
                    inset: Padding::new(2., 1.),
                    corner_radius: 2.,
                },
            },
        }
    }
}
