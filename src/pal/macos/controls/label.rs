// Copyright © Corsica project authors. All rights reserved.
// SPDX-License-Identifier: MIT OR Apache-2.0

use super::super::drawing;
use crate::form;

pub struct LabelFace;

impl LabelFace {
    /// Intrinsic `[width, height]` in logical points.
    pub fn measure(caption: &drawing::Caption) -> [f32; 2] {
        caption.layout_size()
    }

    pub fn paint(context: &drawing::ControlPaint<'_>, frame: form::Frame, caption: &drawing::Caption) {
        caption.paint(context.canvas, [frame.x, frame.y], context.colors.label(true));
    }
}
