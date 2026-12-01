//! Drive the public mount-scoped theme route while the native shared editor is composing.
use objc2_app_kit as app;

use super::*;
use crate::*;

struct Model {
    draft: String,
    rows: Vec<Choice<usize>>,
    selected: Option<usize>,
    writes: usize,
    status: String,
    theme: Theme,
}
struct Toolbar(rc::Rc<cell::Cell<usize>>);
impl View for Toolbar {
    type ViewModel = Model;
    fn build(&self) -> Element<Model> {
        self.0.set(self.0.get() + 1);
        let draft = Textbox::new(
            "Draft",
            Binding::accessors(
                |m: &Model| m.draft.as_str(),
                |m, value| {
                    m.draft = value;
                    m.writes += 1
                },
            ),
        );
        let list = List::new(
            "Items",
            |m: &Model| &m.rows,
            Binding::copied(
                |m: &Model| m.selected,
                |m, key| {
                    m.selected = key;
                    m.writes += 1
                },
            ),
        );
        crate::column![
            crate::row![draft.width(Size::Fill), Button::new("Action", Command::new(|_| {}, |_| true))]
                .width(Size::Fill)
                .gap(Space::Small),
            list.width(Size::Fill).height(Size::Fill),
            Label::new(|model: &Model| model.status.clone()),
        ]
        .padding(Space::Large)
        .gap(Space::Medium)
        .into()
    }
}

enum Stage {
    Mount,
    Resize,
    Paint,
    Compact,
    Dark,
    Contrast,
    Authored,
    Override,
    Restore,
    Overlay,
    Legacy { minimum: [f32; 2], usable: [f32; 2] },
    OverlayRestored { minimum: [f32; 2], usable: [f32; 2] },
}

pub(super) fn run() -> Result<(), WindowError> {
    let mut theme = Theme::default();
    theme.spacing.large = 14.;
    let mut list_theme = theme;
    // In this phase the filling list, not the toolbar, drives the width floor.
    list_theme.list.row_padding.horizontal = 60.;
    let mut painted = theme;
    painted.contrast = crate::Contrast::Standard;
    painted.control_frame.border.color = Color::rgb(25, 120, 100);
    painted.list.selection.emphasized = crate::ColorPair::new(Color::rgb(255, 255, 255), Color::rgb(38, 54, 99));
    painted.list.selection.inactive = crate::ColorPair::new(Color::rgb(22, 35, 53), Color::rgb(201, 222, 232));
    let mut compact = Theme::compact();
    let gray = Color::rgb(119, 119, 119);
    compact.list.selection.inactive = crate::ColorPair::new(gray, gray);
    compact.list.selection.emphasized = compact.list.selection.inactive;
    let builds = rc::Rc::new(cell::Cell::new(0));
    let model = Model {
        draft: "original".into(),
        rows: (0..12).map(|i| Choice::new(i, format!("Item {i}"))).collect(),
        selected: Some(4),
        writes: 0,
        status: "Status".into(),
        theme,
    };
    let settings = Window::new(Toolbar(builds.clone()), model).theme_from(|model| model.theme);
    let mut stage = Stage::Mount;
    let mut frames = rc::Rc::new(Vec::new());
    let mut editor = None;
    let mut list = None;
    let mut selection = (0, 0);
    let mut revision = 0;
    let mut light = None;
    let mut minimum = [0.; 2];
    let completed = rc::Rc::new(cell::Cell::new(false));
    let done = completed.clone();
    run_fixture(settings, move |app, events, _| {
        let Some(m) = &mut app.mount else { return };
        let ui = m.delivery.dispatcher();
        stage = match stage {
            Stage::Mount => {
                assert_eq!(m.theme, theme);
                minimum = m.native.content_minimum();
                assert_eq!(Some(minimum), m.projection.minimum);
                assert!(
                    minimum[0] > m.projection.frames[1].width && minimum[1] >= m.projection.measurements[2].usable[1]
                );
                // A natural label can raise the window minimum above its current width.
                m.input.borrow_mut().update_model(|model| model.status = "W".repeat(50));
                m.flush().unwrap();
                assert!(m.native.content_minimum()[0] > 460.);
                assert!(m.projection.available[0] >= m.native.content_minimum()[0]);
                m.input.borrow_mut().update_model(|model| model.status = "Status".into());
                m.flush().unwrap();
                assert_eq!(m.native.content_minimum(), minimum);
                assert_eq!(m.projection.frames[0].x, 14.);
                frames = m.projection.frames.clone();
                m.native.editor_mark(0, "candidate");
                editor = Some(m.native.focused_editor(0));
                selection = m.native.selection(0);
                list = Some(m.native.scroll_view());
                let _ = m.window.request_inner_size(winit::dpi::LogicalSize::new(740., 360.));
                Stage::Resize
            }
            Stage::Resize => {
                if m.projection.available != [740., 360.] {
                    return;
                }
                let after = &m.projection.frames;
                assert_eq!(m.native.content_minimum(), minimum, "resizing must not ratchet the minimum");
                assert_eq!(after[1].width, frames[1].width, "natural button must not absorb extra width");
                assert!(after[0].width > frames[0].width && after[2].height > frames[2].height);
                assert_eq!(after[3].y + after[3].height, 360. - theme.spacing.large);
                m.native.prepare_row(4);
                frames = after.clone();
                revision = m.projection.frame_revision;
                ui.post(move |model| model.theme = painted);
                Stage::Paint
            }
            Stage::Paint => {
                if m.theme == painted {
                    let (actual, emphasized) = m.native.row_ink(4);
                    let pair =
                        if emphasized { painted.list.selection.emphasized } else { painted.list.selection.inactive };
                    assert_eq!(actual, appearance::ResolvedTheme::native_color(pair.foreground));
                }
                if m.theme != painted || m.drawing.submitted_revision() != Some(m.projection.frame_revision) {
                    return;
                }
                assert!(m.projection.frame_revision > revision);
                assert_eq!(m.native.content_minimum(), minimum, "paint cannot change the floor");
                assert!(rc::Rc::ptr_eq(&frames, &m.projection.frames), "a color change must not trigger layout");
                let mut inset = painted;
                inset.textbox.padding.horizontal += 12.;
                let field = m.native.textbox_frame(0);
                m.input.borrow_mut().update_model(move |model| model.theme = inset);
                m.flush().unwrap();
                assert_eq!(m.projection.frames[0], frames[0], "fill keeps the same outer frame");
                let inset_field = m.native.textbox_frame(0);
                assert_eq!(inset_field.origin.x, field.origin.x + 12.);
                assert_eq!(inset_field.size.width, field.size.width - 24.);
                assert!(m.native.content_minimum()[0] > minimum[0], "a larger inset raises the content minimum");
                ui.post(move |model| model.theme = compact);
                Stage::Compact
            }
            Stage::Compact => {
                if m.theme != compact {
                    return;
                }
                let current = &m.projection.frames;
                let compact_floor = m.native.content_minimum();
                assert!(compact_floor[0] < minimum[0] && compact_floor[1] < minimum[1]);
                assert!(current[0].height < frames[0].height && current[2].height > frames[2].height);
                assert_eq!(current[0].x, compact.spacing.large);
                assert_eq!(current[1].x - (current[0].x + current[0].width), compact.spacing.small);
                assert_eq!(current[3].y - (current[2].y + current[2].height), compact.spacing.medium);
                assert!(ptr::eq(&*m.native.focused_editor(0), &**editor.as_ref().unwrap()));
                assert!(ptr::eq(&*m.native.scroll_view(), &**list.as_ref().unwrap()));
                assert!(m.native.editor_has_mark(0));
                assert_eq!(m.native.editor_text(0), "candidate");
                assert_eq!(m.native.selection(0), selection);
                assert_eq!(m.native.list_selected(), Some(4));
                m.native.set_window_appearance(unsafe { objc2_app_kit::NSAppearanceNameAqua });
                m.flush().unwrap();
                light = Some(m.resolved.palette().window);
                frames = m.projection.frames.clone();
                revision = m.projection.frame_revision;
                m.native.set_window_appearance(unsafe { objc2_app_kit::NSAppearanceNameDarkAqua });
                Stage::Dark
            }
            Stage::Dark => {
                if m.drawing.submitted_revision() != Some(m.projection.frame_revision)
                    || m.projection.frame_revision == revision
                {
                    return;
                }
                let dark = m.resolved.palette().window;
                assert_ne!(Some(dark), light, "system surface resolves against this window, not the global appearance");
                assert!(rc::Rc::ptr_eq(&frames, &m.projection.frames));
                let follows_system = m.resolved.theme().list.selection.inactive != compact.list.selection.inactive;
                assert_eq!(
                    follows_system,
                    objc2_app_kit::NSWorkspace::sharedWorkspace().accessibilityDisplayShouldIncreaseContrast()
                );
                ui.post(move |model| model.theme = Theme { contrast: crate::Contrast::Increased, ..compact });
                Stage::Contrast
            }
            Stage::Contrast => {
                if m.theme.contrast != crate::Contrast::Increased
                    || m.drawing.submitted_revision() != Some(m.projection.frame_revision)
                {
                    return;
                }
                assert!(rc::Rc::ptr_eq(&frames, &m.projection.frames));
                assert_eq!(m.theme.list.selection.inactive, crate::ColorPair::new(gray, gray));
                let check_resolved = |pair: crate::ColorPair| {
                    let rgb = |c| match c {
                        Color::Rgb(r, g, b) => crate::contrast::Rgb(r, g, b),
                        _ => panic!("increased-contrast pair did not resolve"),
                    };
                    assert!(rgb(pair.foreground).ratio(rgb(pair.background)) >= 7.);
                };
                check_resolved(m.resolved.theme().list.selection.inactive);
                m.native.prepare_row(4);
                let (ink, emphasized) = m.native.row_ink(4);
                let selection = &m.resolved.theme().list.selection;
                let pair = if emphasized { selection.emphasized } else { selection.inactive };
                assert_eq!(ink, appearance::ResolvedTheme::native_color(pair.foreground));
                ui.post(move |model| model.theme = Theme { contrast: crate::Contrast::Standard, ..compact });
                Stage::Authored
            }
            Stage::Authored => {
                if m.theme.contrast != crate::Contrast::Standard {
                    return;
                }
                assert_eq!(m.resolved.theme().list.selection.inactive, crate::ColorPair::new(gray, gray));
                m.native.set_window_appearance(unsafe { objc2_app_kit::NSAppearanceNameAqua });
                ui.post(move |model| model.theme = compact);
                Stage::Override
            }
            Stage::Override => {
                if m.theme.contrast != crate::Contrast::System {
                    return;
                }
                assert_eq!(
                    m.resolved.theme().list.selection.inactive != compact.list.selection.inactive,
                    objc2_app_kit::NSWorkspace::sharedWorkspace().accessibilityDisplayShouldIncreaseContrast()
                );
                assert!(rc::Rc::ptr_eq(&frames, &m.projection.frames));
                ui.post(move |model| model.theme = theme);
                Stage::Restore
            }
            Stage::Restore => {
                if m.theme != theme {
                    return;
                }
                assert_eq!(builds.get(), 1);
                assert_eq!(m.native.list_selected(), Some(4));
                assert!(ptr::eq(&*m.native.focused_editor(0), &**editor.as_ref().unwrap()));
                assert!(m.native.editor_has_mark(0));
                assert_eq!(m.native.selection(0), selection);
                m.native.editor_cancel(0);
                m.flush().unwrap();
                assert_eq!(m.native.editor_text(0), "original");
                assert_eq!(m.native.focused_editor(0).font().unwrap().pointSize(), f64::from(theme.textbox.font_size));
                m.input.borrow_mut().form_mut().update(|m| {
                    assert_eq!(m.writes, 0);
                    assert_eq!(m.selected, Some(4));
                    assert_eq!(m.draft, "original")
                });
                m.native.scroll_view().setScrollerStyle(app::NSScrollerStyle::Overlay);
                ui.post(move |model| model.theme = list_theme);
                Stage::Overlay
            }
            Stage::Overlay => {
                if m.theme != list_theme || m.input.borrow().is_dirty() || m.projection.retry.is_some() {
                    return;
                }
                let minimum = m.native.content_minimum();
                let usable = m.projection.measurements[2].usable;
                assert_eq!(minimum[0], (usable[0] + 2. * list_theme.spacing.large).ceil());
                let scroll = m.native.scroll_view();
                assert_eq!(scroll.scrollerStyle(), app::NSScrollerStyle::Overlay);
                // No model/theme request or forced flush: only this view's effective style changes.
                scroll.setScrollerStyle(app::NSScrollerStyle::Legacy);
                Stage::Legacy { minimum, usable }
            }
            Stage::Legacy { minimum, usable } => {
                let current = m.native.content_minimum();
                if current == minimum {
                    return;
                }
                assert_eq!(m.theme, list_theme);
                assert_eq!(Some(current), m.projection.minimum);
                assert!(current[0] > minimum[0], "the legacy scrollbar must raise the window width floor");
                assert_eq!(current[1], minimum[1]);
                assert!(m.projection.measurements[2].usable[0] > usable[0]);
                m.native.scroll_view().setScrollerStyle(app::NSScrollerStyle::Overlay);
                Stage::OverlayRestored { minimum, usable }
            }
            Stage::OverlayRestored { minimum, usable } => {
                if m.native.content_minimum() != minimum {
                    return;
                }
                assert_eq!(m.theme, list_theme);
                assert_eq!(Some(minimum), m.projection.minimum);
                assert_eq!(m.projection.measurements[2].usable, usable);
                assert_eq!(m.native.list_selected(), Some(4));
                m.input.borrow_mut().form_mut().update(|m| assert_eq!(m.writes, 0));
                done.set(true);
                app.close(events);
                eprintln!(
                    "theme: minimum updated for density and scoped scroller styles; contrast, row ink, paint-only submission and editor preservation verified"
                );
                return;
            }
        };
    })?;
    assert!(completed.get(), "theme fixture closed early");
    Ok(())
}
