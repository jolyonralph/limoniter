//! The docked panels switched on from the Layout tab: file properties, JSON and XML managers,
//! Character table, clipboard history, encoding preview, file explorer, open files and bookmarks.

use crate::char_table::{self, TableState};
use crate::charset::Charset;
use crate::codec::{self, Eol, TextFormat};
use crate::hex_buffer::HexBuffer;
use crate::text_buffer::{Counts, TextBuffer, count_lines};
use crate::theme;
use eframe::egui::{self, Align2, Color32, FontId, Panel, Rect, RichText, Sense, Stroke, Ui, pos2, vec2};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// Files larger than this aren't parsed by the JSON and XML managers or counted by File properties.
const MAX_PARSE_BYTES: usize = 32 * 1024 * 1024;
/// While someone is typing, the panels catch up at most this often.
const REFRESH_SECONDS: f64 = 0.5;
const MAX_CLIPBOARD_ITEMS: usize = 50;
const MAX_CLIPBOARD_ITEM_BYTES: usize = 1024 * 1024;
const CLIPBOARD_POLL_SECONDS: f64 = 1.0;

/// What a panel needs to know about the document being shown.
pub struct DocView<'a> {
    pub id: u64,
    pub text: &'a TextBuffer,
    pub hex: &'a HexBuffer,
    pub format: &'a TextFormat,
    pub path: Option<&'a Path>,
    pub hex_mode: bool,
    pub name: String,
    pub language: String,
    /// There's no file open, and this is only standing in.
    pub no_file: bool,
    /// The grammar this file is being read with, if it has one.
    pub syntax: Option<usize>,
    /// For a tab browsing a disk image or archive: what it says about itself, and the file chosen in it.
    pub image: Option<ImageView<'a>>,
}

/// What a browser tab shows File properties: the image's own sections, a picture it carries, and the chosen file.
pub struct ImageView<'a> {
    /// Where in the image the browser is, which also tells one picture from another.
    pub place: String,
    pub sections: &'a [crate::media::InfoSection],
    /// A PNG.
    pub picture: Option<&'a [u8]>,
    pub selected: Option<&'a crate::media::Entry>,
    /// What the chosen file says of itself if it's a program (`file_kinds_exe`).
    pub program: &'a [crate::media::InfoSection],
}

impl DocView<'_> {
    fn version(&self) -> u64 {
        if self.hex_mode { self.hex.version() } else { self.text.version() }
    }

    /// The document's text, unless it's in hex mode or too large to hold in memory.
    fn whole_text(&self) -> Result<String, String> {
        if self.hex_mode {
            return Err(crate::i18n::tr("Switch to text mode to read this file here.").into());
        }
        if self.text.is_disk_backed() {
            return Err(crate::i18n::tr("This file is too large to read here. It is being kept on disk.").into());
        }
        let lines = self.text.all_lines();
        let size: usize = lines.iter().map(|l| l.len() + 1).sum();
        if size > MAX_PARSE_BYTES {
            return Err(crate::i18n::tr("This file is too large to read here.").into());
        }
        Ok(lines.iter().map(|l| &**l).collect::<Vec<_>>().join("\n"))
    }
}

/// One open tab, for the Open Files list.
pub struct TabInfo {
    pub title: String,
    pub path: Option<PathBuf>,
}

/// What someone did in the Edit history panel.
pub enum HistoryAction {
    Jump(crate::undo_tree::NodeId),
    Compare(crate::undo_tree::NodeId),
    Forget,
}

/// When a state was reached: the time, with the date as well if it wasn't today.
fn history_time(when: u64) -> String {
    let Some(time) = i64::try_from(when).ok().and_then(|seconds| chrono::DateTime::from_timestamp(seconds, 0)) else {
        return String::new();
    };
    let time = time.with_timezone(&chrono::Local);
    let same_day = time.date_naive() == chrono::Local::now().date_naive();
    time.format(if same_day { "%H:%M:%S" } else { "%d %b %H:%M" }).to_string()
}

const HISTORY_ROW: f32 = 22.0;
const HISTORY_LANE: f32 = 14.0;
/// However many branches there are, the words stay in reach.
const HISTORY_MOST_LANES: usize = 12;

/// Draws the tree of states, newest at the top, each branch going down its own column.
fn history_panel(ui: &mut Ui, rows: &[crate::undo_tree::Row], hex: bool, actions: &mut Vec<HistoryAction>) {
    if hex {
        ui.label(RichText::new(crate::i18n::tr("The history is for text. In hex mode, Undo and Redo work as a list.")).color(theme::text_faint()).size(12.5));
        return;
    }
    if rows.is_empty() {
        ui.label(RichText::new(crate::i18n::tr("Nothing has been changed yet. Each change will be listed here, and undoing one and typing something else starts a new branch, with nothing lost.")).color(theme::text_faint()).size(12.5));
        return;
    }
    egui::Panel::bottom("history-buttons").frame(egui::Frame::new()).show(ui, |ui| {
        ui.add_space(4.0);
        ui.label(RichText::new(crate::i18n::tr("Click a state to go to it. Right-click to compare it. Where you are now stays in the list.")).color(theme::text_faint()).size(12.0));
        ui.add_space(2.0);
        if ui.button(crate::i18n::tr("Forget this history...")).on_hover_text(crate::i18n::tr("Lets go of every earlier state of this file. The text stays as it is")).clicked() {
            actions.push(HistoryAction::Forget);
        }
    });
    let lanes = rows.iter().map(|row| row.lane + 1).max().unwrap_or(1).min(HISTORY_MOST_LANES);
    let graph = lanes as f32 * HISTORY_LANE + 6.0;
    egui::ScrollArea::both().id_salt("history-scroll").auto_shrink([false, false]).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let width = ui.available_width().max(graph + 220.0);
        let top = ui.cursor().min.y;
        let centre = |lane: usize, row: usize, left: f32| pos2(left + 6.0 + lane.min(HISTORY_MOST_LANES - 1) as f32 * HISTORY_LANE, top + row as f32 * HISTORY_ROW + HISTORY_ROW / 2.0);
        for (index, row) in rows.iter().enumerate() {
            let (rect, response) = ui.allocate_exact_size(vec2(width, HISTORY_ROW), Sense::click());
            let painter = ui.painter();
            if row.here {
                painter.rect_filled(rect, 2.0, theme::selected());
            } else if response.hovered() {
                painter.rect_filled(rect, 2.0, theme::hover());
            }
            let colour = if row.on_path { theme::accent() } else { theme::text_faint() };
            let dot = centre(row.lane, index, rect.min.x);
            if let Some(parent) = row.parent_row.and_then(|place| rows.get(place).map(|above| (above, place))) {
                let target = centre(parent.0.lane, parent.1, rect.min.x);
                // Straight down its own column, then across to what it came from.
                let bend = pos2(dot.x, target.y - HISTORY_ROW / 2.0);
                let stroke = Stroke::new(1.5, colour);
                painter.line_segment([dot, bend], stroke);
                painter.line_segment([bend, target], stroke);
            }
            painter.circle_filled(dot, if row.here { 5.0 } else { 3.5 }, colour);
            let words = match row.id {
                Some(_) => format!("{}  {}", history_time(row.when), row.label),
                None => row.label.clone(),
            };
            let text_colour = if row.on_path { theme::text() } else { theme::text_dim() };
            crate::access::chosen(&response, egui::Role::ListBoxOption, row.here, &words);
            painter.text(pos2(rect.min.x + graph, rect.center().y), Align2::LEFT_CENTER, words, FontId::proportional(12.5), text_colour);
            let Some(id) = row.id else {
                continue;
            };
            if response.clicked() {
                actions.push(HistoryAction::Jump(id));
            }
            crate::fit::context_menu(&response, |ui| {
                if ui.button(crate::i18n::tr("Go to this state")).clicked() {
                    actions.push(HistoryAction::Jump(id));
                    ui.close();
                }
                if ui.button(crate::i18n::tr("Compare with the text now")).clicked() {
                    actions.push(HistoryAction::Compare(id));
                    ui.close();
                }
            });
        }
    });
}

/// What a panel asks the window to do.
pub enum Action {
    /// A table entry: its exact byte if the set is the document's own.
    InsertEntry { set: &'static Charset, table: usize, byte: u8 },
    InsertCharacter(char),
    /// Exact bytes, as one undoable action.
    InsertBytes(Vec<u8>),
    AskInsertByte,
    Paste(String),
    OpenPath(PathBuf),
    OpenDialog,
    GoToLine(usize),
    SwitchTab(usize),
    CopyText(String),
    /// Select these bytes in hex mode, from `start` up to `end`.
    SelectBytes { start: usize, end: usize },
    /// Switch the document to hex mode.
    ViewHex,
    /// Text to go either side of the selection.
    WrapTag(String, String),
    /// Open the page on how structure templates are written.
    StructureHelp,
    /// A picture's Details asked for something (a map, a saved copy, an embedded picture).
    ImageDetails(crate::image_view::Act),
}

/// A piece of text to put in, or to put either side of a selection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tag {
    pub name: String,
    pub before: String,
    pub after: String,
}

/// The tags everyone starts with, in groups.
const BUILT_IN_TAGS: [(&str, &[(&str, &str, &str)]); 2] = [
    (
        "HTML",
        &[
            ("Bold", "<b>", "</b>"),
            ("Italic", "<i>", "</i>"),
            ("Paragraph", "<p>", "</p>"),
            ("Division", "<div>", "</div>"),
            ("Span", "<span>", "</span>"),
            ("Heading 1", "<h1>", "</h1>"),
            ("Heading 2", "<h2>", "</h2>"),
            ("Link", "<a href=\"\">", "</a>"),
            ("List", "<ul>\n", "\n</ul>"),
            ("List item", "<li>", "</li>"),
            ("Code", "<code>", "</code>"),
            ("Comment", "<!-- ", " -->"),
        ],
    ),
    (
        "Markdown",
        &[
            ("Bold", "**", "**"),
            ("Italic", "*", "*"),
            ("Strikethrough", "~~", "~~"),
            ("Code", "`", "`"),
            ("Code block", "```\n", "\n```"),
            ("Link", "[", "]()"),
            ("Image", "![", "]()"),
            ("Heading 1", "# ", ""),
            ("Heading 2", "## ", ""),
            ("Quote", "> ", ""),
            ("Bullet", "- ", ""),
        ],
    ),
];

const MY_TAGS: &str = "My tags";

/// The Tags panel's state.
#[derive(Default)]
struct TagsPanel {
    group: String,
    name: String,
    before: String,
    after: String,
}

/// Works out a file's functions on another thread, so that a long file can't hold up typing.
struct FunctionJob {
    key: (u64, u64),
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    result: std::sync::Arc<std::sync::Mutex<Option<Vec<crate::function_classes::Outlined>>>>,
}

/// The Functions panel's state.
#[derive(Default)]
struct FunctionsPanel {
    /// The document and version these came from.
    key: Option<(u64, u64)>,
    items: Vec<crate::function_classes::Outlined>,
    job: Option<FunctionJob>,
    started: f64,
    filter: String,
    /// How the functions are ordered within each class and outside them, kept with the settings.
    order: crate::function_classes::Order,
    /// The classes folded up, by name.
    folded: std::collections::HashSet<String>,
    /// A screenplay's scenes and characters, in place of functions.
    screenplay: crate::screenplay_panel::State,
}

#[derive(Default)]
pub struct Panels {
    /// The tool windows docked as panels (docking.rs), by their panel's id: "left" or "right".
    pub docked: std::collections::BTreeMap<String, String>,
    pub file_properties: bool,
    pub json_manager: bool,
    pub xml_manager: bool,
    pub ascii_table: bool,
    pub clipboard_history: bool,
    /// Lists of things to put in with a double-click, and the project folder whose own lists it reads.
    pub tag_lists: bool,
    pub tag_lists_root: Option<PathBuf>,
    tag_lists_panel: crate::tag_lists::PanelState,
    pub encoding_preview: bool,
    pub file_explorer: bool,
    pub open_files: bool,
    pub bookmarks: bool,
    pub file_lists: bool,
    pub functions: bool,
    pub tags: bool,
    pub project: bool,
    /// Project and Functions drawn one above the other in a single strip at the left, when both are open.
    pub stacked: bool,
    /// How much of the strip's height Project has, as a share; None until the divider is first moved.
    stack_share: Option<f32>,
    pub macros: bool,
    pub scripts: bool,
    pub history: bool,
    /// TODO, FIXME and the like, in the file in front or across the project.
    pub todos: bool,
    /// The manuscript's chapters, scenes, goals, characters and places.
    pub manuscript: bool,
    /// The files changing in the project, as they change.
    pub files_changing: bool,
    /// AI agent sessions, working on the project.
    pub agents: bool,
    /// The team (`team_panel.rs`), and its shared memory (`team_memory_panel.rs`).
    pub team: bool,
    pub memory: bool,
    /// The software catalogue (`catalogue_host.rs`).
    pub catalogue: bool,
    pub strings: bool,
    /// The value inspector: the bytes at the hex cursor as numbers.
    pub inspector: bool,
    /// The file's bytes taken apart with a structure template.
    pub structure: bool,
    pub structure_panel: crate::structure_panel::StructurePanel,
    /// An assembly program's call graph.
    pub call_graph: bool,
    /// The instruction reference for the processor in front.
    pub instructions: bool,
    /// A notebook's variables, as its kernel holds them.
    pub variables: bool,
    /// Database connections, and what's in them.
    pub database: bool,
    /// The tests a project's runners list, and how they went.
    pub tests: bool,
    /// Docker Compose's services, and what state they're in.
    pub containers: bool,
    call_graph_panel: crate::code_panels::CallGraphPanel,
    instruction_panel: crate::code_panels::InstructionPanel,
    strings_panel: crate::strings_explorer::PanelState,
    macros_panel: crate::scripting::PanelState,
    scripts_panel: crate::scripting::PanelState,
    pub project_panel: crate::project::PanelState,
    todo_panel: crate::todo_panel::TodoPanel,
    /// Tags added by the person. Kept in the settings file.
    pub custom_tags: Vec<Tag>,
    functions_panel: FunctionsPanel,
    tags_panel: TagsPanel,
    /// Recently opened files, newest first. Kept in the settings file.
    pub recent: Vec<PathBuf>,
    properties: Properties,
    xml: TreeManager,
    /// The widths worked out for this frame's panels: properties, trees, character table, plain.
    widths: (f32, f32, f32, f32),
    table: TableState,
    pub control_sequences: bool,
    clip_items: Vec<String>,
    clip_last_poll: f64,
    explorer: Explorer,
}

impl Panels {
    /// One "name=value" per line, for the settings file.
    pub fn to_settings(&self) -> String {
        let flags: String = self.flags().iter().map(|(name, value)| format!("{name}={value}\n")).collect();
        let tags: String = self.custom_tags.iter().map(|tag| format!("custom_tag={}\u{1}{}\u{1}{}\n", tag.name, tag.before.replace('\n', "\u{2}"), tag.after.replace('\n', "\u{2}"))).collect();
        flags + tags.as_str() + self.project_panel.explorer.order.to_settings().as_str() + format!("functions_order={}\n", self.functions_panel.order.id()).as_str() + format!("stack_panels={}\nstack_share={}\n", self.stacked, self.stack_share()).as_str()
            + self.docked.iter().map(|(id, side)| format!("docked_{id}={side}\n")).collect::<String>().as_str()
    }

    /// Where a tool window is docked: "left", "right", or empty while it floats.
    pub fn dock_of(&self, id: &str) -> String {
        self.docked.get(id).cloned().unwrap_or_default()
    }

    /// Keeps where a tool window is docked; says whether that changed.
    pub fn set_dock(&mut self, id: &str, side: String) -> bool {
        let before = self.dock_of(id);
        if side.is_empty() {
            self.docked.remove(id);
        } else {
            self.docked.insert(id.to_string(), side.clone());
        }
        before != side
    }

    fn flags(&self) -> [(&'static str, bool); 34] {
        [
            ("file_properties", self.file_properties),
            ("json_manager", self.json_manager),
            ("xml_manager", self.xml_manager),
            ("ascii_table", self.ascii_table),
            ("control_sequences", self.control_sequences),
            ("clipboard_history", self.clipboard_history),
            ("encoding_preview", self.encoding_preview),
            ("file_explorer", self.file_explorer),
            ("open_files", self.open_files),
            ("bookmarks", self.bookmarks),
            ("file_lists", self.file_lists),
            ("functions", self.functions),
            ("tags", self.tags),
            ("tag_lists_panel", self.tag_lists),
            ("project_panel", self.project),
            ("macros_panel", self.macros),
            ("scripts_panel", self.scripts),
            ("history_panel", self.history),
            ("todo_panel", self.todos),
            ("manuscript_panel", self.manuscript),
            ("strings_panel", self.strings),
            ("inspector_panel", self.inspector),
            ("structure_panel", self.structure),
            ("call_graph_panel", self.call_graph),
            ("instruction_panel", self.instructions),
            ("variables_panel", self.variables),
            ("database_panel", self.database),
            ("tests_panel", self.tests),
            ("containers_panel", self.containers),
            ("files_changing_panel", self.files_changing),
            ("agents_panel", self.agents),
            ("team_panel", self.team),
            ("memory_panel", self.memory),
            ("catalogue_panel", self.catalogue),
        ]
    }

    /// Which panels are open, one "name=value" a line, as a saved layout keeps it.
    pub fn open_ones(&self) -> String {
        self.flags().iter().map(|(name, value)| format!("{name}={value}\n")).collect()
    }

    pub fn read_settings(&mut self, text: &str) {
        for line in text.lines() {
            let Some((name, value)) = line.split_once('=') else {
                continue;
            };
            self.project_panel.explorer.order.read_setting(name.trim(), value.trim());
            if name.trim() == "functions_order" {
                self.functions_panel.order = crate::function_classes::Order::from_id(value.trim()).unwrap_or_default();
                continue;
            }
            if name.trim() == "stack_share" {
                if let Ok(share) = value.trim().parse::<f32>()
                    && share.is_finite()
                {
                    self.stack_share = Some(share.clamp(0.0, 1.0));
                }
                continue;
            }
            if let Some(id) = name.trim().strip_prefix("docked_") {
                if matches!(value.trim(), "left" | "right") {
                    self.docked.insert(id.to_string(), value.trim().to_string());
                }
                continue;
            }
            if name.trim() == "custom_tag" {
                let parts: Vec<&str> = value.split('\u{1}').collect();
                if let [tag_name, before, after] = parts[..] {
                    self.custom_tags.push(Tag { name: tag_name.to_string(), before: before.replace('\u{2}', "\n"), after: after.replace('\u{2}', "\n") });
                }
                continue;
            }
            let Ok(flag) = value.trim().parse::<bool>() else {
                continue;
            };
            match name.trim() {
                "file_properties" => self.file_properties = flag,
                "json_manager" => self.json_manager = flag,
                "xml_manager" => self.xml_manager = flag,
                "ascii_table" => self.ascii_table = flag,
                "control_sequences" => self.control_sequences = flag,
                "clipboard_history" => self.clipboard_history = flag,
                "encoding_preview" => self.encoding_preview = flag,
                "strings_panel" => self.strings = flag,
                "inspector_panel" => self.inspector = flag,
                "structure_panel" => self.structure = flag,
                "call_graph_panel" => self.call_graph = flag,
                "instruction_panel" => self.instructions = flag,
                "variables_panel" => self.variables = flag,
                "database_panel" => self.database = flag,
                "tests_panel" => self.tests = flag,
                "containers_panel" => self.containers = flag,
                "files_changing_panel" => self.files_changing = flag,
                "agents_panel" => self.agents = flag,
                "team_panel" => self.team = flag,
                "memory_panel" => self.memory = flag,
                "catalogue_panel" => self.catalogue = flag,
                "file_explorer" => self.file_explorer = flag,
                "open_files" => self.open_files = flag,
                "bookmarks" => self.bookmarks = flag,
                "file_lists" => self.file_lists = flag,
                "functions" => self.functions = flag,
                "stack_panels" => self.stacked = flag,
                "tags" => self.tags = flag,
                "tag_lists_panel" => self.tag_lists = flag,
                "project_panel" => self.project = flag,
                "macros_panel" => self.macros = flag,
                "scripts_panel" => self.scripts = flag,
                "history_panel" => self.history = flag,
                "todo_panel" => self.todos = flag,
                "manuscript_panel" => self.manuscript = flag,
                _ => {}
            }
        }
    }

    pub fn hide_all(&mut self) {
        self.file_properties = false;
        self.json_manager = false;
        self.xml_manager = false;
        self.ascii_table = false;
        self.control_sequences = false;
        self.clipboard_history = false;
        self.encoding_preview = false;
        self.file_explorer = false;
        self.open_files = false;
        self.bookmarks = false;
        self.file_lists = false;
        self.functions = false;
        self.tags = false;
        self.tag_lists = false;
        self.project = false;
        self.macros = false;
        self.scripts = false;
        self.history = false;
        self.todos = false;
        self.manuscript = false;
        self.strings = false;
        self.inspector = false;
        self.structure = false;
        self.call_graph = false;
        self.instructions = false;
        self.variables = false;
        self.database = false;
        self.tests = false;
        self.containers = false;
        self.files_changing = false;
        self.agents = false;
        self.team = false;
        self.memory = false;
        self.catalogue = false;
    }

    fn right_count(&self) -> usize {
        [self.file_properties, self.json_manager, self.xml_manager, self.ascii_table, self.clipboard_history, self.tag_lists, self.encoding_preview, self.strings, self.inspector, self.structure, self.call_graph, self.instructions, self.variables]
            .iter()
            .filter(|on| **on)
            .count()
    }

    /// Draws the Manuscript panel, if it's open: `content` fills it.
    pub fn show_manuscript(&mut self, ui: &mut Ui, content: impl FnOnce(&mut Ui)) {
        if self.manuscript {
            let mut open = true;
            dock(ui, false, "manuscript-panel", "Manuscript", 260.0, &mut open, content);
            self.manuscript = open;
        }
    }

    /// Draws the TODO panel, if it's open.
    pub fn show_todos(&mut self, ui: &mut Ui, doc: &DocView<'_>, project: Option<&crate::project::Project>) -> Vec<crate::todo_panel::TodoAct> {
        let mut acts = Vec::new();
        if self.todos {
            let mut open = true;
            let panel = &mut self.todo_panel;
            let (root, files) = project.map_or((None, &[][..]), |p| (p.root.as_deref().or_else(|| p.path.parent()), p.files.as_slice()));
            let line_count = if doc.hex_mode || doc.no_file || doc.text.is_disk_backed() { 0 } else { doc.text.line_count() };
            dock(ui, false, "todo-panel", "TODO notes", 240.0, &mut open, |ui| acts = panel.draw(ui, doc.id, line_count, &|i| doc.text.line(i).to_string(), root, files));
            self.todos = open;
        }
        acts
    }

    /// Shows a language server's call hierarchy in the call graph panel, opening it.
    pub fn show_server_graph(&mut self, doc: u64, graph: crate::call_graph::CallGraph, files: Vec<PathBuf>) {
        self.call_graph = true;
        self.call_graph_panel.set_from_server(doc, graph, files);
    }

    /// Draws the Variables panel, if it's open: `content` fills it.
    pub fn show_variables(&mut self, ui: &mut Ui, content: impl FnOnce(&mut Ui)) {
        if self.variables {
            let mut open = true;
            dock(ui, true, "variables-panel", "Variables", 340.0, &mut open, content);
            self.variables = open;
        }
    }

    /// Draws the call graph and instruction reference panels, if they're open.
    pub fn show_code(&mut self, ui: &mut Ui, doc: &DocView<'_>) -> Vec<crate::code_panels::CodeAct> {
        let mut acts = Vec::new();
        if self.instructions {
            let mut open = true;
            let panel = &mut self.instruction_panel;
            dock(ui, true, "instruction-panel", "Instruction reference", 330.0, &mut open, |ui| panel.draw(ui, doc));
            self.instructions = open;
        }
        if self.call_graph {
            let mut open = true;
            let panel = &mut self.call_graph_panel;
            dock(ui, true, "call-graph-panel", "Call graph", 360.0, &mut open, |ui| acts = panel.draw(ui, doc));
            self.call_graph = open;
        }
        acts
    }

    /// Opens the Functions panel at a script's scenes, or its characters.
    pub fn show_screenplay(&mut self, characters: bool) {
        self.functions = true;
        self.functions_panel.screenplay.show_tab(characters);
    }

    /// Opens the scenes cut down to the ones a character speaks in (for a picture).
    pub fn show_screenplay_character(&mut self, name: &str) {
        self.show_screenplay(false);
        self.functions_panel.screenplay.show_character(name);
    }

    /// The paper and breaks a script's scene lengths are counted with.
    pub fn set_script_options(&mut self, options: crate::screenplay_pages::Options) {
        self.functions_panel.screenplay.options = options;
    }

    /// Draws the Project panel, if it's open. With "Stack Project and Functions" on and both open, they're drawn
    /// together here instead, in one strip, which is why this takes what the Functions panel needs too.
    pub fn show_project(&mut self, ui: &mut Ui, project: Option<&crate::project::Project>, active: Option<&Path>, doc: &DocView<'_>, functions_actions: &mut Vec<Action>) -> Vec<crate::project::PanelAction> {
        let mut actions = Vec::new();
        if self.project && self.functions && self.stacked {
            self.show_stack(ui, project, active, doc, functions_actions, &mut actions);
        } else if self.project {
            let mut open = true;
            let state = &mut self.project_panel;
            let mut gear = false;
            dock_with_gear(ui, false, "project-panel", "Project", 220.0, &mut open, project.map(|_| &mut gear), Some(&mut self.stacked), |ui| actions = crate::project::panel(ui, state, project, active));
            if gear {
                actions.push(crate::project::PanelAction::Settings);
            }
            self.project = open;
        }
        actions
    }

    /// Where the divider between Project and Functions is, as Project's share of the strip's height.
    pub fn stack_share(&self) -> f32 {
        self.stack_share.filter(|share| share.is_finite()).unwrap_or(0.5).clamp(0.0, 1.0)
    }

    /// Project on top and Functions underneath in one dock, with a divider to drag between them.
    fn show_stack(&mut self, ui: &mut Ui, project: Option<&crate::project::Project>, active: Option<&Path>, doc: &DocView<'_>, functions_actions: &mut Vec<Action>, actions: &mut Vec<crate::project::PanelAction>) {
        if HIDING.get() && !SHOWING.get()[0] {
            let mut tucked = TUCKED.get();
            tucked[0] = true;
            TUCKED.set(tucked);
            return;
        }
        let (mut project_open, mut functions_open, mut gear) = (true, true, false);
        let mut share = self.stack_share();
        let Self { project_panel, functions_panel: functions_state, stacked, .. } = self;
        let shown = Panel::left("stack-panel")
            .default_size(220.0)
            .size_range(90.0..=900.0)
            .resizable(true)
            .frame(egui::Frame::new().fill(theme::window()).inner_margin(egui::Margin::symmetric(3, 2)))
            .show(ui, |ui| {
                let whole = ui.available_rect_before_wrap();
                let (top, bottom) = stack_split((whole.height() - DIVIDER).max(0.0), share);
                let top_rect = egui::Rect::from_min_size(whole.min, vec2(whole.width(), top));
                let divider = egui::Rect::from_min_size(egui::pos2(whole.min.x, top_rect.max.y), vec2(whole.width(), DIVIDER));
                let bottom_rect = egui::Rect::from_min_size(egui::pos2(whole.min.x, divider.max.y), vec2(whole.width(), bottom));
                // One picture over the whole strip, or one behind each panel.
                let backdrops = BACKDROPS.with(|p| p.borrow().clone());
                if backdrops.both.is_some() {
                    paint_picture(ui, whole.expand2(FRAME_MARGIN), backdrops.both.as_ref());
                } else {
                    paint_picture(ui, top_rect.expand2(FRAME_MARGIN), backdrops.project.as_ref());
                    paint_picture(ui, bottom_rect.expand2(FRAME_MARGIN), backdrops.functions.as_ref());
                }
                ui.scope_builder(egui::UiBuilder::new().max_rect(top_rect), |ui| {
                    ui.set_clip_rect(top_rect.intersect(ui.clip_rect()));
                    title_row(ui, "Project", &mut project_open, project.map(|_| &mut gear), Some(&mut *stacked));
                    ui.add_space(2.0);
                    *actions = crate::project::panel(ui, project_panel, project, active);
                });
                let response = ui.interact(divider, ui.scope_id().with("stack-divider"), Sense::drag());
                if response.hovered() || response.dragged() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
                }
                let line = if response.hovered() || response.dragged() { theme::accent() } else { theme::text_dim().gamma_multiply(0.4) };
                ui.painter().hline(divider.x_range(), divider.center().y, egui::Stroke::new(1.0, line));
                if response.dragged() && top + bottom > 0.0 {
                    share = ((top + response.drag_delta().y) / (top + bottom)).clamp(0.0, 1.0);
                }
                ui.scope_builder(egui::UiBuilder::new().max_rect(bottom_rect), |ui| {
                    ui.set_clip_rect(bottom_rect.intersect(ui.clip_rect()));
                    title_row(ui, "Functions", &mut functions_open, None, Some(&mut *stacked));
                    ui.add_space(2.0);
                    functions_panel(ui, functions_state, doc, functions_actions);
                });
            });
        note_reach(false, shown.response.rect);
        if gear {
            actions.push(crate::project::PanelAction::Settings);
        }
        self.stack_share = Some(share);
        self.project = project_open;
        self.functions = functions_open;
    }

    /// Draws the picture of a file's earlier states, if it's open.
    pub fn show_history(&mut self, ui: &mut Ui, rows: &[crate::undo_tree::Row], hex: bool) -> Vec<HistoryAction> {
        let mut actions = Vec::new();
        if self.history {
            let mut open = true;
            dock(ui, false, "history-panel", "Edit history", 300.0, &mut open, |ui| history_panel(ui, rows, hex, &mut actions));
            self.history = open;
        }
        actions
    }

    /// Draws the Macros and Scripts panels, if they're open.
    pub fn show_library(&mut self, ui: &mut Ui, library: &mut crate::scripting::Library) -> Vec<crate::scripting::LibraryAction> {
        use crate::scripting::{self, Kind};
        let mut actions = Vec::new();
        if self.macros || self.scripts {
            library.refresh_if_stale();
        }
        if self.macros {
            let mut open = true;
            let state = &mut self.macros_panel;
            dock(ui, false, "macros-panel", "Macros", 220.0, &mut open, |ui| scripting::panel(ui, Kind::Macro, state, library, &mut actions));
            self.macros = open;
        }
        if self.scripts {
            let mut open = true;
            let state = &mut self.scripts_panel;
            dock(ui, false, "scripts-panel", "Scripts", 220.0, &mut open, |ui| scripting::panel(ui, Kind::Script, state, library, &mut actions));
            self.scripts = open;
        }
        actions
    }

    /// Draws every open panel except the JSON manager, which needs the text to edit and so is drawn by the window
    /// (`show_json`) between the two halves. (The window calls the halves itself; this is for the tests.)
    #[cfg(test)]
    pub fn show(&mut self, ui: &mut Ui, doc: &DocView<'_>, tabs: &[TabInfo], active: usize, actions: &mut Vec<Action>) {
        self.show_outer(ui, doc, tabs, active, actions);
        self.show_inner(ui, doc, tabs, active, actions);
    }

    /// The panels on the right that go outside the JSON manager.
    pub fn show_outer(&mut self, ui: &mut Ui, doc: &DocView<'_>, tabs: &[TabInfo], active: usize, actions: &mut Vec<Action>) {
        // First widths in the same proportions as the original, leaving the text room however many are open.
        let whole = ui.available_width();
        let squeeze = (0.56 / (self.right_count() as f32 * 0.112).max(0.56)).min(1.0);
        let share = |part: f32, least: f32, most: f32| (whole * part * squeeze).clamp(least, most);
        let (props_width, tree_width, ascii_width, plain_width) =
            (share(0.13, 215.0, 300.0), share(0.107, 120.0, 260.0), share(0.107, 200.0, 280.0), share(0.105, 110.0, 240.0));
        self.widths = (props_width, tree_width, ascii_width, plain_width);
        if self.structure {
            let mut open = true;
            let panel = &mut self.structure_panel;
            dock(ui, true, "structure-panel", "Structure", ascii_width.max(330.0), &mut open, |ui| panel.draw(ui, doc, actions));
            self.structure = open;
        }
        if self.inspector {
            let mut open = true;
            dock(ui, true, "inspector-panel", "Value inspector", ascii_width.max(250.0), &mut open, |ui| inspector_panel(ui, doc, actions));
            self.inspector = open;
        }
        if self.strings {
            let mut open = true;
            let state = &mut self.strings_panel;
            dock(ui, true, "strings-panel", "String explorer", ascii_width.max(240.0), &mut open, |ui| crate::strings_explorer::panel(ui, state, doc, actions));
            self.strings = open;
        }
        if self.encoding_preview {
            let mut open = true;
            dock(ui, true, "encoding-panel", "Encoding Preview", plain_width, &mut open, |ui| encoding_panel(ui, doc));
            self.encoding_preview = open;
        }
        if self.tag_lists {
            let mut open = true;
            let state = &mut self.tag_lists_panel;
            let root = self.tag_lists_root.as_deref();
            dock(ui, true, "tag-lists-panel", "Tag lists", ascii_width.max(230.0), &mut open, |ui| crate::tag_lists::panel(ui, state, doc, root, actions));
            self.tag_lists = open;
        }
        if self.clipboard_history {
            self.poll_clipboard(ui);
            let mut open = true;
            let items = &mut self.clip_items;
            dock(ui, true, "clipboard-panel", "Clipboard History", plain_width, &mut open, |ui| clipboard_panel(ui, items, actions));
            self.clipboard_history = open;
        }
        if self.ascii_table && self.control_sequences {
            let mut open = true;
            let table = &mut self.table;
            dock(ui, true, "sequences-panel", "Control sequences", plain_width.max(170.0), &mut open, |ui| char_table::sequences_panel(ui, table, doc, actions));
            self.control_sequences = open;
        }
        if self.ascii_table {
            let mut open = true;
            let table = &mut self.table;
            let sequences = &mut self.control_sequences;
            dock(ui, true, "ascii-panel", "Character table", ascii_width, &mut open, |ui| char_table::panel(ui, table, doc, sequences, actions));
            self.ascii_table = open;
        }
        if self.xml_manager {
            let mut open = true;
            let tree = &mut self.xml;
            dock(ui, true, "xml-panel", "XML manager", tree_width, &mut open, |ui| {
                tree_panel(ui, tree, doc, tabs, active, parse_xml, &['<'], "Attribute", actions);
            });
            self.xml_manager = open;
        }
    }

    /// The JSON manager, drawn with whatever the window puts in it. Gives false when the person closes it.
    pub fn show_json(&mut self, ui: &mut Ui, content: impl FnOnce(&mut Ui)) {
        if !self.json_manager {
            return;
        }
        let mut open = true;
        // The tree has a search box and buttons above it, so it's given more room than the XML manager.
        dock(ui, true, "json-panel", "JSON manager", self.widths.1.max(280.0), &mut open, content);
        self.json_manager = open;
    }

    /// The panels after the JSON manager, going in towards the text, and the ones on the left and bottom.
    pub fn show_inner(&mut self, ui: &mut Ui, doc: &DocView<'_>, tabs: &[TabInfo], active: usize, actions: &mut Vec<Action>) {
        let (props_width, _tree_width, _ascii_width, _plain_width) = self.widths;
        if self.file_properties {
            let mut open = true;
            let properties = &mut self.properties;
            dock(ui, true, "properties-panel", "File properties", props_width, &mut open, |ui| properties_panel(ui, properties, doc, actions));
            self.file_properties = open;
        }

        if self.file_explorer {
            let mut open = true;
            let explorer = &mut self.explorer;
            dock(ui, false, "explorer-panel", "File explorer", 220.0, &mut open, |ui| explorer_panel(ui, explorer, doc, actions));
            self.file_explorer = open;
        }
        if self.open_files {
            let mut open = true;
            dock(ui, false, "open-files-panel", "Open files", 180.0, &mut open, |ui| open_files_panel(ui, tabs, active, actions));
            self.open_files = open;
        }
        if self.file_lists {
            let mut open = true;
            let recent = &mut self.recent;
            dock(ui, false, "file-lists-panel", "File lists", 220.0, &mut open, |ui| file_lists_panel(ui, recent, actions));
            self.file_lists = open;
        }
        if self.bookmarks {
            let mut open = true;
            dock(ui, false, "bookmarks-panel", "Bookmarks", 220.0, &mut open, |ui| bookmarks_panel(ui, doc, actions));
            self.bookmarks = open;
        }
        if self.functions && !(self.stacked && self.project) {
            let mut open = true;
            let panel = &mut self.functions_panel;
            dock_with_gear(ui, false, "functions-panel", "Functions", 220.0, &mut open, None, Some(&mut self.stacked), |ui| functions_panel(ui, panel, doc, actions));
            self.functions = open;
        }
        if self.tags {
            let mut open = true;
            let (panel, custom) = (&mut self.tags_panel, &mut self.custom_tags);
            dock(ui, false, "tags-panel", "Tags", 200.0, &mut open, |ui| tags_panel(ui, panel, custom, actions));
            self.tags = open;
        }
    }

    fn poll_clipboard(&mut self, ui: &Ui) {
        let now = ui.input(|i| i.time);
        ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(CLIPBOARD_POLL_SECONDS));
        if now - self.clip_last_poll < CLIPBOARD_POLL_SECONDS && self.clip_last_poll != 0.0 {
            return;
        }
        self.clip_last_poll = now.max(0.001);
        if let Ok(text) = arboard::Clipboard::new().and_then(|mut c| c.get_text()) {
            remember_clip(&mut self.clip_items, text);
        }
    }
}

/// Adds to the history, newest first, without repeats. Nothing here is ever saved to disk.
fn remember_clip(items: &mut Vec<String>, text: String) {
    if text.is_empty() || text.len() > MAX_CLIPBOARD_ITEM_BYTES || items.first() == Some(&text) {
        return;
    }
    items.retain(|item| *item != text);
    items.insert(0, text);
    items.truncate(MAX_CLIPBOARD_ITEMS);
}

thread_local! {
    /// The backdrop each side panel is drawn with this frame: the project's own pictures, else the theme's.
    static BACKDROPS: std::cell::RefCell<crate::panel_backdrops::Resolved> = std::cell::RefCell::new(Default::default());
    /// Panels that hide themselves: whether they do, whether each side's are showing now (left, right), and how far
    /// in each side's panels reached when they were last drawn.
    static HIDING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static SHOWING: std::cell::Cell<[bool; 2]> = const { std::cell::Cell::new([false; 2]) };
    static REACH: std::cell::Cell<[f32; 2]> = const { std::cell::Cell::new([0.0; 2]) };
    static TUCKED: std::cell::Cell<[bool; 2]> = const { std::cell::Cell::new([false; 2]) };
}

/// How near the window's edge the pointer has to come to bring hidden panels out.
const EDGE: f32 = 6.0;

/// Works out, once a frame before the panels are drawn, whether each side's hidden panels are showing: while the
/// pointer is at that edge or over them, or something in them is being typed in.
pub fn reveal_sides(ctx: &egui::Context, hiding: bool) {
    HIDING.set(hiding);
    let [was_left, was_right] = SHOWING.get();
    let [reach_left, reach_right] = REACH.get();
    let screen = ctx.content_rect();
    let pointer = ctx.input(|i| i.pointer.latest_pos());
    // Where the widget with the keyboard is, so a panel being typed in stays out.
    let focused = ctx.memory(|m| m.focused()).and_then(|id| ctx.read_response(id)).map(|r| r.rect.center().x);
    let left = pointer.is_some_and(|p| p.x <= screen.min.x + EDGE);
    let right = pointer.is_some_and(|p| p.x >= screen.max.x - EDGE);
    let in_left = pointer.is_some_and(|p| p.x <= reach_left + EDGE) || focused.is_some_and(|x| x <= reach_left);
    let in_right = reach_right > 0.0 && (pointer.is_some_and(|p| p.x >= reach_right - EDGE) || focused.is_some_and(|x| x >= reach_right));
    let side = |was: bool, at_edge: bool, inside: bool| at_edge || (was && (inside || ctx.dragged_id().is_some()));
    SHOWING.set([side(was_left, left, in_left), side(was_right, right, in_right)]);
    REACH.set([0.0, 0.0]);
    TUCKED.set([false, false]);
}

/// Whether each side's panels were drawn in the last frame, and whether any were tucked away instead.
#[cfg(test)]
pub fn sides_drawn() -> ([bool; 2], [bool; 2]) {
    let reach = REACH.get();
    ([reach[0] > 0.0, reach[1] > 0.0], TUCKED.get())
}

/// After the panels: a thin strip at each edge where panels are tucked away, so it's clear where they went.
pub fn mark_tucked(ctx: &egui::Context) {
    let screen = ctx.content_rect();
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("tucked-panels")));
    let [left, right] = TUCKED.get();
    if left {
        painter.rect_filled(egui::Rect::from_min_max(screen.min, egui::pos2(screen.min.x + 3.0, screen.max.y)), 0.0, theme::accent().gamma_multiply(0.6));
    }
    if right {
        painter.rect_filled(egui::Rect::from_min_max(egui::pos2(screen.max.x - 3.0, screen.min.y), screen.max), 0.0, theme::accent().gamma_multiply(0.6));
    }
}

/// A docked panel with a title row and a close button.
/// A panel docked at the right, for panels kept elsewhere (the Python and R console).
pub fn dock_right(ui: &mut Ui, id: &'static str, title: &str, width: f32, open: &mut bool, content: impl FnOnce(&mut Ui)) {
    dock(ui, true, id, title, width, open, content);
}

pub(crate) fn dock(ui: &mut Ui, right: bool, id: &'static str, title: &str, width: f32, open: &mut bool, content: impl FnOnce(&mut Ui)) {
    dock_with_gear(ui, right, id, title, width, open, None, None, content);
}

/// Says which backdrop each side panel gets in this frame (see `panel_backdrops::resolve`), before the panels are drawn.
/// The panels' pictures are let go of when none has one.
pub fn set_backdrops(resolved: crate::panel_backdrops::Resolved) {
    if resolved.is_empty() {
        crate::backdrop::release_panels();
    }
    BACKDROPS.with(|b| *b.borrow_mut() = resolved);
}

/// Paints a panel's picture or gradient behind its contents, over `rect` (the whole panel), if it has one.
fn paint_picture(ui: &Ui, rect: Rect, backdrop: Option<&crate::backdrop::Backdrop>) {
    if let Some(backdrop) = backdrop {
        crate::backdrop::paint_panel(ui, rect, backdrop, theme::window(), theme::text());
    }
}

/// The room a panel's frame takes round what's inside it, which its picture covers too.
const FRAME_MARGIN: egui::Vec2 = vec2(3.0, 2.0);

/// A docked panel with a small gear button beside its close button, for the panel's settings: it sets `gear`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn dock_with_gear(ui: &mut Ui, right: bool, id: &'static str, title: &str, width: f32, open: &mut bool, gear: Option<&mut bool>, stack: Option<&mut bool>, content: impl FnOnce(&mut Ui)) {
    let side = usize::from(right);
    if HIDING.get() && !SHOWING.get()[side] {
        let mut tucked = TUCKED.get();
        tucked[side] = true;
        TUCKED.set(tucked);
        return;
    }
    let panel = if right { Panel::right(id) } else { Panel::left(id) };
    let shown = panel
        .default_size(width)
        .size_range(90.0..=900.0)
        .resizable(true)
        .frame(egui::Frame::new().fill(theme::window()).inner_margin(egui::Margin::symmetric(3, 2)))
        .show(ui, |ui| {
            let backdrop = BACKDROPS.with(|p| p.borrow().for_panel(crate::panel_backdrops::Which::of_dock(id)).cloned());
            paint_picture(ui, ui.max_rect().expand2(FRAME_MARGIN), backdrop.as_ref());
            title_row(ui, title, open, gear, stack);
            ui.add_space(2.0);
            content(ui);
        });
    note_reach(right, shown.response.rect);
}

/// Notes how far in this side's panels reach, so the pointer can move over them without their going.
fn note_reach(right: bool, rect: egui::Rect) {
    let side = usize::from(right);
    let mut reach = REACH.get();
    reach[side] = if right { if reach[side] == 0.0 { rect.min.x } else { reach[side].min(rect.min.x) } } else { reach[side].max(rect.max.x) };
    REACH.set(reach);
}

/// A panel's title with its close button, and a gear if it has settings. A right-click on the title offers to stack
/// Project and Functions (or unstack them), when `stack` is given.
fn title_row(ui: &mut Ui, title: &str, open: &mut bool, mut gear: Option<&mut bool>, stack: Option<&mut bool>) {
    ui.horizontal(|ui| {
        let label = ui.add(egui::Label::new(RichText::new(crate::i18n::tr(title)).color(theme::text()).size(12.5)).sense(Sense::click()));
        if let Some(stack) = stack {
            crate::fit::context_menu(&label, |ui| {
                if ui.checkbox(stack, crate::i18n::tr("Stack Project and Functions")).clicked() {
                    ui.close();
                }
            });
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if crate::access::called(ui.add(egui::Button::new(RichText::new(crate::i18n::tr("\u{D7}")).color(theme::text_dim())).frame(false)), "Close").on_hover_text(crate::i18n::tr("Close")).clicked() {
                *open = false;
            }
            if let Some(gear) = gear.as_mut()
                && crate::access::called(ui.add(egui::Button::new(RichText::new("\u{2699}").color(theme::text_dim())).frame(false)), "Project settings").on_hover_text(crate::i18n::tr("Project settings")).clicked()
            {
                **gear = true;
            }
        });
    });
}

/// The least height either of the stacked panels keeps, and the divider's thickness.
const STACK_LEAST: f32 = 90.0;
const DIVIDER: f32 = 6.0;

/// The heights of the two stacked panels, from the height they share (without the divider) and the top one's share
/// of it. Neither goes below its least height; if there's no room for both, they split what there is evenly.
pub fn stack_split(total: f32, share: f32) -> (f32, f32) {
    let total = if total.is_finite() { total.max(0.0) } else { 0.0 };
    if total < STACK_LEAST * 2.0 {
        return (total / 2.0, total / 2.0);
    }
    let share = if share.is_finite() { share } else { 0.5 };
    let top = (total * share).clamp(STACK_LEAST, total - STACK_LEAST);
    (top, total - top)
}


fn heading_label(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).color(theme::text_dim()).size(12.5));
}

fn readable_size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    let v = bytes as f64;
    let short = if v >= KB * KB * KB {
        format!("{:.2} GB", v / (KB * KB * KB))
    } else if v >= KB * KB {
        format!("{:.1} MB", v / (KB * KB))
    } else if v >= KB {
        format!("{:.1} KB", v / KB)
    } else {
        return format!("{bytes} bytes");
    };
    format!("{short} ({} bytes)", grouped(bytes))
}

fn grouped(value: u64) -> String {
    let digits = value.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

// ---------- File properties ----------

#[derive(Default, Clone)]
struct Stats {
    counts: Counts,
    current_size: Option<u64>,
    /// Lines that are code, not comment or space, for a language whose comments are known.
    code_lines: Option<u64>,
}

/// Who owns a file and what opens it, found in the background since asking the system can take a moment.
type Owners = Arc<Mutex<Option<(Option<String>, Option<String>)>>>;

#[derive(Default)]
struct Properties {
    key: (u64, u64),
    stats: Option<Stats>,
    last_update: f64,
    checksum_path: Option<PathBuf>,
    checksum: Option<Arc<Mutex<Option<String>>>>,
    /// An image's picture on the graphics card, for the place it came from; None if it couldn't be decoded.
    picture: Option<(String, Option<egui::TextureHandle>)>,
    /// What a music module says about itself, for the document and version it was read from.
    module: Option<((u64, u64, bool), Vec<crate::media::InfoSection>)>,
    /// The owner and the program it opens with, for this path.
    owners: Option<(PathBuf, Owners)>,
    /// A picture file's details and thumbnail, for the path and the size and time it had when they were read.
    details: Option<PictureDetails>,
    /// The notes kept beside the file in front (see `disk_notes`).
    notes: crate::disk_notes::Editor,
}

struct PictureDetails {
    path: PathBuf,
    stamp: (u64, Option<std::time::SystemTime>),
    details: Option<crate::image_view::ImageDetails>,
    thumb: Option<egui::TextureHandle>,
    /// The picture as decoded, kept while its details are still being made, to turn it the right way up.
    unturned: Option<crate::pictures::Picture>,
}

/// What another kind of file says about itself (sound, a module, an animation, a disk image, an archive), from
/// `file_kinds`, read again when the file changes; nothing is shown for a kind it doesn't know.
fn kind_details(ui: &mut Ui, p: &mut Properties, path: &Path, name: &str, actions: &mut Vec<Action>) {
    fill_kind_details(p, path, name);
    if let Some(details) = p.details.as_mut().and_then(|d| d.details.as_mut()) {
        for act in details.draw(ui, "properties-details") {
            actions.push(Action::ImageDetails(act));
        }
    }
}

/// Reads the kind's report into `p.details` if it isn't there for this file as it is now.
fn fill_kind_details(p: &mut Properties, path: &Path, name: &str) {
    let meta = std::fs::metadata(path).ok();
    let stamp = (meta.as_ref().map_or(0, std::fs::Metadata::len), meta.as_ref().and_then(|m| m.modified().ok()));
    if p.details.as_ref().is_none_or(|d| d.path != path || d.stamp != stamp) {
        let details = if crate::ffmpeg::is_video_name(name) {
            // FFmpeg is asked, which takes a moment.
            let path = path.to_path_buf();
            Some(crate::image_view::ImageDetails::start_with(move || crate::ffmpeg::report(&path)))
        } else {
            crate::file_kinds::report(path, name).map(crate::image_view::ImageDetails::from_report)
        };
        p.details = Some(PictureDetails { path: path.to_path_buf(), stamp, details, thumb: None, unturned: None });
    }
}

/// A picture file's thumbnail and everything it says about itself, read again when the file changes.
fn picture_details(ui: &mut Ui, p: &mut Properties, path: &Path, name: &str, actions: &mut Vec<Action>) {
    let meta = std::fs::metadata(path).ok();
    let stamp = (meta.as_ref().map_or(0, std::fs::Metadata::len), meta.as_ref().and_then(|m| m.modified().ok()));
    if p.details.as_ref().is_none_or(|d| d.path != path || d.stamp != stamp) {
        let mut loaded = PictureDetails { path: path.to_path_buf(), stamp, details: None, thumb: None, unturned: None };
        if stamp.0 as usize <= crate::image_view::MOST_BYTES
            && let Ok(bytes) = std::fs::read(path)
        {
            let picture = crate::pictures::detect(name, &bytes).and_then(|f| crate::pictures::decode_named(f, name, &bytes).ok());
            let mut details = crate::image_view::ImageDetails::new_for(name, bytes, picture.as_ref().map(|pic| &pic.rgba[..]));
            // A big file's details come later; its thumbnail is turned the right way up then.
            if details.is_loading() {
                loaded.unturned.clone_from(&picture);
            }
            let picture = picture.map(|pic| match details.report.orientation {
                Some(o) if o > 1 => crate::image_strip::orient(&pic, o),
                _ => pic,
            });
            loaded.thumb = picture.map(|pic| ui.ctx().load_texture("properties-thumb", egui::ColorImage::from_rgba_unmultiplied([pic.width, pic.height], &pic.rgba), egui::TextureOptions::LINEAR));
            details.status = None;
            loaded.details = Some(details);
        }
        p.details = Some(loaded);
    }
    let Some(loaded) = &mut p.details else { return };
    if let Some(details) = &mut loaded.details
        && details.poll()
        && let Some(o) = details.report.orientation.filter(|o| *o > 1)
        && let Some(pic) = loaded.unturned.take()
    {
        let pic = crate::image_strip::orient(&pic, o);
        loaded.thumb = Some(ui.ctx().load_texture("properties-thumb", egui::ColorImage::from_rgba_unmultiplied([pic.width, pic.height], &pic.rgba), egui::TextureOptions::LINEAR));
    }
    if let Some(tex) = &loaded.thumb {
        let size = tex.size_vec2();
        let scale = ((ui.available_width() - 8.0) / size.x).min(200.0 / size.y).min(4.0);
        let scale = if scale >= 1.0 { scale.floor() } else { scale };
        ui.add(egui::Image::new(tex).fit_to_exact_size(size * scale));
    }
    if let Some(details) = &mut loaded.details {
        details.badge(ui);
        for act in details.draw(ui, "properties-details") {
            actions.push(Action::ImageDetails(act));
        }
    }
}

/// A music module's or sound file's sections for File properties, read again only when the file changes.
/// The older sections for music and sound files, and a crunched Amiga file's. `has_report`: the file's kind already
/// has its Details from `file_kinds` (sound, modules, SID, ST music), so only the cruncher's section is made here.
fn module_sections<'a>(cache: &'a mut Option<((u64, u64, bool), Vec<crate::media::InfoSection>)>, key: (u64, u64), has_report: bool, doc: &DocView<'_>) -> &'a [crate::media::InfoSection] {
    let key = (key.0, key.1, has_report);
    if cache.as_ref().is_none_or(|(k, _)| *k != key) {
        let named = crate::protracker::named_as_module(&doc.name);
        let st = doc.hex_mode && doc.hex.len() <= 64 << 20 && crate::st_music::recognised(&doc.hex.read(0, 64), &doc.name);
        let sections = if has_report {
            Vec::new()
        } else if doc.hex_mode && crate::sid::looks_like(&doc.hex.read(0, 0x7C)) && doc.hex.len() <= 1 << 20 {
            crate::sid::read(&doc.hex.read(0, doc.hex.len())).map(|t| t.sections()).unwrap_or_default()
        } else if st {
            crate::st_music::read(&doc.hex.read(0, doc.hex.len()), &doc.name).map(|m| m.sections()).unwrap_or_default()
        } else if doc.hex_mode && (crate::tracker::pc_format(&doc.hex.read(0, 64)).is_some() || crate::midi_file::looks_like(&doc.hex.read(0, 16))) && doc.hex.len() <= 256 << 20 {
            crate::tracker::load(&doc.hex.read(0, doc.hex.len()), &doc.name).map(|m| m.sections()).unwrap_or_default()
        } else if doc.hex_mode && crate::sound::recognised(&doc.hex.read(0, 64), &doc.name) && doc.hex.len() <= 512 << 20 {
            crate::sound::info(&doc.hex.read(0, doc.hex.len()), &doc.name).map(|i| i.sections()).unwrap_or_default()
        } else if doc.hex_mode && (named || crate::protracker::has_module_tag(&doc.hex.read(0, 1084))) && doc.hex.len() <= 64 << 20 {
            crate::protracker::read(&doc.hex.read(0, doc.hex.len()), &doc.name).map(|m| m.sections()).unwrap_or_default()
        } else if !doc.hex_mode && named && !doc.text.is_disk_backed() {
            doc.text.encode(doc.format, codec::Lossy::Omit).ok().and_then(|bytes| crate::protracker::read(&bytes, &doc.name).ok()).map(|m| m.sections()).unwrap_or_default()
        } else {
            Vec::new()
        };
        // An Amiga file crunched with PowerPacker, Imploder, StoneCracker, CrunchMania or ByteKiller says so.
        let mut sections = sections;
        if doc.hex_mode && doc.hex.len() <= crate::amiga_crunch::MOST && crate::amiga_crunch::worth_reading(&doc.hex.read(0, 12), doc.hex.len() as u64) {
            sections.extend(crate::amiga_crunch::sections(&doc.hex.read(0, doc.hex.len())));
        }
        *cache = Some((key, sections));
    }
    cache.as_ref().map_or(&[], |(_, sections)| sections.as_slice())
}

fn compute_stats(doc: &DocView<'_>) -> Stats {
    if doc.hex_mode {
        return Stats { current_size: Some(doc.hex.len() as u64), ..Stats::default() };
    }
    if doc.text.is_disk_backed() {
        let counts = Counts { lines: doc.text.line_count() as u64, ..Counts::default() };
        return Stats { counts, current_size: None, code_lines: None };
    }
    let lines = doc.text.all_lines();
    Stats {
        counts: count_lines(&lines, doc.text.insert_eol().char_count()),
        current_size: doc.text.encode(doc.format, codec::Lossy::Refuse).ok().map(|b| b.len() as u64),
        code_lines: crate::tools::comment_marks(&doc.language).map(|marks| crate::file_info::lines_of_code(&lines, &marks)),
    }
}

pub fn format_time(time: std::io::Result<std::time::SystemTime>) -> String {
    match time {
        Ok(time) => chrono::DateTime::<chrono::Local>::from(time).format("%d/%m/%Y %H:%M:%S").to_string(),
        Err(_) => crate::i18n::tr("Not available").into(),
    }
}

#[cfg(not(windows))]
fn attribute_names(meta: &std::fs::Metadata) -> String {
    use std::os::unix::fs::PermissionsExt;
    let mode = meta.permissions().mode();
    let flags: String = [(0o400, 'r'), (0o200, 'w'), (0o100, 'x'), (0o040, 'r'), (0o020, 'w'), (0o010, 'x'), (0o004, 'r'), (0o002, 'w'), (0o001, 'x')].iter().map(|(bit, c)| if mode & bit != 0 { *c } else { '-' }).collect();
    format!("{flags} ({:o})", mode & 0o7777)
}

#[cfg(windows)]
fn attribute_names(meta: &std::fs::Metadata) -> String {
    use std::os::windows::fs::MetadataExt;
    let bits = meta.file_attributes();
    let names: Vec<&str> = [(0x1, "Read-only"), (0x2, "Hidden"), (0x4, "System"), (0x20, "Archive"), (0x800, "Compressed"), (0x4000, "Encrypted")]
        .iter()
        .filter(|(bit, _)| bits & bit != 0)
        .map(|(_, name)| *name)
        .collect();
    if names.is_empty() { "Normal".into() } else { names.join(", ") }
}

fn line_terminator_name(doc: &DocView<'_>) -> String {
    let counts = doc.text.eol_counts();
    if counts.is_mixed() {
        return format!("Mixed: {}", counts.describe());
    }
    match doc.text.insert_eol() {
        Eol::CrLf => crate::i18n::tr("DOS (CR/LF)").to_string(),
        Eol::Lf => crate::i18n::tr("Unix (LF)").to_string(),
        Eol::Cr => crate::i18n::tr("Mac (CR)").to_string(),
        Eol::Atascii => crate::i18n::tr("ATASCII EOL (0x9B)").to_string(),
        Eol::Nl => crate::i18n::tr("EBCDIC (NL, 0x15)").to_string(),
        Eol::None => doc.format.newline.name(),
    }
}

fn bom_text(format: &TextFormat) -> String {
    match format.charset.bom().filter(|_| format.has_bom) {
        Some(mark) => hex_text(mark.iter().copied()),
        None => "None".to_string(),
    }
}

fn properties_panel(ui: &mut Ui, p: &mut Properties, doc: &DocView<'_>, actions: &mut Vec<Action>) {
    if doc.no_file {
        ui.label(RichText::new(crate::i18n::tr("No file open")).color(theme::text_dim()));
        return;
    }
    let key = (doc.id, doc.version());
    let now = ui.input(|i| i.time);
    if p.stats.is_none() || p.key != key {
        if p.stats.is_none() || p.key.0 != doc.id || now - p.last_update >= REFRESH_SECONDS {
            p.stats = Some(compute_stats(doc));
            p.key = key;
            p.last_update = now;
        } else {
            ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(REFRESH_SECONDS));
        }
    }
    let stats = p.stats.clone().unwrap_or_default();
    let meta = doc.path.and_then(|path| std::fs::metadata(path).ok());
    let mut rows_for_copy: Vec<(String, String)> = Vec::new();

    let height = ui.available_height() - 26.0;
    egui::ScrollArea::both().id_salt("properties-scroll").auto_shrink([false, false]).max_height(height.max(40.0)).show(ui, |ui| {
        section(ui, "Information", "properties-info", |ui| {
            let mut row = |ui: &mut Ui, label: &str, value: String| property_row(ui, label, &value, &mut rows_for_copy);
            row(ui, "Path:", doc.path.map_or_else(|| crate::i18n::tr("Not saved yet").to_string(), |path| path.display().to_string()));
            row(ui, "Size (saved):", meta.as_ref().map_or_else(|| crate::i18n::tr("Not saved yet").to_string(), |m| readable_size(m.len())));
            if doc.image.is_none() {
                row(ui, "Size (current):", stats.current_size.map_or_else(|| crate::i18n::tr("Not counted in a file this large").to_string(), readable_size));
            }
            if let Some(m) = &meta {
                row(ui, "Date created:", format_time(m.created()));
                row(ui, "Date modified:", format_time(m.modified()));
                row(ui, "Date accessed:", format_time(m.accessed()));
                row(ui, "Attributes:", attribute_names(m));
            }
            if let Some(path) = doc.path {
                let (owner, program) = owner_and_program(ui, &mut p.owners, path);
                for (label, value) in [("Owner:", owner), ("Opens with:", program)] {
                    match value {
                        Some(Some(value)) => row(ui, label, value),
                        Some(None) => {}
                        None => {
                            property_cells(ui, label, |ui| {
                                ui.spinner();
                            });
                        }
                    }
                }
            }
        });
        // Notes kept beside any saved file (hook: disk_notes).
        if let Some(path) = doc.path.filter(|path| !crate::disk_notes::is_notes_file(path)) {
            section(ui, "Notes", "properties-notes", |ui| crate::disk_notes::draw(ui, &mut p.notes, path));
        }
        if let Some(image) = &doc.image {
            image_sections(ui, &mut p.picture, image, &mut rows_for_copy);
        } else {
            // The kind's Details are made first, so the older sections know whether they're needed.
            let has_report = match doc.path {
                Some(path) if !crate::image_view::is_picture_name(&doc.name) => {
                    fill_kind_details(p, path, &doc.name);
                    p.details.as_ref().is_some_and(|d| d.details.is_some())
                }
                _ => false,
            };
            for info in module_sections(&mut p.module, key, has_report, doc) {
                section(ui, &info.title, &format!("properties-module-{}", info.title), |ui| {
                    for (label, value) in &info.rows {
                        if label.is_empty() {
                            ui.add(egui::Label::new(RichText::new(value).size(12.5)).wrap());
                            rows_for_copy.push((format!("{}:", info.title), value.clone()));
                        } else {
                            property_row(ui, &format!("{label}:"), value, &mut rows_for_copy);
                        }
                    }
                });
            }
        }
        if doc.image.is_none() {
        section(ui, "Contents", "properties-contents", |ui| {
            let mut row = |ui: &mut Ui, label: &str, value: String| property_row(ui, label, &value, &mut rows_for_copy);
            if doc.hex_mode {
                row(ui, "Content type:", "Binary".into());
            } else {
                row(ui, "Encoding:", doc.format.encoding_name());
                if matches!(doc.format.certainty, codec::Certainty::Suggested | codec::Certainty::Remembered) {
                    row(ui, "Encoding is:", doc.format.certainty.describe().into());
                }
                row(ui, "BOM (if applicable):", bom_text(doc.format));
                row(ui, "Content type:", "Text".into());
                row(ui, "Line terminators:", line_terminator_name(doc));
                if doc.format.display != codec::Display::Plain {
                    row(ui, "Display profile:", doc.format.display.name().into());
                }
                row(ui, "Syntax highlighting:", doc.language.clone());
            }
        });
        }
        // A picture's details; any other kind's (a disk image or archive in a browser tab too, below the
        // browser's own sections), from `file_kinds`.
        if let Some(path) = doc.path {
            if doc.image.is_none() && crate::image_view::is_picture_name(&doc.name) {
                picture_details(ui, p, path, &doc.name, actions);
            } else {
                kind_details(ui, p, path, &doc.name, actions);
            }
        }
        checksum_row(ui, p, doc, &mut rows_for_copy);
        if !doc.hex_mode && doc.image.is_none() {
            section(ui, "Statistics", "properties-stats", |ui| {
                if doc.text.is_disk_backed() {
                    property_row(ui, "Lines:", &grouped(stats.counts.lines), &mut rows_for_copy);
                    ui.label(RichText::new(crate::i18n::tr("The other counts need the whole file to be read: Word Count does that in the background.")).color(theme::text_faint()).size(12.0));
                    return;
                }
                let counts = &stats.counts;
                property_row(ui, "Characters:", &grouped(counts.characters), &mut rows_for_copy);
                property_row(ui, "Lines:", &grouped(counts.lines), &mut rows_for_copy);
                property_row(ui, "Non-empty lines:", &grouped(counts.non_empty), &mut rows_for_copy);
                if let Some(code) = stats.code_lines {
                    property_row(ui, "Lines of code:", &grouped(code), &mut rows_for_copy);
                }
                property_row(ui, "Average line length:", &grouped(counts.average), &mut rows_for_copy);
                property_cells(ui, "Longest line:", |ui| {
                    ui.horizontal_wrapped(|ui| {
                        let number = counts.longest_line;
                        if ui.link(RichText::new(grouped(number)).size(12.5)).on_hover_text(crate::i18n::tr("Go to this line")).clicked() {
                            actions.push(Action::GoToLine(number.saturating_sub(1) as usize));
                        }
                        ui.label(RichText::new(crate::i18n::tf!("({} chars)", grouped(counts.longest_chars))).size(12.5));
                    });
                });
                rows_for_copy.push((crate::i18n::tr("Longest line:").into(), format!("{} ({} chars)", counts.longest_line, counts.longest_chars)));
                property_row(ui, "Changed lines:", &grouped(doc.text.changed_line_count() as u64), &mut rows_for_copy);
            });
        }
    });
    ui.add_space(2.0);
    if ui.link(RichText::new(crate::i18n::tr("Copy all")).size(12.5)).clicked() {
        let text: Vec<String> = rows_for_copy.iter().map(|(label, value)| format!("{label} {value}")).collect();
        actions.push(Action::CopyText(text.join("\r\n")));
    }
}

/// A disk image or archive's own sections, its picture, and the file chosen in it.
fn image_sections(ui: &mut Ui, picture: &mut Option<(String, Option<egui::TextureHandle>)>, image: &ImageView<'_>, rows: &mut Vec<(String, String)>) {
    if let Some(png) = image.picture {
        if picture.as_ref().is_none_or(|(place, _)| *place != image.place) {
            let texture = decode_png(png).map(|picture| ui.ctx().load_texture("image-picture", picture, egui::TextureOptions::NEAREST));
            *picture = Some((image.place.clone(), texture));
        }
        if let Some((_, Some(texture))) = picture {
            // Small pictures, as packages carry, are shown twice the size, in whole pixels.
            let size = texture.size_vec2();
            let scale = ((ui.available_width() - 8.0) / size.x).clamp(0.25, 2.0);
            let scale = if scale >= 1.0 { scale.floor() } else { scale };
            ui.add(egui::Image::new(&*texture).fit_to_exact_size(size * scale));
        }
    }
    for (index, info) in image.sections.iter().enumerate() {
        section(ui, &info.title, &format!("properties-image-{index}-{}", info.title), |ui| {
            for (label, value) in &info.rows {
                if label.is_empty() {
                    ui.add(egui::Label::new(RichText::new(value).size(12.5)).wrap());
                    rows.push((format!("{}:", info.title), value.clone()));
                } else {
                    property_row(ui, &format!("{label}:"), value, rows);
                }
            }
        });
    }
    if let Some(entry) = image.selected {
        section(ui, "Chosen in it", "properties-image-entry", |ui| {
            property_row(ui, "Name:", &entry.name, rows);
            if !entry.kind.is_empty() {
                property_row(ui, "Type:", &entry.kind, rows);
            }
            if !entry.is_dir {
                property_row(ui, "Size:", &readable_size(entry.size), rows);
            }
            if !entry.detail.is_empty() {
                property_row(ui, "Details:", &entry.detail, rows);
            }
            property_row(ui, "In:", &image.place, rows);
        });
        for (index, info) in image.program.iter().enumerate() {
            section(ui, &info.title, &format!("properties-image-program-{index}-{}", info.title), |ui| {
                for (label, value) in &info.rows {
                    if label.is_empty() {
                        ui.add(egui::Label::new(RichText::new(value).size(12.5)).wrap());
                    } else {
                        property_row(ui, &format!("{label}:"), value, rows);
                    }
                }
            });
        }
    }
}

/// A PNG as egui takes it, whatever kind of PNG it is: palette, grey, with or without transparency.
fn decode_png(png: &[u8]) -> Option<egui::ColorImage> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(png));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    let mut data = vec![0; reader.output_buffer_size()?];
    let frame = reader.next_frame(&mut data).ok()?;
    data.truncate(frame.buffer_size());
    let size = [frame.width as usize, frame.height as usize];
    let rgba: Vec<u8> = match frame.color_type {
        png::ColorType::Rgba => data,
        png::ColorType::Rgb => data.as_chunks::<3>().0.iter().flat_map(|p| [p[0], p[1], p[2], 255]).collect(),
        png::ColorType::GrayscaleAlpha => data.as_chunks::<2>().0.iter().flat_map(|p| [p[0], p[0], p[0], p[1]]).collect(),
        png::ColorType::Grayscale => data.iter().flat_map(|&g| [g, g, g, 255]).collect(),
        png::ColorType::Indexed => return None,
    };
    (rgba.len() == size[0] * size[1] * 4).then(|| egui::ColorImage::from_rgba_unmultiplied(size, &rgba))
}

fn section(ui: &mut Ui, title: &str, id: &str, content: impl FnOnce(&mut Ui)) {
    egui::CollapsingHeader::new(RichText::new(title).strong().size(12.5)).id_salt(id).default_open(true).show(ui, content);
}

/// Width of the labels in File properties, so the values line up in a column.
const LABEL_WIDTH: f32 = 84.0;

/// A label and its value side by side; the value wraps inside its own column.
fn property_cells(ui: &mut Ui, label: &str, value: impl FnOnce(&mut Ui)) {
    ui.horizontal_top(|ui| {
        ui.allocate_ui_with_layout(vec2(LABEL_WIDTH, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.set_width(LABEL_WIDTH);
            ui.add(egui::Label::new(RichText::new(label).color(theme::text_dim()).size(12.5)).wrap());
        });
        // At least this wide, so a narrow panel scrolls rather than stacking one letter per line.
        let width = ui.available_width().max(80.0);
        ui.allocate_ui_with_layout(vec2(width, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.set_width(width);
            value(ui);
        });
    });
}

fn property_row(ui: &mut Ui, label: &str, value: &str, rows: &mut Vec<(String, String)>) {
    property_cells(ui, label, |ui| {
        ui.add(egui::Label::new(RichText::new(value).size(12.5)).wrap());
    });
    rows.push((label.to_string(), value.to_string()));
}

/// The SHA-256 of the saved file, worked out in the background when asked for.
/// The bytes at the hex cursor, read every way the inspector knows.
fn inspector_panel(ui: &mut Ui, doc: &DocView<'_>, actions: &mut Vec<Action>) {
    if doc.no_file || !doc.hex_mode {
        ui.label(RichText::new(crate::i18n::tr("Switch to hex (Ctrl+Shift+Alt+H) to see the bytes at the cursor read as numbers.")).color(theme::text_dim()));
        return;
    }
    let at = doc.hex.caret;
    let bytes = doc.hex.read(at, crate::inspect::MOST_BYTES);
    ui.label(RichText::new(crate::i18n::tf!("At offset {at} (0x{at:X})")).color(theme::text_dim()).size(12.0));
    ui.add_space(4.0);
    let mut copy = Vec::new();
    egui::ScrollArea::vertical().id_salt("inspector-scroll").auto_shrink([false, false]).show(ui, |ui| {
        for reading in crate::inspect::readings(&bytes) {
            property_row(ui, &format!("{}:", reading.label), &reading.value, &mut copy);
        }
    });
    if !copy.is_empty() && ui.link(RichText::new(crate::i18n::tr("Copy all")).size(12.5)).clicked() {
        let text: Vec<String> = copy.iter().map(|(label, value)| format!("{label} {value}")).collect();
        actions.push(Action::CopyText(text.join("\r\n")));
    }
}

/// The owner and the program the file opens with: None for each while they're being found, then Some of what was.
fn owner_and_program(ui: &Ui, cache: &mut Option<(PathBuf, Owners)>, path: &Path) -> (Option<Option<String>>, Option<Option<String>>) {
    if cache.as_ref().is_none_or(|(kept, _)| kept != path) {
        let slot: Owners = Arc::new(Mutex::new(None));
        let (worker, target, ctx) = (slot.clone(), path.to_path_buf(), ui.ctx().clone());
        std::thread::spawn(move || {
            let found = std::panic::catch_unwind(|| (crate::file_info::owner(&target), crate::file_info::opens_with(&target))).unwrap_or((None, None));
            *worker.lock().unwrap() = Some(found);
            ctx.request_repaint();
        });
        *cache = Some((path.to_path_buf(), slot));
    }
    let found = cache.as_ref().and_then(|(_, slot)| slot.lock().unwrap().clone());
    match found {
        Some((owner, program)) => (Some(owner), Some(program)),
        None => (None, None),
    }
}

fn checksum_row(ui: &mut Ui, p: &mut Properties, doc: &DocView<'_>, rows: &mut Vec<(String, String)>) {
    let Some(path) = doc.path else {
        return;
    };
    if p.checksum_path.as_deref() != Some(path) {
        p.checksum_path = Some(path.to_path_buf());
        p.checksum = None;
    }
    property_cells(ui, "SHA-256:", |ui| {
        match &p.checksum {
            None => {
                if ui.link(RichText::new(crate::i18n::tr("Calculate...")).size(12.5)).on_hover_text(crate::i18n::tr("Reads the saved file, however large")).clicked() {
                    let slot = Arc::new(Mutex::new(None));
                    let (worker, target) = (slot.clone(), path.to_path_buf());
                    let ctx = ui.ctx().clone();
                    std::thread::spawn(move || {
                        let attempt = std::panic::catch_unwind(|| sha256_of_file(&target));
                        let result = match attempt {
                            Ok(Ok(value)) => value,
                            Ok(Err(e)) => crate::i18n::tf!("Couldn't read the file: {e}"),
                            Err(_) => crate::i18n::tr("Couldn't work it out.").to_string(),
                        };
                        *worker.lock().unwrap() = Some(result);
                        ctx.request_repaint();
                    });
                    p.checksum = Some(slot);
                }
            }
            Some(slot) => match slot.lock().unwrap().as_ref() {
                Some(value) => {
                    ui.label(RichText::new(value).monospace().size(11.0));
                    rows.push(("SHA-256:".into(), value.clone()));
                }
                None => {
                    ui.spinner();
                }
            },
        }
    });
}

fn sha256_of_file(path: &Path) -> std::io::Result<String> {
    use std::io::Read;
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 1024 * 1024];
    loop {
        let got = file.read(&mut buffer)?;
        if got == 0 {
            break;
        }
        hasher.update(&buffer[..got]);
    }
    Ok(hasher.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

// ---------- JSON and XML managers ----------

/// One row of the tree, in document order; `end` is where its children stop.
#[derive(Debug)]
struct Node {
    depth: usize,
    label: String,
    end: usize,
    expanded: bool,
    rows: Vec<(String, String)>,
}

#[derive(Default)]
struct TreeManager {
    key: (u64, u64),
    parsed_once: bool,
    last_update: f64,
    nodes: Vec<Node>,
    selected: usize,
    problem: Option<String>,
}

fn short_text(text: &str) -> String {
    const LIMIT: usize = 120;
    if text.chars().count() <= LIMIT {
        return text.to_string();
    }
    let mut out: String = text.chars().take(LIMIT).collect();
    out.push_str("...");
    out
}

fn add_xml(nodes: &mut Vec<Node>, node: roxmltree::Node<'_, '_>, depth: usize) {
    let index = nodes.len();
    let rows: Vec<(String, String)> = node.attributes().map(|a| (a.name().to_string(), short_text(a.value()))).collect();
    let text = node.children().filter(|c| c.is_text()).filter_map(|c| c.text()).map(str::trim).collect::<Vec<_>>().join(" ");
    let name = node.tag_name().name();
    let label = if text.is_empty() { name.to_string() } else { format!("{name}: {}", short_text(&text)) };
    nodes.push(Node { depth, label, end: index + 1, expanded: depth < 2, rows });
    for child in node.children().filter(roxmltree::Node::is_element) {
        add_xml(nodes, child, depth + 1);
    }
    nodes[index].end = nodes.len();
}

fn parse_xml(text: &str) -> Result<Vec<Node>, String> {
    let options = roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() };
    let document = roxmltree::Document::parse_with_options(text, options).map_err(|e| crate::i18n::tf!("This isn't valid XML: {e}"))?;
    let mut nodes = Vec::new();
    add_xml(&mut nodes, document.root_element(), 0);
    Ok(nodes)
}

/// The row at the top of a manager panel: which tab it reads (a drop-down of the open ones) and a button to open a
/// file.
pub(crate) fn tab_picker(ui: &mut Ui, shown: &str, salt: &str, tabs: &[TabInfo], active: usize, actions: &mut Vec<Action>) {
    ui.horizontal(|ui| {
        // Leaves more than the button needs: a row wider than its panel makes the panel grow every frame.
        let width = (ui.available_width() - 48.0).max(30.0);
        egui::ComboBox::from_id_salt(salt).width(width).selected_text(shown).show_ui(ui, |ui| {
            for (i, tab) in tabs.iter().enumerate() {
                if ui.selectable_label(i == active, &tab.title).clicked() {
                    actions.push(Action::SwitchTab(i));
                }
            }
        });
        if ui.button(crate::i18n::tr("...")).on_hover_text(crate::i18n::tr("Open a file")).clicked() {
            actions.push(Action::OpenDialog);
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn tree_panel(
    ui: &mut Ui,
    tree: &mut TreeManager,
    doc: &DocView<'_>,
    tabs: &[TabInfo],
    active: usize,
    parse: fn(&str) -> Result<Vec<Node>, String>,
    starts_with: &[char],
    first_column: &str,
    actions: &mut Vec<Action>,
) {
    let key = (doc.id, doc.version());
    let now = ui.input(|i| i.time);
    if tree.key != key || !tree.parsed_once {
        if !tree.parsed_once || tree.key.0 != doc.id || now - tree.last_update >= REFRESH_SECONDS {
            tree.key = key;
            tree.parsed_once = true;
            tree.last_update = now;
            tree.selected = 0;
            tree.nodes.clear();
            tree.problem = None;
            match doc.whole_text() {
                // A file that isn't this kind at all just leaves the panel empty, as in the original.
                Ok(text) if !text.trim_start().starts_with(starts_with) => {}
                Ok(text) => match parse(&text) {
                    Ok(nodes) => tree.nodes = nodes,
                    Err(problem) => tree.problem = Some(problem),
                },
                Err(problem) => tree.problem = Some(problem),
            }
        } else {
            ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(REFRESH_SECONDS));
        }
    }

    let shown = if tree.nodes.is_empty() && tree.problem.is_none() { String::new() } else { short_text(&doc.name) };
    tab_picker(ui, &shown, first_column, tabs, active, actions);

    let table_height = (ui.available_height() * 0.3).clamp(60.0, 260.0);
    let tree_height = (ui.available_height() - table_height - 8.0).max(30.0);
    let (tree_rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), tree_height), Sense::hover());
    ui.painter().rect_stroke(tree_rect, 0.0, Stroke::new(1.0, theme::strong_line()), egui::StrokeKind::Inside);
    let mut tree_ui = ui.new_child(egui::UiBuilder::new().max_rect(tree_rect.shrink(2.0)).id_salt(("tree-ui", first_column)));
    if let Some(problem) = &tree.problem {
        tree_ui.label(RichText::new(problem).color(theme::text_dim()).size(12.0));
    } else {
        draw_tree(&mut tree_ui, tree, first_column);
    }
    ui.add_space(4.0);
    let rows: &[(String, String)] = tree.nodes.get(tree.selected).map_or(&[], |n| n.rows.as_slice());
    key_value_table(ui, first_column, rows, table_height);
}

fn draw_tree(ui: &mut Ui, tree: &mut TreeManager, salt: &str) {
    let mut visible = Vec::new();
    let mut i = 0;
    while i < tree.nodes.len() {
        visible.push(i);
        i = if tree.nodes[i].expanded { i + 1 } else { tree.nodes[i].end };
    }
    let row = ui.text_style_height(&egui::TextStyle::Body) + 2.0;
    egui::ScrollArea::both().id_salt(("tree", salt)).auto_shrink([false, false]).show_rows(ui, row, visible.len(), |ui, range| {
        for &index in &visible[range] {
            let (depth, has_children, expanded, label) = {
                let n = &tree.nodes[index];
                (n.depth, n.end > index + 1, n.expanded, n.label.clone())
            };
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                ui.add_space(depth as f32 * 12.0);
                if has_children {
                    let arrow = if expanded { "\u{25BC}" } else { "\u{25B6}" };
                    if ui.add(egui::Button::new(RichText::new(arrow).size(9.0)).frame(false)).clicked() {
                        tree.nodes[index].expanded = !expanded;
                    }
                } else {
                    ui.add_space(14.0);
                }
                let text = RichText::new(label).size(12.5);
                if ui.add(egui::Button::selectable(tree.selected == index, text).frame_when_inactive(false).wrap_mode(egui::TextWrapMode::Extend)).clicked() {
                    tree.selected = index;
                }
            });
        }
    });
}

/// The two-column table under a tree, ruled like the original even when it's empty.
fn key_value_table(ui: &mut Ui, first_column: &str, rows: &[(String, String)], height: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let painter = ui.painter_at(rect);
    let line = Stroke::new(1.0, theme::strong_line());
    let row_h = 18.0;
    let middle = rect.min.x + rect.width() * 0.5;
    let font = FontId::proportional(12.5);
    painter.text(pos2(rect.min.x + 4.0, rect.min.y + 3.0), Align2::LEFT_TOP, first_column, font.clone(), theme::text_dim());
    painter.text(pos2(middle + 4.0, rect.min.y + 3.0), Align2::LEFT_TOP, "Value", font.clone(), theme::text_dim());
    painter.vline(middle, rect.y_range(), line);
    let first_y = rect.min.y + 20.0;
    let shown = ((rect.height() - 20.0) / row_h).floor() as usize;
    painter.hline(rect.x_range(), first_y, line);
    for i in 0..shown {
        let y = first_y + i as f32 * row_h;
        painter.hline(rect.x_range(), y + row_h, line);
        if let Some((name, value)) = rows.get(i) {
            let left = Rect::from_min_max(pos2(rect.min.x, y), pos2(middle - 2.0, y + row_h));
            let right = Rect::from_min_max(pos2(middle + 2.0, y), pos2(rect.max.x, y + row_h));
            painter.with_clip_rect(left).text(pos2(rect.min.x + 4.0, y + 2.0), Align2::LEFT_TOP, name, font.clone(), theme::text());
            painter.with_clip_rect(right).text(pos2(middle + 4.0, y + 2.0), Align2::LEFT_TOP, value, font.clone(), theme::text());
        }
    }
}

// ---------- Clipboard history ----------

fn clipboard_panel(ui: &mut Ui, items: &mut Vec<String>, actions: &mut Vec<Action>) {
    // Which clipboard Copy, Cut and Paste use, and what Limoniter's own hold.
    let active = crate::clipboards::active();
    ui.horizontal_wrapped(|ui| {
        for number in 0..crate::clipboards::COUNT {
            let held = number == 0 || crate::clipboards::holding(number).is_some();
            let text = if number == 0 { crate::i18n::tr("Computer").to_string() } else { number.to_string() };
            let label = RichText::new(text).size(12.5).color(if held { theme::text() } else { theme::text_faint() });
            let hint = match crate::clipboards::holding(number) {
                Some(text) => crate::i18n::tf!("{}: {}", crate::clipboards::name(number), short_text(text.lines().next().unwrap_or(""))),
                None if number == 0 => crate::clipboards::name(0),
                None => crate::i18n::tf!("{}: empty", crate::clipboards::name(number)),
            };
            if ui.selectable_label(number == active, label).on_hover_text(hint).clicked() {
                crate::clipboards::choose(number);
            }
        }
    });
    if active != 0 {
        match crate::clipboards::holding(active) {
            Some(text) => {
                ui.horizontal(|ui| {
                    if ui.small_button(crate::i18n::tr("Paste")).clicked() {
                        actions.push(Action::Paste(text.clone()));
                    }
                    if ui.small_button(crate::i18n::tr("Empty it")).clicked() {
                        crate::clipboards::clear(active);
                    }
                });
                ui.label(RichText::new(short_text(&text)).size(12.0).color(theme::text_dim()));
            }
            None => {
                ui.label(RichText::new(crate::i18n::tr("Empty: what's copied or cut now goes here.")).size(12.0).color(theme::text_faint()));
            }
        }
    }
    ui.separator();
    if items.is_empty() {
        ui.label(RichText::new(crate::i18n::tr("Clipboard history is empty")).size(12.5));
        return;
    }
    let mut clear = false;
    ui.horizontal(|ui| clear = ui.small_button(crate::i18n::tr("Clear")).clicked());
    egui::ScrollArea::vertical().id_salt("clipboard-scroll").auto_shrink([false, false]).show(ui, |ui| {
        for item in items.iter() {
            let first = item.lines().next().unwrap_or("");
            let more = item.lines().count().saturating_sub(1);
            let label = if more > 0 { format!("{} (+{more} lines)", short_text(first)) } else { short_text(first) };
            let button = egui::Button::new(RichText::new(label).size(12.5)).wrap_mode(egui::TextWrapMode::Truncate).min_size(vec2(ui.available_width(), 0.0));
            if ui.add(button).on_hover_text(crate::i18n::tr("Paste this")).clicked() {
                actions.push(Action::Paste(item.clone()));
            }
        }
    });
    if clear {
        items.clear();
    }
}

// ---------- Functions ----------

/// How long typing has to pause before the list is worked out again.
const FUNCTIONS_PAUSE_SECONDS: f64 = 0.6;

/// Assembler source's outline: where each ORG puts the code, the labels with their values (local labels under
/// the label they belong to), and the macros. None for anything that isn't assembler source.
pub fn assembler_outline(intel: &crate::code_intel::CodeIntel) -> Option<Vec<(usize, String, String)>> {
    let assembly = intel.assembly.as_ref().filter(|_| intel.cpu.is_some())?;
    let mut items: Vec<(usize, String, String)> = Vec::new();
    // Each ORG: the address the first line after it was put at.
    let mut last_org = None;
    for placed in assembly.lines.iter().filter(|p| p.file == intel.file) {
        if last_org.is_none_or(|(address, len): (i64, usize)| placed.address != address + len as i64 && !placed.bytes.is_empty()) && !placed.bytes.is_empty() {
            items.push((placed.line, format!("at ${:04X}", placed.address), String::new()));
        }
        if !placed.bytes.is_empty() {
            last_org = Some((placed.address, placed.bytes.len()));
        }
    }
    for d in assembly.definitions.iter().filter(|d| d.file == intel.file) {
        let value = assembly.symbols.get(&d.name).map_or_else(String::new, |v| format!("${:04X}", v & 0xFFFF_FFFF));
        let name = if d.written == d.name { d.name.clone() } else { format!("    {}", d.written) };
        items.push((d.line, name, value));
    }
    for m in assembly.macros.iter().filter(|m| m.file == intel.file) {
        items.push((m.line, format!("macro {}", m.name), String::new()));
    }
    items.sort_by_key(|(line, name, _)| (*line, !name.starts_with("at $")));
    Some(items)
}

fn functions_panel(ui: &mut Ui, panel: &mut FunctionsPanel, doc: &DocView<'_>, actions: &mut Vec<Action>) {
    let say = |ui: &mut Ui, text: &str| {
        ui.label(RichText::new(text).color(theme::text_faint()).size(12.5));
    };
    if doc.no_file {
        return say(ui, "No file open");
    }
    if doc.hex_mode {
        return say(ui, "Switch to text mode to list functions.");
    }
    if doc.text.is_disk_backed() {
        return say(ui, "This file is too large to list. It is being kept on disk.");
    }
    // A screenplay: its scenes and characters.
    if doc.language == crate::highlight::FOUNTAIN {
        return crate::screenplay_panel::show(ui, &mut panel.screenplay, doc, actions);
    }
    // Assembler source: its outline, from what the assembler knows.
    if let Some(items) = doc.text.intel.as_deref().and_then(assembler_outline) {
        ui.add(egui::TextEdit::singleline(&mut panel.filter).hint_text(crate::i18n::tr("Filter")).desired_width(f32::INFINITY));
        ui.add_space(2.0);
        if items.is_empty() {
            return say(ui, "No labels yet.");
        }
        let filter = panel.filter.to_lowercase();
        let shown: Vec<&(usize, String, String)> = items.iter().filter(|(_, name, _)| filter.is_empty() || name.to_lowercase().contains(&filter)).collect();
        let row = ui.text_style_height(&egui::TextStyle::Body) + 3.0;
        egui::ScrollArea::vertical().id_salt("functions-scroll").auto_shrink([false, false]).show_rows(ui, row, shown.len(), |ui, range| {
            for (line, name, value) in &shown[range] {
                let words = if value.is_empty() { name.clone() } else { format!("{name}   {value}") };
                let button = egui::Button::new(RichText::new(words).size(12.5).monospace()).frame_when_inactive(false).wrap_mode(egui::TextWrapMode::Truncate).min_size(vec2(ui.available_width(), 0.0));
                if ui.add(button).on_hover_text(crate::i18n::tf!("Line {}", line + 1)).clicked() {
                    actions.push(Action::GoToLine(*line));
                }
            }
        });
        return;
    }
    let (Some(engine), Some(syntax)) = (crate::highlight::engine(), doc.syntax) else {
        return say(ui, "This file has no language, so its functions can't be told apart. Choose one from Tools, Pictures and colour, Colour as.");
    };
    let key = (doc.id, doc.text.version());
    let now = ui.input(|i| i.time);
    let finished = panel.job.as_ref().and_then(|job| job.result.lock().unwrap().take().map(|found| (job.key, found)));
    if let Some((done, found)) = finished {
        panel.key = Some(done);
        panel.items = found;
        panel.job = None;
    }
    if panel.key != Some(key) {
        if panel.job.as_ref().is_some_and(|job| job.key != key) {
            panel.job.take().unwrap().stop.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        // Another file can show straight away; while typing, it waits for a pause.
        let waited = panel.key.is_none_or(|(id, _)| id != doc.id) || now - panel.started >= FUNCTIONS_PAUSE_SECONDS;
        if panel.job.is_none() && waited {
            let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
            let result = std::sync::Arc::new(std::sync::Mutex::new(None));
            let (lines, worker_stop, worker_result) = (doc.text.all_lines(), stop.clone(), result.clone());
            std::thread::spawn(move || {
                let found = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| engine.outline_functions(syntax, &lines, &worker_stop))).unwrap_or_default();
                *worker_result.lock().unwrap() = Some(found);
            });
            panel.job = Some(FunctionJob { key, stop, result });
            panel.started = now;
        }
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
    }
    ui.horizontal(|ui| {
        let order = crate::fit::menu_button(ui, crate::i18n::tr("Order"), |ui| {
            for choice in crate::function_classes::Order::ALL {
                if ui.radio(panel.order == choice, crate::i18n::tr(choice.label())).clicked() {
                    panel.order = choice;
                    ui.close();
                }
            }
        });
        order.response.on_hover_text(crate::i18n::tr("Within each class, and among the functions outside them"));
        ui.add(egui::TextEdit::singleline(&mut panel.filter).hint_text(crate::i18n::tr("Filter")).desired_width(f32::INFINITY));
    });
    ui.add_space(2.0);
    if panel.items.is_empty() {
        return say(ui, if panel.key == Some(key) { "No functions found." } else { "Looking..." });
    }
    let shown = crate::function_classes::rows(&panel.items, panel.order, &panel.filter, &panel.folded);
    let row = ui.text_style_height(&egui::TextStyle::Body) + 3.0;
    let mut fold = None;
    egui::ScrollArea::vertical().id_salt("functions-scroll").auto_shrink([false, false]).show_rows(ui, row, shown.len(), |ui, range| {
        for place in &shown[range] {
            let Some(entry) = place.map(|place| &panel.items[place]) else {
                ui.label(RichText::new(crate::i18n::tr("Not in a class")).size(12.0).color(theme::text_faint()));
                continue;
            };
            let hover = crate::i18n::tf!("{}\nLine {}", entry.signature, entry.line + 1);
            if entry.is_class {
                ui.horizontal(|ui| {
                    let folded = panel.folded.contains(&entry.name);
                    let arrow = ui.add(egui::Button::new(RichText::new(if folded { "\u{25B8}" } else { "\u{25BE}" }).size(12.0)).frame_when_inactive(false));
                    if crate::access::called(arrow, if folded { "Unfold" } else { "Fold" }).clicked() {
                        fold = Some(entry.name.clone());
                    }
                    let button = egui::Button::new(RichText::new(&entry.name).size(12.5).strong()).frame_when_inactive(false).wrap_mode(egui::TextWrapMode::Truncate).min_size(vec2(ui.available_width(), 0.0));
                    // In a column of its own, so the name sits at the left as the other rows' do.
                    if ui.vertical(|ui| ui.add(button)).inner.on_hover_text(&hover).clicked() {
                        actions.push(Action::GoToLine(entry.line));
                    }
                });
                continue;
            }
            ui.horizontal(|ui| {
                if entry.class.is_some() {
                    ui.add_space(30.0);
                }
                let colour = if entry.private { theme::text_dim() } else { theme::text() };
                let words = if entry.private { format!("\u{2212} {}", entry.name) } else { entry.name.clone() };
                let button = egui::Button::new(RichText::new(words).size(12.5).color(colour)).frame_when_inactive(false).wrap_mode(egui::TextWrapMode::Truncate).min_size(vec2(ui.available_width(), 0.0));
                let hover = if entry.private { crate::i18n::tf!("{}\nPrivate. Line {}", entry.signature, entry.line + 1) } else { hover };
                if ui.vertical(|ui| ui.add(button)).inner.on_hover_text(hover).clicked() {
                    actions.push(Action::GoToLine(entry.line));
                }
            });
        }
    });
    if let Some(name) = fold
        && !panel.folded.remove(&name)
    {
        panel.folded.insert(name);
    }
}

// ---------- Tags ----------

fn tags_panel(ui: &mut Ui, panel: &mut TagsPanel, custom: &mut Vec<Tag>, actions: &mut Vec<Action>) {
    if panel.group.is_empty() {
        panel.group = BUILT_IN_TAGS[0].0.to_string();
    }
    egui::ComboBox::from_id_salt("tag-group").selected_text(panel.group.as_str()).width(ui.available_width() - 8.0).show_ui(ui, |ui| {
        for name in BUILT_IN_TAGS.iter().map(|(name, _)| *name).chain([MY_TAGS]) {
            ui.selectable_value(&mut panel.group, name.to_string(), name);
        }
    });
    ui.add_space(2.0);
    let mut gone = None;
    egui::ScrollArea::vertical().id_salt("tags-scroll").auto_shrink([false, false]).show(ui, |ui| {
        let tag_button = |ui: &mut Ui, name: &str, before: &str, after: &str, actions: &mut Vec<Action>| {
            let button = egui::Button::new(RichText::new(name).size(12.5)).frame_when_inactive(false).min_size(vec2(ui.available_width(), 0.0));
            if ui.add(button).on_hover_text(crate::i18n::tf!("{before}...{after}")).clicked() {
                actions.push(Action::WrapTag(before.to_string(), after.to_string()));
            }
        };
        if panel.group == MY_TAGS {
            for (place, tag) in custom.iter().enumerate() {
                ui.horizontal(|ui| {
                    if crate::access::called(ui.small_button(crate::i18n::tr("\u{D7}")), "Take off the list").on_hover_text(crate::i18n::tr("Take off the list")).clicked() {
                        gone = Some(place);
                    }
                    tag_button(ui, &tag.name, &tag.before, &tag.after, actions);
                });
            }
            ui.add_space(6.0);
            ui.label(RichText::new(crate::i18n::tr("Add a tag")).color(theme::text_dim()).size(12.5));
            ui.add(egui::TextEdit::singleline(&mut panel.name).hint_text(crate::i18n::tr("Name")).desired_width(f32::INFINITY));
            ui.add(egui::TextEdit::singleline(&mut panel.before).hint_text(crate::i18n::tr("Text before")).desired_width(f32::INFINITY));
            ui.add(egui::TextEdit::singleline(&mut panel.after).hint_text(crate::i18n::tr("Text after")).desired_width(f32::INFINITY));
            let ready = !panel.name.trim().is_empty() && !(panel.before.is_empty() && panel.after.is_empty());
            if ui.add_enabled(ready, egui::Button::new(crate::i18n::tr("Add"))).clicked() {
                custom.push(Tag { name: panel.name.trim().to_string(), before: std::mem::take(&mut panel.before), after: std::mem::take(&mut panel.after) });
                panel.name.clear();
            }
        } else if let Some((_, tags)) = BUILT_IN_TAGS.iter().find(|(name, _)| *name == panel.group) {
            for (name, before, after) in *tags {
                tag_button(ui, name, before, after, actions);
            }
        }
    });
    if let Some(place) = gone {
        custom.remove(place);
    }
}

// ---------- Encoding preview ----------

fn hex_text(bytes: impl IntoIterator<Item = u8>) -> String {
    bytes.into_iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(" ")
}

fn encoding_panel(ui: &mut Ui, doc: &DocView<'_>) {
    if doc.hex_mode {
        ui.label(crate::i18n::tr("Switch to text mode to preview encodings."));
        return;
    }
    let selection = doc.text.selection_for_preview();
    ui.label(RichText::new(if selection.is_empty() { crate::i18n::tr("The character at the cursor") } else { crate::i18n::tr("The selected text") }).color(theme::text_dim()).size(12.0));
    let text: String = if selection.is_empty() { doc.text.char_at_caret().map(String::from).unwrap_or_default() } else { selection };
    if text.is_empty() {
        ui.label(RichText::new(crate::i18n::tr("There's nothing here to preview.")).color(theme::text_faint()));
        return;
    }
    let latin1 = if text.chars().all(|c| (c as u32) < 256) { hex_text(text.chars().map(|c| c as u32 as u8)) } else { crate::i18n::tr("Can't be stored").to_string() };
    let own: Option<Vec<u8>> = text.chars().map(|c| codec::char_bytes(c, doc.format.charset, doc.format.state)).collect::<Option<Vec<_>>>().map(|parts| parts.concat());
    let own = own.map_or_else(|| crate::i18n::tr("Can't be stored").to_string(), hex_text);
    let points = text.chars().map(|c| format!("U+{:04X}", c as u32)).collect::<Vec<_>>().join(" ");
    egui::ScrollArea::vertical().id_salt("encoding-scroll").auto_shrink([false, false]).show(ui, |ui| {
        for (name, value) in [
            ("Text", text.clone()),
            ("Code points", points),
            ("In this file", own),
            ("UTF-8", hex_text(text.bytes())),
            ("UTF-16 LE", hex_text(text.encode_utf16().flat_map(u16::to_le_bytes))),
            ("UTF-16 BE", hex_text(text.encode_utf16().flat_map(u16::to_be_bytes))),
            ("Latin-1", latin1),
        ] {
            heading_label(ui, name);
            ui.label(RichText::new(value).monospace().size(12.0));
            ui.add_space(4.0);
        }
    });
}

// ---------- File explorer, open files, bookmarks ----------

#[derive(Default)]
struct Explorer {
    folder: Option<PathBuf>,
    following: Option<PathBuf>,
    entries: Vec<(String, bool)>,
    loaded_for: Option<PathBuf>,
    problem: Option<String>,
}

fn explorer_panel(ui: &mut Ui, e: &mut Explorer, doc: &DocView<'_>, actions: &mut Vec<Action>) {
    let doc_folder = doc.path.and_then(Path::parent).map(Path::to_path_buf);
    if doc_folder != e.following {
        e.following.clone_from(&doc_folder);
        if doc_folder.is_some() {
            e.folder = doc_folder;
        }
    }
    if e.folder.is_none() {
        e.folder = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from);
    }
    let Some(folder) = e.folder.clone() else {
        return;
    };
    if e.loaded_for.as_ref() != Some(&folder) {
        e.loaded_for = Some(folder.clone());
        e.entries.clear();
        e.problem = None;
        match std::fs::read_dir(&folder) {
            Ok(list) => {
                for entry in list.flatten() {
                    let is_dir = entry.file_type().is_ok_and(|t| t.is_dir());
                    e.entries.push((entry.file_name().to_string_lossy().into_owned(), is_dir));
                }
                e.entries.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.to_lowercase().cmp(&b.0.to_lowercase())));
            }
            Err(problem) => e.problem = Some(problem.to_string()),
        }
    }
    ui.horizontal(|ui| {
        let up = folder.parent().map(Path::to_path_buf);
        if ui.add_enabled(up.is_some(), egui::Button::new(crate::i18n::tr("Up"))).clicked()
            && let Some(up) = up
        {
            e.folder = Some(up);
        }
        if ui.button(crate::i18n::tr("Refresh")).clicked() {
            e.loaded_for = None;
        }
    });
    ui.label(RichText::new(folder.display().to_string()).color(theme::text_dim()).size(11.5));
    if let Some(problem) = &e.problem {
        ui.label(RichText::new(problem).color(theme::text_faint()));
    }
    let row = ui.text_style_height(&egui::TextStyle::Body) + 3.0;
    let entries = std::mem::take(&mut e.entries);
    let mut enter = None;
    egui::ScrollArea::both().id_salt("explorer-scroll").auto_shrink([false, false]).show_rows(ui, row, entries.len(), |ui, range| {
        for (name, is_dir) in &entries[range] {
            let label = if *is_dir { format!("\u{25B8} {name}") } else { name.clone() };
            if ui.add(egui::Button::selectable(false, RichText::new(label).size(12.5)).frame_when_inactive(false).wrap_mode(egui::TextWrapMode::Extend)).clicked() {
                if *is_dir {
                    enter = Some(folder.join(name));
                } else {
                    actions.push(Action::OpenPath(folder.join(name)));
                }
            }
        }
    });
    e.entries = entries;
    if let Some(next) = enter {
        e.folder = Some(next);
    }
}

fn open_files_panel(ui: &mut Ui, tabs: &[TabInfo], active: usize, actions: &mut Vec<Action>) {
    // Grouped by folder, as the tabs down the side are.
    let paths: Vec<Option<&Path>> = tabs.iter().map(|tab| tab.path.as_deref()).collect();
    let folders = crate::side_tabs::group_by_folder(&paths);
    egui::ScrollArea::both().id_salt("open-files-scroll").auto_shrink([false, false]).show(ui, |ui| {
        for folder in &folders {
            if folders.len() > 1 {
                crate::side_tabs::folder_heading(ui, folder);
            }
            for &i in &folder.members {
                let tab = &tabs[i];
                let button = egui::Button::selectable(i == active, RichText::new(&tab.title).size(12.5)).frame_when_inactive(false).wrap_mode(egui::TextWrapMode::Extend);
                let mut response = ui.add(button);
                if let Some(path) = &tab.path {
                    response = response.on_hover_text(path.display().to_string());
                }
                if response.clicked() {
                    actions.push(Action::SwitchTab(i));
                }
            }
        }
    });
}

/// How many recently opened files are remembered.
const MAX_RECENT: usize = 30;

/// Puts a file at the top of the list, without repeats. Windows paths don't care about case.
/// Takes files that are no longer there off the recent list.
pub fn clean_recent(list: &mut Vec<PathBuf>) {
    list.retain(|path| path.exists());
}

pub fn note_recent(list: &mut Vec<PathBuf>, path: &Path) {
    list.retain(|known| !known.as_os_str().eq_ignore_ascii_case(path.as_os_str()));
    list.insert(0, path.to_path_buf());
    list.truncate(MAX_RECENT);
}

fn file_lists_panel(ui: &mut Ui, recent: &mut Vec<PathBuf>, actions: &mut Vec<Action>) {
    ui.label(RichText::new(crate::i18n::tr("Recently opened")).color(theme::text_dim()).size(12.0));
    if recent.is_empty() {
        ui.label(RichText::new(crate::i18n::tr("Files you open will be listed here.")).color(theme::text_faint()).size(12.0));
        return;
    }
    let mut clear = false;
    let height = (ui.available_height() - 28.0).max(40.0);
    egui::ScrollArea::vertical().id_salt("file-lists-scroll").auto_shrink([false, false]).max_height(height).show(ui, |ui| {
        for path in recent.iter() {
            let name = path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned());
            let exists = path.exists();
            let color = if exists { theme::text() } else { theme::text_faint() };
            let button = egui::Button::new(RichText::new(name).size(12.5).color(color)).frame_when_inactive(false).wrap_mode(egui::TextWrapMode::Truncate).min_size(vec2(ui.available_width(), 0.0));
            let tip = if exists { path.display().to_string() } else { crate::i18n::tf!("{} (no longer there)", path.display()) };
            if ui.add(button).on_hover_text(crate::i18n::tr(&tip)).clicked() {
                actions.push(Action::OpenPath(path.clone()));
            }
        }
    });
    ui.add_space(3.0);
    ui.horizontal(|ui| {
        if ui.button(crate::i18n::tr("Clean up")).on_hover_text(crate::i18n::tr("Take files that are no longer there off the list")).clicked() {
            clean_recent(recent);
        }
        clear = ui.button(crate::i18n::tr("Clear list")).clicked() || clear;
    });
    if clear {
        recent.clear();
    }
}

fn bookmarks_panel(ui: &mut Ui, doc: &DocView<'_>, actions: &mut Vec<Action>) {
    if doc.hex_mode {
        ui.label(crate::i18n::tr("Bookmarks are for text mode."));
        return;
    }
    let marks = doc.text.bookmarks();
    if marks.is_empty() {
        ui.label(crate::i18n::tr("No bookmarks yet."));
        ui.label(RichText::new(crate::i18n::tr("Press Ctrl+Alt+K on a line, or click beside its number.")).color(theme::text_faint()).size(12.0));
        return;
    }
    egui::ScrollArea::both().id_salt("bookmarks-scroll").auto_shrink([false, false]).show(ui, |ui| {
        for line in marks {
            let label = format!("{}: {}", line + 1, short_text(doc.text.line(line).trim()));
            if ui.add(egui::Button::selectable(false, RichText::new(label).size(12.5)).frame_when_inactive(false).wrap_mode(egui::TextWrapMode::Extend)).clicked() {
                actions.push(Action::GoToLine(line));
            }
        }
    });
}

/// A marker shared with the editor's gutter, so the two stay the same colour.
pub const BOOKMARK_COLOR: Color32 = Color32::from_rgb(208, 84, 62);

#[cfg(test)]
mod feature_tests {
    use super::*;

    #[test]
    fn custom_tags_survive_the_settings_file_with_their_line_breaks_and_equals_signs() {
        let mut panels = Panels::default();
        panels.custom_tags.push(Tag { name: "Box".into(), before: "<div class=\"a\">\n".into(), after: "\n</div>".into() });
        panels.functions = true;
        panels.tags = true;
        let mut again = Panels::default();
        again.read_settings(&panels.to_settings());
        assert_eq!(again.custom_tags, panels.custom_tags);
        assert!(again.functions && again.tags);
        again.hide_all();
        assert!(!again.functions && !again.tags);
    }

    #[test]
    fn the_stacking_choice_and_the_dividers_place_survive_the_settings_file() {
        let mut panels = Panels::default();
        assert!(!panels.stacked && panels.stack_share() == 0.5, "off, and halfway, until chosen");
        panels.stacked = true;
        panels.stack_share = Some(0.3);
        let mut again = Panels::default();
        again.read_settings(&panels.to_settings());
        assert!(again.stacked);
        assert!((again.stack_share() - 0.3).abs() < 1e-6);
        let mut odd = Panels::default();
        odd.read_settings("stack_share=nan\nstack_panels=maybe\n");
        assert!(!odd.stacked && odd.stack_share() == 0.5);
        odd.read_settings("stack_share=7\n");
        assert_eq!(odd.stack_share(), 1.0);
    }

    #[test]
    fn the_stack_splits_by_share_and_keeps_both_panels_their_least_height() {
        let (top, bottom) = stack_split(600.0, 0.25);
        assert!((top - 150.0).abs() < 1e-3 && (bottom - 450.0).abs() < 1e-3);
        assert_eq!(stack_split(600.0, 0.0).0, STACK_LEAST);
        assert_eq!(stack_split(600.0, 1.0).1, STACK_LEAST);
        assert_eq!(stack_split(600.0, f32::NAN), (300.0, 300.0));
        // Too short for both: they share what there is.
        assert_eq!(stack_split(100.0, 0.9), (50.0, 50.0));
        assert_eq!(stack_split(0.0, 0.5), (0.0, 0.0));
        assert_eq!(stack_split(-5.0, 0.5), (0.0, 0.0));
        // Huge heights keep the share.
        let (top, bottom) = stack_split(1.0e6, 0.4);
        assert!((top - 4.0e5).abs() < 1.0 && (top + bottom - 1.0e6).abs() < 1.0);
    }

    #[test]
    fn a_broken_tag_line_is_ignored() {
        let mut panels = Panels::default();
        panels.read_settings("custom_tag=only a name\n");
        assert!(panels.custom_tags.is_empty());
    }

    #[test]
    fn built_in_tags_all_put_something_in() {
        for (_, tags) in BUILT_IN_TAGS {
            for (name, before, after) in tags {
                assert!(!name.is_empty() && !(before.is_empty() && after.is_empty()), "{name}");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all_open() -> Panels {
        Panels {
            file_properties: true,
            json_manager: true,
            xml_manager: true,
            ascii_table: true,
            clipboard_history: true,
            encoding_preview: true,
            file_explorer: true,
            open_files: true,
            bookmarks: true,
            ..Panels::default()
        }
    }

    /// Draws the panels for some frames and returns how wide the text area is left after each.
    fn text_width_over_frames(panels: &mut Panels, text: &TextBuffer, frames: usize, size: egui::Vec2) -> Vec<f32> {
        let ctx = egui::Context::default();
        let hex = HexBuffer::default();
        let format = TextFormat::default();
        let tabs = [TabInfo { title: "one.txt".into(), path: None }];
        let mut widths = Vec::new();
        for frame in 0..frames {
            let raw = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, size)),
                time: Some(frame as f64 / 60.0),
                predicted_dt: 1.0 / 60.0,
                ..Default::default()
            };
            let mut left = 0.0;
            let mut output = ctx.run_ui(raw, |ui| {
                let doc = DocView { id: 1, text, hex: &hex, format: &format, path: None, hex_mode: false, name: "one.txt".into(), language: "No highlighting".into(), no_file: false, syntax: None, image: None };
                let mut actions = Vec::new();
                panels.show(ui, &doc, &tabs, 0, &mut actions);
                left = ui.available_rect_before_wrap().width();
            });
            output.textures_delta.clear();
            widths.push(left);
        }
        widths
    }

    #[test]
    fn panels_keep_their_width_and_leave_the_text_room() {
        let mut text = TextBuffer::default();
        text.set_content(vec![r#"{"name": "a long value to fill the tree and the table", "list": [1, 2, 3]}"#.to_string()]);
        // The five panels in the person's picture, in a window of the app's starting size.
        let mut panels = Panels { file_properties: true, json_manager: true, xml_manager: true, ascii_table: true, clipboard_history: true, ..Panels::default() };
        let widths = text_width_over_frames(&mut panels, &text, 240, vec2(1280.0, 720.0));
        assert!((widths[5] - widths[239]).abs() < 1.0, "the panels crept wider: {} to {}", widths[5], widths[239]);
        assert!(widths[239] > 400.0, "the text is squeezed to {}", widths[239]);
        // Every panel at once, with text that gives each something to show.
        let mut every = all_open();
        let widths = text_width_over_frames(&mut every, &text, 240, vec2(1280.0, 720.0));
        assert!((widths[5] - widths[239]).abs() < 1.0, "with all open they crept wider: {} to {}", widths[5], widths[239]);
    }

    #[test]
    fn a_plain_text_file_leaves_the_managers_empty_without_a_complaint() {
        let mut text = TextBuffer::default();
        text.set_content(vec!["just some notes".to_string()]);
        let mut panels = Panels { json_manager: true, xml_manager: true, ..Panels::default() };
        text_width_over_frames(&mut panels, &text, 3, vec2(1280.0, 720.0));
        assert!(panels.xml.nodes.is_empty() && panels.xml.problem.is_none());
    }

    #[test]
    fn panel_settings_are_remembered() {
        let mut panels = Panels { json_manager: true, ascii_table: true, ..Panels::default() };
        let text = panels.to_settings();
        panels.hide_all();
        assert!(!panels.json_manager);
        panels.read_settings(&text);
        assert!(panels.json_manager && panels.ascii_table && !panels.xml_manager);
        panels.read_settings("xml_manager=maybe\nnonsense\nfile_properties=true");
        assert!(panels.file_properties && !panels.xml_manager);
    }

    #[test]
    fn xml_becomes_a_tree_with_attribute_rows() {
        let nodes = parse_xml(r#"<?xml version="1.0"?><root a="1"><item id="x">hello</item><item/></root>"#).unwrap();
        assert_eq!(nodes.len(), 3);
        assert_eq!(nodes[0].label, "root");
        assert_eq!(nodes[0].rows, [("a".to_string(), "1".to_string())]);
        assert_eq!(nodes[1].label, "item: hello");
        assert_eq!(nodes[1].depth, 1);
        assert!(parse_xml("<a><b></a>").unwrap_err().starts_with("This isn't valid XML"));
    }

    #[test]
    fn recent_files_are_newest_first_without_repeats_and_limited() {
        let mut list = Vec::new();
        note_recent(&mut list, Path::new(r"C:\a.txt"));
        note_recent(&mut list, Path::new(r"C:\b.txt"));
        note_recent(&mut list, Path::new(r"c:\A.TXT"));
        assert_eq!(list, [PathBuf::from(r"c:\A.TXT"), PathBuf::from(r"C:\b.txt")]);
        for i in 0..100 {
            note_recent(&mut list, &PathBuf::from(format!(r"C:\{i}.txt")));
        }
        assert_eq!(list.len(), MAX_RECENT);
        assert_eq!(list[0], PathBuf::from(r"C:\99.txt"));
    }

    #[test]
    fn clipboard_history_keeps_newest_first_without_repeats() {
        let mut items = Vec::new();
        remember_clip(&mut items, "one".into());
        remember_clip(&mut items, "two".into());
        remember_clip(&mut items, "two".into());
        remember_clip(&mut items, "one".into());
        remember_clip(&mut items, String::new());
        assert_eq!(items, ["one", "two"]);
        for i in 0..100 {
            remember_clip(&mut items, i.to_string());
        }
        assert_eq!(items.len(), MAX_CLIPBOARD_ITEMS);
        remember_clip(&mut items, "x".repeat(MAX_CLIPBOARD_ITEM_BYTES + 1));
        assert_eq!(items[0], "99", "very large items aren't kept");
    }

    #[test]
    fn sizes_and_checksums() {
        assert_eq!(readable_size(167_450), "163.5 KB (167,450 bytes)");
        assert_eq!(readable_size(12), "12 bytes");
        assert_eq!(grouped(1234567), "1,234,567");
        let path = std::env::temp_dir().join(format!("limoniter-sha-{}.txt", std::process::id()));
        std::fs::write(&path, "abc").unwrap();
        assert_eq!(sha256_of_file(&path).unwrap(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        std::fs::remove_file(&path).unwrap();
    }
}
