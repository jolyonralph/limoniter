//! A sound file's tags in the window: the Tags section of the sound preview, which edits the open file's own bytes (the
//! change lights up in the hex view, is one step of the hex view's undo, and is saved with Ctrl+S), and the pictures
//! that are opened in Paint joined to the tags, to be put back by Paint's Save.

use super::*;
use crate::i18n::{tf, tr};
use crate::sound_tags::{self as st, Container, Picture, Tags};
use crate::sound_tags_ui::{self as tags_ui, Act, TagsUi};

/// The biggest file whose tags are edited in its bytes (the tags are read from the whole file).
const MOST_BYTES: usize = 192 << 20;

/// A Paint tab joined to a picture in a sound's tags.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct TagLink {
    /// The tab of the sound file (open in the hex view or in the sound editor).
    pub owner: u64,
    /// Which picture; none for one not yet in the tags (it is added by the first put back).
    pub picture: Option<usize>,
    pub jpeg: bool,
}

/// The tags of the sound file in front, as the preview edits them.
pub(super) struct DocTags {
    doc: u64,
    /// The file as it was when the present step began, which the plan of each change is made from.
    base: Vec<u8>,
    /// The version of the hex buffer that the tags shown match.
    seen: u64,
    /// The tags as they were when the file was last saved or opened.
    original: Tags,
    working: Tags,
    ui: TagsUi,
    error: Option<String>,
    /// What is typed next starts a new step of undo.
    new_step: bool,
}

impl Limoniter {
    /// Makes the session for the tab at `index` match its bytes: read again when they have changed other than by this.
    fn sound_tags_sync(&mut self, index: usize) -> Result<(), String> {
        let doc = &self.docs[index];
        let (id, version) = (doc.id, doc.hex.version());
        if self.sound_tags.as_ref().is_some_and(|t| t.doc == id && t.seen == version) {
            return Ok(());
        }
        if doc.hex.len() > MOST_BYTES {
            return Err(tr("This file is too big to edit its tags here.").to_string());
        }
        let bytes = doc.hex.bytes();
        let clean = !doc.hex.is_modified();
        let keep = self.sound_tags.take().filter(|t| t.doc == id);
        match st::read(&bytes) {
            Ok(tags) => {
                let (original, ui) = match keep {
                    // Saved: what is in the file now is what the tags go back to.
                    Some(t) if !clean => (t.original, t.ui),
                    Some(t) => (tags.clone(), t.ui),
                    None => (tags.clone(), TagsUi::default()),
                };
                self.sound_tags = Some(Box::new(DocTags { doc: id, base: bytes, seen: version, original, working: tags, ui, error: None, new_step: true }));
                self.sound_tags_to_limamp(index);
                Ok(())
            }
            Err(e) => Err(e),
        }
    }

    /// The tags changed: the file's bytes are rewritten to match, as one step of undo with the typing before it.
    fn sound_tags_apply(&mut self, index: usize) -> Result<(), String> {
        let Some(mut t) = self.sound_tags.take() else { return Ok(()) };
        let doc = &mut self.docs[index];
        let merge = !t.new_step && doc.hex.can_merge_rewrite();
        if !merge {
            t.base = doc.hex.bytes();
        }
        let result = st::plan(&t.base, &t.working).map(|splices| {
            let tuples: Vec<(usize, usize, &[u8])> = splices.iter().map(|s| (s.at, s.remove, &s.insert[..])).collect();
            doc.hex.rewrite(&tuples, merge);
            t.seen = doc.hex.version();
            t.new_step = false;
        });
        t.error = result.as_ref().err().cloned();
        self.sound_tags = Some(t);
        if result.is_ok() {
            self.sound_tags_to_limamp(index);
        }
        result
    }

    /// The title and artist of the tags being edited, handed to LimAmp for the file's entries in its lists, so its
    /// playlist and its playing track show them at once.
    fn sound_tags_to_limamp(&mut self, index: usize) {
        let Some(path) = self.docs[index].path.clone() else { return };
        let Some(t) = self.sound_tags.as_ref() else { return };
        let (title, artist) = (t.working.get(st::Std::Title), t.working.get(st::Std::Artist));
        self.limamp_retitle(&path, &title, &artist);
    }

    /// Under the player: what the file says of itself, then the Tags section.
    pub(super) fn draw_sound_preview(&mut self, ui: &mut Ui) {
        let index = self.active;
        let editable = self.docs[index].hex_mode && Container::of_bytes(&self.docs[index].hex.read(0, 4096)).is_some();
        let folder = self.docs[index].path.as_deref().and_then(Path::parent).map(Path::to_path_buf);
        if !editable {
            return preview::draw_in(ui, &self.preview_blocks, folder.as_deref());
        }
        self.sound_tags_drawn = Some((self.docs[index].id, ui.ctx().cumulative_pass_nr()));
        let area = ui.available_rect_before_wrap();
        ui.allocate_rect(area, egui::Sense::hover());
        let mut contained = ui.new_child(egui::UiBuilder::new().max_rect(area).layout(egui::Layout::top_down(egui::Align::Min)));
        contained.set_clip_rect(area.intersect(ui.clip_rect()));
        egui::ScrollArea::vertical().id_salt("preview-scroll").auto_shrink([false, false]).show(&mut contained, |ui| {
            ui.set_min_width(ui.available_width());
            preview::draw_inline(ui, &self.preview_blocks);
            ui.add_space(8.0);
            ui.separator();
            ui.label(RichText::new(tr("Tags")).size(16.0).strong());
            self.sound_tags_section(ui, index);
        });
    }

    fn sound_tags_section(&mut self, ui: &mut Ui, index: usize) {
        if let Err(why) = self.sound_tags_sync(index) {
            ui.label(RichText::new(why).color(theme::text_faint()));
            return;
        }
        let Some(mut t) = self.sound_tags.take() else { return };
        // A sound file that opened read-only only so its bytes aren't changed by hand still has its tags edited here, as
        // they're written back properly.
        let read_only = self.docs[index].hex.read_only && self.docs[index].fragile.is_none();
        let (dirty, can_save) = (t.working != t.original, self.docs[index].hex.is_modified() && !read_only);
        let out = ui.add_enabled_ui(!read_only, |ui| tags_ui::show(ui, &mut t.working, &mut t.ui, dirty, can_save)).inner;
        if let Some(why) = &t.error {
            ui.label(RichText::new(why).color(theme::text_faint()));
        }
        if out.fresh {
            t.new_step = true;
        }
        let mut changed = out.changed;
        let (doc_id, name) = (self.docs[index].id, self.docs[index].name());
        let mut paint = None;
        for act in out.acts {
            match act {
                Act::Revert => {
                    t.working = t.original.clone();
                    t.new_step = true;
                    changed = true;
                }
                Act::SaveTags => {
                    self.sound_tags = Some(t);
                    self.save_with_hooks(index);
                    return;
                }
                Act::EditInPaint(i) => paint = t.working.pictures.get(i).map(|p| (Some(i), p.bytes.to_vec(), p.is_jpeg())),
                Act::NewInPaint(size) => paint = tags_ui::blank_square(size).ok().map(|b| (None, b, false)),
            }
        }
        self.sound_tags = Some(t);
        if changed {
            let _ = self.sound_tags_apply(index);
        }
        if let Some((picture, bytes, jpeg)) = paint {
            self.tags_open_in_paint(doc_id, picture, bytes, jpeg, &name);
        }
    }

    /// Steps for a picture of the tags: `edit` opens the first picture in Paint joined to the file, `new` a new square one,
    /// and `type:Title=text` types a tag into the file.
    pub(super) fn sound_tags_screenshot_step(&mut self, value: &str) {
        let index = self.active;
        if self.sound_tags_sync(index).is_err() {
            return;
        }
        let (doc_id, name) = (self.docs[index].id, self.docs[index].name());
        match value {
            "edit" => {
                if let Some(p) = self.sound_tags.as_ref().and_then(|t| t.working.pictures.first().cloned()) {
                    self.tags_open_in_paint(doc_id, Some(0), p.bytes.to_vec(), p.is_jpeg(), &name);
                }
            }
            "new" => {
                if let Ok(bytes) = tags_ui::blank_square(500) {
                    self.tags_open_in_paint(doc_id, None, bytes, false, &name);
                }
            }
            _ => {
                if let Some((field, text)) = value.strip_prefix("type:").and_then(|v| v.split_once('='))
                    && let Some(std) = st::Std::ALL.into_iter().find(|s| s.label() == field)
                    && let Some(t) = self.sound_tags.as_mut()
                {
                    t.working.set(std, text);
                    t.new_step = true;
                    let _ = self.sound_tags_apply(index);
                }
            }
        }
    }

    /// A picture of a sound's tags in a Paint tab joined to it.
    pub(super) fn tags_open_in_paint(&mut self, owner: u64, picture: Option<usize>, bytes: Vec<u8>, jpeg: bool, name: &str) {
        let file = if jpeg { "cover.jpg" } else { "cover.png" };
        match crate::paint::files::load(file, bytes) {
            Ok(page) => {
                self.open_paint_page(page, None);
                if let Some(doc) = self.docs.get_mut(self.active) {
                    doc.untitled = tf!("Picture of {name}");
                    if let Some(tab) = doc.paint.as_deref_mut() {
                        tab.tag_link = Some(TagLink { owner, picture, jpeg });
                    }
                }
            }
            Err(e) => self.message("Limonite Paint", tf!("The picture couldn't be opened.\n\n{e}")),
        }
    }

    /// Puts bytes of a PNG or JPEG into a picture of a sound's tags (a new one when `picture` is none or gone), and gives
    /// which it is.
    pub(super) fn tags_put_picture(&mut self, owner: u64, picture: Option<usize>, bytes: Vec<u8>) -> Result<usize, String> {
        let Some(at) = self.docs.iter().position(|d| d.id == owner) else {
            return Err(tr("The sound file these tags belong to has been closed.").to_string());
        };
        fn put(pictures: &mut Vec<Picture>, picture: Option<usize>, bytes: Vec<u8>) -> Result<usize, String> {
            let media = st::media_type_of(&bytes).ok_or_else(|| tr("The picture is neither a PNG nor a JPEG.").to_string())?;
            if let Some(p) = picture.and_then(|i| pictures.get_mut(i).map(|p| (i, p))) {
                p.1.bytes = bytes.into();
                p.1.media_type = media.to_string();
                return Ok(p.0);
            }
            let kind = if pictures.iter().any(|p| p.kind == 3) { 0 } else { 3 };
            pictures.push(Picture { kind, media_type: media.to_string(), description: String::new(), bytes: bytes.into() });
            Ok(pictures.len() - 1)
        }
        if let Some(tab) = self.docs[at].sound.as_mut() {
            return put(&mut tab.tags.pictures, picture, bytes);
        }
        self.sound_tags_sync(at)?;
        let Some(t) = self.sound_tags.as_mut() else { return Err(tr("The tags can't be edited.").to_string()) };
        let i = put(&mut t.working.pictures, picture, bytes)?;
        t.new_step = true;
        self.sound_tags_apply(at)?;
        Ok(i)
    }

    /// Paint's Save (or Put back) for a picture joined to a sound's tags.
    pub(super) fn paint_put_back_tags(&mut self, index: usize) -> bool {
        let Some(tab) = self.docs[index].paint.as_deref() else { return false };
        let Some(link) = tab.tag_link.clone() else { return false };
        let bytes = if link.jpeg { crate::paint::files::jpeg_bytes(&tab.editor.page, 92, [255, 255, 255]) } else { crate::paint::files::png_bytes(&tab.editor.page) };
        match bytes.and_then(|b| self.tags_put_picture(link.owner, link.picture, b)) {
            Ok(i) => {
                if let Some(tab) = self.docs[index].paint.as_deref_mut() {
                    tab.editor.mark_saved();
                    if let Some(l) = tab.tag_link.as_mut() {
                        l.picture = Some(i);
                    }
                }
                true
            }
            Err(e) => {
                self.message("Limonite Paint", tf!("The picture couldn't be put back.\n\n{e}"));
                false
            }
        }
    }
}

#[cfg(test)]
#[path = "sound_tags_host_tests.rs"]
mod tests;
