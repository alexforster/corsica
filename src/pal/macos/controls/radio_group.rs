// Copyright © Corsica project authors. All rights reserved.
// SPDX-License-Identifier: MIT OR Apache-2.0

use std::cell;

use skia_safe as skia;

use super::super::drawing;
use super::super::interaction;
use super::super::target;
use super::choice_indicator;
use crate::form;

/// Painting, pointer tracking and accessibility all use the same rows, in logical points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RadioLayout {
    header_height: f32,
    row_height: f32,
}

impl RadioLayout {
    /// Extract the radio header and option heights from `style`.
    pub fn from_style(style: &crate::ChoiceStyle) -> Self {
        Self { header_height: style.header_height, row_height: style.row_height }
    }

    /// Natural height in logical points for the group header plus `count` option rows.
    pub fn preferred_height(self, count: usize) -> f32 {
        self.header_height + count as f32 * self.row_height
    }

    /// Logical frame of option `option` clipped to `group`. Options past the bottom of `group`
    /// clamp to `height == 0.0`, and a partially visible last row is clipped to `group.height`.
    pub fn option_frame(self, group: form::Frame, option: usize) -> form::Frame {
        let height = group.height.max(0.0);
        let top = self.preferred_height(option);
        let y = group.y + top.min(height);
        let bottom = group.y + (top + self.row_height).min(height);
        form::Frame { y, height: bottom - y, ..group }
    }

    fn hit(self, group: form::Frame, count: usize, x: f32, y: f32) -> Option<usize> {
        if !group.contains([x, y]) || y < group.y + self.header_height {
            return None;
        }
        // Compare against the very same rounded frame edges used by AX and Skia,
        // including when the group has a fractional origin or a clipped final row.
        let mut range = 0..count;
        while !range.is_empty() {
            let option = range.start + range.len() / 2;
            let row = self.option_frame(group, option);
            if y < row.y {
                range.end = option;
            } else if y >= row.y + row.height {
                range.start = option + 1;
            } else {
                return Some(option);
            }
        }
        None
    }
}

/// Borrowed presentation inputs for painting one radio group.
pub struct RadioGroupView<'a> {
    pub id: usize,
    pub frame: form::Frame,
    pub name: &'a str,
    pub rows: &'a form::Rows,
    pub enabled: bool,
    pub selected: Option<usize>,
}

pub struct RadioFace {
    rows: form::Rows,
    selected: cell::Cell<Option<usize>>,
    enabled: cell::Cell<bool>,
}
impl RadioFace {
    pub fn new(rows: form::Rows, selected: Option<usize>, enabled: bool) -> Self {
        Self { rows, selected: cell::Cell::new(selected), enabled: cell::Cell::new(enabled) }
    }

    pub fn reconcile(&self, selected: Option<usize>, enabled: bool) {
        self.selected.set(selected);
        self.enabled.set(enabled);
    }

    /// Option index that receives focus when entering this group, or `None` when the group is empty.
    pub fn initial_option(&self) -> Option<usize> {
        (!self.rows.is_empty()).then(|| self.selected.get().unwrap_or(0))
    }

    /// Next or previous option index wrapping around the group, or `None` when the group is empty.
    pub fn adjacent_option(&self, active: usize, backwards: bool) -> Option<usize> {
        let count = self.rows.len();
        if count == 0 {
            return None;
        }
        Some(if backwards { active.checked_sub(1).unwrap_or(count - 1) } else { (active + 1) % count })
    }

    pub fn hit(&self, group: form::Frame, layout: RadioLayout, x: f32, y: f32) -> Option<usize> {
        layout.hit(group, self.rows.len(), x, y)
    }

    pub fn activation(&self, target: target::Target) -> Option<interaction::Activation> {
        if !self.enabled.get() {
            return None;
        }
        Some(interaction::Activation::Radio(target, self.rows.target(target.option?)?))
    }

    /// Intrinsic `[width, height]` in logical points.
    pub fn measure(
        captions: &mut drawing::CaptionCache,
        id: usize,
        name: &str,
        rows: &form::Rows,
        style: &crate::ChoiceStyle,
    ) -> [f32; 2] {
        let layout = RadioLayout::from_style(style);
        let mut width = captions.get(target::Target::leaf(id), name, style.font_size).layout_size()[0];
        for option in 0..rows.len() {
            let option_width =
                captions.get(target::Target::radio(id, option), rows.label(option), style.font_size).layout_size()[0];
            width = width.max(option_width + choice_indicator::Mark::CAPTION_OFFSET);
        }
        [width, layout.preferred_height(rows.len())]
    }

    pub fn paint(
        context: &drawing::ControlPaint<'_>,
        captions: &mut drawing::CaptionCache,
        group: RadioGroupView<'_>,
        style: &crate::ChoiceStyle,
    ) {
        let RadioGroupView { id, frame, name, rows, enabled, selected } = group;
        let layout = RadioLayout::from_style(style);
        let canvas = context.canvas;
        let header = canvas.save();
        canvas.clip_rect(skia::Rect::from_xywh(frame.x, frame.y, frame.width, layout.header_height), None, false);
        let title = captions.get(target::Target::leaf(id), name, style.font_size);
        title.paint(
            canvas,
            [frame.x, frame.y + (layout.header_height - title.height()) * 0.5],
            context.colors.label(enabled),
        );
        canvas.restore_to_count(header);
        for option in 0..rows.len() {
            let row = layout.option_frame(frame, option);
            if row.height <= 0.0 {
                break;
            }
            // A clipped last option exposes only the top of its ordinary, fixed-height face.
            choice_indicator::Mark::Dot.paint(
                context,
                choice_indicator::IndicatorRow {
                    row,
                    face_height: layout.row_height,
                    caption: captions.get(target::Target::radio(id, option), rows.label(option), style.font_size),
                    target: target::Target::radio(id, option),
                    enabled,
                    selected: selected == Some(option),
                },
            );
        }
    }
}

#[cfg(test)]
#[path = "radio_group_test.rs"]
mod tests;
