// Copyright © Corsica project authors. All rights reserved.
// SPDX-License-Identifier: MIT OR Apache-2.0

use super::*;
use crate::Binding;
use crate::Choice;
use crate::Command;
use crate::form::Form;
use crate::form::Rows;
use crate::form::Value;

struct Library {
    books: Vec<Choice<String>>,
    blocked: Option<String>,
    selected: Option<String>,
    writes: Vec<Option<String>>,
    opened: Vec<String>,
}

fn library() -> Form<Library> {
    let selection = Binding::cloned(
        |vm: &Library| &vm.selected,
        |vm, key| {
            vm.writes.push(key.clone());
            vm.selected = key;
        },
    );
    let list = List::new("Books", |vm: &Library| &vm.books, selection)
        .on_open(Command::targeted(|vm, key| vm.opened.push(key), |vm, key| vm.blocked.as_ref() != Some(key)));
    Form::new(
        list.into(),
        Library {
            books: vec![
                Choice::new("a".to_owned(), "Same label"),
                Choice::new("b".to_owned(), "Same label"),
                Choice::new("c".to_owned(), "Other"),
            ],
            blocked: None,
            selected: Some("c".into()),
            writes: vec![],
            opened: vec![],
        },
    )
}

fn list(value: &Value) -> (&Rows, Option<usize>) {
    let Value::List { rows, selected, .. } = value else { panic!("expected a list") };
    (rows, *selected)
}

#[test]
fn captured_actions_follow_the_key_across_reorder_but_not_removal() {
    let mut form = library();
    let book = list(&form.snapshot()[0]).0.target(1).unwrap();
    form.update(|vm| {
        vm.books.swap(0, 1);
        vm.blocked = Some("b".into());
    });

    form.open(0, book.clone());
    form.update(|vm| {
        assert!(vm.opened.is_empty(), "Open must check current permission for the captured key");
        vm.blocked = None;
    });

    // The captured index now holds "a" and the current selection is "c". Neither is the activated book.
    form.open(0, book.clone());
    form.update(|vm| {
        assert_eq!(vm.selected.as_deref(), Some("c"));
        assert!(vm.writes.is_empty());
    });
    form.select(0, Some(book.clone()));
    form.update(|vm| assert_eq!(vm.selected.as_deref(), Some("b")));

    form.update(|vm| {
        vm.books.remove(0);
    });
    form.select(0, Some(book.clone()));
    form.open(0, book);
    form.update(|vm| {
        assert_eq!(vm.writes, [Some("b".to_owned())]);
        assert_eq!(vm.opened, ["b"]);
    });
}

#[test]
fn a_newly_ambiguous_key_cannot_be_activated_and_does_not_clear_the_binding() {
    let mut form = library();
    form.update(|vm| vm.selected = Some("b".into()));
    let mut shown = form.snapshot();
    let (rows, selected) = list(&shown[0]);
    assert_eq!(selected, Some(1));
    let book = rows.target(1).unwrap();
    form.update(|vm| vm.books.push(Choice::new("b".to_owned(), "Another edition")));

    form.select(0, Some(book.clone()));
    form.open(0, book);
    form.refresh(&mut shown, &mut [false]);
    let (rows, selected) = list(&shown[0]);
    assert_eq!(selected, None);
    assert!(rows.target(0).is_some());
    assert!(rows.target(1).is_none());
    assert!(rows.target(3).is_none());
    form.update(|vm| {
        assert_eq!(vm.selected.as_deref(), Some("b"));
        assert!(vm.writes.is_empty());
        assert!(vm.opened.is_empty());
    });
}

#[test]
fn derived_rows_revalidate_captured_actions_before_refresh() {
    struct Shelf {
        keys: Vec<&'static str>,
        reverse_order: bool,
        selected: Option<&'static str>,
        writes: usize,
        opened: Vec<&'static str>,
    }

    let selection = Binding::copied(
        |shelf: &Shelf| shelf.selected,
        |shelf, key| {
            shelf.writes += 1;
            shelf.selected = key;
        },
    );
    let books = List::derived(
        "Books",
        |shelf: &Shelf| {
            let mut rows: Vec<_> = shelf.keys.iter().map(|&key| Choice::new(key, "Same label")).collect();
            if shelf.reverse_order {
                rows.reverse();
            }
            rows
        },
        selection,
    )
    .on_open(Command::targeted(|shelf, key| shelf.opened.push(key), |_, _| true));
    let shelf =
        Shelf { keys: vec!["a", "b", "c"], reverse_order: false, selected: Some("b"), writes: 0, opened: vec![] };
    let mut form = Form::new(books.into(), shelf);
    let mut shown = form.snapshot();
    let book = list(&shown[0]).0.target(0).unwrap();

    form.update(|vm| vm.reverse_order = true);
    form.open(0, book.clone());
    form.update(|vm| {
        assert_eq!(vm.selected, Some("b"));
        assert_eq!(vm.writes, 0);
    });
    form.select(0, Some(book.clone()));
    form.update(|vm| assert_eq!(vm.selected, Some("a")));
    form.refresh(&mut shown, &mut [false]);
    assert_eq!(list(&shown[0]).1, Some(2));

    form.update(|vm| vm.keys.push("a"));
    form.open(0, book.clone());
    form.select(0, Some(book.clone()));
    form.refresh(&mut shown, &mut [false]);
    let (rows, selected) = list(&shown[0]);
    assert_eq!(selected, None);
    assert!(rows.target(0).is_none());
    assert!(rows.target(3).is_none());

    form.update(|vm| vm.keys.retain(|&key| key != "a"));
    form.open(0, book.clone());
    form.select(0, Some(book));
    form.update(|vm| {
        assert_eq!(vm.selected, Some("a"));
        assert_eq!(vm.writes, 1);
        assert_eq!(vm.opened, ["a"]);
    });
}
