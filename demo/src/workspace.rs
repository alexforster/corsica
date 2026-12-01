// Copyright © Corsica project authors. All rights reserved.
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Portable ViewModel and View exercising Corsica's controls, bindings, commands, and themes.

use std::mem;

use corsica::column;
use corsica::*;

use crate::catalog;
use crate::preset;

/// Interactive document library and live theme inspector.
pub struct Workspace {
    catalog: catalog::Catalog,
    draft: String,
    includes_archived: bool,
    order: SortOrderSelection,
    selected: Option<catalog::DocumentId>,
    opened: Option<String>,
    preset: preset::ThemePreset,
    compact: bool,
    contrast: Contrast,
}

type SortOrderSelection = Option<catalog::SortOrder>;

impl Default for Workspace {
    fn default() -> Self {
        Self::new()
    }
}

impl Workspace {
    /// Construct the demo state with starter documents and default system styling.
    pub fn new() -> Self {
        let catalog = catalog::Catalog::default();
        let selected = catalog.initial_selection();
        Self {
            catalog,
            draft: String::new(),
            includes_archived: false,
            order: Some(catalog::SortOrder::Recent),
            selected,
            opened: None,
            preset: preset::ThemePreset::System,
            compact: false,
            contrast: Contrast::System,
        }
    }

    /// Resolve the active `Theme` from the selected preset, density, and contrast policy.
    pub fn theme(&self) -> Theme {
        self.preset.resolve(self.compact, self.contrast)
    }

    fn documents(&self) -> Vec<Choice<catalog::DocumentId>> {
        let order = self.order.unwrap_or(catalog::SortOrder::Recent);
        self.catalog.choices(self.includes_archived, order)
    }

    fn can_add(&self) -> bool {
        catalog::Catalog::accepts_draft(&self.draft)
    }

    fn add(&mut self) {
        let draft = mem::take(&mut self.draft);
        match self.catalog.insert(draft) {
            Ok(id) => self.selected = Some(id),
            Err(rejected) => {
                self.draft = rejected;
            }
        }
    }

    fn can_remove(&self) -> bool {
        self.selected.is_some_and(|id| self.catalog.contains_visible(id, self.includes_archived))
    }

    fn remove(&mut self) {
        let Some(id) = self.selected else { return };
        if self.catalog.remove(id) {
            self.selected = None;
        }
    }

    fn allows_open(&self, id: &catalog::DocumentId) -> bool {
        self.catalog.allows_open(*id)
    }

    fn open(&mut self, id: catalog::DocumentId) {
        if let Some(title) = self.catalog.title(id) {
            self.opened = Some(title.to_owned());
        }
    }

    fn includes_archived(&self) -> bool {
        self.includes_archived
    }

    fn set_includes_archived(&mut self, includes_archived: bool) {
        self.includes_archived = includes_archived;
        if let Some(id) = self.selected
            && !self.catalog.contains_visible(id, includes_archived)
        {
            self.selected = None;
        }
    }

    fn preset_selection(&self) -> Option<preset::ThemePreset> {
        Some(self.preset)
    }

    fn set_preset_selection(&mut self, preset: Option<preset::ThemePreset>) {
        if let Some(preset) = preset {
            self.preset = preset;
        }
    }

    fn contrast_selection(&self) -> Option<Contrast> {
        Some(self.contrast)
    }

    fn set_contrast_selection(&mut self, contrast: Option<Contrast>) {
        if let Some(contrast) = contrast {
            self.contrast = contrast;
        }
    }

    fn summary_label(&self) -> String {
        let visible = self.catalog.visible_count(self.includes_archived);
        let density = if self.compact { "Compact" } else { "Comfortable" };
        let contrast = match self.contrast {
            Contrast::System => "System contrast",
            Contrast::Increased => "Increased contrast",
            Contrast::Standard => "Standard contrast",
        };
        format!("Theme: {}  ·  {density}  ·  {contrast}  ·  {visible} visible", self.preset.name())
    }

    fn activity_label(&self) -> String {
        if let Some(opened) = &self.opened {
            return format!("Opened: {opened}");
        }
        match self.selected.and_then(|id| self.catalog.title(id)) {
            Some(title) if self.selected.is_some_and(|id| self.catalog.allows_open(id)) => {
                format!("Selected: {title} (Return or double-click to open)")
            }
            Some(title) => format!("Selected: {title} (offline archive cannot be opened)"),
            None => "Select an entry or add a new document".to_owned(),
        }
    }
}

/// Declarative layout for [`Workspace`].
pub struct WorkspaceView;

impl View for WorkspaceView {
    type ViewModel = Workspace;

    fn build(&self) -> Element<Workspace> {
        let draft_bar = row![
            Textbox::new("New document title", field!(Workspace::draft)).width(Size::Fill),
            Button::new("Add", Command::new(Workspace::add, Workspace::can_add)),
            Button::new("Remove", Command::new(Workspace::remove, Workspace::can_remove)),
        ]
        .gap(Space::Small)
        .align_cross(Align::Center)
        .width(Size::Fill);

        let documents = List::derived("Documents", Workspace::documents, field!(Workspace::selected))
            .on_open(Command::targeted(Workspace::open, Workspace::allows_open))
            .width(Size::Fill)
            .height(Size::Fill);

        let catalog_options = column![
            Checkbox::new(
                "Show archived",
                Binding::copied(Workspace::includes_archived, Workspace::set_includes_archived),
            ),
            Checkbox::new("Compact", field!(Workspace::compact)),
            RadioGroup::new(
                "Sort by",
                [Choice::new(catalog::SortOrder::Recent, "Recent"), Choice::new(catalog::SortOrder::Title, "Title")],
                field!(Workspace::order),
            ),
        ]
        .gap(Space::Small);

        let theme_options = column![
            RadioGroup::new(
                "Theme",
                preset::ThemePreset::choices(),
                Binding::copied(Workspace::preset_selection, Workspace::set_preset_selection),
            ),
            RadioGroup::new(
                "Contrast",
                [
                    Choice::new(Contrast::System, "System"),
                    Choice::new(Contrast::Increased, "Increased"),
                    Choice::new(Contrast::Standard, "Standard"),
                ],
                Binding::copied(Workspace::contrast_selection, Workspace::set_contrast_selection),
            ),
        ]
        .gap(Space::Medium);

        let sidebar = column![catalog_options, theme_options].gap(Space::Large);

        let content = row![documents, sidebar].gap(Space::Large).width(Size::Fill).height(Size::Fill);

        let footer =
            column![Label::new(Workspace::activity_label), Label::new(Workspace::summary_label)].gap(Space::Small);

        column![draft_bar, content, footer].padding(Space::Large).gap(Space::Medium).into()
    }
}

#[cfg(test)]
#[path = "workspace_test.rs"]
mod tests;
