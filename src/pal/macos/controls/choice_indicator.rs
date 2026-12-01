// Copyright © Corsica project authors. All rights reserved.
// SPDX-License-Identifier: MIT OR Apache-2.0

use skia_safe as skia;

use super::super::drawing;
use super::super::native_chrome;
use super::super::target;
use crate::form;

#[derive(Clone, Copy)]
pub enum Mark {
    Check,
    Dot,
}

/// Inputs describing one painted checkbox or radio option row.
pub struct IndicatorRow<'a> {
    pub row: form::Frame,
    pub face_height: f32,
    pub caption: &'a drawing::Caption,
    pub target: target::Target,
    pub enabled: bool,
    pub selected: bool,
}

impl Mark {
    const INDICATOR_RADIUS: f32 = 7.5;
    const CAPTION_GAP: f32 = 4.0;
    const OUTER_RADIUS: f32 = Self::INDICATOR_RADIUS + native_chrome::FocusLayer::CHOICE.extent();

    /// Horizontal distance from the control's leading edge to its caption, in logical points.
    /// Leaves room for the indicator, its focus ring, and a gap before the label.
    pub const CAPTION_OFFSET: f32 = Self::OUTER_RADIUS * 2.0 + Self::CAPTION_GAP;

    /// Paint the indicator and caption clipped to `item.row`, vertically centering the indicator within
    /// `item.face_height` (which may exceed `item.row.height` for a clipped final radio row).
    pub fn paint(self, context: &drawing::ControlPaint<'_>, item: IndicatorRow<'_>) {
        let IndicatorRow { row, face_height, caption, target, enabled, selected } = item;
        let drawing::ControlPaint { canvas, colors, focus, pressed } = *context;
        let saved = canvas.save();
        canvas.clip_rect(skia::Rect::from_xywh(row.x, row.y, row.width, row.height), None, false);
        let focus_layer = native_chrome::FocusLayer::CHOICE;
        let center_x = row.x + Self::OUTER_RADIUS;
        let center_y = row.y + face_height * 0.5;
        let mut paint = skia::Paint::default();
        paint.set_anti_alias(true);
        let shape = |radius: f32| {
            let face = skia::Rect::from_xywh(center_x - radius, center_y - radius, radius * 2.0, radius * 2.0);
            let corner = match self {
                Self::Check => (radius - 4.0).max(2.0),
                Self::Dot => radius,
            };
            skia::RRect::new_rect_xy(face, corner, corner)
        };
        if enabled && focus == Some(target) {
            focus_layer.paint(canvas, colors.choice_focus, |inset| shape(Self::OUTER_RADIUS - inset), &mut paint);
        }
        let is_pressed = pressed == Some(target);
        let indicator = shape(Self::INDICATOR_RADIUS);
        if selected {
            let face = colors.checked(enabled, is_pressed);
            canvas.draw_rrect(indicator, paint.set_color(face.fill));
            paint.set_color(face.ink);
            match self {
                Self::Dot => {
                    canvas.draw_circle((center_x, center_y), 3.0, &paint);
                }
                Self::Check => {
                    paint.set_stroke_width(1.9).set_stroke_cap(skia::paint::Cap::Round);
                    canvas.draw_line((center_x - 4.0, center_y), (center_x - 1.0, center_y + 3.0), &paint);
                    canvas.draw_line((center_x - 1.0, center_y + 3.0), (center_x + 4.3, center_y - 3.4), &paint);
                }
            }
        } else {
            let bezel = colors.choice(enabled, is_pressed);
            bezel.paint_face(canvas, indicator, &mut paint);
        }
        caption.paint(canvas, [row.x + Self::CAPTION_OFFSET, center_y - caption.height() * 0.5], colors.label(enabled));
        canvas.restore_to_count(saved);
    }
}
