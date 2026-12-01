// Copyright © Corsica project authors. All rights reserved.
// SPDX-License-Identifier: MIT OR Apache-2.0

use accesskit::ActivationHandler;

use super::*;
use crate::pal::macos::controls::RadioLayout;
use crate::pal::macos::target::Target;
fn request(id: accesskit::NodeId, action: accesskit::Action) -> accesskit::ActionRequest {
    accesskit::ActionRequest { action, target_tree: accesskit::TreeId::ROOT, target_node: id, data: None }
}

#[test]
fn checkbox_press_captures_a_value_before_delivery() {
    use accesskit::ActionHandler as _;

    let mut values = [form::Value::Checkbox { name: "Pinned".into(), checked: false, enabled: true }];
    let snapshot = rc::Rc::new(cell::RefCell::new(Snapshot::mounted(&values)));
    let mut activation = Activation(rc::Rc::clone(&snapshot));
    assert!(activation.request_initial_tree().is_none());
    let frames = [form::Frame { x: 0., y: 0., width: 80., height: 24. }];
    let id = accesskit::NodeId(0);
    let target = Target::leaf(0);
    let radio_layout = RadioLayout::from_style(&crate::Theme::default().choice);
    let first = snapshot.borrow_mut().update(&values, &frames, radio_layout, Some(target), 1.).unwrap();
    assert!(first.tree.is_some());
    assert_eq!(first.focus, id);
    let queued = cell::Cell::new(None);
    let mut handler = ActionHandler {
        snapshot: rc::Rc::clone(&snapshot),
        enqueue: |action| {
            assert!(snapshot.try_borrow_mut().is_ok(), "enqueue must not hold a tree borrow");
            queued.set(Some(action));
        },
    };
    handler.do_action(request(id, accesskit::Action::Click));
    values[0] = form::Value::Checkbox { name: "Pinned".into(), checked: true, enabled: true };
    snapshot.borrow_mut().update(&values, &frames, radio_layout, Some(target), 1.).unwrap();
    assert_eq!(queued.take(), Some(Action::Check { target, checked: true }));
    handler.do_action(request(id, accesskit::Action::Click));
    assert_eq!(queued.take(), Some(Action::Check { target, checked: false }));
}

#[test]
fn radio_children_keep_identity_bounds_and_single_selection() {
    let choices = [form::Choice::new(5u8, "Book"), form::Choice::new(9u8, "Film")];
    let binding = form::Binding::copied(|vm: &Option<u8>| *vm, |vm, key| *vm = key);
    let group = form::Form::new(form::RadioGroup::new("Kind", choices, binding).into(), None).snapshot().pop().unwrap();
    let form::Value::RadioGroup { rows, .. } = &group else { unreachable!() };
    let list =
        form::Value::List { name: "Other".into(), rows: rows.clone(), selected: None, enabled: true, has_open: false };
    let text = form::Value::Textbox { name: "Text".into(), text: String::new() };
    let mut values = [list, group.clone(), text, group];
    let radio_layout = RadioLayout::from_style(&crate::Theme::default().choice);
    let frame = form::Frame { x: 8., y: 4., width: 80., height: radio_layout.preferred_height(2) };
    let frames = [frame; 4];
    let target = Target::radio(3, 1);
    let snapshot = rc::Rc::new(cell::RefCell::new(Snapshot::mounted(&values)));
    assert!(snapshot.borrow_mut().update(&values, &frames, radio_layout, Some(target), 2.).is_none());
    let tree = Activation(rc::Rc::clone(&snapshot)).request_initial_tree().unwrap();
    let node = |id| &tree.nodes.iter().find(|(actual, _)| *actual == id).unwrap().1;
    let group = accesskit::NodeId(3);
    assert_eq!(node(ROOT).children(), &[accesskit::NodeId(1), group]);
    let [book, film] = *node(group).children() else { panic!("expected two radio children") };
    assert!(node(accesskit::NodeId(1)).children().iter().all(|id| *id != book && *id != film));
    assert_eq!(tree.focus, film);
    let row = radio_layout.option_frame(frame, 1);
    let px = |point: f32| f64::from(point) * 2.;
    let bounds = accesskit::Rect::new(px(row.x), px(row.y), px(row.x + row.width), px(row.y + row.height));
    assert_eq!(node(film).bounds(), Some(bounds));
    let action = |id, kind| snapshot.borrow().action(request(id, kind));
    assert_eq!(action(group, accesskit::Action::Click), None);
    assert_eq!(action(accesskit::NodeId(2), accesskit::Action::Focus), None);
    assert_eq!(action(film, accesskit::Action::Focus), Some(Action::Focus(target)));
    assert_eq!(action(film, accesskit::Action::Click), Some(Action::Press(target)));

    let update =
        |values: &[form::Value]| snapshot.borrow_mut().update(values, &frames, radio_layout, Some(target), 2.).unwrap();
    let form::Value::RadioGroup { selected, .. } = &mut values[3] else { unreachable!() };
    *selected = Some(0);
    let delta = update(&values);
    assert_eq!(delta.nodes.len(), 1);
    assert_eq!(delta.nodes[0].0, book);
    let form::Value::RadioGroup { selected, .. } = &mut values[3] else { unreachable!() };
    *selected = Some(1);
    let delta = update(&values);
    assert_eq!(delta.nodes.len(), 2);
    for (id, expected) in [(book, false), (film, true)] {
        let (_, node) = delta.nodes.iter().find(|(actual, _)| *actual == id).unwrap();
        assert_eq!(node.toggled(), Some(expected.into()));
    }

    let form::Value::RadioGroup { enabled, .. } = &mut values[3] else { unreachable!() };
    *enabled = false;
    let delta = update(&values);
    assert_eq!(delta.focus, ROOT);
    assert_eq!(delta.nodes.len(), 3);
    assert!(delta.nodes.iter().all(|(_, node)| node.is_disabled()));
    assert_eq!(action(film, accesskit::Action::Click), None);
    assert_eq!(action(book, accesskit::Action::Focus), None);
}

#[test]
fn late_activation_then_focus_only_and_leaf_only_updates() {
    let mut values = [
        form::Value::Button { name: "Add".into(), enabled: false },
        form::Value::Textbox { name: "Draft".into(), text: String::new() },
        form::Value::Label { text: "Empty".into() },
    ];
    let frame = form::Frame { x: 3., y: 5., width: 20., height: 10. };
    let frames = [frame; 3];
    let button = accesskit::NodeId(0);
    let label = accesskit::NodeId(2);
    let snapshot = rc::Rc::new(cell::RefCell::new(Snapshot::mounted(&values)));
    let mut activation = Activation(rc::Rc::clone(&snapshot));

    let radio_layout = RadioLayout::from_style(&crate::Theme::default().choice);
    assert!(snapshot.borrow_mut().update(&values, &frames, radio_layout, None, 2.).is_none());
    values[0] = form::Value::Button { name: "Add".into(), enabled: true };
    assert!(snapshot.borrow_mut().update(&values, &frames, radio_layout, None, 2.).is_none());
    let initial = activation.request_initial_tree().unwrap();
    let (_, node) = initial.nodes.iter().find(|(id, _)| *id == button).unwrap();
    assert!(!node.is_disabled());

    let focus = Some(Target::leaf(0));
    let delta = snapshot.borrow_mut().update(&values, &frames, radio_layout, focus, 2.).unwrap();
    assert_eq!(delta.focus, button);
    assert!(delta.tree.is_none() && delta.nodes.is_empty());
    values[2] = form::Value::Label { text: "Added".into() };
    let delta = snapshot.borrow_mut().update(&values, &frames, radio_layout, focus, 2.).unwrap();
    assert_eq!(delta.nodes.len(), 1);
    assert_eq!(delta.nodes[0].0, label);
    assert_eq!(delta.nodes[0].1.value(), Some("Added"));
    assert!(snapshot.borrow_mut().update(&values, &frames, radio_layout, focus, 2.).is_none());
}
