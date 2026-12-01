// Copyright © Corsica project authors. All rights reserved.
// SPDX-License-Identifier: MIT OR Apache-2.0

use std::ptr;

use objc2::MainThreadOnly;
use objc2::rc;
use objc2::sel;
use objc2_app_kit as app;
use objc2_foundation as ns;

/// Installs a standard Edit menu when the application's main menu lacks one. Actions have nil
/// targets so selection, clipboard, and undo route to the current first responder. Dropping
/// `EditMenu` removes the inserted item from the main menu.
pub struct EditMenu {
    parent: rc::Retained<app::NSMenu>,
    item: rc::Retained<app::NSMenuItem>,
}

impl EditMenu {
    /// Install an Edit menu if `NSApplication::mainMenu()` exists and does not already provide
    /// an Edit menu or Cut/Paste actions. Returns `None` otherwise.
    pub fn install(mtm: objc2::MainThreadMarker) -> Option<Self> {
        let parent = app::NSApplication::sharedApplication(mtm).mainMenu()?;
        let bundle = ns::NSBundle::mainBundle();
        let localized = |key| bundle.localizedStringForKey_value_table(key, None, None);
        let title = localized(ns::ns_string!("Edit"));
        for item in parent.itemArray() {
            if item.title() == title || item.title().isEqualToString(ns::ns_string!("Edit")) {
                return None;
            }
            if let Some(menu) = item.submenu() {
                // SAFETY: Standard NSResponder actions, looked up without restricting the target.
                if unsafe {
                    menu.indexOfItemWithTarget_andAction(None, Some(sel!(cut:))) >= 0
                        && menu.indexOfItemWithTarget_andAction(None, Some(sel!(paste:))) >= 0
                } {
                    return None;
                }
            }
        }
        let edit = app::NSMenu::initWithTitle(app::NSMenu::alloc(mtm), &title);
        let add = |name, action, key| {
            // SAFETY: The six selectors below are all one-argument AppKit editing actions.
            unsafe { edit.addItemWithTitle_action_keyEquivalent(&localized(name), Some(action), key) }
        };
        add(ns::ns_string!("Undo"), sel!(undo:), ns::ns_string!("z"));
        add(ns::ns_string!("Redo"), sel!(redo:), ns::ns_string!("z"))
            .setKeyEquivalentModifierMask(app::NSEventModifierFlags::Command | app::NSEventModifierFlags::Shift);
        edit.addItem(&app::NSMenuItem::separatorItem(mtm));
        add(ns::ns_string!("Cut"), sel!(cut:), ns::ns_string!("x"));
        add(ns::ns_string!("Copy"), sel!(copy:), ns::ns_string!("c"));
        add(ns::ns_string!("Paste"), sel!(paste:), ns::ns_string!("v"));
        add(ns::ns_string!("Select All"), sel!(selectAll:), ns::ns_string!("a"));
        let item = app::NSMenuItem::new(mtm);
        item.setTitle(&title);
        item.setSubmenu(Some(&edit));
        let file_menu_index = parent.indexOfItemWithTitle(&localized(ns::ns_string!("File")));
        parent.insertItem_atIndex(
            &item,
            if file_menu_index >= 0 { file_menu_index + 1 } else { parent.numberOfItems().min(1) },
        );
        Some(Self { parent, item })
    }
}

impl Drop for EditMenu {
    fn drop(&mut self) {
        if self.parent.itemArray().iter().any(|item| ptr::eq(&*item, &*self.item)) {
            self.parent.removeItem(&self.item);
        }
    }
}
