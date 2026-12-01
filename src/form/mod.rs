// Copyright © Corsica project authors. All rights reserved.
// SPDX-License-Identifier: MIT OR Apache-2.0

//! `element` and `container` declare what the form contains. `mounted` applies
//! actions to the ViewModel and projects its current values. `layout` turns the
//! declaration and measured sizes into frames. Each control owns its behavior in
//! its namesake module; `keyed_selection` owns shared list and radio identity.

#[macro_use] // Shared size builders for elements, containers, and controls.
mod element;

mod binding;
mod button;
mod checkbox;
mod command;
mod container;
mod keyed_selection;
mod label;
mod layout;
mod list;
mod mounted;
mod radio_group;
mod textbox;

pub use binding::Binding;
pub use binding::BindingValue;
pub use button::Button;
pub use checkbox::Checkbox;
pub use command::Command;
pub use command::TargetedCommand;
pub use container::Align;
pub use container::Container;
pub use element::Element;
pub use element::Size;
pub use element::View;
pub use keyed_selection::Choice;
pub(crate) use keyed_selection::RowTarget;
pub(crate) use keyed_selection::Rows;
pub use label::Label;
pub(crate) use layout::Frame;
pub(crate) use layout::LeafMeasurement;
pub use list::List;
pub(crate) use mounted::Form;
pub(crate) use mounted::Value;
pub use radio_group::RadioGroup;
pub use textbox::Textbox;
