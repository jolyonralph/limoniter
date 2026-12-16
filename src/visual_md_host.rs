//! The window's side of visual Markdown editing (Settings, the view switch and Show › Preview › Visual editing): which
//! tabs it can be used on, and drawing it for the tab in front. The editor itself is `visual_md_view`.

use super::*;

impl Limoniter {
    /// Visual editing is for Markdown files kept in memory, in text mode.
    pub(super) fn visual_md_allowed(doc: &Document) -> bool {
        !doc.placeholder && !doc.hex_mode && !doc.text.is_disk_backed() && matches!(Self::preview_kind(doc), Some(preview::Kind::Markdown))
    }

    /// Draws the tab in front as the page it makes, to be edited there.
    pub(super) fn visual_md_view(&mut self, ui: &mut Ui, index: usize, input_on: bool) {
        let doc = &mut self.docs[index];
        doc.update_syntax();
        let folder = doc.path.as_deref().and_then(Path::parent).map(Path::to_path_buf);
        let state = self.visual_md.entry(doc.id).or_default();
        state.path = doc.path.clone();
        crate::visual_md_view::show(ui, &mut doc.text, state, &mut self.clip, folder.as_deref(), input_on);
        if let Some(why) = state.notice.take() {
            self.message("Picture", why);
        }
        let state = self.visual_md.entry(self.docs[index].id).or_default();
        // A link to a file beside this one, Ctrl+clicked: opened here, keeping the way of looking at it.
        if let (Some(link), Some(folder)) = (state.followed.take(), folder) {
            let path = folder.join(link);
            if self.open_path(&path) && self.docs[self.active].path.as_deref().is_some_and(|p| same_path(p, &path)) {
                self.docs[self.active].preview_view = settings::PreviewView::Visual;
            }
        }
    }

    /// Pictures dropped on the page of a Markdown file being edited as it reads are saved beside the file and linked at
    /// the caret. False if they aren't for that (the page isn't in front, the pointer isn't over it, or something
    /// that isn't a picture was dropped), so that they open as files do.
    pub(super) fn drop_on_visual_md(&mut self, ctx: &egui::Context, dropped: &[PathBuf]) -> bool {
        if dropped.is_empty() || !dropped.iter().all(|path| path.is_file() && crate::visual_md_pictures::is_picture(path)) {
            return false;
        }
        let index = self.active;
        let doc = &self.docs[index];
        if doc.preview_view != settings::PreviewView::Visual || doc.table.is_some() || doc.split.is_some() || !Self::visual_md_allowed(doc) {
            return false;
        }
        let Some(pointer) = ctx.input(|i| i.pointer.hover_pos().or(i.pointer.latest_pos())) else { return false };
        if !self.visual_md.get(&doc.id).is_some_and(|state| state.area.contains(pointer)) {
            return false;
        }
        let pictures: Vec<crate::visual_md_pictures::Picture> = dropped.iter().cloned().map(crate::visual_md_pictures::Picture::File).collect();
        let doc = &mut self.docs[index];
        let path = doc.path.clone();
        if let Err(why) = crate::visual_md_pictures::insert(&mut doc.text, path.as_deref(), &pictures) {
            self.message("Picture", why);
        }
        true
    }

    /// Screenshot step: the file in front, edited as it reads, with the caret at `line/column` (both from 1), and
    /// from there to `line/column` selected if two places are given: `visual-md:3/5` or `visual-md:3/5-4/10` (steps
    /// are separated by commas, so the place can't be).
    pub(super) fn visual_md_screenshot_step(&mut self, value: &str) {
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
}
