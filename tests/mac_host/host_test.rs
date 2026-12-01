//! Called by the harness-free mac_host executable on its main thread, not by libtest worker threads.
#[path = "choices_test.rs"]
mod choices;
#[path = "driver.rs"]
mod driver;
#[path = "theme_test.rs"]
mod theme;
use driver::run_fixture;
#[path = "list_test.rs"]
mod list;
#[path = "native_test.rs"]
mod native;

use std::cell;
use std::process;
use std::ptr;
use std::rc;
use std::sync;
use std::sync::atomic;
use std::sync::mpsc;
use std::thread;

use objc2::runtime::AnyObject;

use super::*;
use crate::dispatcher::Update;
use crate::form::Value;
use crate::pal::macos::interaction::Activation;
use crate::pal::macos::native::Input;
use crate::pal::macos::native::PointerPhase;
use crate::pal::macos::target::Target;
use crate::*;
fn assert_same_ax(actual: &AnyObject, expected: &AnyObject) {
    // Compare the objects AppKit returned, not their values or NSObject's isEqual: result.
    assert!(ptr::eq(actual, expected), "expected AX object {expected:p}, got {actual:p}");
}

#[derive(Default)]
struct Audit {
    writes: cell::Cell<usize>,
    adds: cell::Cell<usize>,
    drops: cell::Cell<usize>,
    builds: cell::Cell<usize>,
}
struct Editor {
    draft: String,
    status: String,
    audit: rc::Rc<Audit>,
}
impl Editor {
    fn draft(&self) -> &str {
        &self.draft
    }
    fn edit(&mut self, text: String) {
        self.audit.writes.set(self.audit.writes.get() + 1);
        self.draft = text.trim().to_owned();
    }
    fn add(&mut self) {
        self.audit.adds.set(self.audit.adds.get() + 1);
        self.status = format!("Added {}: {}", self.audit.adds.get(), self.draft);
        self.draft.clear();
    }
    fn enabled(&self) -> bool {
        !self.draft.is_empty()
    }
    fn status(&self) -> String {
        self.status.clone()
    }
}
struct Fixture {
    mixed: bool,
    audit: rc::Rc<Audit>,
}
impl View for Fixture {
    type ViewModel = Editor;
    fn build(&self) -> Element<Editor> {
        self.audit.builds.set(self.audit.builds.get() + 1);
        let field = Textbox::new("Draft", Binding::accessors(Editor::draft, Editor::edit));
        let command = || Command::new(Editor::add, Editor::enabled);
        if self.mixed {
            crate::row![Button::new("A", command()), field, Button::new("B", command())].into()
        } else {
            crate::column![crate::row![field, Button::new("Add", command())], Label::new(Editor::status)].into()
        }
    }
}
fn fixture(mixed: bool, audit: &rc::Rc<Audit>) -> Window<Fixture> {
    Window::new(
        Fixture { mixed, audit: audit.clone() },
        Editor { draft: "pears".into(), status: "Ready".into(), audit: audit.clone() },
    )
}

pub(crate) fn run_checks() {
    const SCENARIOS: [&str; 5] = ["mixed", "shared-editor", "choices", "lifecycle", "theme"];
    if let Some(mode) = std::env::args().nth(1).filter(|s| SCENARIOS.contains(&s.as_str())) {
        eprintln!("Starting hidden {mode} scenario in three seconds.");
        thread::sleep(time::Duration::from_secs(3));
        // A watchdog must not wake the UI: a broken wakeup is a failure, not an invitation to poll.
        thread::spawn(|| {
            thread::sleep(time::Duration::from_secs(30));
            eprintln!("mac_host timed out");
            process::exit(1);
        });
        match mode.as_str() {
            "mixed" => mixed().unwrap(),
            "shared-editor" => shared_editor().unwrap(),
            "choices" => choices::run().unwrap(),
            "theme" => theme::run().unwrap(),
            _ => lifecycle().unwrap(),
        }
    } else {
        for mode in SCENARIOS {
            assert!(
                process::Command::new(std::env::current_exe().unwrap()).arg(mode).status().unwrap().success(),
                "{mode} scenario failed"
            );
        }
    }
}

fn mixed() -> Result<(), WindowError> {
    let audit = rc::Rc::new(Audit::default());
    run_fixture(fixture(true, &audit), move |app, events, _| {
        let Some(m) = &mut app.mount else {
            return;
        };
        let children = m.native.ax_children();
        assert_eq!(
            children.iter().map(|e| e.role.as_str()).collect::<Vec<_>>(),
            ["AXButton", "AXTextField", "AXButton"]
        );
        assert_eq!(children[0].label, "A");
        assert_eq!(children[2].label, "B");
        let drawn = m.native.canvas_ax();
        assert_same_ax(&children[0].object, &drawn[0].object);
        assert_same_ax(&children[2].object, &drawn[1].object);
        assert_same_ax(&children[1].object, &m.native.field_ax(0).expect("field has no accessible descendant"));
        assert_eq!(children[1].label, "Draft");
        let from_window = m.native.window_form_children();
        assert_eq!(from_window.len(), children.len());
        for (reachable, direct) in from_window.iter().zip(&children) {
            assert_same_ax(&reachable.object, &direct.object);
        }
        eprintln!("mixed: window AX tree reaches the form and its original A / Draft field / B children");
        if m.native.keyboard_navigation() {
            m.native.focus(1);
            for (backwards, expected) in [(false, 2), (false, 0), (false, 1), (true, 0), (true, 2), (true, 1)] {
                m.native.tab(backwards);
                m.flush().unwrap();
                assert_eq!(m.native.focused(), Some(expected), "AppKit traversal backwards={backwards}");
                assert_eq!(m.projection.focus, Some(Target::leaf(expected)));
                assert_same_ax(
                    &m.native.ax_focus_element().expect("parent has no AX focus"),
                    &children[expected].object,
                );
            }
            eprintln!("mixed: both field-editor commands, forward/reverse wrap, responder and parent AX focus agreed");
        } else {
            eprintln!("mixed: traversal skipped (Keyboard navigation off)");
        }
        assert_eq!(audit.builds.get(), 1);
        app.close(events);
    })
}

fn shared_editor() -> Result<(), WindowError> {
    struct Names {
        given: String,
        family: String,
        family_writes: usize,
    }
    struct NameForm;
    impl View for NameForm {
        type ViewModel = Names;
        fn build(&self) -> Element<Names> {
            crate::row![
                Textbox::new("Given", crate::field!(Names::given)),
                Textbox::new(
                    "Family",
                    Binding::accessors(
                        |names: &Names| names.family.as_str(),
                        |names, value| {
                            names.family = value;
                            names.family_writes += 1;
                        },
                    ),
                ),
            ]
            .into()
        }
    }
    let settings = Window::new(NameForm, Names { given: "Ada".into(), family: "Byron".into(), family_writes: 0 });
    run_fixture(settings, |app, events, _| {
        let Some(m) = &mut app.mount else {
            return;
        };
        let first = m.native.focused_editor(0);
        m.native.editor_replace(0, "Anne");
        m.native.tab(false);
        assert_eq!(m.native.focused(), Some(1));
        let second = m.native.focused_editor(1);
        assert!(ptr::eq(&*first, &*second), "expected AppKit's window-shared field editor");
        // UTF-16 offsets can be in-bounds but split a surrogate pair or a base
        // glyph and its combining mark. The valid nonempty range must still survive.
        for ((start, len), replacement, expected) in
            [((1, 0), "😀b", (0, 0)), ((2, 0), "ae\u{301}b", (1, 0)), ((1, 2), "Byron", (1, 2))]
        {
            m.native.set_selection(1, start, len);
            m.input.borrow_mut().update_model(|names| names.family = replacement.into());
            m.flush().unwrap();
            assert_eq!(m.native.editor_text(1), replacement);
            assert_eq!(m.native.selection(1), expected);
            assert!(ptr::eq(&*m.native.focused_editor(1), &*second));
        }
        m.input.borrow_mut().form_mut().update(|names| assert_eq!(names.family_writes, 0));
        m.native.editor_mark(1, "Byron");
        let marked_selection = m.native.selection(1);
        m.input.borrow_mut().update_model(|names| names.family = "app replacement".into());
        m.flush().unwrap();
        assert!(m.native.editor_has_mark(1));
        assert_eq!(m.native.editor_text(1), "Byron");
        assert_eq!(m.native.selection(1), marked_selection);
        // unmarkText alone confirms an unchanged candidate. Only the second binding
        // should see it; there is no subsequent insertion or text delta to rely on.
        objc2_app_kit::NSTextInputClient::unmarkText(&*second);
        m.input.borrow_mut().update_model(|names| {
            assert_eq!(names.given, "Anne");
            assert_eq!(names.family, "Byron");
            assert_eq!(names.family_writes, 1);
        });
        m.native.tab(true);
        m.flush().unwrap();
        assert_eq!(m.native.focused(), Some(0));
        assert_eq!(m.native.editor_text(0), "Anne");
        assert_eq!(m.native.editor_text(1), "Byron");
        eprintln!(
            "shared editor: same AppKit responder changed clients; unmark-only commit reached the active binding before flush"
        );
        app.close(events);
    })
}

struct Repository {
    idle: mpsc::Receiver<()>,
    audit: rc::Rc<Audit>,
    delivered: sync::Arc<atomic::AtomicBool>,
}

struct Subscription {
    stale: Dispatcher<Editor>,
    main: thread::ThreadId,
    audit: rc::Rc<Audit>,
}

impl Repository {
    fn subscribe(self, ui: Dispatcher<Editor>) -> Subscription {
        let main = thread::current().id();
        let publisher = ui.clone();
        let notify = move |change: Update<Editor>| publisher.post(change);
        let observed = self.delivered.clone();
        notify(Box::new(move |editor| {
            assert_eq!(thread::current().id(), main);
            editor.draft = "A".into();
            observed.store(true, atomic::Ordering::Release);
        }));
        notify(Box::new(|editor| editor.draft.push('B')));
        assert!(!self.delivered.load(atomic::Ordering::Acquire));
        thread::spawn(move || {
            self.idle.recv().unwrap();
            notify(Box::new(move |editor| {
                assert_eq!(thread::current().id(), main);
                editor.draft = "from repository".into();
                editor.status = "Publisher update".into();
            }));
        });
        Subscription { stale: ui, main, audit: self.audit }
    }
}

impl Drop for Subscription {
    fn drop(&mut self) {
        assert_eq!(thread::current().id(), self.main);
        self.audit.drops.set(self.audit.drops.get() + 1);
        // If close didn't revoke the route before dropping the guard, the event loop would
        // still own this capture when post returned, even if it later ignored the stale ID.
        let witness = sync::Arc::new(());
        let captured = witness.clone();
        self.stale.post(move |_| {
            drop(captured);
            panic!("guard destructor reached an editor");
        });
        assert_eq!(sync::Arc::strong_count(&witness), 1);
    }
}

fn lifecycle() -> Result<(), WindowError> {
    let audit = rc::Rc::new(Audit::default());
    let (start, idle) = mpsc::channel();
    let stale = rc::Rc::new(cell::RefCell::new(None::<Dispatcher<Editor>>));
    let on_close = stale.clone();
    let delivered = sync::Arc::new(atomic::AtomicBool::new(false));
    let repository = Repository { idle, audit: audit.clone(), delivered: delivered.clone() };
    let mut settings = fixture(false, &audit);
    settings.view_model.draft.clear();
    let settings = settings.on_mount(move |ui| {
        *on_close.borrow_mut() = Some(ui.clone());
        repository.subscribe(ui)
    });
    let after_stop = stale.clone();
    enum Await {
        Subscription,
        Worker,
        AxFocus,
        Press,
        DisabledPress,
        InterleavedEdit,
        Resize,
        RestoredSize,
        RestoredDevice,
        Replacement,
        ClosedDelivery,
    }
    let mut stage = Await::Subscription;
    let mut before_suspend = None;
    let discarded_write = sync::Arc::new(());
    let completed = rc::Rc::new(cell::Cell::new(false));
    let finished = completed.clone();
    run_fixture(settings, move |app, events, edit_after_write| {
        let Some(m) = &mut app.mount else {
            return;
        };
        stage = match stage {
            Await::Subscription => {
                if m.native.editor_text(0) != "AB" {
                    return;
                }
                assert!(delivered.load(atomic::Ordering::Acquire));
                if m.input.borrow().is_dirty() || m.projection.retry.is_some() {
                    return;
                }
                start.send(()).unwrap();
                Await::Worker
            }
            Await::Worker => {
                if m.native.editor_text(0) != "from repository" {
                    return;
                }
                assert!(!m.ax.activated(), "late-activation probe needs a previously unqueried adapter");
                let elements = m.native.ax_children();
                assert_eq!(
                    elements.iter().map(|e| e.role.as_str()).collect::<Vec<_>>(),
                    ["AXTextField", "AXButton", "AXStaticText"]
                );
                assert_same_ax(&elements[0].object, &m.native.field_ax(0).expect("field has no accessible descendant"));
                assert!(elements[1].enabled);
                assert_eq!(elements[2].value, "Publisher update");
                eprintln!(
                    "lifecycle: synchronous subscription deferred; FIFO AB; idle worker delivered and presented on main thread"
                );
                native_edits(m, &audit);
                // Call the original accessible element, not the queue handler. Nothing happens on this stack.
                m.native.ax_request_focus(&elements[1].object);
                assert_eq!(m.native.focused(), Some(0));
                Await::AxFocus
            }
            Await::AxFocus => {
                if m.native.focused() != Some(1) {
                    return;
                }
                let button = &m.native.ax_children()[1].object;
                m.native.ax_press(button);
                assert_eq!(audit.adds.get(), 0);
                Await::Press
            }
            Await::Press => {
                if audit.adds.get() == 0 {
                    return;
                }
                assert_eq!(audit.adds.get(), 1);
                assert_eq!(m.native.focused(), Some(0));
                assert_eq!(m.native.editor_text(0), "");
                m.native.editor_replace(0, "queued");
                m.flush().unwrap();
                m.native.ax_press(&m.native.ax_children()[1].object);
                m.input.borrow_mut().update_model(|e| e.draft.clear());
                // A following event witnesses dispatch of the now-disabled request.
                m.delivery.dispatcher().post(|e| e.status = "barrier".into());
                Await::DisabledPress
            }
            Await::DisabledPress => {
                if !matches!(&m.projection.values[2],Value::Label{text} if text=="barrier") {
                    return;
                }
                assert_eq!(audit.adds.get(), 1);
                eprintln!("accessibility: deferred focus and press; disabled-before-delivery press ignored");
                // Queue both writes before delivery. Processing the first write must not drain
                // the second one ahead of the intervening call to the real field editor.
                let ui = m.delivery.dispatcher();
                ui.post(|e| e.draft = "first".into());
                *edit_after_write = Some((0, "native"));
                ui.post(|e| e.draft.push('!'));
                Await::InterleavedEdit
            }
            Await::InterleavedEdit => {
                if m.native.editor_text(0) != "native!" {
                    return;
                }
                gestures(m, &audit);
                let _ = m.window.request_inner_size(winit::dpi::LogicalSize::new(640., 200.));
                Await::Resize
            }
            Await::Resize => {
                if m.projection.available != [640., 200.] {
                    return;
                }
                let f = m.projection.frames[1];
                let button = &m.native.ax_children()[1].object;
                assert_eq!(m.native.ax_frame(button), f);
                let hit = m.native.ax_hit(f.x + f.width / 2., f.y + f.height / 2.).expect("parent AX hit missed");
                assert_same_ax(&hit, button);
                let old_canvas = m.native.canvas_size();
                assert!(old_canvas[0] > 0. && old_canvas[1] > 0.);
                m.native.editor_replace(0, "much wider text which changes preferred width");
                m.flush().unwrap();
                let zero_width = m.projection.measurements[2].preferred[0];
                m.native.set_canvas_size([0., 0.]);
                before_suspend = m.drawing.submitted_revision();
                m.input.borrow_mut().handle_input(Input::Activate(Activation::Button(1)));
                m.flush().unwrap();
                assert_ne!(zero_width, m.projection.measurements[2].preferred[0]);
                assert_eq!(m.native.canvas_size(), [0., 0.]);
                assert_eq!(m.drawing.submitted_revision(), before_suspend);
                assert_ne!(before_suspend, Some(m.projection.frame_revision));
                assert!(m.projection.retry.is_none());
                m.native.set_canvas_size(old_canvas);
                Await::RestoredSize
            }
            Await::RestoredSize => {
                if m.drawing.submitted_revision() == before_suspend {
                    return;
                }
                assert_eq!(audit.adds.get(), 4);
                assert_eq!(m.drawing.submitted_revision(), Some(m.projection.frame_revision));
                assert_eq!(m.native.ax_children()[2].value, "Added 4: much wider text which changes preferred width");
                m.native.editor_replace(0, "device recovery");
                m.flush().unwrap();
                let layer = m.native.canvas().layer().unwrap().downcast::<objc2_quartz_core::CAMetalLayer>().unwrap();
                let device = layer.device().expect("renderer mounted with a Metal device");
                layer.setDevice(None);
                before_suspend = m.drawing.submitted_revision();
                m.input.borrow_mut().handle_input(Input::Activate(Activation::Button(1)));
                m.flush().unwrap();
                assert!(m.projection.retry.is_some());
                assert_eq!(m.drawing.submitted_revision(), before_suspend);
                assert_ne!(before_suspend, Some(m.projection.frame_revision));
                layer.setDevice(Some(&device));
                Await::RestoredDevice
            }
            Await::RestoredDevice => {
                if m.drawing.submitted_revision() == before_suspend {
                    return;
                }
                assert_eq!(audit.adds.get(), 5);
                assert_eq!(m.drawing.submitted_revision(), Some(m.projection.frame_revision));
                assert_eq!(m.native.ax_children()[2].value, "Added 5: device recovery");
                eprintln!(
                    "Metal: zero-size did not submit or retry; restored size and restored device both submitted current state"
                );
                m.native.editor_replace(0, "stale");
                m.flush().unwrap();
                m.native.ax_press(&m.native.ax_children()[1].object);
                m.native.ax_request_focus(&m.native.ax_children()[1].object);
                m.delivery.dispatcher().post(|_| panic!("queued post reached replacement"));
                app.mount.take();
                assert_eq!(audit.drops.get(), 1);
                stale.borrow().as_ref().unwrap().post(|_| panic!("stale post reached replacement"));
                app.open(events, fixture(false, &audit));
                app.mount.as_ref().unwrap().delivery.dispatcher().post(|e| e.draft = "replacement".into());
                Await::Replacement
            }
            Await::Replacement => {
                if m.native.editor_text(0) != "replacement" {
                    return;
                }
                assert_eq!(audit.adds.get(), 5);
                assert_eq!(m.native.focused(), Some(0));
                assert_eq!(audit.builds.get(), 2);
                let queued = sync::Arc::clone(&discarded_write);
                m.delivery.dispatcher().post(move |_| {
                    drop(queued);
                    panic!("queued write ran after delivery closed");
                });
                assert_eq!(sync::Arc::strong_count(&discarded_write), 2);
                m.delivery.close();
                Await::ClosedDelivery
            }
            Await::ClosedDelivery => {
                // Keep the mount installed until the real event loop discards the write.
                if sync::Arc::strong_count(&discarded_write) != 1 {
                    return;
                }
                finished.set(true);
                app.close(events);
                eprintln!(
                    "lifecycle: replacement ignored stale events; closed delivery discarded its own queued write"
                );
                return;
            }
        };
    })?;
    assert!(completed.get(), "window closed before lifecycle checks completed, possibly on composition Escape");
    after_stop.borrow().as_ref().unwrap().post(|_| panic!("post after shutdown executed"));
    Ok(())
}

fn native_edits(m: &mut Mount<Editor>, audit: &Audit) {
    m.native.focus(0);
    m.input.borrow_mut().update_model(|e| e.draft = "pears".into());
    m.flush().unwrap();
    m.native.editor_replace(0, "pears ");
    m.flush().unwrap();
    assert_eq!(m.native.editor_text(0), "pears");
    assert_eq!(audit.writes.get(), 1);
    m.native.set_selection(0, 1, 2);
    m.input.borrow_mut().update_model(|e| e.status = "unrelated".into());
    m.flush().unwrap();
    assert_eq!(m.native.selection(0), (1, 2));
    // First confirm the *original* text after application writes. An equality check against
    // the editor's last report must not discard the user's deliberate commit.
    for (commit, expected) in [(Some("pears"), "pears"), (Some("user "), "user"), (None, "second")] {
        m.native.editor_mark(0, "candidate");
        assert!(m.native.editor_has_mark(0));
        let candidate = m.native.editor_text(0);
        let selection = m.native.selection(0);
        let before = audit.writes.get();
        for replacement in ["first", "second"] {
            m.input.borrow_mut().update_model(|e| e.draft = replacement.into());
            m.flush().unwrap();
            assert!(matches!(&m.projection.values[0],Value::Textbox{text,..} if text==replacement));
            assert_eq!(m.native.editor_text(0), candidate);
            assert_eq!(m.native.selection(0), selection);
        }
        if let Some(committed) = commit {
            m.native.editor_commit(0, committed);
        } else {
            m.native.editor_cancel(0);
        }
        assert_eq!(
            audit.writes.get(),
            before + usize::from(commit.is_some()),
            "commit/cancel must be settled before reconciliation"
        );
        m.flush().unwrap();
        assert!(!m.native.editor_has_mark(0));
        assert_eq!(audit.writes.get(), before + usize::from(commit.is_some()));
        assert_eq!(m.native.editor_text(0), expected);
        assert_eq!(m.native.focused(), Some(0));
        assert_eq!(audit.adds.get(), 0);
    }
    eprintln!(
        "editor: normalized once; marked commit (including original text) and window-routed Escape resolved two app writes"
    );
}

fn gestures(m: &mut Mount<Editor>, audit: &Audit) {
    let button = m.projection.frames[1];
    let (x, y) = (button.x + button.width / 2., button.y + button.height / 2.);
    let pointer = |phase, x, y| m.native.pointer(phase, x, y);
    pointer(PointerPhase::Down, x, y);
    pointer(PointerPhase::Move, -1., y);
    pointer(PointerPhase::Move, x, y);
    assert_eq!(audit.adds.get(), 1);
    pointer(PointerPhase::Up, x, y);
    assert_eq!(audit.adds.get(), 2);
    m.input.borrow_mut().update_model(|e| e.draft = "again".into());
    pointer(PointerPhase::Down, x, y);
    pointer(PointerPhase::Up, -1., y);
    pointer(PointerPhase::Down, x, y);
    m.native.cancel_pointer();
    pointer(PointerPhase::Up, x, y);
    pointer(PointerPhase::Down, x, y);
    m.input.borrow_mut().deactivate();
    pointer(PointerPhase::Up, x, y);
    pointer(PointerPhase::Down, x, y);
    m.input.borrow_mut().update_model(|e| e.draft.clear());
    m.input.borrow_mut().update_model(|e| e.draft = "space".into());
    pointer(PointerPhase::Up, x, y);
    assert_eq!(audit.adds.get(), 2);
    m.native.focus(1);
    for repeat in [false, true, true] {
        m.native.space(true, repeat);
    }
    assert_eq!(audit.adds.get(), 2);
    m.native.space(false, false);
    m.flush().unwrap();
    assert_eq!(audit.adds.get(), 3);
    assert_eq!(m.native.focused(), Some(0));
    eprintln!(
        "gestures: native mouse/Space handlers, drag out/back, outside release, cancellation, deactivation, disable, and key repeat"
    );
}
