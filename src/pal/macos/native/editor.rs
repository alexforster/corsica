// Copyright © Corsica project authors. All rights reserved.
// SPDX-License-Identifier: MIT OR Apache-2.0

use std::cell;
use std::ptr;
use std::rc;

use objc2::AnyThread;
use objc2::DefinedClass;
use objc2::MainThreadOnly;
use objc2::rc as objc_rc;
use objc2::runtime;
use objc2::sel;
use objc2_app_kit as app;
use objc2_app_kit::NSAccessibility;
use objc2_app_kit::NSControlTextEditingDelegate;
use objc2_app_kit::NSTextFieldDelegate;
use objc2_app_kit::NSTextInputClient;
use objc2_foundation as ns;
use objc2_foundation::NSObjectProtocol;

use super::super::appearance;
use super::super::native_chrome;
use super::tree;
use crate::TextboxStyle;
use crate::Theme;

/// Mounted AppKit text field coordinating commits, IME composition, and theme styling.
pub struct Field {
    view: objc_rc::Retained<app::NSTextField>,
    placeholder: objc_rc::Retained<ns::NSString>,
    // Each mounted field retains its own delegate (NSTextField's delegate reference is weak).
    delegate: objc_rc::Retained<Delegate>,
    // Don't overwrite attributes supplied by an input method while it owns marked text.
    editor_style_deferred: cell::Cell<bool>,
}

struct DelegateState {
    owner: rc::Weak<tree::NativeState>,
    id: usize,
    suppress_change: cell::Cell<bool>,
}

objc2::define_class!(
    #[unsafe(super(ns::NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = DelegateState]
    #[name = "CorsicaFieldDelegate"]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}
    unsafe impl NSTextFieldDelegate for Delegate {}
    unsafe impl NSControlTextEditingDelegate for Delegate {
        #[unsafe(method(controlTextDidBeginEditing:))]
        fn begin(&self, _note: &ns::NSNotification) {
            self.refresh();
        }
        #[unsafe(method(controlTextDidEndEditing:))]
        fn end(&self, _note: &ns::NSNotification) {
            self.refresh();
        }
        #[unsafe(method(controlTextDidChange:))]
        fn change(&self, note: &ns::NSNotification) {
            self.committed_change(note);
        }
        #[unsafe(method(control:textView:doCommandBySelector:))]
        fn command(&self, _field: &app::NSControl, editor: &app::NSTextView, command: runtime::Sel) -> bool {
            self.handle_command(editor, command)
        }
    }
);

impl Delegate {
    fn committed_change(&self, note: &ns::NSNotification) {
        let delegate = self.ivars();
        if delegate.suppress_change.get() {
            return;
        }
        let Some(owner) = delegate.owner.upgrade().filter(|owner| owner.mounted.get()) else {
            return;
        };
        let field = owner.field(delegate.id);
        let editor = note
            .userInfo()
            .and_then(|info| info.objectForKey(ns::ns_string!("NSFieldEditor")))
            .and_then(|editor| editor.downcast::<app::NSTextView>().ok())
            .or_else(|| field.editor());
        if editor.as_ref().is_some_and(|editor| editor.hasMarkedText()) {
            return;
        }
        let text = field.current_text(editor.as_deref());
        // This is a native commit, even if it confirms the pre-composition text. The
        // ViewModel may have changed in the meantime. Never infer a commit in reconcile.
        owner.send(tree::Input::Edit(delegate.id, text.to_string()));
    }

    fn handle_command(&self, editor: &app::NSTextView, command: runtime::Sel) -> bool {
        if command == sel!(insertTab:) || command == sel!(insertBacktab:) {
            let direction = if command == sel!(insertBacktab:) {
                tree::FocusDirection::Backward
            } else {
                tree::FocusDirection::Forward
            };
            return self.ivars().owner.upgrade().is_some_and(|owner| owner.traverse(direction));
        }
        if command != sel!(cancelOperation:) {
            return false;
        }
        // Swallow reentrant cancellation triggered while discarding marked text so Escape
        // never escapes to the window during a suppressed writeback.
        if self.ivars().suppress_change.get() {
            return true;
        }
        if !editor.hasMarkedText() {
            return false;
        }
        self.without_writeback(|| {
            if let Some(context) = editor.inputContext() {
                context.discardMarkedText();
            }
            if editor.hasMarkedText() {
                editor.unmarkText();
            }
        });
        self.refresh(); // Keep the responder; restore the latest getter at the next flush.
        true
    }

    fn without_writeback(&self, action: impl FnOnce()) {
        let flag = &self.ivars().suppress_change;
        let previous = flag.replace(true);
        action();
        flag.set(previous);
    }

    fn refresh(&self) {
        if let Some(owner) = self.ivars().owner.upgrade() {
            owner.send(tree::Input::Refresh);
        }
    }
}

impl Field {
    pub fn new(
        mtm: objc2::MainThreadMarker,
        owner: rc::Weak<tree::NativeState>,
        id: usize,
        name: &str,
        text: &str,
        style: &TextboxStyle,
    ) -> Self {
        let view = app::NSTextField::textFieldWithString(&ns::NSString::from_str(text), mtm);
        view.setBezeled(false);
        view.setBordered(false);
        view.setDrawsBackground(false);
        view.setFocusRingType(app::NSFocusRingType::None);
        view.setTextColor(Some(&appearance::ResolvedTheme::native_color(style.text)));
        let font = app::NSFont::systemFontOfSize(f64::from(style.font_size));
        view.setFont(Some(&font));
        let label = ns::NSString::from_str(name);
        Self::apply_placeholder(&view, &label, &font, style.placeholder);
        view.setAccessibilityLabel(Some(&label));
        view.setUsesSingleLineMode(true);
        let cell = view.cell().expect("NSTextField has an editing cell");
        cell.setScrollable(true);
        cell.setAllowsUndo(true);
        cell.setAccessibilityLabel(Some(&label));
        let this = Delegate::alloc(mtm).set_ivars(DelegateState { owner, id, suppress_change: cell::Cell::new(false) });
        // SAFETY: NSObject's designated initializer initializes our subclass after ivars are set.
        let delegate: objc_rc::Retained<Delegate> = unsafe { objc2::msg_send![super(this), init] };
        // SAFETY: The field and its delegate are retained together until detach() clears it.
        unsafe { view.setDelegate(Some(runtime::ProtocolObject::from_ref(&*delegate))) };
        Self { view, placeholder: label, delegate, editor_style_deferred: cell::Cell::new(false) }
    }

    pub fn view(&self) -> &app::NSTextField {
        &self.view
    }

    /// Clear the weak AppKit delegate link before teardown.
    pub fn detach(&self) {
        // SAFETY: Clearing the delegate prevents callbacks during and after view teardown.
        unsafe {
            self.view.setDelegate(None);
        }
    }

    /// Report whether `responder` is this field or its active shared field editor.
    pub fn owns_responder(&self, responder: &app::NSResponder) -> bool {
        let view: &app::NSResponder = &self.view;
        ptr::eq(view, responder)
            || self.view.currentEditor().is_some_and(|editor| {
                let editor: &app::NSResponder = &editor;
                ptr::eq(editor, responder)
            })
    }

    /// AppKit may expose the field's cell rather than the field itself. Preserve whichever
    /// native accessibility object it publishes, including during editing.
    pub fn accessible(&self) -> Option<objc_rc::Retained<runtime::AnyObject>> {
        // SAFETY: An NSTextField is an AppKit accessibility element.
        unsafe { app::NSAccessibilityUnignoredDescendant(&self.view) }
    }

    fn editor(&self) -> Option<objc_rc::Retained<app::NSTextView>> {
        self.view.currentEditor()?.downcast().ok()
    }

    fn current_text(&self, editor: Option<&app::NSTextView>) -> objc_rc::Retained<ns::NSString> {
        editor.map_or_else(|| self.view.stringValue(), |editor| editor.string())
    }

    pub fn apply_theme(&self, previous: &Theme, next: &Theme) -> tree::LayoutEffects {
        let insets_changed = native_chrome::NativeChrome::Textbox.insets_changed(previous, next);
        let (old, new) = (&previous.textbox, &next.textbox);
        let font_changed = old.font_size != new.font_size;
        let text_changed = old.text != new.text;
        let placeholder_changed = old.placeholder != new.placeholder;
        let effects = tree::LayoutEffects { measure: insets_changed || font_changed, place: insets_changed };
        if !font_changed && !text_changed && !placeholder_changed {
            return effects;
        }
        let editor = self.editor();
        let cell = self
            .view
            .cell()
            .and_then(|cell| cell.downcast::<app::NSTextFieldCell>().ok())
            .expect("stock NSTextField owns a text field cell");
        self.delegate.without_writeback(|| {
            // Set the cell's presentation, not the control's value. The window keeps its live editing buffer.
            if font_changed {
                cell.setFont(Some(&app::NSFont::systemFontOfSize(f64::from(new.font_size))));
            }
            if text_changed {
                cell.setTextColor(Some(&appearance::ResolvedTheme::native_color(new.text)));
            }
            if font_changed || placeholder_changed {
                let font = self.view.font().expect("field initialized with system font");
                Self::apply_placeholder(&self.view, &self.placeholder, &font, new.placeholder);
            }
            if let Some(editor) = editor.as_deref() {
                if editor.hasMarkedText() {
                    self.editor_style_deferred.set(true);
                } else {
                    let deferred = self.editor_style_deferred.replace(false);
                    self.style_editor(editor, font_changed || deferred, text_changed || deferred);
                }
            }
        });
        app::NSView::setNeedsDisplay(&self.view, true);
        effects
    }

    fn apply_placeholder(view: &app::NSTextField, text: &ns::NSString, font: &app::NSFont, color: crate::Color) {
        let color = appearance::ResolvedTheme::native_color(color);
        // SAFETY: NSForegroundColorAttributeName and NSFontAttributeName are non-null AppKit string keys.
        let attributes = unsafe {
            ns::NSDictionary::from_slices(
                &[app::NSForegroundColorAttributeName, app::NSFontAttributeName],
                &[color.as_ref() as &runtime::AnyObject, font.as_ref() as &runtime::AnyObject],
            )
        };
        // SAFETY: `attributes` contains valid NSAttributedString key/value pairs for foreground color and font.
        let attributed = unsafe {
            ns::NSAttributedString::initWithString_attributes(ns::NSAttributedString::alloc(), text, Some(&attributes))
        };
        view.setPlaceholderAttributedString(Some(&attributed));
    }

    /// Natural and smallest usable outer sizes in logical points, including textbox chrome.
    pub fn measure(&self, theme: &Theme) -> tree::MeasuredSize {
        let fit = self.view.cell().expect("field owns its editing cell").cellSize();
        let font = self.view.font().expect("field initialized with system font");
        let height = fit.height.ceil() as f32;
        let em = font.pointSize() as f32;
        let chrome = native_chrome::NativeChrome::Textbox;
        tree::MeasuredSize {
            preferred: chrome.outer_size([(14. * em).ceil(), height], theme),
            usable: chrome.outer_size([(6. * em).ceil(), height], theme),
        }
    }

    fn style_editor(&self, editor: &app::NSTextView, apply_font: bool, apply_text: bool) {
        if apply_font {
            editor.setFont(self.view.font().as_deref());
        }
        if apply_text {
            editor.setTextColor(self.view.textColor().as_deref());
        }
    }

    /// Project the model text without writeback or a responder change. Leave marked text
    /// to the input method; otherwise restore the selection at valid AppKit boundaries.
    pub fn reconcile(&self, wanted: &str) {
        let editor = self.editor();
        if editor.as_ref().is_some_and(|editor| editor.hasMarkedText()) {
            return;
        }
        if self.editor_style_deferred.replace(false)
            && let Some(editor) = editor.as_deref()
        {
            self.delegate.without_writeback(|| self.style_editor(editor, true, true));
        }
        let actual = self.current_text(editor.as_deref());
        // SAFETY: The borrowed UTF-8 view never leaves this innermost autorelease pool.
        if objc_rc::autoreleasepool(|pool| unsafe { actual.to_str(pool) == wanted }) {
            return;
        }
        let replacement = ns::NSString::from_str(wanted);
        self.delegate.without_writeback(|| {
            if let Some(editor) = editor {
                let selection = editor.selectedRange();
                editor.replaceCharactersInRange_withString(ns::NSRange::new(0, actual.len_utf16()), &replacement);
                self.view.validateEditing();
                let len = replacement.len_utf16();
                let start = selection.location.min(len);
                // The clamped UTF-16 offsets can still bisect a glyph in the new text.
                let range = editor.selectionRangeForProposedRange_granularity(
                    ns::NSRange::new(start, selection.length.min(len - start)),
                    app::NSSelectionGranularity::SelectByCharacter,
                );
                if editor.selectedRange() != range {
                    editor.setSelectedRange(range);
                }
            } else {
                self.view.setStringValue(&replacement);
            }
        });
    }
}
