//! One hidden window with all three controls; query actual AX nodes and deliver events to their responders.
use super::*;
use crate::pal::macos::controls::RadioLayout;
use crate::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Color {
    Red,
    Blue,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum File {
    Readme,
    Budget,
    Locked,
}

#[derive(Default)]
struct Trace {
    checks: cell::Cell<usize>,
    radio_writes: cell::Cell<usize>,
    list_writes: cell::Cell<usize>,
    opens: cell::RefCell<Vec<File>>,
    delivered: cell::Cell<bool>,
}
struct Choices {
    checked: bool,
    editable: bool,
    list_enabled: bool,
    color: Option<Color>,
    files: Vec<Choice<File>>,
    selected: Option<File>,
    trace: rc::Rc<Trace>,
}
impl Choices {
    fn set_checked(&mut self, checked: bool) {
        self.checked = checked;
        self.trace.checks.set(self.trace.checks.get() + 1);
    }
    fn set_color(&mut self, color: Option<Color>) {
        self.color = color;
        self.trace.radio_writes.set(self.trace.radio_writes.get() + 1);
    }
    fn open(&mut self, file: File) {
        self.trace.opens.borrow_mut().push(file);
    }
    fn select(&mut self, selected: Option<File>) {
        self.trace.list_writes.set(self.trace.list_writes.get() + 1);
        if selected != Some(File::Budget) {
            self.selected = selected;
        }
    }
}
struct ChoiceForm;
impl View for ChoiceForm {
    type ViewModel = Choices;
    fn build(&self) -> Element<Choices> {
        let check = Checkbox::new("Notify", Binding::copied(|m: &Choices| m.checked, Choices::set_checked))
            .enabled_when(|m| m.editable);
        let radio = RadioGroup::new(
            "Color",
            [Choice::new(Color::Red, "Red"), Choice::new(Color::Blue, "Blue")],
            Binding::copied(|m: &Choices| m.color, Choices::set_color),
        );
        let radio = radio.enabled_when(|model| model.editable);
        let list =
            List::new("Files", |m: &Choices| &m.files, Binding::copied(|m: &Choices| m.selected, Choices::select))
                .on_open(Command::targeted(Choices::open, |_, file| *file != File::Locked))
                .enabled_when(|model| model.list_enabled);
        crate::row![crate::column![check, radio], list].into()
    }
}

fn fixture(trace: rc::Rc<Trace>) -> Window<ChoiceForm> {
    Window::new(
        ChoiceForm,
        Choices {
            checked: false,
            editable: true,
            list_enabled: true,
            color: None,
            files: vec![
                Choice::new(File::Readme, "README"),
                Choice::new(File::Budget, "Budget"),
                Choice::new(File::Locked, "Locked"),
            ],
            selected: None,
            trace,
        },
    )
}

pub(super) fn run() -> Result<(), WindowError> {
    let trace = rc::Rc::new(Trace::default());
    let settings = fixture(trace.clone());
    let finished = rc::Rc::new(cell::Cell::new(false));
    let complete = finished.clone();
    let mut stage = 0;
    run_fixture(settings, move |app, events, _| {
        let Some(m) = &mut app.mount else {
            return;
        };
        match stage {
            0 => {
                let leaves = m.native.window_form_children();
                assert_eq!(leaves.len(), 3);
                assert_eq!((&*leaves[0].role, &*leaves[0].label), ("AXCheckBox", "Notify"));
                assert_eq!(leaves[1].label, "Color");
                let options = leaves[1].children();
                assert_eq!(
                    options.iter().map(|e| (e.role.as_str(), e.label.as_str(), e.value.as_str())).collect::<Vec<_>>(),
                    [("AXRadioButton", "Red", "0"), ("AXRadioButton", "Blue", "0")]
                );
                assert_eq!(leaves[2].label, "Files");
                assert_eq!(leaves[0].value, "0");
                assert!(leaves[0].press());
                // The queued request was 'set true'. Do not invert the later application value.
                m.input.borrow_mut().update_model(|m| m.checked = true);
                m.delivery.dispatcher().post(|m| m.trace.delivered.set(true));
            }
            1 => {
                if !trace.delivered.replace(false) {
                    return;
                }
                assert_eq!(trace.checks.get(), 1);
                let leaves = m.native.ax_children();
                assert_eq!(leaves[0].value, "1");
                assert!(leaves[0].press());
                m.input.borrow_mut().update_model(|m| m.editable = false);
                m.delivery.dispatcher().post(|m| m.trace.delivered.set(true));
            }
            2 => {
                if !trace.delivered.replace(false) {
                    return;
                }
                assert_eq!(trace.checks.get(), 1);
                let leaves = m.native.ax_children();
                assert!(!leaves[0].enabled);
                assert_eq!(leaves[0].value, "1");
                m.input.borrow_mut().update_model(|model| {
                    model.editable = true;
                    model.list_enabled = false;
                });
                m.flush().unwrap();
                assert!(m.native.focus(0));
                m.input.borrow_mut().update_model(|model| {
                    model.editable = false;
                    model.list_enabled = true;
                });
                m.flush().unwrap();
                assert_eq!(m.native.focused(), Some(2), "fallback must see the newly enabled list");
                assert_eq!(m.projection.focus, Some(Target::leaf(2)));
                assert_same_ax(&m.native.ax_focus_element().unwrap(), &m.native.ax_children()[2].object);
                m.input.borrow_mut().update_model(|model| model.editable = true);
                m.flush().unwrap();
                m.native.focus(0);
                m.native.space(true, false);
                m.native.space(false, false);
                m.flush().unwrap();
                assert_eq!(m.native.ax_children()[0].value, "0");
                assert_eq!(trace.checks.get(), 2);
                let group = m.projection.frames[1];
                let second = RadioLayout::from_style(&m.theme.choice).option_frame(group, 1);
                let (x, y) = (second.x + second.width / 2., second.y + second.height / 2.);
                let hit = m.native.ax_hit(x, y).expect("radio AX hit");
                assert_same_ax(&hit, &leaves[1].children()[1].object);
                m.native.pointer(PointerPhase::Down, x, y);
                m.native.pointer(PointerPhase::Up, x, y);
                m.flush().unwrap();
                assert_eq!(trace.radio_writes.get(), 1);
                assert_eq!(m.native.focused_target(), Some(Target::radio(1, 1)));
                m.native.key(126, "\u{f700}", false);
                m.flush().unwrap();
                assert_eq!(m.native.focused_target(), Some(Target::radio(1, 0)));
                let options = leaves[1].children();
                assert_eq!(options[0].value, "1");
                assert_eq!(options[1].value, "0");
                assert_same_ax(&m.native.ax_focus_element().unwrap(), &options[0].object);
                assert!(options[1].press());
                assert_eq!(trace.radio_writes.get(), 2, "AX actions run after their callback");
                m.delivery.dispatcher().post(|m| m.trace.delivered.set(true));
            }
            3 => {
                if !trace.delivered.replace(false) {
                    return;
                }
                assert_eq!(trace.radio_writes.get(), 3);
                let options = m.native.ax_children()[1].children();
                assert_eq!(options[1].value, "1");
                if m.native.keyboard_navigation() {
                    m.native.key(48, "\t", false);
                    assert_eq!(m.native.focused(), Some(2));
                    m.native.key(48, "\t", true);
                    assert_eq!(m.native.focused_target(), Some(Target::radio(1, 1)), "one radio group is one Tab stop");
                }
                m.native.focus(2);
                m.native.list_select(Some(0));
                m.flush().unwrap();
                assert_eq!(m.native.list_selected(), Some(0));
                assert_eq!(trace.list_writes.get(), 1);
                assert!(trace.opens.borrow().is_empty());
                m.native.list_select(Some(1));
                m.flush().unwrap();
                assert_eq!(m.native.list_selected(), Some(0), "setter refused Budget; restore the native selection");
                assert_eq!(trace.list_writes.get(), 2, "restoring selection must not write back");
                m.native.key(36, "\r", false);
                assert_eq!(&*trace.opens.borrow(), &[File::Readme]);
                assert!(m.native.list_confirm(1));
                assert_eq!(&*trace.opens.borrow(), &[File::Readme], "AX Open must not run on the request stack");
                m.input.borrow_mut().update_model(|m| {
                    m.files.swap(0, 1);
                    m.selected = Some(File::Locked);
                });
                m.flush().unwrap();
                m.delivery.dispatcher().post(|m| m.trace.delivered.set(true));
            }
            4 => {
                if !trace.delivered.replace(false) {
                    return;
                }
                assert_eq!(&*trace.opens.borrow(), &[File::Readme, File::Budget]);
                assert_eq!(m.native.list_selected(), Some(2));
                assert_eq!(trace.list_writes.get(), 2, "refresh must not write selection");
                m.native.key(36, "\r", false);
                assert_eq!(trace.opens.borrow().len(), 2, "guarded Open must not run");
                assert_eq!(m.native.list_selected(), Some(2), "guarded Open must leave selection alone");
                assert!(m.native.list_confirm(0));
                m.delivery.dispatcher().post(|model| model.files.retain(|item| item.key != File::Budget));
                assert!(m.native.list_confirm(0));
                m.delivery.dispatcher().post(|m| m.trace.delivered.set(true));
            }
            5 => {
                if !trace.delivered.replace(false) {
                    return;
                }
                assert_eq!(
                    &*trace.opens.borrow(),
                    &[File::Readme, File::Budget, File::Budget],
                    "each wake delivers only its captured Open, on its side of the removal"
                );
                assert!(m.native.list_confirm(0));
                m.input
                    .borrow_mut()
                    .update_model(|model| model.files.push(Choice::new(File::Readme, "Another README")));
                m.delivery.dispatcher().post(|model| model.trace.delivered.set(true));
            }
            6 => {
                if !trace.delivered.replace(false) {
                    return;
                }
                assert_eq!(trace.opens.borrow().len(), 3, "an ambiguous captured key must not open");
                m.input.borrow_mut().update_model(|model| {
                    model.files = vec![Choice::new(File::Readme, "README")];
                });
                m.flush().unwrap();
                assert!(m.native.list_confirm(0));
                app.mount.take();
                app.open(events, fixture(trace.clone()));
                app.mount.as_ref().unwrap().delivery.dispatcher().post(|model| model.trace.delivered.set(true));
            }
            7 => {
                if !trace.delivered.replace(false) {
                    return;
                }
                assert_eq!(trace.opens.borrow().len(), 3, "a captured Open cannot reach the replacement mount");
                eprintln!(
                    "choices: batched focus fallback; native selection and Return; deferred Open across reorder, removal, ambiguity, and mount replacement"
                );
                complete.set(true);
                app.close(events);
            }
            _ => return,
        }
        stage += 1;
    })?;
    assert!(finished.get(), "choices window closed early");
    Ok(())
}
