// Copyright © Corsica project authors. All rights reserved.
// SPDX-License-Identifier: MIT OR Apache-2.0

use std::cell;
use std::ptr;
use std::rc;

use objc2::AnyThread;
use objc2::DefinedClass;
use objc2::MainThreadOnly;
use objc2::msg_send;
use objc2::rc as objc_rc;
use objc2::runtime;
use objc2::sel;
use objc2_app_kit as app;
use objc2_app_kit::NSAccessibility;
use objc2_app_kit::NSControlTextEditingDelegate;
use objc2_app_kit::NSTableViewDataSource;
use objc2_app_kit::NSTableViewDelegate;
use objc2_app_kit::NSUserInterfaceItemIdentification;
use objc2_foundation as ns;
use objc2_foundation::NSObjectProtocol;

use super::super::appearance;
use super::super::native_chrome;
use super::tree;
use crate::ColorPair;
use crate::ListStyle;
use crate::Theme;
use crate::form;

const VK_RETURN: u16 = 36;
const VK_TAB: u16 = 48;
const VK_KEYPAD_ENTER: u16 = 76;

/// Borrowed initial snapshot for mounting a native list view.
pub struct ListInit<'a> {
    pub name: &'a str,
    pub rows: &'a form::Rows,
    pub selected: Option<usize>,
    pub enabled: bool,
    pub has_open: bool,
}

pub struct NativeList {
    scroll: objc_rc::Retained<Scroll>,
    table: objc_rc::Retained<Table>,
    measured_scrollbar_width: cell::Cell<f32>,
}

struct ScrollState {
    owner: rc::Weak<tree::NativeState>,
    // Start observing once the mounted view has been measured.
    scrollbar_width: cell::Cell<Option<f32>>,
}

objc2::define_class!(
    #[unsafe(super(app::NSScrollView))]
    #[name = "CorsicaListScroll"]
    #[ivars = ScrollState]
    struct Scroll;

    impl Scroll {
        #[unsafe(method(tile))]
        fn tile(&self) {
            let _: () = unsafe { msg_send![super(self), tile] };
            // AppKit has now applied the view's effective style. A preferred-style
            // notification could arrive before this view has actually retiled.
            let state = self.ivars();
            if let Some(previous) = state.scrollbar_width.get() {
                let width = self.reserved_scrollbar_width();
                if width != previous {
                    state.scrollbar_width.set(Some(width));
                    if let Some(owner) = state.owner.upgrade() {
                        owner.invalidate_layout();
                    }
                }
            }
        }
    }
);

impl Scroll {
    fn reserved_scrollbar_width(&self) -> f32 {
        let style = self.scrollerStyle();
        if style != app::NSScrollerStyle::Legacy {
            return 0.;
        }
        // Reserve room even while a legacy scroller is hidden for short content.
        self.verticalScroller().map_or(0., |scroller| {
            app::NSScroller::scrollerWidthForControlSize_scrollerStyle(scroller.controlSize(), style, self.mtm()) as f32
        })
    }
}

struct TableState {
    owner: rc::Weak<tree::NativeState>,
    id: usize,
    rows: cell::RefCell<form::Rows>,
    has_open: bool,
    style: SharedStyle,
    projecting: cell::Cell<bool>,
}

objc2::define_class!(
    #[unsafe(super(app::NSTableView))]
    #[name = "CorsicaListTable"]
    #[ivars = TableState]
    struct Table;

    unsafe impl NSObjectProtocol for Table {}
    unsafe impl NSControlTextEditingDelegate for Table {}
    unsafe impl NSTableViewDataSource for Table {
        #[unsafe(method(numberOfRowsInTableView:))]
        fn row_count(&self, _table: &app::NSTableView) -> isize {
            self.ivars().rows.borrow().len() as isize
        }
    }
    unsafe impl NSTableViewDelegate for Table {
        #[unsafe(method_id(tableView:viewForTableColumn:row:))]
        fn row_cell(&self, _table: &app::NSTableView, _column: Option<&app::NSTableColumn>, row: isize) -> Option<objc_rc::Retained<app::NSView>> {
            self.label(row).map(|label| self.cell_view(&label))
        }

        #[unsafe(method_id(tableView:rowViewForRow:))]
        fn row_view(&self, _table: &app::NSTableView, _row: isize) -> Option<objc_rc::Retained<app::NSTableRowView>> {
            let identifier = ns::ns_string!("CorsicaListRow");
            // SAFETY: This table creates its own reusable row views; there is no nib owner.
            let reused = unsafe { self.makeViewWithIdentifier_owner(identifier, None) };
            let view = if let Some(reused) = reused {
                reused.downcast::<Row>().expect("CorsicaListRow is a native list row")
            } else {
                let this = Row::alloc(self.mtm()).set_ivars(self.ivars().style.clone());
                // SAFETY: NSTableRowView's designated initializer accepts any initial frame.
                let view: objc_rc::Retained<Row> = unsafe { msg_send![super(this), initWithFrame: ns::NSRect::ZERO] };
                view.setIdentifier(Some(identifier));
                if self.ivars().has_open {
                    // SAFETY: The action's target is weak; its selector returns BOOL.
                    let open = unsafe {
                        app::NSAccessibilityCustomAction::initWithName_target_selector(
                            app::NSAccessibilityCustomAction::alloc(), ns::ns_string!("Open"),
                            runtime::ProtocolObject::from_ref(&*view), sel!(accessibilityPerformConfirm),
                        )
                    };
                    view.setAccessibilityCustomActions(Some(&ns::NSArray::from_retained_slice(&[open])));
                }
                view
            };
            Some(view.into_super())
        }

        #[unsafe(method(tableView:didAddRowView:forRow:))]
        fn did_add_row(&self, _table: &app::NSTableView, row: &app::NSTableRowView, _index: isize) {
            // A row may bring its already-attached cell back from outside the
            // available set; refresh it even if its selection never changed.
            if let Some(row) = row.downcast_ref::<Row>() {
                row.refresh_style(RowRefresh::FULL, Some(&self.backgroundColor()));
            }
        }

        #[unsafe(method_id(tableView:typeSelectStringForTableColumn:row:))]
        fn type_select_label(&self, _table: &app::NSTableView, _column: Option<&app::NSTableColumn>, row: isize) -> Option<objc_rc::Retained<ns::NSString>> {
            self.label(row)
        }

        #[unsafe(method(selectionShouldChangeInTableView:))]
        fn can_change_selection(&self, table: &app::NSTableView) -> bool {
            self.ivars().projecting.get() || table.isEnabled()
        }

        #[unsafe(method(tableViewSelectionDidChange:))]
        fn selection_changed(&self, _notification: &ns::NSNotification) {
            if self.ivars().projecting.get() {
                return;
            }
            let id = self.ivars().id;
            let input = match usize::try_from(self.selectedRow()) {
                Err(_) => tree::Input::Select(id, None),
                Ok(index) => match self.ivars().rows.borrow().target(index) {
                    Some(target) => tree::Input::Select(id, Some(target)),
                    // An unresolvable row isn't a request to clear the model's selection.
                    None => tree::Input::Refresh,
                },
            };
            self.send(input);
        }
    }

    impl Table {
        #[unsafe(method(corsicaOpenClickedRow:))]
        fn open_clicked(&self, sender: &app::NSTableView) {
            self.open(sender.clickedRow()); // A double-click in empty space has no target.
        }

        #[unsafe(method(insertTab:))]
        fn insert_tab(&self, _sender: Option<&runtime::AnyObject>) {
            self.traverse(tree::FocusDirection::Forward);
        }

        #[unsafe(method(insertBacktab:))]
        fn insert_backtab(&self, _sender: Option<&runtime::AnyObject>) {
            self.traverse(tree::FocusDirection::Backward);
        }

        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &app::NSEvent) {
            let modifiers = event.modifierFlags();
            if !modifiers.intersects(
                app::NSEventModifierFlags::Command
                    | app::NSEventModifierFlags::Control
                    | app::NSEventModifierFlags::Option,
            ) {
                match event.keyCode() {
                    VK_TAB => {
                        let direction = if modifiers.contains(app::NSEventModifierFlags::Shift) {
                            tree::FocusDirection::Backward
                        } else {
                            tree::FocusDirection::Forward
                        };
                        if self.traverse(direction) {
                            return;
                        }
                    }
                    VK_RETURN | VK_KEYPAD_ENTER if self.ivars().has_open => {
                        if !event.isARepeat() {
                            self.open(self.selectedRow());
                        }
                        return;
                    }
                    _ => (),
                }
            }
            // SAFETY: Leave selection, arrows, type-to-select and the rest of AppKit's key handling intact.
            unsafe { msg_send![super(self), keyDown: event] }
        }

        #[unsafe(method(becomeFirstResponder))]
        fn become_first_responder(&self) -> bool {
            let accepted = self.isEnabled() && unsafe { msg_send![super(self), becomeFirstResponder] };
            if accepted {
                self.send(tree::Input::Refresh);
            }
            accepted
        }

        #[unsafe(method(resignFirstResponder))]
        fn resign_first_responder(&self) -> bool {
            let accepted = unsafe { msg_send![super(self), resignFirstResponder] };
            if accepted {
                self.send(tree::Input::Refresh);
            }
            accepted
        }
    }
);

// The table, its row views and their cells share one native presentation, including
// views in the reuse pool. Semantic NSColors stay dynamic in each view's appearance.
type SharedStyle = rc::Rc<cell::RefCell<RowStyle>>;

#[derive(Clone, Copy, Default)]
struct RowRefresh {
    font: bool,
    layout: bool,
    foreground: bool,
    redraw: bool,
}

impl RowRefresh {
    const FULL: Self = Self { font: true, layout: true, foreground: true, redraw: true };

    fn needs_cell(self) -> bool {
        self.font || self.layout || self.foreground
    }
}

#[derive(Default)]
struct RowStyleEffects {
    rows: RowRefresh,
    /// A new candidate height; rounding or the minimum height may leave the table's pitch unchanged.
    pitch: Option<f64>,
}

struct RowColors {
    foreground: objc_rc::Retained<app::NSColor>,
    background: objc_rc::Retained<app::NSColor>,
    outline: Option<objc_rc::Retained<app::NSColor>>,
}

impl RowColors {
    fn new(pair: ColorPair, outline: Option<crate::Color>) -> Self {
        Self {
            foreground: appearance::ResolvedTheme::native_color(pair.foreground),
            background: appearance::ResolvedTheme::native_color(pair.background),
            outline: outline.map(appearance::ResolvedTheme::native_color),
        }
    }

    fn update(&mut self, old: ColorPair, new: ColorPair, rows: &mut RowRefresh) {
        if old.foreground != new.foreground {
            self.foreground = appearance::ResolvedTheme::native_color(new.foreground);
            rows.foreground = true;
            rows.redraw = true;
        }
        if old.background != new.background {
            self.background = appearance::ResolvedTheme::native_color(new.background);
            rows.redraw = true;
        }
    }

    fn set_outline(&mut self, outline: Option<crate::Color>) {
        self.outline = outline.map(appearance::ResolvedTheme::native_color);
    }
}

struct RowStyle {
    list: ListStyle,
    font: objc_rc::Retained<app::NSFont>,
    line_height: f64,
    text: objc_rc::Retained<app::NSColor>,
    emphasized: RowColors,
    inactive: RowColors,
}

impl RowStyle {
    fn new(list: ListStyle, outlines: appearance::SelectionOutlines) -> Self {
        let (font, line_height) = Self::font_metrics(list.font_size);
        Self {
            list,
            font,
            line_height,
            text: appearance::ResolvedTheme::native_color(list.text),
            emphasized: RowColors::new(list.selection.emphasized, outlines.emphasized),
            inactive: RowColors::new(list.selection.inactive, outlines.inactive),
        }
    }

    /// Apply the changed snapshots and return the native work to do after releasing the shared style.
    fn update(&mut self, list: Option<&ListStyle>, outlines: Option<appearance::SelectionOutlines>) -> RowStyleEffects {
        let mut rows = RowRefresh::default();
        if let Some(outlines) = outlines {
            self.emphasized.set_outline(outlines.emphasized);
            self.inactive.set_outline(outlines.inactive);
            rows.redraw = true;
        }
        let Some(list) = list else { return RowStyleEffects { rows, pitch: None } };
        let old = &self.list;
        if old.font_size != list.font_size {
            (self.font, self.line_height) = Self::font_metrics(list.font_size);
            rows.font = true;
        }
        rows.layout = rows.font || old.row_padding.horizontal != list.row_padding.horizontal;
        if old.text != list.text {
            self.text = appearance::ResolvedTheme::native_color(list.text);
            rows.foreground = true;
        }
        let selection = &list.selection;
        rows.redraw |= old.selection.inset != selection.inset || old.selection.corner_radius != selection.corner_radius;
        self.emphasized.update(old.selection.emphasized, selection.emphasized, &mut rows);
        self.inactive.update(old.selection.inactive, selection.inactive, &mut rows);
        let pitch_inputs_changed =
            rows.font || old.row_height != list.row_height || old.row_padding.vertical != list.row_padding.vertical;
        self.list = *list;
        RowStyleEffects { rows, pitch: pitch_inputs_changed.then(|| self.pitch()) }
    }

    fn font_metrics(size: f32) -> (objc_rc::Retained<app::NSFont>, f64) {
        let font = app::NSFont::systemFontOfSize(f64::from(size));
        let height = app::NSLayoutManager::new().defaultLineHeightForFont(&font);
        (font, height)
    }

    fn pitch(&self) -> f64 {
        let padded = self.line_height + 2. * f64::from(self.list.row_padding.vertical);
        // NSTableView requires a positive integral row height. Round upward so
        // AppKit's pixel alignment never cuts into either padding or line height.
        padded.max(f64::from(self.list.row_height)).ceil().max(1.)
    }

    fn selection_colors(&self, emphasized: bool) -> &RowColors {
        if emphasized { &self.emphasized } else { &self.inactive }
    }
}

struct CellContent {
    text: objc_rc::Retained<app::NSTextField>,
    style: SharedStyle,
}

objc2::define_class!(
    #[unsafe(super(app::NSTableCellView))]
    #[name = "CorsicaListCellView"]
    #[ivars = CellContent]
    struct ListCell;

    unsafe impl NSObjectProtocol for ListCell {}
    impl ListCell {
        #[unsafe(method(viewDidMoveToSuperview))]
        fn attach_to_row(&self) {
            let _: () = unsafe { msg_send![super(self), viewDidMoveToSuperview] };
            // Cells can also be attached after their row already received its state.
            // AppKit installs the new live parent (or nil on removal) before this
            // main-thread callback. Retain it for the duration of the style update.
            if let Some(parent) = unsafe { self.superview() }
                && let Some(row) = parent.downcast_ref::<Row>() {
                row.apply_foreground(self);
            }
        }

        #[unsafe(method(layout))]
        fn layout_content(&self) {
            // SAFETY: Preserve NSTableCellView's own layout before placing our label.
            let _: () = unsafe { msg_send![super(self), layout] };
            let content = self.ivars();
            let (inset, line_height) = {
                let style = content.style.borrow();
                (f64::from(style.list.row_padding.horizontal), style.line_height)
            };
            let bounds = self.bounds();
            // A narrow cell can have no room for text, but never a negative frame.
            let inset = inset.min(bounds.size.width * 0.5);
            let height = line_height.min(bounds.size.height);
            let text_rect = ns::NSRect::new(
                ns::NSPoint::new(bounds.origin.x + inset, bounds.origin.y + (bounds.size.height - height) * 0.5),
                ns::NSSize::new(bounds.size.width - 2. * inset, height),
            );
            // Align the label's text, not AppKit's surrounding cell margins.
            content.text.setFrame(content.text.frameForAlignmentRect(text_rect));
        }
    }
);
impl ListCell {
    fn set_label(&self, label: &ns::NSString, style: &RowStyle) {
        let text = &self.ivars().text;
        text.setStringValue(label);
        text.setFont(Some(&style.font));
        text.setTextColor(Some(&style.text));
        self.setToolTip(Some(label));
        self.setNeedsLayout(true);
    }

    fn set_font(&self, font: &app::NSFont) {
        self.ivars().text.setFont(Some(font));
    }

    fn set_text_color(&self, color: &app::NSColor) {
        self.ivars().text.setTextColor(Some(color));
    }
}

// AppKit owns the AXRow and exposes the text through its cell. Add an Open action
// that addresses the row, even when VoiceOver is exploring outside the selection.
objc2::define_class!(
    #[unsafe(super(app::NSTableRowView))]
    #[name = "CorsicaListRow"]
    #[ivars = SharedStyle]
    struct Row;

    unsafe impl NSObjectProtocol for Row {}
    impl Row {
        #[unsafe(method(drawSelectionInRect:))]
        fn draw_selection(&self, _dirty: ns::NSRect) {
            // A partial repaint or vertical scroll must not change the row's height.
            // AppKit can extend row bounds past the clip view at the trailing edge.
            let mut row = self.bounds();
            let visible = self.visibleRect();
            row.origin.x = visible.origin.x;
            row.size.width = visible.size.width;
            let style = self.ivars().borrow();
            let selection = style.list.selection;
            let bounds = ns::NSInsetRect(row, f64::from(selection.inset.horizontal), f64::from(selection.inset.vertical));
            if bounds.size.width > 0. && bounds.size.height > 0. {
                let colors = style.selection_colors(self.isEmphasized());
                colors.background.setFill();
                // Rounded corners meet, but must not cross, on a small highlight.
                let radius = f64::from(selection.corner_radius).min(bounds.size.width.min(bounds.size.height) * 0.5);
                app::NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(bounds, radius, radius).fill();
                if let Some(outline) = &colors.outline {
                    let inside = ns::NSInsetRect(bounds, 0.5, 0.5);
                    if inside.size.width > 0. && inside.size.height > 0. {
                        let inner_radius = (radius - 0.5).max(0.);
                        let path = app::NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(
                            inside,
                            inner_radius,
                            inner_radius,
                        );
                        outline.setStroke();
                        path.setLineWidth(1.);
                        path.stroke();
                    }
                }
            }
        }

        // Supply both foregrounds ourselves: AppKit must not invert one based
        // on an inferred background, even in an increased-contrast appearance.
        #[unsafe(method(interiorBackgroundStyle))]
        fn interior_background(&self) -> app::NSBackgroundStyle { app::NSBackgroundStyle::Normal }

        #[unsafe(method(setSelected:))]
        fn set_selected(&self, selected: bool) {
            let changed = self.isSelected() != selected;
            let _: () = unsafe { msg_send![super(self), setSelected: selected] };
            if changed { self.refresh_selection(); }
        }

        #[unsafe(method(setEmphasized:))]
        fn set_emphasized(&self, emphasized: bool) {
            let changed = self.isEmphasized() != emphasized;
            let _: () = unsafe { msg_send![super(self), setEmphasized: emphasized] };
            if changed { self.refresh_selection(); }
        }

        #[unsafe(method(accessibilityPerformConfirm))]
        fn confirm(&self) -> bool {
            let table = self.enclosingScrollView().and_then(|scroll| scroll.documentView());
            table.and_then(|view| view.downcast::<Table>().ok()).is_some_and(|table| table.request_open(table.rowForView(self)))
        }
    }
);

impl Row {
    fn cell(&self) -> Option<objc_rc::Retained<ListCell>> {
        if self.numberOfColumns() == 0 {
            return None; // AppKit is attaching or recycling this row.
        }
        self.viewAtColumn(0)?.downcast().ok()
    }

    fn apply_foreground(&self, cell: &ListCell) {
        let style = self.ivars().borrow();
        let ink = if self.isSelected() { &style.selection_colors(self.isEmphasized()).foreground } else { &style.text };
        cell.set_text_color(ink);
    }

    fn refresh_style(&self, refresh: RowRefresh, surface: Option<&app::NSColor>) {
        if let Some(surface) = surface {
            self.setBackgroundColor(surface);
        }
        if refresh.redraw {
            self.setNeedsDisplay(true);
        }
        if !refresh.needs_cell() {
            return;
        }
        let Some(cell) = self.cell() else { return };
        if refresh.font {
            cell.set_font(&self.ivars().borrow().font);
        }
        if refresh.layout {
            cell.setNeedsLayout(true);
        }
        if refresh.foreground {
            self.apply_foreground(&cell);
        }
    }

    fn refresh_selection(&self) {
        if let Some(cell) = self.cell() {
            self.apply_foreground(&cell);
        }
        self.setNeedsDisplay(true);
    }
}

impl Table {
    fn cell_view(&self, label: &ns::NSString) -> objc_rc::Retained<app::NSView> {
        let identifier = ns::ns_string!("CorsicaListCell");
        // SAFETY: This table creates its reusable cell views; there is no nib owner.
        let reused = unsafe { self.makeViewWithIdentifier_owner(identifier, None) };
        let cell = if let Some(view) = reused {
            view.downcast::<ListCell>().expect("CorsicaListCell is a native list cell")
        } else {
            let text = app::NSTextField::labelWithString(ns::ns_string!(""), self.mtm());
            text.setUsesSingleLineMode(true);
            text.setLineBreakMode(app::NSLineBreakMode::ByTruncatingTail);
            let this = ListCell::alloc(self.mtm()).set_ivars(CellContent { text, style: self.ivars().style.clone() });
            // SAFETY: The superclass accepts any initial frame and NSTableView sizes the cell.
            let cell: objc_rc::Retained<ListCell> = unsafe { msg_send![super(this), initWithFrame: ns::NSRect::ZERO] };
            let text = &cell.ivars().text;
            cell.addSubview(text);
            // SAFETY: Both the subview hierarchy and our ivars keep the outlet alive.
            unsafe { cell.setTextField(Some(text)) };
            cell.setIdentifier(Some(identifier));
            cell
        };
        cell.set_label(label, &self.ivars().style.borrow());
        objc_rc::Retained::into_super(objc_rc::Retained::into_super(cell))
    }

    fn label(&self, row: isize) -> Option<objc_rc::Retained<ns::NSString>> {
        let index = usize::try_from(row).ok()?;
        // The cheap snapshot keeps the string alive without borrowing across a native call.
        let rows = self.ivars().rows.borrow().clone();
        (index < rows.len()).then(|| ns::NSString::from_str(rows.label(index)))
    }

    fn traverse(&self, direction: tree::FocusDirection) -> bool {
        self.ivars().owner.upgrade().is_some_and(|state| state.traverse(direction))
    }

    fn send(&self, input: tree::Input) {
        if let Some(state) = self.ivars().owner.upgrade() {
            state.send(input);
        }
    }

    fn activated_row(&self, row: isize) -> Option<(rc::Rc<tree::NativeState>, form::RowTarget)> {
        let state = self.ivars();
        if !state.has_open || state.projecting.get() || !self.isEnabled() {
            return None;
        }
        let target = state.rows.borrow().target(usize::try_from(row).ok()?)?;
        Some((state.owner.upgrade()?, target))
    }

    fn open(&self, row: isize) {
        let Some((owner, target)) = self.activated_row(row) else { return };
        owner.send(tree::Input::Open(self.ivars().id, target));
    }

    fn request_open(&self, row: isize) -> bool {
        let Some((owner, target)) = self.activated_row(row) else { return false };
        owner.defer(tree::Input::Open(self.ivars().id, target))
    }
}

impl NativeList {
    pub fn new(
        mtm: objc2::MainThreadMarker,
        owner: rc::Weak<tree::NativeState>,
        id: usize,
        init: ListInit<'_>,
        resolved: &appearance::ResolvedTheme,
    ) -> Self {
        let theme = resolved.theme();
        let style = RowStyle::new(theme.list, resolved.selection_outlines());
        let pitch = style.pitch();
        let this = Table::alloc(mtm).set_ivars(TableState {
            owner: owner.clone(),
            id,
            has_open: init.has_open,
            rows: cell::RefCell::new(init.rows.clone()),
            style: rc::Rc::new(cell::RefCell::new(style)),
            projecting: cell::Cell::new(true),
        });
        // SAFETY: NSTableView's designated initializer; its Rust ivars are already installed.
        let table: objc_rc::Retained<Table> = unsafe { msg_send![super(this), initWithFrame: ns::NSRect::ZERO] };
        let surface = appearance::ResolvedTheme::native_color(theme.control_frame.surface);
        table.setStyle(app::NSTableViewStyle::Plain);
        table.setFocusRingType(app::NSFocusRingType::None);
        table.setBackgroundColor(&surface);
        table.setUsesAlternatingRowBackgroundColors(false);
        // Padding belongs to the cell's text layout, not the space between rows.
        table.setRowSizeStyle(app::NSTableViewRowSizeStyle::Custom);
        table.setUsesAutomaticRowHeights(false);
        table.setIntercellSpacing(ns::NSSize::new(0., 0.));
        table.setRowHeight(pitch);
        table.setHeaderView(None);
        table.setAllowsEmptySelection(true);
        table.setAllowsMultipleSelection(false);
        let label = ns::NSString::from_str(init.name);
        table.setAccessibilityLabel(Some(&label));
        table.setAutoresizingMask(app::NSAutoresizingMaskOptions::ViewWidthSizable);

        let frame = ns::NSRect::new(ns::NSPoint::ZERO, Self::viewport_size(&table));
        let this = Scroll::alloc(mtm).set_ivars(ScrollState { owner, scrollbar_width: cell::Cell::new(None) });
        // SAFETY: NSScrollView's designated initializer; the Rust ivars are already installed.
        let scroll: objc_rc::Retained<Scroll> = unsafe { msg_send![super(this), initWithFrame: frame] };
        scroll.setBorderType(app::NSBorderType::NoBorder);
        scroll.setFocusRingType(app::NSFocusRingType::None);
        scroll.setBackgroundColor(&surface);
        scroll.setHasVerticalScroller(true);
        scroll.setAutohidesScrollers(true);
        scroll.setAccessibilityLabel(Some(&label));
        table.setFrameSize(scroll.contentSize());
        let column = app::NSTableColumn::initWithIdentifier(app::NSTableColumn::alloc(mtm), ns::ns_string!("choice"));
        column.setEditable(false);
        column.setTitle(&label);
        column.setResizingMask(app::NSTableColumnResizingOptions::AutoresizingMask);
        table.setColumnAutoresizingStyle(app::NSTableViewColumnAutoresizingStyle::LastColumnOnlyAutoresizingStyle);
        table.addTableColumn(&column);
        scroll.setDocumentView(Some(&table));
        table.sizeLastColumnToFit();
        // SAFETY: The table implements both protocols and its registered action accepts an NSTableView sender.
        // All three links are non-owning; there is no delegate lifetime separate from the table itself.
        unsafe {
            table.setDelegate(Some(runtime::ProtocolObject::from_ref(&*table)));
            table.setDataSource(Some(runtime::ProtocolObject::from_ref(&*table)));
            table.setTarget(Some(&table));
            if init.has_open {
                table.setDoubleAction(Some(sel!(corsicaOpenClickedRow:)));
            }
        }
        table.reloadData();
        let list = Self { scroll, table, measured_scrollbar_width: cell::Cell::new(0.) };
        list.reconcile(init.rows, init.selected, init.enabled);
        list.table.ivars().projecting.set(false);
        list
    }

    fn viewport_size(table: &app::NSTableView) -> ns::NSSize {
        // Bounded viewport, not the table's document height: changing rows never resizes the form.
        // AppKit uses CGFloat but the form's preferred dimensions must fit in f32.
        ns::NSSize::new(220., (5. * table.rowHeight()).min(f64::from(f32::MAX)))
    }

    pub fn apply_theme(
        &self,
        previous_theme: &appearance::ResolvedTheme,
        next_theme: &appearance::ResolvedTheme,
    ) -> tree::LayoutEffects {
        let (old, new) = (previous_theme.theme(), next_theme.theme());
        let insets_changed = native_chrome::NativeChrome::List.insets_changed(old, new);
        let list = (old.list != new.list).then_some(&new.list);
        let new_outlines = next_theme.selection_outlines();
        let outlines = (previous_theme.selection_outlines() != new_outlines).then_some(new_outlines);
        let style_changed = list.is_some() || outlines.is_some();
        let surface_changed = old.control_frame.surface != new.control_frame.surface;
        if !style_changed && !surface_changed {
            return tree::LayoutEffects { measure: insets_changed, place: insets_changed };
        }
        let state = self.table.ivars();
        let previous = state.projecting.replace(true);
        let mut effects =
            if style_changed { state.style.borrow_mut().update(list, outlines) } else { RowStyleEffects::default() };
        // AppKit may request new cells synchronously when changing the height.
        let changed_pitch = effects.pitch.filter(|&pitch| self.table.rowHeight() != pitch);
        if let Some(pitch) = changed_pitch {
            self.table.setRowHeight(pitch);
        }
        let surface = surface_changed.then(|| appearance::ResolvedTheme::native_color(new.control_frame.surface));
        if let Some(surface) = &surface {
            self.table.setBackgroundColor(surface);
            self.scroll.setBackgroundColor(surface);
            effects.rows.redraw = true;
        }
        if effects.rows.redraw || effects.rows.needs_cell() {
            // Includes prepared and animating rows without asking for any new ones.
            let update = block2::StackBlock::new(|view: ptr::NonNull<app::NSTableRowView>, _: isize| {
                // SAFETY: AppKit lends a live row view for this non-escaping callback.
                let Some(row) = (unsafe { view.as_ref() }).downcast_ref::<Row>() else { return };
                row.refresh_style(effects.rows, surface.as_deref());
            });
            self.table.enumerateAvailableRowViewsUsingBlock(&update);
        }
        state.projecting.set(previous);
        let measure = insets_changed || changed_pitch.is_some() || effects.rows.layout;
        tree::LayoutEffects { measure, place: insets_changed }
    }

    pub fn view(&self) -> &app::NSView {
        &self.scroll
    }

    /// Whether AppKit now reserves a different width than the last list measurement.
    pub fn needs_measurement(&self) -> bool {
        self.scroll.ivars().scrollbar_width.get().is_some_and(|width| width != self.measured_scrollbar_width.get())
    }

    fn minimum_viewport(&self, theme: &Theme, scrollbar: f32) -> [f32; 2] {
        // One usable row, including text insets and room for a non-overlay scrollbar.
        [
            (6. * theme.list.font_size + 2. * theme.list.row_padding.horizontal + scrollbar).ceil(),
            self.table.rowHeight() as f32,
        ]
    }

    /// Natural and smallest usable outer sizes in logical points, including list chrome.
    /// Records the current reserved scrollbar width as the baseline for `needs_measurement()`.
    pub fn measure(&self, theme: &Theme) -> tree::MeasuredSize {
        let scrollbar = self.scroll.reserved_scrollbar_width();
        self.scroll.ivars().scrollbar_width.set(Some(scrollbar));
        self.measured_scrollbar_width.set(scrollbar);
        let viewport = self.minimum_viewport(theme, scrollbar);
        let size = Self::viewport_size(&self.table);
        let chrome = native_chrome::NativeChrome::List;
        tree::MeasuredSize {
            preferred: chrome.outer_size([(size.width as f32).max(viewport[0]), size.height as f32], theme),
            usable: chrome.outer_size(viewport, theme),
        }
    }

    pub fn reconcile(&self, rows: &form::Rows, selected: Option<usize>, enabled: bool) {
        let state = self.table.ivars();
        let previous = state.projecting.replace(true);
        if *state.rows.borrow() != *rows {
            state.rows.replace(rows.clone());
            self.table.reloadData(); // Drops native selection and may notify the delegate synchronously.
        }
        if self.table.isEnabled() != enabled {
            self.table.setEnabled(enabled);
            self.scroll.setAccessibilityEnabled(enabled);
        }
        // Even an unchanged projection may be restoring a selection edit that the setter refused.
        if self.selected() != selected {
            self.select_row(selected);
        }
        state.projecting.set(previous);
    }

    pub fn focus(&self, window: &app::NSWindow) -> bool {
        self.table.isEnabled() && window.makeFirstResponder(Some(&self.table))
    }

    pub fn owns_responder(&self, responder: &app::NSResponder) -> bool {
        let table: &app::NSResponder = &self.table;
        ptr::eq(table, responder)
    }

    pub fn accessible(&self) -> Option<objc_rc::Retained<runtime::AnyObject>> {
        // SAFETY: Preserve the native scroll area, table, rows/cells and scroller as one subtree.
        unsafe { app::NSAccessibilityUnignoredDescendant(&self.scroll) }
    }

    fn selected(&self) -> Option<usize> {
        usize::try_from(self.table.selectedRow()).ok()
    }

    fn select_row(&self, row: Option<usize>) {
        let indexes = row.map_or_else(ns::NSIndexSet::indexSet, ns::NSIndexSet::indexSetWithIndex);
        self.table.selectRowIndexes_byExtendingSelection(&indexes, false);
    }
}
