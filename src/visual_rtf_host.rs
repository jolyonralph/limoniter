//! The window's side of visual RTF editing: which tabs it can be used on, drawing it for the tab in front, the switch
//! between the page and the file's own RTF, "Open as a document" for the old word processors' files, and the
//! screenshot steps. The editor itself is `visual_rtf_view`.

use super::*;

impl Limoniter {
    /// Whether a tab holds an RTF file kept in memory, in text mode, which can be edited as a page: its name ends .rtf,
    /// or its text starts as RTF does.
    pub(super) fn visual_rtf_allowed(doc: &Document) -> bool {
        if doc.placeholder || doc.hex_mode || doc.text.is_disk_backed() {
            return false;
        }
        let named = doc.path_or_name().extension().is_some_and(|ending| ending.eq_ignore_ascii_case("rtf"));
        named || doc.text.line(0).trim_start_matches('\u{feff}').starts_with("{\\rtf")
    }

    /// Draws the tab in front as the page it makes, to be edited there.
    pub(super) fn visual_rtf_view(&mut self, ui: &mut Ui, index: usize, input_on: bool) {
        let doc = &mut self.docs[index];
        doc.update_syntax();
        let state = self.visual_rtf.entry(doc.id).or_default();
        state.path = doc.path.clone();
        crate::visual_rtf_view::show(ui, &mut doc.text, state, input_on);
        if let Some(why) = state.notice.take() {
            self.message("Picture", why);
        }
    }

    /// Picture files dropped on the page of an RTF file are put in at the caret. False if they weren't for it.
    pub(super) fn drop_on_visual_rtf(&mut self, ctx: &egui::Context, dropped: &[PathBuf]) -> bool {
        let is_picture = |path: &PathBuf| path.is_file() && path.extension().is_some_and(|e| ["png", "jpg", "jpeg"].iter().any(|ok| e.eq_ignore_ascii_case(ok)));
        if dropped.is_empty() || !dropped.iter().all(is_picture) {
            return false;
        }
        let doc = &self.docs[self.active];
        if doc.preview_view != settings::PreviewView::Visual || !Self::visual_rtf_allowed(doc) {
            return false;
        }
        let Some(pointer) = ctx.input(|i| i.pointer.hover_pos().or(i.pointer.latest_pos())) else { return false };
        let id = doc.id;
        let Some(state) = self.visual_rtf.get_mut(&id).filter(|state| state.area.contains(pointer)) else { return false };
        for path in dropped {
            if let Ok(bytes) = std::fs::read(path) {
                state.incoming.push(bytes);
            }
        }
        true
    }

    /// The switch above an RTF file: the page, or the file's own text. Its buttons are added right to left.
    pub(super) fn rtf_switch(ui: &mut Ui, now: settings::PreviewView) -> Option<settings::PreviewView> {
        use settings::PreviewView::{Text, Visual};
        let mut chosen = None;
        for (view, label, hover) in [(Text, "RTF source", "Show the file's own text, with its control words, to edit it"), (Visual, "Visual", "Edit the file as the page it makes, as a word processor does")] {
            if ui.selectable_label(now == view, crate::i18n::tr(label)).on_hover_text(crate::i18n::tr(hover)).clicked() && now != view {
                chosen = Some(view);
            }
        }
        ui.label(RichText::new(crate::i18n::tr("Show as:")).color(theme::text_dim()).size(12.5));
        chosen
    }

    /// File, Export, Open as a document: an old word processor's file made into RTF, in a new tab with no file, shown
    /// as a page to be edited.
    pub(super) fn open_as_document(&mut self) {
        let doc = &self.docs[self.active];
        let whole = doc.path_or_name().file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let name = whole.rsplit('\u{203A}').next().unwrap_or(&whole).trim().to_string();
        let bytes = self.document_bytes();
        let converted = crate::legacy_docs::detect(&name, &bytes).ok_or_else(|| crate::i18n::tr("This isn't a document Limoniter can convert.").to_string()).and_then(|kind| crate::legacy_docs::convert(kind, &bytes));
        let converted = match converted {
            Ok(converted) => converted,
            Err(problem) => return self.message("Open as a document", problem),
        };
        let rtf = crate::legacy_docs::to_rtf(&converted);
        let stem = Path::new(&name).file_stem().map_or(name.clone(), |s| s.to_string_lossy().into_owned());
        let preset = self.new_file_preset_now();
        let mut fresh = Document::untitled(format!("{stem}.rtf"), preset);
        fresh.text.set_content(rtf.split('\n').map(str::to_string).collect());
        fresh.preview_view = settings::PreviewView::Visual;
        self.docs.push(fresh);
        self.active = self.docs.len() - 1;
        self.pending_focus = true;
        if !converted.notes.is_empty() {
            self.message("Open as a document", crate::i18n::tf!("Opened {}, from {}.\n\n{}", stem, converted.format, converted.notes.join("\n")));
        }
    }

    /// Screenshot step: the file in front, edited as a page, with the caret at `line/column` (both from 1), and from
    /// there to `line/column` selected if two places are given: `visual-rtf:3/5` or `visual-rtf:3/5-4/10`.
    pub(super) fn visual_rtf_screenshot_step(&mut self, value: &str) {
        let place = |text: &str| {
            let (line, column) = text.split_once('/').unwrap_or((text, "1"));
            (line.trim().parse::<usize>().unwrap_or(1).saturating_sub(1), column.trim().parse::<usize>().unwrap_or(1).saturating_sub(1))
        };
        let doc = self.doc();
        doc.preview_view = settings::PreviewView::Visual;
        match value.split_once('-') {
            Some((from, to)) => {
                let (from, to) = (place(from), place(to));
                doc.text.select_chars(from, to);
            }
            None => {
                let at = place(value);
                doc.text.move_caret_to_char(at.0, at.1);
            }
        }
        self.pending_focus = true;
    }

    /// Screenshot step: a button of the bar pressed: `rtf-act:bold`, `italic`, `underline`, `bullets`, `centre`...
    pub(super) fn visual_rtf_act_step(&mut self, value: &str) {
        use crate::visual_rtf_view::{Act, Toggle};
        let act = match value {
            "bold" => Act::Toggle(Toggle::Bold),
            "italic" => Act::Toggle(Toggle::Italic),
            "underline" => Act::Toggle(Toggle::Underline),
            "bullets" => Act::Bullets,
            "numbers" => Act::Numbers,
            "centre" => Act::Align(1),
            "right" => Act::Align(2),
            "justify" => Act::Align(3),
            "indent" => Act::Indent(360),
            "table" => Act::Table,
            "red" => Act::Colour(Some((255, 0, 0))),
            "yellow" => Act::Highlight(Some((255, 255, 0))),
            "serif" => Act::Font("Times New Roman".to_string()),
            "big" => Act::Size(24),
            _ => return,
        };
        let id = self.docs[self.active].id;
        let state = self.visual_rtf.entry(id).or_default();
        let doc = &mut self.docs[self.active];
        state.ensure(&doc.text);
        crate::visual_rtf_view::apply(&mut doc.text, state, act);
    }
}
