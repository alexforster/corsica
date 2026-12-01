// Copyright © Corsica project authors. All rights reserved.
// SPDX-License-Identifier: MIT OR Apache-2.0

use super::button;
use super::checkbox;
use super::container;
use super::keyed_selection;
use super::label;
use super::list;
use super::textbox;

// Inherent setters preserve the declaration's type, including its control-specific builders.
macro_rules! size_setters {
    () => {
        /// Set how layout allocates this element's outer width.
        pub fn width(mut self, width: $crate::Size) -> Self {
            self.sizing.width = width;
            self
        }

        /// Set how layout allocates this element's outer height.
        pub fn height(mut self, height: $crate::Size) -> Self {
            self.sizing.height = height;
            self
        }
    };
}

/// Declares a form once, when its ViewModel is mounted.
pub trait View {
    /// The UI-thread-owned state operated on by this form.
    type ViewModel;

    /// Declare the controls in reading order; called once per mount.
    fn build(&self) -> Element<Self::ViewModel>;
}

/// The size of a control or container on one axis, in logical points.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Size {
    /// Use the measured extent without shrinking it. A natural root container fills the
    /// viewport; a nested container measures its contents instead.
    #[default]
    Natural,
    /// Share the remaining space equally with other fills on the parent's main axis, or
    /// stretch across its content box on the cross axis, regardless of alignment.
    /// A fill may receive zero space. At the root it fills the viewport on this axis.
    Fill,
    /// An exact outer extent, including any padding. Negative or nonfinite values mean zero.
    Points(f32),
}

#[derive(Clone, Copy, Default)]
pub struct Sizing {
    pub width: Size,
    pub height: Size,
}

/// A declared control or group. The declaration order is the reading and traversal order.
pub struct Element<VM> {
    sizing: Sizing,
    node: Node<VM>,
}

impl<VM> Element<VM> {
    size_setters!();

    pub(super) fn control(sizing: Sizing, control: Control<VM>) -> Self {
        Self { sizing, node: Node::Control(control) }
    }

    pub(super) fn group(sizing: Sizing, group: container::Group<VM>) -> Self {
        Self { sizing, node: Node::Group(group) }
    }

    pub(super) fn into_parts(self) -> (Sizing, Node<VM>) {
        (self.sizing, self.node)
    }
}

pub enum Node<VM> {
    Group(container::Group<VM>),
    Control(Control<VM>),
}

pub enum Control<VM> {
    Textbox(textbox::TextboxControl<VM>),
    Checkbox(checkbox::CheckboxControl<VM>),
    List(Box<dyn list::MountedList<VM>>),
    RadioGroup(Box<dyn keyed_selection::BoundSelection<VM>>),
    Button(button::ButtonControl<VM>),
    Label(label::LabelControl<VM>),
}
