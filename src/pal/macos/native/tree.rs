// Copyright © Corsica project authors. All rights reserved.
// SPDX-License-Identifier: MIT OR Apache-2.0

use std::cell;
use std::rc;

use objc2::MainThreadOnly;
use objc2::rc as objc_rc;
use objc2_app_kit as app;
use objc2_foundation as ns;

use super::super::accessibility;
use super::super::appearance;
use super::super::controls;
use super::super::interaction;
use super::super::native_chrome;
use super::super::target;
use super::canvas;
use super::editor;
use super::list;
use super::menu;
use super::parent;
use crate::Theme;
use crate::form;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PointerPhase {
    Down,
    Move,
    Up,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FocusDirection {
    Forward,
    Backward,
}

/// Semantic input routed from native AppKit views and delegates to the host interaction state.
pub enum Input {
    Edit(usize, String),
    Select(usize, Option<form::RowTarget>),
    Open(usize, form::RowTarget),
    Activate(interaction::Activation),
    Refresh,
    CancelGesture,
    Space { action: interaction::Activation, down: bool, repeat: bool },
    Pointer { phase: PointerPhase, hit: Option<interaction::Activation> },
}

/// Layout work required after applying a theme update to one native control.
#[derive(Default)]
pub struct LayoutEffects {
    /// Whether the control's intrinsic measurement may have changed.
    pub measure: bool,
    /// Whether the control's content view must be repositioned even if its outer frame is unchanged.
    pub place: bool,
}

/// Natural and smallest usable outer sizes for a native control, as `[width, height]` in logical points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MeasuredSize {
    pub preferred: [f32; 2],
    pub usable: [f32; 2],
}

// One entry per declared leaf, independent of accessibility exposure.
pub enum Leaf {
    Field(editor::Field),
    List(list::NativeList),
    Drawn(Face),
}

pub enum Face {
    Button(controls::ButtonFace),
    Checkbox(controls::CheckboxFace),
    Radio(controls::RadioFace),
    Label,
}

impl Leaf {
    pub fn view(&self) -> Option<&app::NSView> {
        match self {
            Self::Field(field) => Some(field.view()),
            Self::List(list) => Some(list.view()),
            Self::Drawn(_) => None,
        }
    }

    fn chrome(&self) -> Option<native_chrome::NativeChrome> {
        match self {
            Self::Field(_) => Some(native_chrome::NativeChrome::Textbox),
            Self::List(_) => Some(native_chrome::NativeChrome::List),
            Self::Drawn(_) => None,
        }
    }
}

pub struct NativeState {
    pub parent: objc_rc::Retained<parent::FormView>,
    pub canvas: objc_rc::Retained<canvas::Canvas>,
    pub leaves: cell::OnceCell<Vec<Leaf>>,
    pub contributions: cell::OnceCell<accessibility::ContributionOrder>,
    pub drawn_focus: cell::Cell<Option<target::Target>>,
    frames: cell::RefCell<rc::Rc<Vec<form::Frame>>>,
    radio_layout: cell::Cell<controls::RadioLayout>,
    pub mounted: cell::Cell<bool>,
    layout_changed: cell::Cell<bool>,
    deliver_input: Box<dyn Fn(Input)>,
    defer_input: Box<dyn Fn(Input) -> bool>,
    request_layout: Box<dyn Fn()>,
}

impl NativeState {
    pub fn send(&self, input: Input) {
        if self.mounted.get() {
            (self.deliver_input)(input);
        }
    }

    pub fn defer(&self, input: Input) -> bool {
        self.mounted.get() && (self.defer_input)(input)
    }

    pub fn invalidate_layout(&self) {
        if self.mounted.get() && !self.layout_changed.replace(true) {
            (self.request_layout)();
        }
    }

    pub fn leaves(&self) -> &[Leaf] {
        self.leaves.get().map_or(&[], Vec::as_slice)
    }

    pub fn field(&self, id: usize) -> &editor::Field {
        let Leaf::Field(field) = &self.leaves()[id] else { unreachable!("binding belongs to a native field") };
        field
    }

    pub fn activation(&self, target: target::Target) -> Option<interaction::Activation> {
        let Leaf::Drawn(face) = self.leaves().get(target.id)? else { return None };
        match (face, target.option) {
            (Face::Button(button), None) => button.activation(target.id),
            (Face::Checkbox(checkbox), None) => checkbox.activation(target.id),
            (Face::Radio(radio), Some(_)) => radio.activation(target),
            _ => None,
        }
    }

    pub fn target_at(&self, x: f32, y: f32) -> Option<target::Target> {
        let frames = self.frames.borrow();
        let (id, frame) = frames.iter().enumerate().find(|(_, frame)| frame.contains([x, y]))?;
        let target = match &self.leaves()[id] {
            Leaf::Drawn(Face::Radio(radio)) => {
                target::Target::radio(id, radio.hit(*frame, self.radio_layout.get(), x, y)?)
            }
            _ => target::Target::leaf(id),
        };
        Some(target)
    }

    pub fn has_drawn_focus(&self) -> bool {
        self.drawn_focus.get().is_some()
    }

    pub fn clear_drawn_focus(&self) {
        self.drawn_focus.set(None);
    }

    pub fn focused_drawn_activation(&self) -> Option<interaction::Activation> {
        let target = self.focused_target()?;
        if self.drawn_focus.get() != Some(target) {
            return None;
        }
        self.activation(target)
    }

    pub fn handle_pointer_down(&self, x: f32, y: f32) -> Option<interaction::Activation> {
        let target = self.target_at(x, y);
        let hit = target.and_then(|target| self.activation(target));
        if let Some(action @ (interaction::Activation::Check(..) | interaction::Activation::Radio(..))) = &hit {
            self.focus_target(action.target());
        } else if let Some(target) = target
            && self.leaves()[target.id].view().is_some()
        {
            // The native view handles content hits. Its stationary padding can take
            // focus too, but must never select a row or change the insertion point.
            self.focus_target(target);
        }
        hit
    }
}

/// Detached native canvas awaiting accessibility and Metal layer setup before mounting the form.
pub struct UnmountedNative {
    content: objc_rc::Retained<app::NSView>,
    state: rc::Rc<NativeState>,
}

impl UnmountedNative {
    /// Create a detached form parent and canvas view sized to `content`.
    /// Call `mount` once AccessKit and the Metal layer are installed on `canvas()`.
    /// - `deliver_input`: invoked synchronously for UI-thread input events while mounted.
    /// - `defer_input`: queues an input for asynchronous delivery; returns whether the wake was accepted.
    /// - `request_layout`: wakes the event loop after a native layout invalidation (e.g. scrollbar change).
    pub fn new(
        content: objc_rc::Retained<app::NSView>,
        deliver_input: impl Fn(Input) + 'static,
        defer_input: impl Fn(Input) -> bool + 'static,
        request_layout: impl Fn() + 'static,
    ) -> Self {
        let bounds = content.bounds();
        let mtm = content.mtm();
        let state = rc::Rc::new_cyclic(|weak| NativeState {
            parent: parent::FormView::new(bounds, weak.clone(), mtm),
            canvas: canvas::Canvas::new(mtm, weak.clone(), ns::NSRect::new(ns::NSPoint::ZERO, bounds.size)),
            leaves: cell::OnceCell::new(),
            contributions: cell::OnceCell::new(),
            drawn_focus: cell::Cell::new(None),
            frames: cell::RefCell::default(),
            radio_layout: cell::Cell::new(controls::RadioLayout::from_style(&Theme::default().choice)),
            mounted: cell::Cell::new(false),
            layout_changed: cell::Cell::new(false),
            deliver_input: Box::new(deliver_input),
            defer_input: Box::new(defer_input),
            request_layout: Box::new(request_layout),
        });
        Self { content, state }
    }

    /// Borrow the detached canvas view so AccessKit and Metal can attach before mounting.
    pub fn canvas(&self) -> &app::NSView {
        &self.state.canvas
    }

    /// Populate native control subviews for `values`, attach the subtree to the window's content view,
    /// start observing window/appearance notifications, and install a fallback Edit menu if needed.
    pub fn mount(
        self,
        values: &[form::Value],
        theme: &appearance::ResolvedTheme,
        contributions: accessibility::ContributionOrder,
    ) -> Native {
        let state = &self.state;
        let mtm = state.parent.mtm();
        let leaves = values
            .iter()
            .enumerate()
            .map(|(id, value)| {
                let face = match value {
                    form::Value::Textbox { name, text } => {
                        return Leaf::Field(editor::Field::new(
                            mtm,
                            rc::Rc::downgrade(state),
                            id,
                            name,
                            text,
                            &theme.theme().textbox,
                        ));
                    }
                    form::Value::List { name, rows, selected, enabled, has_open } => {
                        return Leaf::List(list::NativeList::new(
                            mtm,
                            rc::Rc::downgrade(state),
                            id,
                            list::ListInit { name, rows, selected: *selected, enabled: *enabled, has_open: *has_open },
                            theme,
                        ));
                    }
                    form::Value::Button { enabled, .. } => Face::Button(controls::ButtonFace::new(*enabled)),
                    form::Value::Checkbox { checked, enabled, .. } => {
                        Face::Checkbox(controls::CheckboxFace::new(*checked, *enabled))
                    }
                    form::Value::RadioGroup { rows, selected, enabled, .. } => {
                        Face::Radio(controls::RadioFace::new(rows.clone(), *selected, *enabled))
                    }
                    form::Value::Label { .. } => Face::Label,
                };
                Leaf::Drawn(face)
            })
            .collect();
        state.radio_layout.set(controls::RadioLayout::from_style(&theme.theme().choice));
        state.leaves.set(leaves).ok().expect("unmounted native tree has no leaves yet");
        state.contributions.set(contributions).ok().expect("unmounted native tree has no contribution order yet");
        state.parent.addSubview(&state.canvas);
        for leaf in state.leaves() {
            if let Some(view) = leaf.view() {
                state.parent.addSubview(view);
            }
        }
        state.mounted.set(true);
        self.content.addSubview(&state.parent);
        state.canvas.start_observing();
        let edit_menu = menu::EditMenu::install(mtm);
        Native { content: self.content, edit_menu, state: self.state }
    }
}

/// Mounted AppKit view subtree for one form. Dropping detaches the subtree from the content view,
/// removes notification observers and field delegates, and suppresses further callbacks.
pub struct Native {
    content: objc_rc::Retained<app::NSView>,
    edit_menu: Option<menu::EditMenu>,
    state: rc::Rc<NativeState>,
}

impl Native {
    pub fn canvas(&self) -> &app::NSView {
        &self.state.canvas
    }

    /// Report and clear whether the canvas observed an appearance or display-options change.
    pub fn take_appearance_change(&self) -> bool {
        self.state.canvas.take_appearance_change()
    }

    /// Apply a resolved theme update to leaf `id` (0-based declaration index).
    pub fn apply_theme(
        &self,
        id: usize,
        previous_theme: &appearance::ResolvedTheme,
        next_theme: &appearance::ResolvedTheme,
    ) -> LayoutEffects {
        let old = previous_theme.theme();
        let new = next_theme.theme();
        self.state.radio_layout.set(controls::RadioLayout::from_style(&new.choice));
        match &self.state.leaves()[id] {
            Leaf::Field(field) => field.apply_theme(old, new),
            Leaf::List(list) => list.apply_theme(previous_theme, next_theme),
            Leaf::Drawn(Face::Button(_)) => LayoutEffects {
                measure: old.button.font_size != new.button.font_size || old.button.padding != new.button.padding,
                place: false,
            },
            Leaf::Drawn(Face::Checkbox(_)) => LayoutEffects {
                measure: old.choice.font_size != new.choice.font_size || old.choice.row_height != new.choice.row_height,
                place: false,
            },
            Leaf::Drawn(Face::Radio(_)) => LayoutEffects {
                measure: old.choice.font_size != new.choice.font_size
                    || old.choice.row_height != new.choice.row_height
                    || old.choice.header_height != new.choice.header_height,
                place: false,
            },
            Leaf::Drawn(Face::Label) => {
                LayoutEffects { measure: old.window.font_size != new.window.font_size, place: false }
            }
        }
    }

    /// Report and clear a pending native size invalidation, independent of theme and model.
    pub fn take_layout_change(&self) -> bool {
        self.state.layout_changed.replace(false)
    }

    /// Whether leaf `id` has native size inputs differing from its last measurement.
    pub fn needs_measurement(&self, id: usize) -> bool {
        matches!(&self.state.leaves()[id], Leaf::List(list) if list.needs_measurement())
    }

    /// Natural and smallest usable fill sizes in logical points for native leaf `id`,
    /// or `None` for canvas-drawn leaves.
    pub fn measure(&self, id: usize, theme: &Theme) -> Option<MeasuredSize> {
        match &self.state.leaves()[id] {
            Leaf::Field(field) => Some(field.measure(theme)),
            Leaf::List(list) => Some(list.measure(theme)),
            Leaf::Drawn(_) => None,
        }
    }

    /// Place native views, then publish the outer frames used for hit testing. Supply one
    /// frame and one flag per leaf in declaration order. Set a flag when the view's content
    /// needs repositioning even if its outer frame did not change.
    pub fn apply_layout(&self, frames: rc::Rc<Vec<form::Frame>>, reposition_content: &[bool], theme: &Theme) {
        assert_eq!(frames.len(), self.state.leaves().len(), "one frame is required per control");
        assert_eq!(reposition_content.len(), frames.len(), "one placement flag is required per control");
        // AppKit can reenter during placement. Keep the old snapshot visible without borrowing the cell.
        let previous = rc::Rc::clone(&self.state.frames.borrow());
        for (id, (frame, &reposition)) in frames.iter().zip(reposition_content).enumerate() {
            if reposition || previous.get(id) != Some(frame) {
                self.place_view(id, *frame, theme);
            }
        }
        self.state.frames.replace(frames);
    }

    fn place_view(&self, id: usize, outer_frame: form::Frame, theme: &Theme) {
        let leaf = &self.state.leaves()[id];
        let (Some(view), Some(chrome)) = (leaf.view(), leaf.chrome()) else { return };
        let content_frame = chrome.content_frame(outer_frame, theme);
        let logical = ns::NSRect::new(
            ns::NSPoint::new(content_frame.x.into(), content_frame.y.into()),
            ns::NSSize::new(content_frame.width.into(), content_frame.height.into()),
        );
        let parent_frame = self.canvas().convertRect_toView(logical, Some(&self.state.parent));
        if view.frame() != parent_frame {
            view.setFrame(parent_frame);
        }
    }

    /// Apply every leaf before choosing a fallback. `values` must match the mounted declaration count
    /// and control kinds. A binding that did not change can still disagree with the live editor or a
    /// rejected native selection.
    pub fn reconcile(&self, values: &[form::Value]) {
        let state = &self.state;
        assert_eq!(values.len(), state.leaves().len(), "one value is required per mounted control");
        let before = state.focused();
        for (leaf, value) in state.leaves().iter().zip(values) {
            match (leaf, value) {
                (Leaf::Field(field), form::Value::Textbox { text, .. }) => field.reconcile(text),
                (Leaf::List(list), form::Value::List { rows, selected, enabled, .. }) => {
                    list.reconcile(rows, *selected, *enabled);
                }
                (Leaf::Drawn(Face::Button(button)), form::Value::Button { enabled, .. }) => button.reconcile(*enabled),
                (Leaf::Drawn(Face::Checkbox(checkbox)), form::Value::Checkbox { checked, enabled, .. }) => {
                    checkbox.reconcile(*checked, *enabled);
                }
                (Leaf::Drawn(Face::Radio(radio)), form::Value::RadioGroup { selected, enabled, .. }) => {
                    radio.reconcile(*selected, *enabled);
                }
                (Leaf::Drawn(Face::Label), form::Value::Label { .. }) => (),
                _ => unreachable!("mounted controls retain their declaration kind"),
            }
        }
        state.repair_focus(before, values, &self.content);
    }

    /// Move initial focus to the first textbox, or else the first focusable leaf in declaration order.
    pub fn focus_initial(&self, values: &[form::Value]) {
        if let Some(field) = values.iter().position(|value| matches!(value, form::Value::Textbox { .. })) {
            self.focus(field);
            return;
        }
        for id in 0..values.len() {
            if self.focus(id) {
                break;
            }
        }
    }

    /// Request responder focus on leaf `id`; returns whether the window accepted it.
    pub fn focus(&self, id: usize) -> bool {
        self.state.focus(id)
    }

    /// Request responder focus on `target`; returns whether the window accepted it.
    pub fn focus_target(&self, target: target::Target) -> bool {
        self.state.focus_target(target)
    }

    pub fn focused_target(&self) -> Option<target::Target> {
        self.state.focused_target()
    }

    pub fn activation(&self, target: target::Target) -> Option<interaction::Activation> {
        self.state.activation(target)
    }

    /// Canvas bounds `[width, height]` in logical points.
    pub fn canvas_size(&self) -> [f32; 2] {
        let size = self.canvas().bounds().size;
        [size.width as f32, size.height as f32]
    }
}

impl Drop for Native {
    fn drop(&mut self) {
        let state = &self.state;
        state.mounted.set(false);
        state.canvas.stop_observing();
        if let Some(window) = state.parent.window()
            && state.focused().is_some()
        {
            window.makeFirstResponder(Some(&self.content));
        }
        for leaf in state.leaves() {
            if let Leaf::Field(field) = leaf {
                field.detach();
            }
        }
        state.parent.removeFromSuperview();
    }
}
