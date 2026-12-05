//! The window's side of the JSON tree: which document it shows, and the steps for screenshots. The tree itself is
//! `json_view::show`.

use super::*;

impl Limoniter {
    /// Draws the tree for the document in front: beside the text it follows the cursor.
    pub(super) fn draw_json_preview(&mut self, ui: &mut Ui) {
        let doc = &mut self.docs[self.active];
        let split = doc.preview_view == settings::PreviewView::Split;
        let name = doc.path_or_name();
        let ending = name.extension().and_then(|e| e.to_str()).map(str::to_lowercase);
        let source = crate::json_view::Source::of(ending.as_deref(), &doc.language_name());
        let state = self.json_trees.entry(doc.id).or_default();
        crate::json_view::show(ui, state, &mut doc.text, doc.id, source, split);
    }

    /// Screenshot steps: the tree alone, beside the text with a value found, and a value being edited.
    pub(super) fn json_screenshot_step(&mut self, step: &str) {
        use crate::json_edit::Seg;
        let doc = &mut self.docs[self.active];
        doc.preview_view = if step == "json-tree" { settings::PreviewView::Full } else { settings::PreviewView::Split };
        let state = self.json_trees.entry(doc.id).or_default();
        state.refresh(&doc.text, doc.id, crate::json_view::Source::Json);
        if step != "json-tree" {
            // The caret is on the value, as the tree follows it.
            doc.text.move_caret_to_char(5, 14);
            state.select_path(vec![Seg::Key("settings".into()), Seg::Key("theme".into())]);
            state.follow_now(&doc.text);
        }
        if step == "json-edit" {
            state.start_edit(&doc.text, crate::json_view::Field::Value);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{app_with, draw};
    use super::*;
    use crate::json_edit::Seg;
    use crate::json_view::Op;

    fn lines(app: &Limoniter) -> String {
        (0..app.docs[0].text.line_count()).map(|i| app.docs[0].text.line(i).to_string()).collect::<Vec<_>>().join("\n")
    }

    #[test]
    fn json_files_get_the_tree_and_geojson_its_map() {
        let (mut app, _ctx) = app_with("");
        app.docs[0].path = Some(PathBuf::from("settings.jsonc"));
        app.docs[0].text.set_content(vec!["{\"type\": \"module\"}".to_string()]);
        assert_eq!(Limoniter::preview_kind(&app.docs[0]), Some(preview::Kind::Json));
        // GeoJSON in a JSON file is told by its own "type", and shown as a map (with the tree beside it in a tab).
        app.docs[0].text.set_content(vec!["{\"type\": \"FeatureCollection\", \"features\": []}".to_string()]);
        assert_eq!(Limoniter::preview_kind(&app.docs[0]), Some(preview::Kind::GeoJson));
        app.docs[0].path = Some(PathBuf::from("map.geojson"));
        assert_eq!(Limoniter::preview_kind(&app.docs[0]), Some(preview::Kind::GeoJson));
        app.docs[0].text.set_content(vec!["on: push".to_string()]);
        app.docs[0].path = Some(PathBuf::from("ci.yml"));
        assert_eq!(Limoniter::preview_kind(&app.docs[0]), Some(preview::Kind::Json));
        app.docs[0].path = Some(PathBuf::from("notes.txt"));
        assert_eq!(Limoniter::preview_kind(&app.docs[0]), None);
        // A JSON file still opens as text.
        assert_eq!(app.opening_view(Some(Path::new("a.json")), false), settings::PreviewView::Text);
    }

    #[test]
    fn tree_edits_go_through_the_buffer_and_undo() {
        let (mut app, ctx) = app_with("");
        let original = "{\n  // keep\n  \"a\": 1,\n  \"list\": [1, 2]\n}";
        app.docs[0].path = Some(PathBuf::from("data.json"));
        app.docs[0].text.set_content(original.lines().map(str::to_string).collect());
        app.docs[0].preview_view = settings::PreviewView::Full;
        draw(&mut app, &ctx, vec![]);
        draw(&mut app, &ctx, vec![]);
        let id = app.docs[0].id;
        let mut state = app.json_trees.remove(&id).expect("the tree was drawn");
        assert!(state.editable(&app.docs[0].text));
        state.select_path(vec![Seg::Key("a".into())]);
        state.run(&mut app.docs[0].text, Op::SetValue(crate::json_edit::Kind::Text, "x\"y".into())).unwrap();
        assert_eq!(lines(&app), original.replacen("1,", "\"x\\\"y\",", 1));
        state.select_path(vec![Seg::Key("list".into()), Seg::Index(0)]);
        state.run(&mut app.docs[0].text, Op::Delete).unwrap();
        assert!(lines(&app).ends_with("\"list\": [2]\n}"));
        app.json_trees.insert(id, state);
        draw(&mut app, &ctx, vec![]);
        app.docs[0].text.undo();
        assert!(lines(&app).contains("[1, 2]"));
        app.docs[0].text.undo();
        assert_eq!(lines(&app), original);
        app.docs[0].text.redo();
        assert!(lines(&app).contains("x\\\"y"));
    }

    #[test]
    fn a_broken_file_draws_without_trouble() {
        let (mut app, ctx) = app_with("");
        app.docs[0].path = Some(PathBuf::from("bad.json"));
        app.docs[0].text.set_content(vec!["{\"a\": 1,".to_string(), "\"b\" 2}".to_string()]);
        app.docs[0].preview_view = settings::PreviewView::Split;
        draw(&mut app, &ctx, vec![]);
        let state = &app.json_trees[&app.docs[0].id];
        assert!(!state.editable(&app.docs[0].text));
    }
}
