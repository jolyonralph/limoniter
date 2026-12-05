//! The window's side of what goes into an agent's prompt: what the editor shows (the file in front, what's selected in
//! it, its problems), kept ready for the box under the transcript, and pictures dropped on the panel.

use super::*;
use crate::agent_prompt::{EditorContext, MOST_PROBLEMS, MOST_SELECTED, Problem, Selected};

/// What the editor shows, worked out again only when it has changed, and where the panel is on screen.
#[derive(Default)]
pub(super) struct Host {
    key: Option<(u64, u64, usize, usize, usize, usize, usize, usize)>,
    editor: Option<EditorContext>,
    /// Where the panel was drawn, so a picture dropped on it is known to be for it.
    pub(super) panel: Option<egui::Rect>,
    /// A screenshot shows this in place of what the editor really shows.
    pretend: Option<EditorContext>,
}

impl Limoniter {
    /// Tells the session in front what the editor shows, and whether it goes with prompts (the setting).
    pub(super) fn agent_prompt_context(&mut self) {
        let doc = self.docs.get(self.active);
        let key = doc.map(|doc| (doc.id, doc.text.version(), doc.text.caret_line, doc.text.caret_col, doc.text.anchor_line, doc.text.anchor_col, self.docs.len(), doc.text.intel.as_ref().map_or(0, |intel| intel.lsp_problems.len())));
        if key != self.agents.prompt.key || (key.is_none() && self.agents.prompt.editor.is_some()) {
            self.agents.prompt.key = key;
            self.agents.prompt.editor = self.editor_context();
        }
        let send = self.prefs.agent_prompt.send_context;
        let editor = self.agents.prompt.pretend.clone().or_else(|| self.agents.prompt.editor.clone());
        let active = self.agents.active.min(self.agents.tabs.len().saturating_sub(1));
        if let Some(tab) = self.agents.tabs.get_mut(active) {
            tab.session.send_context = send;
            tab.session.editor = editor;
        }
    }

    /// The file in front, its selection and its problems, as a prompt carries them; None when there's no file of text.
    fn editor_context(&self) -> Option<EditorContext> {
        let selection = self.claude_current_selection()?;
        let doc = self.docs.get(self.active)?;
        let selected = (!selection.text.is_empty()).then(|| {
            // A selection that ends at the start of a line hasn't reached that line.
            let first = selection.start.0 + 1;
            let last = if selection.end.1 == 0 && selection.end.0 > selection.start.0 { selection.end.0 } else { selection.end.0 + 1 };
            Selected { first, last, text: selection.text.chars().take(MOST_SELECTED).collect() }
        });
        let mut problems: Vec<Problem> = doc.text.intel.as_ref().map(|intel| intel.lsp_problems.iter().map(Problem::from_json).collect()).unwrap_or_default();
        problems.sort_by_key(|p| p.line);
        problems.truncate(MOST_PROBLEMS);
        Some(EditorContext { file: Some(PathBuf::from(&selection.path)), selection: selected, problems })
    }

    /// Pictures dropped on the panel go with the next message instead of opening as files. Returns whether it took
    /// them: only when every file dropped is a picture of a kind the tools take, and the pointer is over the panel.
    pub(super) fn drop_on_agent_panel(&mut self, ctx: &Context, dropped: &[PathBuf]) -> bool {
        if dropped.is_empty() || !dropped.iter().all(|path| crate::agent_prompt::is_picture_name(path)) {
            return false;
        }
        let over = self.agents.prompt.panel.zip(ctx.pointer_latest_pos()).is_some_and(|(panel, at)| panel.contains(at));
        if !over || !self.panels.agents {
            return false;
        }
        let active = self.agents.active.min(self.agents.tabs.len().saturating_sub(1));
        let Some(tab) = self.agents.tabs.get_mut(active) else { return false };
        crate::agent_prompt_ui::attach_files(&mut tab.session, dropped);
        true
    }
}

impl Limoniter {
    /// For screenshots (`agents:prompt`): the box with a picture waiting, what the editor shows, and the `/` list.
    pub(super) fn prompt_screenshot_step(&mut self) {
        use crate::agent_prompt::{Severity, SlashCommand};
        let folder = self.agent_folder().unwrap_or_else(|| PathBuf::from("."));
        self.agents.prompt.pretend = Some(EditorContext {
            file: Some(folder.join("src").join("parser.rs")),
            selection: Some(Selected { first: 3, last: 9, text: "fn read_lines() {}".into() }),
            problems: vec![Problem { line: 4, severity: Severity::Error, message: "mismatched types".into() }, Problem { line: 8, severity: Severity::Warning, message: "unused variable".into() }],
        });
        let Some(tab) = self.agents.tabs.first_mut() else { return };
        let session = &mut tab.session;
        // The picture is of the box, so the rest of the bar is cleared away to leave it room.
        session.tasks.clear();
        session.limits = Default::default();
        session.tokens = Default::default();
        session.context = None;
        // A small picture, drawn here: a blue sky over a green hill.
        let rgba: Vec<u8> = (0..160 * 100).flat_map(|n| if (n / 160) as f32 > 60.0 + 20.0 * ((n % 160) as f32 / 25.0).sin() { [60, 150, 70, 255] } else { [90, 150, 230, 255] }).collect();
        if let Ok(image) = crate::agent_prompt::from_pixels("sketch.png", 160, 100, &rgba) {
            session.pictures.push(image);
        }
        let one = |name: &str, description: &str, hint: &str| SlashCommand { name: name.into(), description: description.into(), hint: hint.into(), ..SlashCommand::default() };
        session.slash_commands = vec![one("compact", "Clear history but keep a summary", "<optional instructions>"), one("context", "Show what is filling the context", ""), one("code-review", "Review the current changes", "[level]"), one("review", "Review a pull request", "[pr]")];
        session.draft = "/co".into();
        session.left_out.problems = false;
    }
}
