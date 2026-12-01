use objc2::rc::Retained;
use objc2_app_kit as app;
use objc2_app_kit::NSAccessibility;
use objc2_foundation as ns;

use crate::pal::macos::native::Native;

impl Native {
    fn table(&self) -> Retained<app::NSTableView> {
        self.scroll_view().documentView().unwrap().downcast().expect("expected list's native table")
    }

    pub(super) fn prepare_row(&self, row: usize) {
        let table = self.table();
        let index = isize::try_from(row).unwrap();
        assert!(index < table.numberOfRows());
        // A hidden window isn't guaranteed a display pass. Realize the native row before
        // the update; the observation below must not instantiate a new cell after it.
        self.scroll_view().layoutSubtreeIfNeeded();
        table.prepareContentInRect(ns::NSUnionRect(table.visibleRect(), table.rectOfRow(index)));
        table.rowViewAtRow_makeIfNecessary(index, true).unwrap().layoutSubtreeIfNeeded();
        table.viewAtColumn_row_makeIfNecessary(0, index, true).unwrap().layoutSubtreeIfNeeded();
    }

    pub(super) fn row_ink(&self, index: usize) -> (Retained<app::NSColor>, bool) {
        let table = self.table();
        let index = isize::try_from(index).unwrap();
        let row = table.rowViewAtRow_makeIfNecessary(index, false).expect("row was prepared before the theme change");
        let cell = table
            .viewAtColumn_row_makeIfNecessary(0, index, false)
            .unwrap()
            .downcast::<app::NSTableCellView>()
            .unwrap();
        // The mounted cell retains its text-field outlet in its subview hierarchy.
        let label = unsafe { cell.textField() }.unwrap();
        (label.textColor().unwrap(), row.isEmphasized())
    }

    pub(super) fn list_select(&self, row: Option<usize>) {
        let indexes = row.map_or_else(ns::NSIndexSet::indexSet, ns::NSIndexSet::indexSetWithIndex);
        self.table().selectRowIndexes_byExtendingSelection(&indexes, false);
    }

    pub(super) fn list_selected(&self) -> Option<usize> {
        usize::try_from(self.table().selectedRow()).ok()
    }

    pub(super) fn list_confirm(&self, row: usize) -> bool {
        self.table()
            .rowViewAtRow_makeIfNecessary(isize::try_from(row).unwrap(), true)
            .unwrap()
            .accessibilityPerformConfirm()
    }
}
