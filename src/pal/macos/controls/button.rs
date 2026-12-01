// Copyright © Corsica project authors. All rights reserved.
// SPDX-License-Identifier: MIT OR Apache-2.0

use std::cell;

use skia_safe as skia;

use super::super::drawing;
use super::super::interaction;
use super::super::target;
use crate::form;

pub struct ButtonFace {
    enabled: cell::Cell<bool>,
}

impl ButtonFace {
    const MIN_WIDTH: f32 = 48.0;

    pub fn new(enabled: bool) -> Self {
        Self { enabled: cell::Cell::new(enabled) }
    }

    pub fn reconcile(&self, enabled: bool) {
        self.enabled.set(enabled);
    }

    pub fn activation(&self, id: usize) -> Option<interaction::Activation> {
        self.enabled.get().then_some(interaction::Activation::Button(id))
    }

    /// Intrinsic `[width, height]` in logical points.
    pub fn measure(caption: &drawing::Caption, style: &crate::ButtonStyle) -> [f32; 2] {
        let [width, height] = caption.layout_size();
        [(width + 2. * style.padding.horizontal).max(Self::MIN_WIDTH), height + 2. * style.padding.vertical]
    }

    pub fn paint(
        context: &drawing::ControlPaint<'_>,
        id: usize,
        frame: form::Frame,
        caption: &drawing::Caption,
        enabled: bool,
    ) {
        let rect = skia::Rect::from_xywh(frame.x, frame.y, frame.width, frame.height);
        let target = Some(target::Target::leaf(id));
        let bezel = context.colors.button(enabled, context.pressed == target);
        bezel.paint_button(context.canvas, rect, enabled && context.focus == target);
        caption.paint(
            context.canvas,
            [rect.center_x() - caption.width() * 0.5, rect.center_y() - caption.height() * 0.5],
            bezel.face.ink,
        );
    }
}
