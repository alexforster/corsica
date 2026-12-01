//! Compile-only downstream examples: worker commands bind a non-Send ViewModel, and a mount
//! can own a non-Send subscription. Neither requirement leaks into the ordinary Draft view.
#![allow(dead_code)]

use std::rc;

use corsica::column;
use corsica::*;

struct SearchEditor {
    query: String,
    results: rc::Rc<Vec<String>>,
    searching: bool,
}

impl SearchEditor {
    fn draft(&self) -> &str {
        &self.query
    }
    fn set_draft(&mut self, text: String) {
        self.query = text;
    }
    fn can_search(&self) -> bool {
        !self.searching && !self.query.is_empty()
    }
    fn search(&mut self, ui: Dispatcher<Self>) {
        let query = self.query.clone();
        self.searching = true;
        std::thread::spawn(move || {
            let hits: Vec<String> = ["pears", "peaches", "plums"]
                .into_iter()
                .filter(|name| name.contains(&query))
                .map(str::to_owned)
                .collect();
            ui.post(move |editor| {
                editor.results = rc::Rc::new(hits);
                editor.searching = false;
            });
        });
    }
    fn status(&self) -> String {
        self.results.join(", ")
    }
}

struct SearchView;
impl View for SearchView {
    type ViewModel = SearchEditor;
    fn build(&self) -> Element<SearchEditor> {
        column![
            Textbox::new("Search", Binding::accessors(SearchEditor::draft, SearchEditor::set_draft)),
            Button::new("Find", Command::with_dispatcher(SearchEditor::search, SearchEditor::can_search)),
            Label::new(SearchEditor::status),
        ]
        .into()
    }
}

#[cfg(target_os = "macos")]
fn launch_subscribed(
    editor: SearchEditor,
    subscribe: impl FnOnce(Box<dyn Fn(String) + Send>) -> rc::Rc<()> + 'static,
) -> Result<(), Box<dyn std::error::Error>> {
    corsica::Window::new(SearchView, editor)
        .on_mount(move |ui| subscribe(Box::new(move |query| ui.post(move |editor| editor.query = query))))
        .run()?;
    Ok(())
}
