// Copyright © Corsica project authors. All rights reserved.
// SPDX-License-Identifier: MIT OR Apache-2.0

use corsica::Contrast;
use corsica::Theme;

use super::*;

#[test]
fn draft_submission_trims_valid_titles_and_preserves_rejected_blank_input() {
    let mut workspace = Workspace::new();
    let initial_count = workspace.documents().len();

    workspace.draft = "   \t  ".to_owned();
    assert!(!workspace.can_add());
    workspace.add();
    assert_eq!(workspace.draft, "   \t  ");
    assert_eq!(workspace.documents().len(), initial_count);

    workspace.draft = "  Release checklist  ".to_owned();
    assert!(workspace.can_add());
    workspace.add();
    assert!(workspace.draft.is_empty());

    let added = workspace.selected.expect("newly added entry becomes selected");
    assert_eq!(workspace.catalog.title(added), Some("Release checklist"));
    assert_eq!(workspace.documents().len(), initial_count + 1);
}

#[test]
fn hiding_archived_entries_clears_archived_selection_without_touching_available_selection() {
    let mut workspace = Workspace::new();
    workspace.set_includes_archived(true);

    let archived_id = workspace
        .documents()
        .into_iter()
        .find(|choice| !workspace.allows_open(&choice.key))
        .expect("default catalog includes offline archived entries")
        .key;

    workspace.selected = Some(archived_id);
    workspace.set_includes_archived(false);
    assert_eq!(workspace.selected, None, "hiding archived entries clears hidden selection");

    let available_id = workspace.documents().first().expect("available entries remain visible").key;
    workspace.selected = Some(available_id);
    workspace.set_includes_archived(true);
    workspace.set_includes_archived(false);
    assert_eq!(workspace.selected, Some(available_id));
}

#[test]
fn title_sorting_preserves_document_identity_across_case_insensitive_reorders() {
    let mut workspace = Workspace::new();
    workspace.draft = "alpha addendum".to_owned();
    workspace.add();
    let alpha_id = workspace.selected.expect("added entry is selected");

    workspace.order = Some(catalog::SortOrder::Title);
    let sorted = workspace.documents();
    assert_eq!(sorted.first().map(|choice| choice.key), Some(alpha_id));

    let labels: Vec<&str> = sorted.iter().map(|choice| choice.label.as_str()).collect();
    let mut expected = labels.clone();
    expected.sort_by_key(|label| label.to_ascii_lowercase());
    assert_eq!(labels, expected);
}

#[test]
fn theme_presets_produce_distinct_themes_and_combine_with_compact_and_contrast() {
    let mut workspace = Workspace::new();
    assert_eq!(workspace.theme(), Theme::default());

    workspace.compact = true;
    assert_eq!(workspace.theme(), Theme::compact());
    workspace.compact = false;

    let presets = preset::ThemePreset::choices().map(|choice| choice.key);
    for (index, left) in presets.iter().enumerate() {
        for right in &presets[index + 1..] {
            assert_ne!(left.resolve(false, Contrast::System), right.resolve(false, Contrast::System));
        }
    }

    for contrast in [Contrast::System, Contrast::Increased, Contrast::Standard] {
        workspace.set_contrast_selection(Some(contrast));
        for choice in preset::ThemePreset::choices() {
            workspace.set_preset_selection(Some(choice.key));
            workspace.compact = false;
            let comfortable = workspace.theme();
            workspace.compact = true;
            let compact = workspace.theme();
            assert_eq!(comfortable.contrast, contrast);
            assert_eq!(compact.contrast, contrast);
            assert_ne!(comfortable, compact);
            assert_eq!(comfortable.window.background, compact.window.background);
        }
    }
}
