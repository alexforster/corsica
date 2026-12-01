// Copyright © Corsica project authors. All rights reserved.
// SPDX-License-Identifier: MIT OR Apache-2.0

//! Ordered document entries with stable keys across filtering and sorting.

use corsica::Choice;

/// Unique key identifying a document across reorders and filter changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DocumentId(usize);

/// Display order for visible catalog entries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SortOrder {
    /// Insertion order, newest entries at the bottom.
    Recent,
    /// Case-insensitive ASCII alphabetical order by title.
    Title,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Availability {
    Available,
    ArchivedOffline,
}

struct Document {
    id: DocumentId,
    title: String,
    availability: Availability,
}

impl Document {
    fn is_archived(&self) -> bool {
        self.availability == Availability::ArchivedOffline
    }

    fn allows_open(&self) -> bool {
        self.availability == Availability::Available
    }

    fn choice_label(&self) -> String {
        match self.availability {
            Availability::Available => self.title.clone(),
            Availability::ArchivedOffline => format!("{} (archived, offline)", self.title),
        }
    }
}

/// Authoritative list of documents, including archived entries hidden by filter settings.
pub struct Catalog {
    entries: Vec<Document>,
    next_id: usize,
}

impl Default for Catalog {
    fn default() -> Self {
        let mut catalog = Self { entries: Vec::new(), next_id: 0 };
        for (title, availability) in [
            ("Architecture notes", Availability::Available),
            ("macOS responder guide", Availability::Available),
            ("Contrast verification", Availability::Available),
            ("Layout specification", Availability::Available),
            ("2025 prototype notes", Availability::ArchivedOffline),
            ("Legacy GTK sketch", Availability::ArchivedOffline),
        ] {
            catalog.push(title.to_owned(), availability);
        }
        catalog
    }
}

impl Catalog {
    /// Return the first entry's identifier when the catalog is nonempty.
    pub fn initial_selection(&self) -> Option<DocumentId> {
        self.entries.first().map(|entry| entry.id)
    }

    /// Report whether `draft` contains non-whitespace text suitable for a new title.
    pub fn accepts_draft(draft: &str) -> bool {
        !draft.trim().is_empty()
    }

    /// Trim and append `draft` as an available document, returning its assigned key.
    /// Returns `Err(draft)` unchanged when `draft` is blank.
    pub fn insert(&mut self, draft: String) -> Result<DocumentId, String> {
        let trimmed = draft.trim();
        if trimmed.is_empty() {
            return Err(draft);
        }
        let title = if trimmed.len() == draft.len() { draft } else { trimmed.to_owned() };
        Ok(self.push(title, Availability::Available))
    }

    /// Remove the document identified by `id` and report whether it existed.
    pub fn remove(&mut self, id: DocumentId) -> bool {
        let Some(index) = self.position(id) else {
            return false;
        };
        self.entries.remove(index);
        true
    }

    /// Report whether `id` exists in the visible set under `includes_archived`.
    pub fn contains_visible(&self, id: DocumentId, includes_archived: bool) -> bool {
        self.find(id).is_some_and(|entry| includes_archived || !entry.is_archived())
    }

    /// Report whether `id` identifies an available document that can be opened.
    pub fn allows_open(&self, id: DocumentId) -> bool {
        self.find(id).is_some_and(Document::allows_open)
    }

    /// Look up the plain title of `id`.
    pub fn title(&self, id: DocumentId) -> Option<&str> {
        self.find(id).map(|entry| entry.title.as_str())
    }

    /// Count visible entries under `includes_archived`.
    pub fn visible_count(&self, includes_archived: bool) -> usize {
        self.entries.iter().filter(|entry| includes_archived || !entry.is_archived()).count()
    }

    /// Project visible choices in `order`, preserving stable `DocumentId` keys.
    pub fn choices(&self, includes_archived: bool, order: SortOrder) -> Vec<Choice<DocumentId>> {
        let mut visible: Vec<&Document> =
            self.entries.iter().filter(|entry| includes_archived || !entry.is_archived()).collect();
        if order == SortOrder::Title {
            visible.sort_by(|left, right| {
                left.title
                    .to_ascii_lowercase()
                    .cmp(&right.title.to_ascii_lowercase())
                    .then_with(|| left.id.0.cmp(&right.id.0))
            });
        }
        visible.into_iter().map(|entry| Choice::new(entry.id, entry.choice_label())).collect()
    }

    fn push(&mut self, title: String, availability: Availability) -> DocumentId {
        let id = DocumentId(self.next_id);
        self.next_id += 1;
        self.entries.push(Document { id, title, availability });
        id
    }

    fn position(&self, id: DocumentId) -> Option<usize> {
        self.entries.iter().position(|entry| entry.id == id)
    }

    fn find(&self, id: DocumentId) -> Option<&Document> {
        self.entries.iter().find(|entry| entry.id == id)
    }
}
