// Copyright © Corsica project authors. All rights reserved.
// SPDX-License-Identifier: MIT OR Apache-2.0

/// An opaque sRGB color or a role resolved in the window's current system appearance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Color {
    /// Red, green and blue components in sRGB, each in 0..=255.
    Rgb(u8, u8, u8),
    /// Follows the platform appearance, including its accessibility variants.
    System(SystemColor),
}
impl Color {
    /// A fixed opaque color, independent of light or dark appearance.
    pub const fn rgb(red: u8, green: u8, blue: u8) -> Self {
        Self::Rgb(red, green, blue)
    }
}

/// Platform color roles. Prefer these when a fixed color would obscure text in another appearance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SystemColor {
    /// Window canvas.
    WindowBackground,
    /// Control content surface.
    Surface,
    /// Regular control text.
    Text,
    /// Secondary or deemphasized label.
    SecondaryText,
    /// Control outline.
    Border,
    /// Keyboard focus indicator.
    Focus,
    /// System accent.
    Accent,
    /// Background of an emphasized selection.
    SelectionBackground,
    /// Text on an emphasized selection.
    SelectionText,
    /// Background of an unemphasized selection.
    InactiveSelectionBackground,
    /// Text on an unemphasized selection.
    InactiveSelectionText,
}

/// Foreground and background chosen together for contrast.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ColorPair {
    /// Text or symbol color.
    pub foreground: Color,
    /// Surface behind the foreground.
    pub background: Color,
}
impl ColorPair {
    /// Specify the ink first, then its background.
    pub const fn new(foreground: Color, background: Color) -> Self {
        Self { foreground, background }
    }
}

/// Insets in logical points, applied on *each* corresponding edge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Padding {
    /// Left and right inset.
    pub horizontal: f32,
    /// Top and bottom inset.
    pub vertical: f32,
}
impl Padding {
    /// Set horizontal and vertical insets independently.
    pub const fn new(horizontal: f32, vertical: f32) -> Self {
        Self { horizontal, vertical }
    }
    #[cfg(target_os = "macos")]
    fn normalized(self) -> Self {
        Self::new(
            if self.horizontal.is_finite() { self.horizontal.max(0.) } else { 0. },
            if self.vertical.is_finite() { self.vertical.max(0.) } else { 0. },
        )
    }
}

/// The width and color of an outline in logical points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stroke {
    /// Width; zero removes this stroke.
    pub width: f32,
    /// Stroke color.
    pub color: Color,
}
/// Window canvas and label presentation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WindowStyle {
    /// Window canvas clear color.
    pub background: Color,
    /// Primary label and caption text color.
    pub text: Color,
    /// Disabled or secondary text color.
    pub secondary_text: Color,
    /// System font size in points for labels.
    pub font_size: f32,
}
/// Push button presentation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ButtonStyle {
    /// Button face fill color.
    pub surface: Color,
    /// Button caption color.
    pub text: Color,
    /// Border stroke around the button face.
    pub border: Stroke,
    /// Keyboard focus ring stroke.
    pub focus_ring: Stroke,
    /// Outer corner radius in points.
    pub corner_radius: f32,
    /// Horizontal and vertical padding around the caption.
    pub padding: Padding,
    /// System font size in points.
    pub font_size: f32,
}
/// Checkbox and radio group presentation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChoiceStyle {
    /// Unchecked indicator fill color.
    pub surface: Color,
    /// Unchecked indicator border stroke.
    pub border: Stroke,
    /// Checked indicator fill color.
    pub accent: Color,
    /// Checkmark or radio dot color on the checked fill.
    pub check_mark: Color,
    /// Keyboard focus ring color.
    pub focus_ring: Color,
    /// Height of one checkbox or radio option row in points.
    pub row_height: f32,
    /// Height of a radio group's header caption in points.
    pub header_height: f32,
    /// System font size in points for choice captions and radio headers.
    pub font_size: f32,
}
/// Stationary chrome shared by textboxes and lists.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ControlFrameStyle {
    /// Control background, including the empty portion of a list.
    pub surface: Color,
    /// Border inside the focus ring.
    pub border: Stroke,
    /// Space for this ring is reserved even when the control is not focused.
    pub focus_ring: Stroke,
    /// Outer corner radius in points.
    pub corner_radius: f32,
}
/// Editable text style. The native text field still owns the caret, composition, and text selection.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextboxStyle {
    /// Committed text color.
    pub text: Color,
    /// Placeholder text color shown when the field is empty.
    pub placeholder: Color,
    /// Content inset in addition to reserved control chrome.
    pub padding: Padding,
    /// System font size in points.
    pub font_size: f32,
}
/// Paint for a list's selected row. Not a selection binding or focus request.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SelectionStyle {
    /// Colors when the native table emphasizes its selection.
    pub emphasized: ColorPair,
    /// Colors when the selection remains but is no longer emphasized.
    pub inactive: ColorPair,
    /// Inset of the selection highlight from row edges.
    pub inset: Padding,
    /// Highlight corner radius in points.
    pub corner_radius: f32,
}
/// Single-selection list styling. More allocated space exposes more rows; it does not stretch them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ListStyle {
    /// Text color of unselected rows.
    pub text: Color,
    /// System font size in points.
    pub font_size: f32,
    /// Minimum full row height. The font and row padding may require more space.
    pub row_height: f32,
    /// Content inset on each side of a row's text.
    pub row_padding: Padding,
    /// Active and inactive row selection.
    pub selection: SelectionStyle,
}
/// Point values for the three container spacing tokens.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spacing {
    /// Tight spacing within a group.
    pub small: f32,
    /// Normal separation between groups.
    pub medium: f32,
    /// Generous separation or outer inset.
    pub large: f32,
}
/// A container gap or uniform inset. Literal points do not change with the theme.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Space {
    /// Resolve `theme.spacing.small`.
    Small,
    /// Resolve `theme.spacing.medium`.
    Medium,
    /// Resolve `theme.spacing.large`.
    Large,
    /// An explicit distance in logical points.
    Points(f32),
}
impl From<f32> for Space {
    fn from(value: f32) -> Self {
        Self::Points(value)
    }
}
impl Space {
    /// The nonnegative, finite distance represented by this token or literal.
    pub fn resolve(self, spacing: &Spacing) -> f32 {
        let value = match self {
            Self::Small => spacing.small,
            Self::Medium => spacing.medium,
            Self::Large => spacing.large,
            Self::Points(value) => value,
        };
        if value.is_finite() { value.max(0.) } else { 0. }
    }
}

/// Per-window policy for correcting contrast after resolving the window's appearance.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Contrast {
    /// Follow the system's Increase Contrast setting.
    #[default]
    System,
    /// Apply contrast correction even when the system hasn't requested it.
    Increased,
    /// Do not correct authored colors. System color roles still follow the window appearance.
    Standard,
}

/// Per-window presentation values. All dimensions are logical points. Negative and nonfinite
/// lengths resolve to zero; nonpositive or nonfinite font sizes use the default font size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Theme {
    /// Contrast policy; never mutates this theme's authored colors.
    pub contrast: Contrast,
    /// Named distances referenced by the layout declaration.
    pub spacing: Spacing,
    /// Window canvas and label presentation.
    pub window: WindowStyle,
    /// Push button presentation.
    pub button: ButtonStyle,
    /// Checkbox and radio group presentation.
    pub choice: ChoiceStyle,
    /// Chrome shared by textboxes and lists.
    pub control_frame: ControlFrameStyle,
    /// Textbox content style.
    pub textbox: TextboxStyle,
    /// List rows and selection.
    pub list: ListStyle,
}
impl Default for Theme {
    fn default() -> Self {
        use SystemColor::*;
        let system = Color::System;
        Self {
            contrast: Contrast::System,
            spacing: Spacing { small: 4., medium: 8., large: 12. },
            window: WindowStyle {
                background: system(WindowBackground),
                text: system(Text),
                secondary_text: system(SecondaryText),
                font_size: Self::DEFAULT_FONT_SIZE,
            },
            button: ButtonStyle {
                surface: system(Surface),
                text: system(Text),
                border: Stroke { width: 1., color: system(Border) },
                focus_ring: Stroke { width: 2.5, color: system(Focus) },
                corner_radius: 7.,
                padding: Padding::new(14., 6.),
                font_size: Self::DEFAULT_FONT_SIZE,
            },
            choice: ChoiceStyle {
                surface: system(Surface),
                border: Stroke { width: 1., color: system(Border) },
                accent: system(Accent),
                check_mark: system(SelectionText),
                focus_ring: system(Focus),
                row_height: 24.,
                header_height: 22.,
                font_size: Self::DEFAULT_FONT_SIZE,
            },
            control_frame: ControlFrameStyle {
                surface: system(Surface),
                border: Stroke { width: 1., color: system(Border) },
                focus_ring: Stroke { width: 2., color: system(Focus) },
                corner_radius: 7.,
            },
            textbox: TextboxStyle {
                text: system(Text),
                placeholder: system(SecondaryText),
                padding: Padding::new(5., 3.),
                font_size: Self::DEFAULT_FONT_SIZE,
            },
            list: ListStyle {
                text: system(Text),
                font_size: Self::DEFAULT_FONT_SIZE,
                row_height: 24.,
                row_padding: Padding::new(6., 3.),
                selection: SelectionStyle {
                    emphasized: ColorPair::new(system(SelectionText), system(SelectionBackground)),
                    inactive: ColorPair::new(system(InactiveSelectionText), system(InactiveSelectionBackground)),
                    inset: Padding::new(2., 1.),
                    corner_radius: 4.,
                },
            },
        }
    }
}
impl Theme {
    const DEFAULT_FONT_SIZE: f32 = 13.;

    /// Tighter spacing and metrics with the same adaptive colors as the comfortable default.
    pub fn compact() -> Self {
        let defaults = Self::default();
        Self {
            spacing: Spacing { small: 2., medium: 4., large: 6. },
            window: WindowStyle { font_size: 12., ..defaults.window },
            button: ButtonStyle { padding: Padding::new(10., 4.), font_size: 12., ..defaults.button },
            choice: ChoiceStyle { row_height: 20., header_height: 18., font_size: 12., ..defaults.choice },
            textbox: TextboxStyle { padding: Padding::new(3., 1.), font_size: 12., ..defaults.textbox },
            list: ListStyle { font_size: 12., row_height: 18., row_padding: Padding::new(4., 1.), ..defaults.list },
            ..defaults
        }
    }
    #[cfg(target_os = "macos")]
    pub(crate) fn normalized(mut self) -> Self {
        for value in [
            &mut self.spacing.small,
            &mut self.spacing.medium,
            &mut self.spacing.large,
            &mut self.button.border.width,
            &mut self.button.focus_ring.width,
            &mut self.button.corner_radius,
            &mut self.choice.border.width,
            &mut self.choice.row_height,
            &mut self.choice.header_height,
            &mut self.control_frame.border.width,
            &mut self.control_frame.focus_ring.width,
            &mut self.control_frame.corner_radius,
            &mut self.list.selection.corner_radius,
            &mut self.list.row_height,
        ] {
            *value = if value.is_finite() { value.max(0.) } else { 0. };
        }
        self.button.padding = self.button.padding.normalized();
        self.textbox.padding = self.textbox.padding.normalized();
        self.list.row_padding = self.list.row_padding.normalized();
        self.list.selection.inset = self.list.selection.inset.normalized();
        for size in [
            &mut self.window.font_size,
            &mut self.button.font_size,
            &mut self.choice.font_size,
            &mut self.textbox.font_size,
            &mut self.list.font_size,
        ] {
            if !size.is_finite() || *size <= 0. {
                *size = Self::DEFAULT_FONT_SIZE;
            }
        }
        self
    }
}
