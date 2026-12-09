//! JSON as a tree you can read and edit: the state of one document's tree and the code that draws it. `show` draws
//! it into any `Ui` for a text buffer, so a preview (the one for JSON, or a tab of another) can put it wherever it
//! likes. Every edit is a text edit through the buffer (see `json_edit`), so it can be undone like typing. The same
//! tree shows YAML, read-only, by way of JSON text made from it.

use crate::i18n::{tf, tr};
use crate::json_edit::{self as je, Edit, Kind, PathStyle, Seg, Tree};
use crate::json_spans::{self as spans, NONE, Parsed, Ty};
use crate::src_map::{self, Ctx, Format, Lock, SrcMap};
use crate::text_buffer::TextBuffer;
use crate::theme;
use eframe::egui::{self, Align2, Color32, FontId, Key, Rect, RichText, Sense, Ui, pos2, vec2};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// A text longer than this is read on another thread.
const INLINE_BYTES: usize = 2 << 20;
/// The most text the tree will read.
pub const MOST_BYTES: usize = 200 << 20;

/// What a tree edit does, to the value that is selected.
#[derive(Clone, Debug, PartialEq)]
pub enum Op {
    /// Sets a scalar to this text, read as the given kind.
    SetValue(Kind, String),
    Rename(String),
    Delete,
    AddAfter,
    AddChild,
    Duplicate,
    Move(i32),
    /// Makes the value an empty object or array (`{}` or `[]`).
    Empty(Ty),
}

struct Problem {
    line: usize,
    col: usize,
    message: String,
}

type Job = Arc<Mutex<Option<(u64, Result<(String, Parsed), (String, spans::ParseError)>)>>>;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Key,
    Value,
}

struct Editing {
    path: Vec<Seg>,
    field: Field,
    text: String,
    kind: Kind,
    fresh: bool,
}

#[derive(Default)]
pub struct JsonState {
    doc: u64,
    seen: Option<(u64, u64)>,
    text: Arc<String>,
    tree: Option<Arc<Parsed>>,
    good_version: u64,
    readonly: bool,
    error: Option<Problem>,
    job: Option<(u64, Job)>,
    toggled: HashMap<u64, bool>,
    pub filter: String,
    visible: Vec<u32>,
    visible_for: Option<(u64, String)>,
    generation: u64,
    selected: Option<Vec<Seg>>,
    sel_node: Option<usize>,
    edit: Option<Editing>,
    followed: Option<((usize, usize), u64)>,
    scroll_to: Option<usize>,
    pub message: Option<String>,
    focus_tree: bool,
    /// What the text is written in.
    source: Source,
    /// For YAML and TOML: where the values are in the real text, so they can be edited (None if they can't).
    src: Option<Arc<SrcMap>>,
    /// The real text of a YAML or TOML file (the tree is drawn from JSON made from it).
    real: Arc<String>,
}

fn joined(buf: &TextBuffer) -> String {
    let lines = buf.all_lines();
    let mut out = String::with_capacity(lines.iter().map(|l| l.len() + 1).sum());
    for (i, line) in lines.iter().enumerate() {
        if i > 0 {
            out.push('\n');
        }
        out.push_str(&buf.format.readable_text(line));
    }
    out
}

fn problem_at(text: &str, e: &spans::ParseError) -> Problem {
    let (line, col) = je::line_col(text, e.offset.min(text.len()));
    Problem { line, col, message: e.message.clone() }
}

/// YAML read into JSON text, so the same tree can show it.
pub fn yaml_as_json(text: &str) -> Result<String, String> {
    use yaml_rust::Yaml;
    use serde_json::Value;
    fn convert(y: &Yaml) -> Value {
        match y {
            Yaml::Real(s) => s.parse::<f64>().ok().and_then(serde_json::Number::from_f64).map_or_else(|| Value::String(s.clone()), Value::Number),
            Yaml::Integer(i) => Value::from(*i),
            Yaml::String(s) => Value::String(s.clone()),
            Yaml::Boolean(b) => Value::Bool(*b),
            Yaml::Array(a) => Value::Array(a.iter().map(convert).collect()),
            Yaml::Hash(h) => Value::Object(h.iter().map(|(k, v)| (key_text(k), convert(v))).collect()),
            Yaml::Null | Yaml::BadValue | Yaml::Alias(_) => Value::Null,
        }
    }
    fn key_text(y: &Yaml) -> String {
        match y {
            Yaml::String(s) | Yaml::Real(s) => s.clone(),
            Yaml::Integer(i) => i.to_string(),
            Yaml::Boolean(b) => b.to_string(),
            Yaml::Null => "null".into(),
            other => serde_json::to_string(&convert(other)).unwrap_or_default(),
        }
    }
    let docs = yaml_rust::YamlLoader::load_from_str(text).map_err(|e| tf!("This isn't YAML that can be read: {e}"))?;
    let value = match docs.as_slice() {
        [one] => convert(one),
        many => Value::Array(many.iter().map(convert).collect()),
    };
    serde_json::to_string_pretty(&value).map_err(|e| e.to_string())
}

/// What the text being shown is written in: JSON can be edited in the tree, the others are read into JSON text and
/// shown read-only.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Source {
    #[default]
    Json,
    Yaml,
    Toml,
}

impl Source {
    /// The source for a file's ending and the language it's viewed as.
    pub fn of(ending: Option<&str>, language: &str) -> Source {
        match ending {
            Some("yaml" | "yml") => Source::Yaml,
            Some("toml") => Source::Toml,
            _ if language == "YAML" => Source::Yaml,
            _ if language == "TOML" => Source::Toml,
            _ => Source::Json,
        }
    }
}

/// TOML read into JSON text, so the same tree can show it: tables are objects, arrays of tables are arrays, dates are
/// strings.
pub fn toml_as_json(text: &str) -> Result<String, String> {
    let value = crate::convert_data::read_toml(text)?;
    serde_json::to_string_pretty(&value).map_err(|e| e.to_string())
}

impl JsonState {
    fn tree_view(&self) -> Option<Tree<'_>> {
        self.tree.as_ref().map(|t| Tree { text: self.text.as_str(), nodes: &t.nodes })
    }

    /// Whether the tree can be edited: it's up to date with the text, and the text is JSON.
    pub fn editable(&self, buf: &TextBuffer) -> bool {
        !self.readonly && self.error.is_none() && self.job.is_none() && self.tree.is_some() && self.good_version == buf.version() && !buf.is_disk_backed()
    }

    /// Reads the text again if it has changed since the tree was made.
    pub fn refresh(&mut self, buf: &TextBuffer, doc: u64, source: Source) {
        if self.doc != doc {
            *self = Self { doc, filter: std::mem::take(&mut self.filter), ..Self::default() };
        }
        self.poll();
        let key = (doc, buf.version());
        if self.seen == Some(key) {
            return;
        }
        self.seen = Some(key);
        self.source = source;
        self.readonly = source != Source::Json;
        self.src = None;
        if buf.is_disk_backed() {
            self.error = Some(Problem { line: 0, col: 0, message: tr("This file is too large to show as a tree. It is being kept on disk.").to_string() });
            return;
        }
        let mut text = joined(buf);
        let real = (source != Source::Json).then(|| text.clone());
        if text.len() > MOST_BYTES {
            self.error = Some(Problem { line: 0, col: 0, message: tr("This file is too large to show as a tree.").to_string() });
            return;
        }
        if source != Source::Json {
            match if source == Source::Yaml { yaml_as_json(&text) } else { toml_as_json(&text) } {
                Ok(json) => text = json,
                Err(message) => {
                    self.error = Some(Problem { line: 0, col: 0, message });
                    return;
                }
            }
        }
        if text.len() > INLINE_BYTES {
            let slot: Job = Arc::new(Mutex::new(None));
            let there = slot.clone();
            let version = buf.version();
            std::thread::spawn(move || {
                let result = match spans::parse(&text) {
                    Ok(parsed) => Ok((text, parsed)),
                    Err(e) => Err((text, e)),
                };
                *there.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some((version, result));
            });
            self.job = Some((version, slot));
            return;
        }
        self.job = None;
        match spans::parse(&text) {
            Ok(parsed) => {
                self.accept(buf.version(), text, parsed);
                if let Some(real) = real {
                    self.attach_map(real);
                }
            }
            Err(e) => self.error = Some(problem_at(&text, &e)),
        }
    }

    /// Finds where the values of a YAML or TOML file are in its text, which lets the tree edit them. Without that
    /// (the file is too big, or has something the scanners don't read) the tree stays read-only.
    fn attach_map(&mut self, real: String) {
        let format = match self.source {
            Source::Json => return,
            Source::Yaml => Format::Yaml,
            Source::Toml => Format::Toml,
        };
        let Some(tree) = self.tree.clone() else { return };
        self.src = SrcMap::build(format, &real, &self.text, &tree.nodes).map(Arc::new);
        self.real = Arc::new(if self.src.is_some() { real } else { String::new() });
        self.readonly = self.src.is_none();
    }

    /// Why a value can't be changed from the tree, if it can't.
    pub fn lock_of(&self, node: usize) -> Option<Lock> {
        self.src.as_ref().and_then(|m| m.lock_of(node))
    }

    fn accept(&mut self, version: u64, text: String, parsed: Parsed) {
        self.text = Arc::new(text);
        self.tree = Some(Arc::new(parsed));
        self.good_version = version;
        self.error = None;
        self.generation += 1;
        self.edit = None;
        self.resolve_selection();
    }

    /// Takes what the reading thread has made, if it has finished.
    fn poll(&mut self) {
        let Some((version, slot)) = &self.job else { return };
        let done = slot.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take();
        let Some((read_version, result)) = done else { return };
        if read_version != *version {
            return;
        }
        self.job = None;
        match result {
            Ok((text, parsed)) => self.accept(read_version, text, parsed),
            Err((text, e)) => self.error = Some(problem_at(&text, &e)),
        }
    }

    pub fn busy(&self) -> bool {
        self.job.is_some()
    }

    fn resolve_selection(&mut self) {
        self.sel_node = match (&self.selected, self.tree_view()) {
            (Some(path), Some(tree)) => tree.find(path),
            _ => None,
        };
        if self.sel_node.is_none() && self.selected.is_some() && self.tree.is_some() {
            self.selected = None;
        }
    }

    fn select(&mut self, node: usize) {
        self.selected = self.tree_view().map(|t| t.path_of(node));
        self.sel_node = Some(node);
        self.edit = None;
    }

    fn is_open(&self, i: usize) -> bool {
        let Some(tree) = &self.tree else { return false };
        let n = &tree.nodes[i];
        n.children > 0 && self.toggled.get(&n.phash).copied().unwrap_or(n.depth < 2)
    }

    /// Opens everything above a value, so it can be seen.
    fn reveal(&mut self, node: usize) {
        let Some(tree) = self.tree.clone() else { return };
        let mut at = tree.nodes[node].parent;
        while at != NONE {
            self.toggled.insert(tree.nodes[at as usize].phash, true);
            at = tree.nodes[at as usize].parent;
        }
        self.generation += 1;
    }

    /// Opens or closes a value and everything inside it.
    pub fn set_all_below(&mut self, node: usize, open: bool) {
        let Some(tree) = self.tree.clone() else { return };
        for n in &tree.nodes[node..tree.nodes[node].end as usize] {
            if n.children > 0 {
                self.toggled.insert(n.phash, open);
            }
        }
        self.generation += 1;
    }

    pub fn expand_all(&mut self, open: bool) {
        if self.tree.is_some() {
            self.set_all_below(0, open);
            if !open {
                self.toggled.insert(self.tree.as_ref().map_or(0, |t| t.nodes[0].phash), true);
            }
        }
    }

    fn toggle(&mut self, node: usize) {
        let Some(tree) = self.tree.clone() else { return };
        let n = &tree.nodes[node];
        let now = self.is_open(node);
        self.toggled.insert(n.phash, !now);
        self.generation += 1;
    }

    /// The values in view, in order: the open ones, or while searching the matching ones and what holds them.
    fn rebuild_visible(&mut self) {
        let key = (self.generation, self.filter.clone());
        if self.visible_for.as_ref() == Some(&key) {
            return;
        }
        self.visible_for = Some(key);
        self.visible.clear();
        let Some(tree) = self.tree.clone() else { return };
        let n = tree.nodes.len();
        let keep = (!self.filter.trim().is_empty()).then(|| {
            let view = Tree { text: self.text.as_str(), nodes: &tree.nodes };
            je::keep_for(&view, &je::matches(&view, self.filter.trim()))
        });
        let mut i = 0;
        while i < n {
            let node = &tree.nodes[i];
            match &keep {
                Some(keep) if !keep[i] => i = node.end as usize,
                Some(_) => {
                    self.visible.push(i as u32);
                    i = if node.children > 0 && self.toggled.get(&node.phash) == Some(&false) { node.end as usize } else { i + 1 };
                }
                None => {
                    self.visible.push(i as u32);
                    i = if self.is_open(i) { i + 1 } else { node.end as usize };
                }
            }
        }
    }

    /// Makes an edit to the value that is selected, as a change to the text.
    pub fn run(&mut self, buf: &mut TextBuffer, op: Op) -> Result<(), String> {
        if !self.editable(buf) {
            return Err(tr("The text must be valid JSON before the tree can edit it.").to_string());
        }
        let (Some(node), Some(tree)) = (self.sel_node, self.tree_view()) else { return Err(tr("Nothing is selected.").to_string()) };
        let adds_inside = matches!(op, Op::AddChild);
        let mapped = self.src.clone();
        let (edits, select): (Vec<Edit>, Option<Vec<Seg>>) = if let Some(map) = &mapped {
            src_map::change(&Ctx { format: map.format, text: &self.real, json: tree, infos: &map.infos }, node, &op)?
        } else {
            match op {
            Op::SetValue(kind, input) => {
                if tree.nodes[node].is_container() {
                    return Err(tr("Only a string, number, true, false or null can be set this way.").to_string());
                }
                let literal = je::literal_for(kind, &input)?;
                (tree.set_value(node, &literal), self.selected.clone())
            }
            Op::Rename(key) => (tree.rename_key(node, &key)?, {
                let mut path = self.selected.clone().unwrap_or_default();
                if let Some(last) = path.last_mut() {
                    *last = Seg::Key(key);
                }
                Some(path)
            }),
            Op::Empty(ty) => (tree.set_value(node, if ty == Ty::Object { "{}" } else { "[]" }), self.selected.clone()),
            Op::Delete => tree.delete(node)?,
            Op::AddAfter => tree.add_after(node)?,
            Op::AddChild => tree.add_child(node)?,
            Op::Duplicate => tree.duplicate(node)?,
            Op::Move(delta) => tree.move_by(node, delta)?,
            }
        };
        let old = if mapped.is_some() { self.real.clone() } else { self.text.clone() };
        let new = je::apply(&old, &edits);
        let change = je::minimal(&old, &new);
        let (from, to) = (je::line_col(&old, change.start), je::line_col(&old, change.end));
        // A container being added to must show what's been added.
        let reveal = if adds_inside { self.sel_node } else { None };
        buf.replace_text_span(from, to, &change.text);
        self.selected = select;
        self.seen = None;
        let doc = self.doc;
        let source = self.source;
        self.refresh(buf, doc, source);
        self.resolve_selection();
        if let Some(parent) = reveal {
            self.toggled.insert(self.tree.as_ref().map_or(0, |t| t.nodes[parent.min(t.nodes.len() - 1)].phash), true);
            self.generation += 1;
        }
        if let Some(n) = self.sel_node {
            self.reveal(n);
            self.scroll_to = Some(n);
        }
        Ok(())
    }

    /// Selects the value at a path (as from outside the tree).
    pub fn select_path(&mut self, path: Vec<Seg>) {
        self.selected = Some(path);
        self.resolve_selection();
        if let Some(n) = self.sel_node {
            self.reveal(n);
            self.scroll_to = Some(n);
        }
    }

    /// The index of the selected value in the tree.
    #[cfg(test)]
    pub fn selected_node(&self) -> Option<usize> {
        self.sel_node
    }

    /// Where the values are in the real text (YAML and TOML that can be edited).
    #[cfg(test)]
    pub fn map(&self) -> Option<&SrcMap> {
        self.src.as_deref()
    }

    pub fn selected_path(&self) -> Option<&[Seg]> {
        self.selected.as_deref().filter(|_| self.sel_node.is_some())
    }

    /// The text of the selected value as JSON, for copying.
    pub fn selected_value_json(&self) -> Option<String> {
        let tree = self.tree_view()?;
        Some(tree.value_text(self.sel_node?).to_string())
    }

    pub fn path_text(&self, style: PathStyle) -> Option<String> {
        Some(je::path_text(self.selected_path()?, style))
    }

    /// Starts editing the selected value (or its key).
    pub fn start_edit(&mut self, buf: &TextBuffer, field: Field) {
        if !self.editable(buf) {
            return;
        }
        let (Some(node), Some(tree)) = (self.sel_node, self.tree_view()) else { return };
        let n = &tree.nodes[node];
        if let Some(lock) = self.lock_of(node)
            && lock.blocks(if field == Field::Key { src_map::Kind::Rename } else { src_map::Kind::Value })
        {
            self.message = Some(lock.why());
            return;
        }
        let (text, kind) = match field {
            Field::Key if n.has_key() => (tree.key_text(node), Kind::Text),
            Field::Value if !n.is_container() => (je::edit_text(&tree, node), Kind::of(n.ty)),
            _ => return,
        };
        self.edit = Some(Editing { path: self.selected.clone().unwrap_or_default(), field, text, kind, fresh: true });
    }

    fn go_to(&mut self, buf: &mut TextBuffer, node: usize) {
        let Some(tree) = self.tree_view() else { return };
        if self.good_version != buf.version() || self.readonly {
            return;
        }
        let (line, col) = match &self.src {
            Some(map) => {
                let Some(at) = map.start_of(node) else { return };
                je::line_col(&self.real, at)
            }
            None => je::line_col(tree.text, tree.nodes[node].start()),
        };
        buf.move_caret_to_char(line, col);
        self.followed = Some((buf.caret_char_position(), buf.version()));
    }

    /// Counts the cursor as already followed (for a screenshot that puts the selection itself).
    pub fn follow_now(&mut self, buf: &TextBuffer) {
        self.followed = Some((buf.caret_char_position(), buf.version()));
    }

    /// Selects the value under the text cursor, if it has moved since last time.
    fn follow(&mut self, buf: &TextBuffer) {
        if self.readonly || self.error.is_some() || self.good_version != buf.version() || self.edit.is_some() {
            return;
        }
        let pos = buf.caret_char_position();
        let now = (pos, buf.version());
        if self.followed == Some(now) {
            return;
        }
        self.followed = Some(now);
        let Some(tree) = self.tree_view() else { return };
        let found = match &self.src {
            Some(map) => map.node_at(je::offset_of(&self.real, pos.0, pos.1)),
            None => tree.at_offset(je::offset_of(tree.text, pos.0, pos.1)),
        };
        if let Some(node) = found {
            if self.sel_node != Some(node) {
                self.select(node);
                self.reveal(node);
            }
            self.scroll_to = Some(node);
        }
    }
}

thread_local! {
    static GEO: std::cell::RefCell<Option<((u64, u64), bool)>> = const { std::cell::RefCell::new(None) };
}

/// Whether a document holds GeoJSON (which has a map of its own to show it), told by the top-level "type" in its
/// first 256 KB. Kept until the text changes.
pub fn is_geojson_doc(doc: u64, buf: &TextBuffer) -> bool {
    let key = (doc, buf.version());
    if let Some((k, v)) = GEO.with(|g| *g.borrow()) && k == key {
        return v;
    }
    let mut head = String::new();
    for i in 0..buf.line_count() {
        head.push_str(&buf.line(i));
        head.push('\n');
        if head.len() > 256 << 10 {
            break;
        }
    }
    let found = je::is_geojson(&head);
    GEO.with(|g| *g.borrow_mut() = Some((key, found)));
    found
}

fn value_colour(ty: Ty) -> Color32 {
    match ty {
        Ty::String => theme::rainbow_4(),
        Ty::Number => theme::rainbow_5(),
        Ty::Bool => theme::rainbow_3(),
        Ty::Null => theme::text_faint(),
        Ty::Object | Ty::Array => theme::text_dim(),
    }
}

fn short(text: &str, most: usize) -> String {
    if text.chars().count() <= most {
        return text.to_string();
    }
    let mut out: String = text.chars().take(most).collect();
    out.push('\u{2026}');
    out
}

enum Act {
    Select(usize),
    Toggle(usize, bool),
    Edit(usize, Field),
    Do(usize, Op),
    Below(usize, bool),
}

/// Draws the tree for a document's text. `follow_caret` has the tree keep the value under the text cursor selected
/// (for when the text is shown beside it); a click in the tree moves the cursor to the value either way.
pub fn show(ui: &mut Ui, state: &mut JsonState, buf: &mut TextBuffer, doc: u64, source: Source, follow_caret: bool) {
    state.refresh(buf, doc, source);
    if state.busy() {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
    }
    if follow_caret {
        state.follow(buf);
    }
    let mut acts: Vec<Act> = Vec::new();
    let editable = state.editable(buf);
    top_bar(ui, state, buf, &mut acts);
    if let Some(problem) = &state.error {
        let line = tf!("Line {}, column {}: {}", problem.line + 1, problem.col + 1, problem.message);
        let r = ui.add(egui::Label::new(RichText::new(line).color(theme::mistake()).size(12.5)).sense(Sense::click()));
        if r.on_hover_text(tr("Go to the place in the text")).clicked() {
            buf.move_caret_to_char(problem.line, problem.col);
        }
        ui.label(RichText::new(tr("The tree shows the last text that could be read, and can't be edited until the text is valid.")).color(theme::text_faint()).size(11.5));
    } else if state.busy() {
        ui.label(RichText::new(tr("Reading the file\u{2026}")).color(theme::text_faint()));
    }
    if let Some(message) = state.message.clone() {
        ui.label(RichText::new(message).color(theme::mistake()).size(12.5));
    }
    if state.tree.is_none() {
        return;
    }
    state.rebuild_visible();
    if state.error.is_some() || state.busy() {
        ui.set_opacity(0.55);
    }
    let row_h = ui.text_style_height(&egui::TextStyle::Body) + 5.0;
    let tree_id = ui.scope_id().with("json-tree-focus");
    let area_rect = ui.available_rect_before_wrap();
    let mut area = egui::ScrollArea::vertical().id_salt("json-tree-rows").auto_shrink([false, false]);
    if let Some(node) = state.scroll_to.take()
        && let Ok(row) = state.visible.binary_search(&(node as u32))
    {
        area = area.vertical_scroll_offset((row as f32 * row_h - area_rect.height() / 2.0 + row_h).max(0.0));
    }
    let tree = state.tree.clone().expect("checked");
    let text = state.text.clone();
    let alt = ui.input(|i| i.modifiers.alt);
    let selected = state.sel_node;
    let mut finished: Option<(Option<String>, bool)> = None;
    let visible = std::mem::take(&mut state.visible);
    let base_opacity = ui.opacity();
    area.show_rows(ui, row_h, visible.len(), |ui, range| {
        for &node_index in &visible[range] {
            let i = node_index as usize;
            let n = &tree.nodes[i];
            // A value the tree won't change (an anchor, block text...) is greyed, and says why when pointed at.
            let lock = state.lock_of(i);
            ui.set_opacity(if lock.is_some() { base_opacity * 0.6 } else { base_opacity });
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width().max(200.0), row_h), Sense::hover());
            let painter = ui.painter_at(rect);
            let is_sel = selected == Some(i);
            if is_sel {
                painter.rect_filled(rect, 2.0, theme::selection());
            }
            let x0 = rect.min.x + 4.0 + n.depth as f32 * 14.0;
            let open = state.is_open(i);
            if n.children > 0 {
                painter.text(pos2(x0 + 6.0, rect.center().y), Align2::CENTER_CENTER, if open { "\u{25BC}" } else { "\u{25B6}" }, FontId::proportional(9.0), theme::text_dim());
            }
            let mut x = x0 + 16.0;
            let font = FontId::proportional(13.0);
            let mono = FontId::monospace(12.5);
            let editing_here = state.edit.as_ref().filter(|e| e.path == tree_path(&tree, &text, i));
            // The key (or the index).
            let key_label = if n.has_key() { spans::unescape(&text[n.key.0 as usize..n.key.1 as usize]) } else if n.parent != NONE { n.index.to_string() } else { tr("root").to_string() };
            let key_colour = if n.has_key() { theme::editor_text() } else { theme::text_faint() };
            let key_rect;
            if editing_here.is_some_and(|e| e.field == Field::Key) {
                key_rect = Rect::from_min_size(pos2(x, rect.min.y + 1.0), vec2(180.0, row_h - 2.0));
                x += 186.0;
            } else {
                let galley = painter.layout_no_wrap(short(&key_label, 60), font.clone(), key_colour);
                key_rect = Rect::from_min_size(pos2(x, rect.center().y - galley.size().y / 2.0), galley.size());
                let w = galley.size().x;
                painter.galley(key_rect.min, galley, key_colour);
                x += w;
            }
            if n.parent != NONE {
                let colon = painter.layout_no_wrap(": ".into(), font.clone(), theme::text_faint());
                painter.galley(pos2(x, rect.center().y - colon.size().y / 2.0), colon.clone(), theme::text_faint());
                x += colon.size().x;
            }
            // The value.
            let value_rect;
            if editing_here.is_some_and(|e| e.field == Field::Value) {
                value_rect = Rect::from_min_size(pos2(x, rect.min.y + 1.0), vec2((rect.max.x - x - 250.0).clamp(120.0, 600.0), row_h - 2.0));
            } else {
                let shown = if n.is_container() {
                    let (open_c, close_c) = if n.ty == Ty::Object { ('{', '}') } else { ('[', ']') };
                    format!("{open_c}{}{close_c}", n.children)
                } else {
                    short(&text[n.value.0 as usize..n.value.1 as usize], 200)
                };
                let colour = value_colour(n.ty);
                let galley = painter.layout_no_wrap(shown, mono.clone(), colour);
                value_rect = Rect::from_min_size(pos2(x, rect.center().y - galley.size().y / 2.0), galley.size());
                painter.galley(value_rect.min, galley, colour);
            }
            // The type, at the right.
            let badge = painter.layout_no_wrap(tr(n.ty.name()).to_string(), FontId::proportional(10.5), theme::text_faint());
            if rect.max.x - badge.size().x - 8.0 > value_rect.max.x + 8.0 {
                painter.galley(pos2(rect.max.x - badge.size().x - 8.0, rect.center().y - badge.size().y / 2.0), badge, theme::text_faint());
            }
            // Editing in place.
            if let Some(e) = editing_here {
                let is_value = e.field == Field::Value;
                let (mut text_now, mut kind) = (e.text.clone(), e.kind);
                let field_rect = if is_value { value_rect } else { key_rect };
                let id = ui.scope_id().with(("json-edit", i));
                let r = ui.put(field_rect, egui::TextEdit::singleline(&mut text_now).id(id).font(mono.clone()).desired_width(field_rect.width()));
                if e.fresh {
                    r.request_focus();
                    if let Some(mut st) = egui::TextEdit::load_state(ui.ctx(), id) {
                        st.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(text_now.chars().count()))));
                        st.store(ui.ctx(), id);
                    }
                }
                if is_value && n.ty != Ty::Object {
                    let mut bx = field_rect.max.x + 6.0;
                    for k in [Kind::Text, Kind::Number, Kind::Bool, Kind::Null] {
                        let g = painter.layout_no_wrap(tr(k.label()).to_string(), FontId::proportional(11.0), theme::text());
                        let br = Rect::from_min_size(pos2(bx, rect.min.y + 1.0), vec2(g.size().x + 18.0, row_h - 2.0));
                        let b = ui.put(br, egui::Button::selectable(kind == k, RichText::new(tr(k.label())).size(11.0)).wrap_mode(egui::TextWrapMode::Extend));
                        if b.clicked() {
                            kind = k;
                            if k == Kind::Null {
                                text_now = "null".into();
                            } else if k == Kind::Bool && !matches!(text_now.trim(), "true" | "false") {
                                text_now = "true".into();
                            }
                            r.request_focus();
                        }
                        bx += br.width() + 3.0;
                    }
                }
                let enter = ui.input(|i| i.key_pressed(Key::Enter));
                let escape = ui.input(|i| i.key_pressed(Key::Escape));
                let pressed_inside = ui.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|p| rect.contains(p)));
                if let Some(slot) = state.edit.as_mut() {
                    slot.text = text_now.clone();
                    slot.kind = kind;
                    slot.fresh = false;
                }
                if escape {
                    finished = Some((None, false));
                } else if enter || (r.lost_focus() && !pressed_inside) {
                    finished = Some((Some(text_now), is_value));
                }
                continue;
            }
            // Clicks.
            let mut resp = ui.interact(rect, ui.scope_id().with(("json-row", i)), Sense::click());
            if let Some(l) = lock {
                resp = resp.on_hover_text(l.why());
            }
            if resp.secondary_clicked() {
                acts.push(Act::Select(i));
            }
            if resp.clicked() {
                let pos = resp.interact_pointer_pos().unwrap_or(rect.min);
                if n.children > 0 && pos.x < x0 + 16.0 {
                    acts.push(Act::Toggle(i, alt));
                } else if editable && n.has_key() && !lock.is_some_and(|l| l.blocks(src_map::Kind::Rename)) && key_rect.expand2(vec2(4.0, 0.0)).contains(pos) {
                    acts.push(Act::Select(i));
                    acts.push(Act::Edit(i, Field::Key));
                } else if editable && !n.is_container() && !lock.is_some_and(|l| l.blocks(src_map::Kind::Value)) && pos.x >= value_rect.min.x - 2.0 && pos.x <= value_rect.max.x + 6.0 {
                    acts.push(Act::Select(i));
                    acts.push(Act::Edit(i, Field::Value));
                } else if n.children > 0 && value_rect.expand(2.0).contains(pos) {
                    acts.push(Act::Toggle(i, alt));
                } else {
                    acts.push(Act::Select(i));
                }
            }
            if resp.double_clicked() && n.children > 0 {
                acts.push(Act::Toggle(i, alt));
            }
            crate::fit::context_menu(&resp, |ui| row_menu(ui, &tree, &text, i, editable, lock, &mut acts));
        }
    });
    state.visible = visible;
    if let Some((text_now, is_value)) = finished {
        let editing = state.edit.take();
        if let (Some(text_now), Some(e)) = (text_now, editing) {
            let op = if is_value { Op::SetValue(e.kind, text_now.clone()) } else { Op::Rename(text_now.clone()) };
            let unchanged = state.tree_view().and_then(|t| state.sel_node.map(|n| if is_value { je::edit_text(&t, n) == text_now && Kind::of(t.nodes[n].ty) == e.kind } else { t.key_text(n) == text_now })).unwrap_or(false);
            state.message = if unchanged { None } else { state.run(buf, op).err() };
        }
    }
    // The keys, when the tree has the focus.
    let focus_rect = area_rect;
    let r = ui.interact(focus_rect, tree_id, Sense::focusable_noninteractive());
    ui.memory_mut(|m| m.set_focus_lock_filter(tree_id, egui::EventFilter { horizontal_arrows: true, vertical_arrows: true, tab: false, escape: false }));
    if state.focus_tree {
        r.request_focus();
        state.focus_tree = false;
    }
    let focused = r.has_focus() && state.edit.is_none();
    if focused {
        keys(ui, state, buf, &mut acts, editable);
    }
    let had_acts = !acts.is_empty();
    for act in acts {
        apply_act(state, buf, act);
    }
    if had_acts {
        state.focus_tree = true;
    }
}

fn tree_path(tree: &Parsed, text: &str, i: usize) -> Vec<Seg> {
    Tree { text, nodes: &tree.nodes }.path_of(i)
}

fn apply_act(state: &mut JsonState, buf: &mut TextBuffer, act: Act) {
    match act {
        Act::Select(i) => {
            state.select(i);
            state.message = None;
            state.go_to(buf, i);
        }
        Act::Toggle(i, all) => {
            if all {
                let open = !state.is_open(i);
                state.set_all_below(i, open);
            } else {
                state.toggle(i);
            }
            state.select(i);
        }
        Act::Edit(i, field) => {
            state.select(i);
            state.message = None;
            state.start_edit(buf, field);
        }
        Act::Do(i, op) => {
            state.select(i);
            state.message = state.run(buf, op).err();
        }
        Act::Below(i, open) => state.set_all_below(i, open),
    }
}

fn keys(ui: &mut Ui, state: &mut JsonState, buf: &mut TextBuffer, acts: &mut Vec<Act>, editable: bool) {
    let Some(sel) = state.sel_node else {
        if ui.input(|i| i.key_pressed(Key::ArrowDown)) && !state.visible.is_empty() {
            acts.push(Act::Select(state.visible[0] as usize));
        }
        return;
    };
    let pos = state.visible.binary_search(&(sel as u32)).ok();
    let pressed = |ui: &Ui, k: Key| ui.input(|i| i.key_pressed(k) && !i.modifiers.alt);
    let step = |delta: i64| pos.and_then(|p| usize::try_from(p as i64 + delta).ok()).and_then(|p| state.visible.get(p)).map(|n| *n as usize);
    let page = 12;
    let target = if pressed(ui, Key::ArrowDown) {
        step(1)
    } else if pressed(ui, Key::ArrowUp) {
        step(-1)
    } else if pressed(ui, Key::PageDown) {
        step(page)
    } else if pressed(ui, Key::PageUp) {
        step(-page)
    } else if pressed(ui, Key::Home) {
        state.visible.first().map(|n| *n as usize)
    } else if pressed(ui, Key::End) {
        state.visible.last().map(|n| *n as usize)
    } else {
        None
    };
    if let Some(t) = target {
        acts.push(Act::Select(t));
        state.scroll_to = Some(t);
        return;
    }
    let Some(tree) = state.tree.clone() else { return };
    let n = &tree.nodes[sel];
    if pressed(ui, Key::ArrowRight) && n.children > 0 {
        if state.is_open(sel) {
            if let Some(c) = step(1) {
                acts.push(Act::Select(c));
            }
        } else {
            state.toggle(sel);
        }
    } else if pressed(ui, Key::ArrowLeft) {
        if n.children > 0 && state.is_open(sel) {
            state.toggle(sel);
        } else if n.parent != NONE {
            acts.push(Act::Select(n.parent as usize));
            state.scroll_to = Some(n.parent as usize);
        }
    }
    if editable {
        if ui.input(|i| i.key_pressed(Key::Enter) || i.key_pressed(Key::F2)) {
            acts.push(Act::Edit(sel, if n.is_container() { Field::Key } else { Field::Value }));
        }
        if ui.input(|i| i.key_pressed(Key::Insert)) {
            acts.push(Act::Do(sel, if n.is_container() && n.children == 0 { Op::AddChild } else { Op::AddAfter }));
        }
        if ui.input(|i| i.key_pressed(Key::Delete)) {
            acts.push(Act::Do(sel, Op::Delete));
        }
        if ui.input(|i| i.modifiers.alt && i.key_pressed(Key::ArrowUp)) {
            acts.push(Act::Do(sel, Op::Move(-1)));
        }
        if ui.input(|i| i.modifiers.alt && i.key_pressed(Key::ArrowDown)) {
            acts.push(Act::Do(sel, Op::Move(1)));
        }
    }
    let _ = buf;
}

fn row_menu(ui: &mut Ui, tree: &Parsed, text: &str, i: usize, editable: bool, lock: Option<Lock>, acts: &mut Vec<Act>) {
    let n = &tree.nodes[i];
    let view = Tree { text, nodes: &tree.nodes };
    let path = view.path_of(i);
    let item = |ui: &mut Ui, label: &str, enabled: bool| ui.add_enabled(enabled, egui::Button::new(tr(label)).frame(false)).clicked();
    let allowed = |what: src_map::Kind| editable && !lock.is_some_and(|l| l.blocks(what));
    if let Some(l) = lock {
        ui.label(RichText::new(l.why()).color(theme::text_faint()).size(11.5));
        ui.separator();
    }
    if !n.is_container() && item(ui, "Edit value", allowed(src_map::Kind::Value)) {
        acts.push(Act::Edit(i, Field::Value));
        ui.close();
    }
    if n.has_key() && item(ui, "Rename key", allowed(src_map::Kind::Rename)) {
        acts.push(Act::Edit(i, Field::Key));
        ui.close();
    }
    ui.add_enabled_ui(allowed(src_map::Kind::Value), |ui| {
        crate::fit::menu_button(ui, tr("Change type"), |ui| {
            for (label, op) in [("String", Op::SetValue(Kind::Text, if n.is_container() { String::new() } else { je::edit_text(&view, i) })), ("Number", Op::SetValue(Kind::Number, "0".into())), ("true", Op::SetValue(Kind::Bool, "true".into())), ("false", Op::SetValue(Kind::Bool, "false".into())), ("null", Op::SetValue(Kind::Null, String::new())), ("Empty object {}", Op::Empty(Ty::Object)), ("Empty array []", Op::Empty(Ty::Array))] {
                if ui.button(tr(label)).clicked() {
                    // Turning a scalar into a number keeps its digits if it already has them.
                    let op = match op {
                        Op::SetValue(Kind::Number, _) if n.ty == Ty::Number => Op::SetValue(Kind::Number, je::edit_text(&view, i)),
                        other => other,
                    };
                    acts.push(Act::Do(i, op));
                    ui.close();
                }
            }
        });
    });
    ui.separator();
    if n.parent != NONE && item(ui, "Add after", allowed(src_map::Kind::Structure)) {
        acts.push(Act::Do(i, Op::AddAfter));
        ui.close();
    }
    if n.is_container() && item(ui, "Add inside", allowed(src_map::Kind::Inside)) {
        acts.push(Act::Do(i, Op::AddChild));
        ui.close();
    }
    if n.parent != NONE {
        for (label, op) in [("Duplicate", Op::Duplicate), ("Move up", Op::Move(-1)), ("Move down", Op::Move(1)), ("Delete", Op::Delete)] {
            if item(ui, label, allowed(src_map::Kind::Structure)) {
                acts.push(Act::Do(i, op));
                ui.close();
            }
        }
    }
    ui.separator();
    for (label, style) in [("Copy path (JSONPath)", PathStyle::JsonPath), ("Copy path (jq)", PathStyle::Jq), ("Copy path (JavaScript)", PathStyle::JavaScript)] {
        if item(ui, label, true) {
            ui.ctx().copy_text(je::path_text(&path, style));
            ui.close();
        }
    }
    if item(ui, "Copy value as JSON", true) {
        ui.ctx().copy_text(view.value_text(i).to_string());
        ui.close();
    }
    if n.children > 0 {
        ui.separator();
        if item(ui, "Open everything below", true) {
            acts.push(Act::Below(i, true));
            ui.close();
        }
        if item(ui, "Close everything below", true) {
            acts.push(Act::Below(i, false));
            ui.close();
        }
    }
}

fn top_bar(ui: &mut Ui, state: &mut JsonState, buf: &TextBuffer, acts: &mut Vec<Act>) {
    let _ = (buf, &acts);
    ui.horizontal(|ui| {
        let width = (ui.available_width() - 250.0).clamp(80.0, 260.0);
        ui.add(egui::TextEdit::singleline(&mut state.filter).hint_text(tr("Search keys and values")).desired_width(width));
        if ui.button(tr("Open all")).on_hover_text(tr("Open every object and array")).clicked() {
            state.expand_all(true);
        }
        if ui.button(tr("Close all")).on_hover_text(tr("Close every object and array")).clicked() {
            state.expand_all(false);
        }
        let has = state.selected_path().is_some();
        ui.add_enabled_ui(has, |ui| {
            crate::fit::menu_button(ui, tr("Copy path"), |ui| {
                for (label, style) in [("JSONPath", PathStyle::JsonPath), ("jq", PathStyle::Jq), ("JavaScript", PathStyle::JavaScript)] {
                    if ui.button(label).clicked() {
                        if let Some(t) = state.path_text(style) {
                            ui.ctx().copy_text(t);
                        }
                        ui.close();
                    }
                }
            });
            if ui.button(tr("Copy value")).on_hover_text(tr("Copy the value as JSON")).clicked()
                && let Some(t) = state.selected_value_json()
            {
                ui.ctx().copy_text(t);
            }
        });
    });
    let line = match (state.selected_path(), state.tree.as_ref()) {
        (Some(path), _) => je::path_text(path, PathStyle::JsonPath),
        (None, Some(t)) => tf!("{} values", t.nodes.len()),
        _ => String::new(),
    };
    ui.label(RichText::new(line).color(theme::text_faint()).size(11.5));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn buffer(text: &str) -> TextBuffer {
        let mut b = TextBuffer::default();
        b.set_content(text.lines().map(str::to_string).collect());
        b
    }

    fn text(b: &TextBuffer) -> String {
        (0..b.line_count()).map(|i| b.line(i).to_string()).collect::<Vec<_>>().join("\n")
    }

    fn state_for(b: &TextBuffer) -> JsonState {
        let mut s = JsonState::default();
        s.refresh(b, 1, Source::Json);
        s
    }

    fn pick(s: &mut JsonState, path: &[Seg]) {
        s.select_path(path.to_vec());
        assert!(s.sel_node.is_some(), "{path:?}");
    }

    const DOC: &str = "{\n  // note\n  \"name\": \"x\", // trailing\n  \"n\": 12345678901234567890,\n  \"list\": [1, 2],\n  \"deep\": {\"a\": null}\n}";

    #[test]
    fn editing_a_value_changes_only_that_text_and_undoes() {
        let mut b = buffer(DOC);
        let mut s = state_for(&b);
        pick(&mut s, &[Seg::Key("name".into())]);
        s.run(&mut b, Op::SetValue(Kind::Text, "he said \"hi\"".into())).unwrap();
        assert_eq!(text(&b), DOC.replace("\"x\"", "\"he said \\\"hi\\\"\""));
        assert!(b.line(2).contains("// trailing"));
        assert_eq!(s.selected_path(), Some(&[Seg::Key("name".into())][..]));
        b.undo();
        assert_eq!(text(&b), DOC);
        b.redo();
        assert!(text(&b).contains("he said"));
    }

    #[test]
    fn numbers_are_checked_and_kept_as_written() {
        let mut b = buffer(DOC);
        let mut s = state_for(&b);
        pick(&mut s, &[Seg::Key("n".into())]);
        assert!(s.run(&mut b, Op::SetValue(Kind::Number, "12x".into())).is_err());
        assert_eq!(text(&b), DOC);
        s.run(&mut b, Op::SetValue(Kind::Number, "98765432109876543210.5e3".into())).unwrap();
        assert!(text(&b).contains("\"n\": 98765432109876543210.5e3,"));
        s.run(&mut b, Op::SetValue(Kind::Bool, "TRUE".into())).unwrap();
        assert!(text(&b).contains("\"n\": true,"));
        s.run(&mut b, Op::SetValue(Kind::Null, String::new())).unwrap();
        assert!(text(&b).contains("\"n\": null,"));
    }

    #[test]
    fn structure_edits_keep_comments_and_undo_one_step_each() {
        let mut b = buffer(DOC);
        let mut s = state_for(&b);
        pick(&mut s, &[Seg::Key("name".into())]);
        s.run(&mut b, Op::Rename("title".into())).unwrap();
        assert!(text(&b).contains("\"title\": \"x\", // trailing"));
        s.run(&mut b, Op::AddAfter).unwrap();
        assert_eq!(s.selected_path(), Some(&[Seg::Key("new_key".into())][..]));
        assert!(text(&b).contains("// trailing\n  \"new_key\": null,\n  \"n\""));
        s.run(&mut b, Op::Duplicate).unwrap();
        s.run(&mut b, Op::Move(1)).unwrap();
        s.run(&mut b, Op::Delete).unwrap();
        pick(&mut s, &[Seg::Key("list".into()), Seg::Index(1)]);
        s.run(&mut b, Op::Delete).unwrap();
        assert!(text(&b).contains("\"list\": [1],"));
        pick(&mut s, &[Seg::Key("deep".into())]);
        s.run(&mut b, Op::AddChild).unwrap();
        assert!(text(&b).contains("\"a\": null, \"new_key\": null}"), "{}", text(&b));
        assert!(text(&b).starts_with("{\n  // note\n"));
        assert!(crate::json_spans::parse(&text(&b)).is_ok());
        let after = text(&b);
        b.undo();
        assert_ne!(text(&b), after);
        for _ in 0..20 {
            b.undo();
        }
        assert_eq!(text(&b), DOC);
    }

    #[test]
    fn other_lines_keep_their_endings() {
        let mut b = buffer("{\n  \"a\": 1,\n  \"b\": 2\n}");
        b.set_insert_eol(crate::codec::Eol::CrLf);
        let mut s = state_for(&b);
        pick(&mut s, &[Seg::Key("a".into())]);
        s.run(&mut b, Op::SetValue(Kind::Number, "5".into())).unwrap();
        assert_eq!(b.line_count(), 4);
        assert_eq!(text(&b), "{\n  \"a\": 5,\n  \"b\": 2\n}");
    }

    #[test]
    fn a_broken_text_keeps_the_last_good_tree_and_refuses_edits() {
        let mut b = buffer(DOC);
        let mut s = state_for(&b);
        pick(&mut s, &[Seg::Key("name".into())]);
        b.set_content("{\n  \"name\": ,\n}".lines().map(str::to_string).collect());
        s.refresh(&b, 1, Source::Json);
        let e = s.error.as_ref().unwrap();
        assert_eq!((e.line, e.col), (1, 10));
        assert!(s.tree.is_some() && !s.editable(&b));
        assert!(s.run(&mut b, Op::Delete).is_err());
        b.set_content(DOC.lines().map(str::to_string).collect());
        s.refresh(&b, 1, Source::Json);
        assert!(s.error.is_none() && s.editable(&b));
    }

    #[test]
    fn the_caret_selects_a_value_and_search_filters() {
        let mut b = buffer(DOC);
        let mut s = state_for(&b);
        b.move_caret_to_char(4, 11);
        s.follow(&b);
        assert_eq!(s.selected_path(), Some(&[Seg::Key("list".into()), Seg::Index(0)][..]));
        assert_eq!(s.path_text(PathStyle::JsonPath).unwrap(), "$.list[0]");
        s.filter = "null".into();
        s.rebuild_visible();
        assert_eq!(s.visible.len(), 3);
        s.filter.clear();
        s.rebuild_visible();
        assert!(s.visible.len() > 3);
    }

    #[test]
    fn yaml_shows_as_a_tree_and_is_read_only_only_when_it_cant_be_lined_up() {
        let b = buffer("a: 1\nb:\n  - x\n  - true\n");
        let mut s = JsonState::default();
        s.refresh(&b, 1, Source::Yaml);
        assert!(s.tree.is_some() && s.editable(&b));
        assert_eq!(s.tree.as_ref().unwrap().nodes.len(), 5);
        // Several documents show as a list of them, and can't be edited.
        let b = buffer("a: 1\n---\nb: 2\n");
        let mut s = JsonState::default();
        s.refresh(&b, 1, Source::Yaml);
        assert!(s.tree.is_some() && !s.editable(&b));
    }

    #[test]
    fn toml_shows_tables_as_objects_and_arrays_of_tables_as_arrays() {
        let b = buffer("title = \"x\"\nwhen = 1979-05-27T07:32:00Z\n[owner]\nname = \"Tom\"\n[[items]]\nid = 1\n[[items]]\nid = 2\n");
        let mut s = JsonState::default();
        s.refresh(&b, 1, Source::Toml);
        assert!(s.error.is_none(), "{:?}", s.error.as_ref().map(|e| &e.message));
        assert!(s.tree.is_some() && s.editable(&b));
        let shown: serde_json::Value = serde_json::from_str(&s.text).unwrap();
        assert_eq!(shown["owner"]["name"], "Tom");
        assert_eq!(shown["items"][1]["id"], 2);
        assert_eq!(shown["when"], "1979-05-27T07:32:00Z");
        // A mistake is shown as a problem, not a tree.
        let bad = buffer("a = \n");
        let mut t = JsonState::default();
        t.refresh(&bad, 2, Source::Toml);
        assert!(t.error.is_some() && t.tree.is_none());
    }

    #[test]
    fn the_source_follows_the_ending_or_the_language() {
        assert_eq!(Source::of(Some("toml"), ""), Source::Toml);
        assert_eq!(Source::of(Some("yml"), ""), Source::Yaml);
        assert_eq!(Source::of(None, "TOML"), Source::Toml);
        assert_eq!(Source::of(Some("json"), "JSON"), Source::Json);
    }
}
