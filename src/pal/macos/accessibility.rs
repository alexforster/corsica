// Copyright © Corsica project authors. All rights reserved.
// SPDX-License-Identifier: MIT OR Apache-2.0

use std::cell;
use std::ptr;
use std::rc;

use super::controls;
use super::target;
use crate::form;

// Declaration indices (including native leaves) occupy the low half of the ID space.
// A radio child's ID is the bitwise complement of its nonzero slot in the mounted
// tree. Vec slots fit in isize, so neither the declaration IDs nor ROOT can collide.
const ROOT: accesskit::NodeId = accesskit::NodeId(u64::MAX);

/// Maps form declaration indices to their positions among the canvas adapter's top-level children.
pub struct ContributionOrder(Box<[usize]>);

impl ContributionOrder {
    /// Return the index of `declaration` among the canvas's top-level accessibility children,
    /// or `None` for native (non-drawn) controls.
    pub fn drawn_index(&self, declaration: usize) -> Option<usize> {
        self.0.binary_search(&declaration).ok()
    }
}

/// Accessibility action decoded from an AppKit / AccessKit request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Focus(target::Target),
    Press(target::Target),
    /// Request a specific checked state (not a toggle delta).
    Check {
        target: target::Target,
        checked: bool,
    },
}

struct ActionHandler<F> {
    snapshot: rc::Rc<cell::RefCell<Snapshot>>,
    enqueue: F,
}

impl<F: Fn(Action)> accesskit::ActionHandler for ActionHandler<F> {
    fn do_action(&mut self, request: accesskit::ActionRequest) {
        let action = self.snapshot.borrow().action(request);
        if let Some(action) = action {
            (self.enqueue)(action);
        }
    }
}

struct Activation(rc::Rc<cell::RefCell<Snapshot>>);

impl accesskit::ActivationHandler for Activation {
    fn request_initial_tree(&mut self) -> Option<accesskit::TreeUpdate> {
        let mut snapshot = self.0.borrow_mut();
        snapshot.activated = true;
        snapshot.presented.then(|| snapshot.tree.clone())
    }
}

struct Snapshot {
    tree: accesskit::TreeUpdate,
    // starts[id]..starts[id + 1] contains a leaf then its options, or is empty for a native leaf.
    starts: Vec<usize>,
    drawn_declarations: Box<[usize]>,
    presented: bool,
    activated: bool,
}

impl Snapshot {
    fn mounted(values: &[form::Value]) -> Self {
        // The transparent root exposes one child per *drawn* declaration. The native
        // form interleaves these children with the original AppKit accessibility subtrees.
        let mut nodes = Vec::with_capacity(values.len() + 1);
        nodes.push((ROOT, accesskit::Node::new(accesskit::Role::GenericContainer)));
        let mut starts = Vec::with_capacity(values.len() + 1);
        let mut drawn_declarations = Vec::new();
        for (declaration_id, value) in values.iter().enumerate() {
            let start = nodes.len();
            starts.push(start);
            let node = match value {
                form::Value::Textbox { .. } | form::Value::List { .. } => continue,
                form::Value::Button { name, .. } => Self::labeled_node(accesskit::Role::Button, name),
                form::Value::Checkbox { name, .. } => Self::labeled_node(accesskit::Role::CheckBox, name),
                form::Value::RadioGroup { name, .. } => Self::labeled_node(accesskit::Role::RadioGroup, name),
                form::Value::Label { .. } => accesskit::Node::new(accesskit::Role::Label),
            };
            let node_id = accesskit::NodeId(declaration_id as u64);
            nodes[0].1.push_child(node_id);
            nodes.push((node_id, node));
            drawn_declarations.push(declaration_id);
            if let form::Value::RadioGroup { rows, .. } = value {
                // Radio choices and their labels are static for this mount.
                let mut children = Vec::with_capacity(rows.len());
                for option in 0..rows.len() {
                    let option_node_id = accesskit::NodeId(!(nodes.len() as u64));
                    children.push(option_node_id);
                    nodes.push((option_node_id, Self::labeled_node(accesskit::Role::RadioButton, rows.label(option))));
                }
                nodes[start].1.set_children(children);
            }
        }
        starts.push(nodes.len());
        Self {
            tree: accesskit::TreeUpdate {
                nodes,
                tree: Some(accesskit::TreeInfo::new(ROOT)),
                tree_id: accesskit::TreeId::ROOT,
                focus: ROOT,
            },
            starts,
            drawn_declarations: drawn_declarations.into_boxed_slice(),
            presented: false,
            activated: false,
        }
    }

    fn labeled_node(role: accesskit::Role, name: &str) -> accesskit::Node {
        let mut node = accesskit::Node::new(role);
        node.set_label(name);
        if role != accesskit::Role::RadioGroup {
            node.add_action(accesskit::Action::Click);
            node.add_action(accesskit::Action::Focus);
        }
        node
    }

    fn action(&self, request: accesskit::ActionRequest) -> Option<Action> {
        if !self.presented || request.target_tree != accesskit::TreeId::ROOT || request.target_node == ROOT {
            return None;
        }
        let raw = request.target_node.0;
        let (slot, target) = if raw <= isize::MAX as u64 {
            let declaration_id = raw as usize;
            (*self.starts.get(declaration_id)?, target::Target::leaf(declaration_id))
        } else {
            let slot = usize::try_from(!raw).ok()?;
            // A run of equal starts denotes skipped native leaves; the last start
            // before this child is its real drawn parent.
            let declaration_id = self.starts.partition_point(|&start| start < slot).checked_sub(1)?;
            (slot, target::Target::radio(declaration_id, slot - self.starts[declaration_id] - 1))
        };
        let (node_id, node) = self.tree.nodes.get(slot)?;
        if *node_id != request.target_node || !node.supports_action(request.action) {
            return None;
        }
        match request.action {
            accesskit::Action::Focus => Some(Action::Focus(target)),
            accesskit::Action::Click if node.role() == accesskit::Role::CheckBox => {
                // Capture what the AX user asked for. A queued model write may have
                // already established this value by the time the request is delivered.
                let checked = node.toggled()? == accesskit::Toggled::False;
                Some(Action::Check { target, checked })
            }
            accesskit::Action::Click => Some(Action::Press(target)),
            _ => None,
        }
    }

    fn update(
        &mut self,
        values: &[form::Value],
        frames: &[form::Frame],
        radio_layout: controls::RadioLayout,
        focus: Option<target::Target>,
        scale: f64,
    ) -> Option<accesskit::TreeUpdate> {
        assert_eq!(values.len() + 1, self.starts.len(), "mounted accessibility tree matches declaration count");
        let initial = !self.presented;
        self.presented = true;
        let mut nodes = Vec::new();
        let mut focused = ROOT;
        for (declaration_id, span) in self.starts.windows(2).enumerate() {
            for (offset, (node_id, node)) in self.tree.nodes[span[0]..span[1]].iter_mut().enumerate() {
                let target = if offset == 0 {
                    target::Target::leaf(declaration_id)
                } else {
                    target::Target::radio(declaration_id, offset - 1)
                };
                if Self::update_node(
                    node,
                    &values[declaration_id],
                    target.option,
                    frames[declaration_id],
                    radio_layout,
                    scale,
                ) && self.activated
                    && !initial
                {
                    nodes.push((*node_id, node.clone()));
                }
                if focus == Some(target) && node.supports_action(accesskit::Action::Focus) {
                    focused = *node_id;
                }
            }
        }
        let focus_changed = self.tree.focus != focused;
        self.tree.focus = focused;
        if !self.activated {
            return None;
        }
        if initial {
            // The adapter was activated before the first presentation.
            return Some(self.tree.clone());
        }
        (focus_changed || !nodes.is_empty()).then_some(accesskit::TreeUpdate {
            nodes,
            tree: None,
            tree_id: accesskit::TreeId::ROOT,
            focus: focused,
        })
    }

    fn set_enabled(node: &mut accesskit::Node, enabled: bool) -> bool {
        if node.is_disabled() != enabled {
            return false;
        }
        if enabled {
            node.clear_disabled();
            if node.role() != accesskit::Role::RadioGroup {
                node.add_action(accesskit::Action::Click);
                node.add_action(accesskit::Action::Focus);
            }
        } else {
            node.set_disabled();
            node.remove_action(accesskit::Action::Click);
            node.remove_action(accesskit::Action::Focus);
        }
        true
    }

    fn set_toggled(node: &mut accesskit::Node, value: bool) -> bool {
        let value = accesskit::Toggled::from(value);
        if node.toggled() == Some(value) {
            return false;
        }
        node.set_toggled(value);
        true
    }

    fn update_node(
        node: &mut accesskit::Node,
        value: &form::Value,
        option: Option<usize>,
        mut frame: form::Frame,
        radio_layout: controls::RadioLayout,
        scale: f64,
    ) -> bool {
        let mut changed = false;
        match value {
            form::Value::Button { enabled, .. } => changed |= Self::set_enabled(node, *enabled),
            form::Value::Checkbox { enabled, checked, .. } => {
                changed |= Self::set_enabled(node, *enabled);
                changed |= Self::set_toggled(node, *checked);
            }
            form::Value::RadioGroup { enabled, selected, .. } => {
                changed |= Self::set_enabled(node, *enabled);
                if let Some(option) = option {
                    changed |= Self::set_toggled(node, *selected == Some(option));
                    frame = radio_layout.option_frame(frame, option);
                }
            }
            form::Value::Label { text } if node.value() != Some(text.as_str()) => {
                node.set_value(text.as_str());
                changed = true;
            }
            _ => {}
        }
        // Frames are logical points measured down from the top. AccessKit uses backing pixels
        // and performs the conversion to AppKit screen coordinates itself.
        let x = f64::from(frame.x);
        let y = f64::from(frame.y);
        let bounds = accesskit::Rect::new(
            x * scale,
            y * scale,
            (x + f64::from(frame.width)) * scale,
            (y + f64::from(frame.height)) * scale,
        );
        if node.bounds() != Some(bounds) {
            node.set_bounds(bounds);
            changed = true;
        }
        changed
    }
}

pub struct Accessibility {
    adapter: cell::RefCell<accesskit_macos::SubclassingAdapter>,
    snapshot: rc::Rc<cell::RefCell<Snapshot>>,
    canvas_focused: cell::Cell<bool>,
}

impl Accessibility {
    /// Mount the accessibility tree for `values` on `canvas`.
    ///
    /// # Safety
    /// `canvas` must be a live `NSView` on the main thread, not yet shown, observed, or focused,
    /// and this `Accessibility` instance must be dropped before `canvas` is deallocated.
    pub unsafe fn new(
        canvas: &objc2_app_kit::NSView,
        values: &[form::Value],
        enqueue: impl Fn(Action) + Send + Sync + 'static,
    ) -> Self {
        let snapshot = rc::Rc::new(cell::RefCell::new(Snapshot::mounted(values)));
        let adapter = unsafe {
            accesskit_macos::SubclassingAdapter::new(
                ptr::from_ref(canvas).cast_mut().cast(),
                Activation(rc::Rc::clone(&snapshot)),
                ActionHandler { snapshot: rc::Rc::clone(&snapshot), enqueue },
            )
        };
        Self { adapter: cell::RefCell::new(adapter), snapshot, canvas_focused: cell::Cell::new(false) }
    }

    /// Return the declaration-to-canvas-child order established at construction.
    pub fn contribution_order(&self) -> ContributionOrder {
        ContributionOrder(self.snapshot.borrow().drawn_declarations.clone())
    }

    /// Publish updated values, logical-point `frames`, and backing `scale` to AccessKit.
    /// `values` and `frames` must match the declaration count and kinds passed to `new`.
    /// `focus` is the responder AppKit actually accepted, not an accessibility navigation cursor.
    /// Notifications are raised synchronously and may re-enter `enqueue` or query the canvas.
    pub fn present(
        &self,
        values: &[form::Value],
        frames: &[form::Frame],
        radio_layout: controls::RadioLayout,
        focus: Option<target::Target>,
        scale: f64,
        window_focused: bool,
    ) {
        let (update, canvas_focused) = {
            let mut snapshot = self.snapshot.borrow_mut();
            let update = snapshot.update(values, frames, radio_layout, focus, scale);
            (update, window_focused && snapshot.tree.focus != ROOT)
        };
        let was_focused = self.canvas_focused.replace(canvas_focused);
        if update.is_none() && was_focused == canvas_focused {
            return;
        }
        let events = {
            let mut adapter = self.adapter.borrow_mut();
            // A focused generic root would be promoted to an extra exposed element. Relinquish
            // canvas focus before switching to ROOT, and acquire it only after naming a focused control.
            let blur = (was_focused && !canvas_focused).then(|| adapter.update_view_focus_state(false)).flatten();
            let changes = update.and_then(|update| adapter.update_if_active(|| update));
            let focus = (!was_focused && canvas_focused).then(|| adapter.update_view_focus_state(true)).flatten();
            [blur, changes, focus]
        };
        // A notification can synchronously cause AppKit to query the tree or request an action.
        for event_batch in events.into_iter().flatten() {
            event_batch.raise();
        }
    }
}
#[cfg(test)]
#[path = "accessibility_test.rs"]
mod tests;
