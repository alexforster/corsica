// Copyright © Corsica project authors. All rights reserved.
// SPDX-License-Identifier: MIT OR Apache-2.0

use std::cell;

use super::super::drawing;
use super::super::interaction;
use super::super::target;
use super::choice_indicator;
use crate::form;

pub struct CheckboxFace {
    checked: cell::Cell<bool>,
    enabled: cell::Cell<bool>,
}

impl CheckboxFace {
    const VERTICAL_PADDING: f32 = 4.0;

    pub fn new(checked: bool, enabled: bool) -> Self {
        Self { checked: cell::Cell::new(checked), enabled: cell::Cell::new(enabled) }
    }

    pub fn reconcile(&self, checked: bool, enabled: bool) {
        self.checked.set(checked);
        self.enabled.set(enabled);
    }

    pub fn activation(&self, id: usize) -> Option<interaction::Activation> {
        self.enabled.get().then(|| interaction::Activation::Check(id, !self.checked.get()))
    }

    /// Intrinsic `[width, height]` in logical points.
    pub fn measure(caption: &drawing::Caption, style: &crate::ChoiceStyle) -> [f32; 2] {
        let [width, height] = caption.layout_size();
        [width + choice_indicator::Mark::CAPTION_OFFSET, (height + Self::VERTICAL_PADDING).max(style.row_height)]
    }

    pub fn paint(
        context: &drawing::ControlPaint<'_>,
        id: usize,
        frame: form::Frame,
        caption: &drawing::Caption,
        checked: bool,
        enabled: bool,
    ) {
        choice_indicator::Mark::Check.paint(
            context,
            choice_indicator::IndicatorRow {
                row: frame,
                face_height: frame.height,
                caption,
                target: target::Target::leaf(id),
                enabled,
                selected: checked,
            },
        );
    }
}
