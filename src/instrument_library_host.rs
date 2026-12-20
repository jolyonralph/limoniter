//! The sample library in the window: the library box (folders on the left, the folder's instruments on the
//! right, search across all of them, a short preview that takes part in the one-sound rule), the Save to the
//! library box with its name, folder and note, and the ways in and out: the sound editor's selection saved, an
//! instrument opened in it and put back, and the tracker's sample slots filled from the library or added to it.
//! What the files hold and the folder work are `instrument_library`; what a slot makes of an instrument is
//! `instrument_slots`.

use super::sound_edit_host::SoundCmd;
use super::sound_edit_screen::{LibLink, SoundTab};
use super::*;
use crate::audio_out::{self as ao, Settings};
use crate::i18n::{tf, tr};
use crate::instrument_library::{Entry, InsLoop, Instrument, Library, Source};
use crate::instrument_slots::{self as slots, Fit};
use crate::sound_edit::{LoopKind, Wave};
use crate::sound_pitch as pitch;
use crate::sound_play::{Playback, Player};
use std::path::{Path, PathBuf};

/// What to carry on with when the setup box is done.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Then {
    Nothing,
    /// A library command, for the tab with this number.
    Command(SoundCmd, u64),
    /// Save the selection of the sound in the tab with this number.
    SaveSelection(u64),
    /// Save what was recorded from the synthesizer.
    SaveTake,
}

/// The Set up the sample library box, asked the first time the library is used.
pub struct SetupBox {
    pub folder: String,
    pub starters: bool,
    pub then: Then,
    pub said: String,
    /// Whether the folder suggested already has instruments in it.
    pub has_some: bool,
}

impl SetupBox {
    pub fn new(then: Then, suggested: PathBuf) -> SetupBox {
        let has_some = Library::new(suggested.clone()).has_instruments();
        SetupBox { folder: suggested.display().to_string(), starters: true, then, said: String::new(), has_some }
    }
}

/// What an instrument chosen in the library box is for, besides looking at it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LibTarget {
    Browse,
    /// A song (by its tab's number) whose chosen sample slot it can go into.
    Song(u64),
}

/// What the library box asks the window to do, after it's drawn.
enum Act {
    Play(PathBuf),
    Stop,
    Rename(PathBuf, String),
    Delete(PathBuf),
    Move(PathBuf, PathBuf),
    NewFolder(PathBuf, String),
    Open(PathBuf),
    Put(PathBuf),
    ImportFiles(PathBuf),
    ImportFolder(PathBuf),
    AddStarters,
}

/// The library box.
pub struct LibraryBox {
    pub lib: Library,
    pub target: LibTarget,
    /// The folder being looked at, from the library's own.
    pub folder: PathBuf,
    pub selected: Option<PathBuf>,
    pub search: String,
    pub new_folder: String,
    pub rename: Option<(PathBuf, String)>,
    pub move_choice: Option<(PathBuf, PathBuf)>,
    /// Restore an 8-bit instrument to 16 bits on the way into a PC song.
    pub restore: bool,
    /// Whether choosing a row plays it (remembered).
    pub play_chosen: bool,
    /// Things asked for outside the drawing (a row chosen), done with the rest at the next frame.
    queued: Vec<Act>,
    pub said: String,
    folders: Vec<PathBuf>,
    entries: Vec<Entry>,
    detail: Option<(PathBuf, Instrument)>,
    shown_for: Option<(PathBuf, String)>,
    stale: bool,
    preview: Option<Playback>,
}

impl LibraryBox {
    pub fn new(lib: Library, target: LibTarget) -> LibraryBox {
        LibraryBox { lib, target, folder: PathBuf::new(), selected: None, search: String::new(), new_folder: String::new(), rename: None, move_choice: None, restore: false, play_chosen: crate::instrument_library::play_when_chosen(), queued: Vec::new(), said: String::new(), folders: Vec::new(), entries: Vec::new(), detail: None, shown_for: None, stale: true, preview: None }
    }

    /// Whether a preview is sounding.
    pub fn previewing(&self) -> bool {
        self.preview.as_ref().is_some_and(|p| !p.ended())
    }

    pub fn stop_preview(&mut self) {
        self.preview = None;
    }

    pub fn refresh(&mut self) {
        self.stale = true;
    }

    /// The lists, read again when what they show has changed.
    fn update(&mut self) {
        let key = (self.folder.clone(), self.search.clone());
        if self.stale || self.shown_for.as_ref() != Some(&key) {
            self.folders = self.lib.all_folders();
            self.entries = if self.search.trim().is_empty() { self.lib.instruments(&self.folder) } else { self.lib.search(&self.search) };
            self.shown_for = Some(key);
            self.stale = false;
            if !self.folders.contains(&self.folder) {
                self.folder = PathBuf::new();
            }
            if self.selected.as_ref().is_some_and(|s| !self.lib.path(s).is_ok_and(|p| p.exists())) {
                self.selected = None;
            }
            self.detail = None;
        }
        if let Some(sel) = &self.selected
            && self.detail.as_ref().is_none_or(|(p, _)| p != sel)
        {
            self.detail = self.lib.load(sel).ok().map(|i| (sel.clone(), i));
        }
        if self.preview.as_ref().is_some_and(Playback::ended) {
            self.preview = None;
        }
    }
}

/// A folder's name for showing: its last part, or the library's own.
fn folder_label(rel: &Path) -> String {
    rel.file_name().map_or_else(|| tr("The library").to_string(), |n| n.to_string_lossy().into_owned())
}

/// A folder's whole way, for choosing among them.
fn folder_path(rel: &Path) -> String {
    if rel.as_os_str().is_empty() { tr("The library").to_string() } else { rel.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect::<Vec<_>>().join(" / ") }
}

fn length_text(e: &Entry) -> String {
    format!("{:.2} s", e.frames as f64 / f64::from(e.rate.max(1)))
}

/// A row of the folder tree or the list that can be picked up and dropped on a folder.
fn row(ui: &mut egui::Ui, text: &str, selected: bool, payload: &Path) -> egui::Response {
    let r = ui.add(egui::Button::selectable(selected, text).sense(egui::Sense::click_and_drag()));
    r.dnd_set_drag_payload(payload.to_path_buf());
    r
}

/// A small picture of a sound in a row: its shape, with its loop tinted.
fn draw_picture(ui: &mut egui::Ui, e: &Entry) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(crate::instrument_library::PICTURE_WIDTH as f32, 20.0), egui::Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 2.0, egui::Color32::from_black_alpha(50));
    if let Some((a, b)) = e.loop_range
        && e.frames > 0
    {
        let x = |f: usize| rect.min.x + rect.width() * f as f32 / e.frames as f32;
        painter.rect_filled(egui::Rect::from_min_max(egui::pos2(x(a), rect.min.y), egui::pos2(x(b).max(x(a) + 1.0), rect.max.y)), 0.0, egui::Color32::from_rgb(90, 200, 120).gamma_multiply(0.3));
    }
    let mid = rect.center().y;
    let colour = theme::accent();
    for (i, &(lo, hi)) in e.picture.iter().enumerate() {
        let x = rect.min.x + i as f32 + 0.5;
        let (y0, y1) = (mid - f32::from(hi) / 128.0 * 9.0, mid - f32::from(lo) / 128.0 * 9.0);
        painter.line_segment([egui::pos2(x, y0.min(y1 - 1.0)), egui::pos2(x, y1.max(y0 + 1.0))], egui::Stroke::new(1.0, colour));
    }
}

/// A row chosen: it's the one looked at, and plays if choosing does.
fn chosen(b: &mut LibraryBox, rel: &Path, acts: &mut Vec<Act>) {
    b.selected = Some(rel.to_path_buf());
    if b.play_chosen {
        acts.push(Act::Play(rel.to_path_buf()));
    }
}

fn draw_library(ctx: &egui::Context, b: &mut LibraryBox, acts: &mut Vec<Act>) -> (bool, Option<egui::Rect>) {
    b.update();
    acts.append(&mut b.queued);
    let mut close = false;
    let shown = crate::fit::Dialog::new(tr("Sample library")).collapsible(false).resizable(true).default_width(900.0).default_height(520.0).show(ctx, |ui| {
        ui.horizontal(|ui| {
            ui.label(tr("Search"));
            ui.add(egui::TextEdit::singleline(&mut b.search).desired_width(220.0).hint_text(tr("a name, folder or note, in every folder")));
            if !b.search.is_empty() && ui.small_button("\u{2715}").clicked() {
                b.search.clear();
            }
            ui.separator();
            if ui.checkbox(&mut b.play_chosen, tr("Play when chosen")).on_hover_text(tr("A click on a row plays it through the speakers. Space plays the chosen row either way")).changed() && !cfg!(test) {
                crate::instrument_library::set_play_when_chosen(b.play_chosen);
            }
            ui.separator();
            ui.label(egui::RichText::new(b.lib.root.display().to_string()).small().color(theme::text_dim()));
        });
        ui.separator();
        ui.horizontal_top(|ui| {
            // The folders.
            ui.vertical(|ui| {
                ui.set_width(230.0);
                egui::ScrollArea::vertical().id_salt("lib-folders").max_height(300.0).auto_shrink([false, false]).show(ui, |ui| {
                    for f in b.folders.clone() {
                        let depth = f.components().count();
                        ui.horizontal(|ui| {
                            ui.add_space(depth as f32 * 12.0);
                            let r = row(ui, &folder_label(&f), b.folder == f && b.search.trim().is_empty(), &f);
                            if r.clicked() {
                                b.folder = f.clone();
                                b.search.clear();
                            }
                            if let Some(from) = r.dnd_release_payload::<PathBuf>() {
                                acts.push(Act::Move((*from).clone(), f.clone()));
                            }
                            crate::fit::context_menu(&r, |ui| {
                                if !f.as_os_str().is_empty() && ui.button(tr("Rename")).clicked() {
                                    b.rename = Some((f.clone(), folder_label(&f)));
                                    ui.close();
                                }
                                if !f.as_os_str().is_empty() && ui.button(tr("Move to\u{2026}")).clicked() {
                                    b.move_choice = Some((f.clone(), PathBuf::new()));
                                    ui.close();
                                }
                                if !f.as_os_str().is_empty() && ui.button(tr(crate::trash::MOVE_TO_BIN)).clicked() {
                                    acts.push(Act::Delete(f.clone()));
                                    ui.close();
                                }
                            });
                        });
                    }
                });
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut b.new_folder).desired_width(110.0).hint_text(tr("folder name")));
                    let ok = !b.new_folder.trim().is_empty();
                    if ui.add_enabled(ok, egui::Button::new(tr("New folder"))).on_hover_text(tr("Makes it inside the folder chosen above (a subfolder), or in the library itself if that is chosen")).clicked() {
                        acts.push(Act::NewFolder(b.folder.clone(), b.new_folder.clone()));
                    }
                });
                ui.horizontal(|ui| {
                    if ui.button(tr("Rename folder")).clicked() && !b.folder.as_os_str().is_empty() {
                        b.rename = Some((b.folder.clone(), folder_label(&b.folder)));
                    }
                    if ui.button(tr("Delete folder")).on_hover_text(tr(crate::trash::MOVE_TO_BIN)).clicked() && !b.folder.as_os_str().is_empty() {
                        acts.push(Act::Delete(b.folder.clone()));
                    }
                });
            });
            ui.separator();
            // The instruments.
            ui.vertical(|ui| {
                let searching = !b.search.trim().is_empty();
                ui.label(egui::RichText::new(if searching { tf!("Found in every folder: {}", b.entries.len()) } else { folder_path(&b.folder) }).strong());
                egui::ScrollArea::both().id_salt("lib-entries").max_height(260.0).auto_shrink([false, false]).show(ui, |ui| {
                    if b.entries.is_empty() {
                        ui.label(egui::RichText::new(if searching { tr("Nothing by that name.") } else { tr("No instruments in this folder. Save a selection from the sound editor, add a sample from the tracker, or import sound files.") }).color(theme::text_dim()));
                    }
                    egui::Grid::new("lib-grid").striped(true).num_columns(9).spacing([12.0, 3.0]).show(ui, |ui| {
                        for h in ["", tr("Name"), tr("Length"), tr("Rate"), tr("Depth"), tr("Note"), tr("Loop"), tr("From"), if searching { tr("Folder") } else { "" }] {
                            ui.label(egui::RichText::new(h).strong());
                        }
                        ui.end_row();
                        for e in b.entries.clone() {
                            draw_picture(ui, &e);
                            let r = row(ui, &e.name, b.selected.as_ref() == Some(&e.rel), &e.rel);
                            // Space on the chosen row plays it, whether or not choosing does.
                            let space = r.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Space));
                            if r.clicked() {
                                chosen(b, &e.rel, acts);
                            }
                            if space {
                                acts.push(Act::Play(e.rel.clone()));
                            }
                            if r.double_clicked() {
                                acts.push(Act::Open(e.rel.clone()));
                            }
                            crate::fit::context_menu(&r, |ui| {
                                if ui.button(tr("Play")).clicked() {
                                    acts.push(Act::Play(e.rel.clone()));
                                    ui.close();
                                }
                                if ui.button(tr("Open in the sound editor")).clicked() {
                                    acts.push(Act::Open(e.rel.clone()));
                                    ui.close();
                                }
                                if ui.button(tr("Rename")).clicked() {
                                    b.rename = Some((e.rel.clone(), e.name.clone()));
                                    ui.close();
                                }
                                if ui.button(tr("Move to\u{2026}")).clicked() {
                                    b.move_choice = Some((e.rel.clone(), e.rel.parent().map(Path::to_path_buf).unwrap_or_default()));
                                    ui.close();
                                }
                                if ui.button(tr(crate::trash::MOVE_TO_BIN)).clicked() {
                                    acts.push(Act::Delete(e.rel.clone()));
                                    ui.close();
                                }
                            });
                            ui.label(length_text(&e));
                            ui.label(format!("{} Hz", e.rate));
                            ui.label(tf!("{}-bit", e.bits));
                            ui.label(e.note.map_or_else(|| "\u{2013}".to_string(), pitch::describe));
                            ui.label(match e.loop_range {
                                Some((a, z)) if e.looped => tf!("loop {} to {}", a, z),
                                _ => String::new(),
                            });
                            ui.label(&e.from);
                            if searching {
                                ui.label(folder_path(e.rel.parent().unwrap_or(Path::new(""))));
                            }
                            ui.end_row();
                        }
                    });
                });
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    let has = b.selected.is_some();
                    let playing = b.previewing();
                    if ui.add_enabled(has || playing, egui::Button::new(if playing { tr("Stop") } else { tr("Play") })).clicked()
                        && let Some(sel) = b.selected.clone()
                    {
                        acts.push(if playing { Act::Stop } else { Act::Play(sel) });
                    }
                    if ui.add_enabled(has, egui::Button::new(tr("Rename"))).clicked()
                        && let Some(sel) = &b.selected
                    {
                        let name = b.detail.as_ref().map_or_else(|| folder_label(sel), |(_, i)| i.name.clone());
                        b.rename = Some((sel.clone(), name));
                    }
                    if ui.add_enabled(has, egui::Button::new(tr("Move to\u{2026}"))).clicked()
                        && let Some(sel) = &b.selected
                    {
                        b.move_choice = Some((sel.clone(), sel.parent().map(Path::to_path_buf).unwrap_or_default()));
                    }
                    if ui.add_enabled(has, egui::Button::new(tr(crate::trash::MOVE_TO_BIN))).clicked()
                        && let Some(sel) = b.selected.clone()
                    {
                        acts.push(Act::Delete(sel));
                    }
                    ui.separator();
                    if ui.add_enabled(has, egui::Button::new(tr("Open in the sound editor"))).clicked()
                        && let Some(sel) = b.selected.clone()
                    {
                        acts.push(Act::Open(sel));
                    }
                    if let LibTarget::Song(_) = b.target {
                        if ui.add_enabled(has, egui::Button::new(tr("Put into the song's sample"))).on_hover_text(tr("Into the sample slot chosen in the song: converted to the song's kind, with its loop, and tuned so each key plays its own note. One undo step")).clicked()
                            && let Some(sel) = b.selected.clone()
                        {
                            acts.push(Act::Put(sel));
                        }
                        ui.checkbox(&mut b.restore, tr("Restore 8-bit to 16 bits (a PC song)"));
                    }
                });
                if let Some((_, ins)) = &b.detail {
                    ui.separator();
                    ui.label(egui::RichText::new(tr("Where it came from")).strong());
                    if !ins.comment.is_empty() {
                        ui.label(&ins.comment);
                    }
                    let lines = ins.source.lines();
                    if lines.is_empty() {
                        ui.label(egui::RichText::new(tr("Nothing is known of where this one came from.")).color(theme::text_dim()));
                    }
                    for l in lines {
                        ui.label(egui::RichText::new(l).small());
                    }
                }
            });
        });
        // Renaming and moving, where the folder tree's own list can't ask.
        if let Some((rel, mut text)) = b.rename.take() {
            ui.separator();
            let (mut ok, mut cancel) = (false, false);
            ui.horizontal(|ui| {
                ui.label(tr("New name"));
                let r = ui.add(egui::TextEdit::singleline(&mut text).desired_width(240.0));
                if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    ok = true;
                }
                ok |= ui.button(tr("Rename")).clicked();
                cancel = ui.button(tr("Cancel")).clicked();
            });
            if ok {
                acts.push(Act::Rename(rel, text));
            } else if !cancel {
                b.rename = Some((rel, text));
            }
        }
        if let Some((rel, mut to)) = b.move_choice.take() {
            ui.separator();
            let (mut ok, mut cancel) = (false, false);
            ui.horizontal(|ui| {
                ui.label(tf!("Move {} to", rel.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()));
                egui::ComboBox::from_id_salt("lib-move-to").width(220.0).selected_text(folder_path(&to)).show_ui(ui, |ui| {
                    for f in &b.folders {
                        ui.selectable_value(&mut to, f.clone(), folder_path(f));
                    }
                });
                ok = ui.button(tr("Move")).clicked();
                cancel = ui.button(tr("Cancel")).clicked();
            });
            if ok {
                acts.push(Act::Move(rel, to));
            } else if !cancel {
                b.move_choice = Some((rel, to));
            }
        }
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            if ui.button(tr("Import sound files\u{2026}")).on_hover_text(tr("WAV, 8SVX, AIFF and the other sound files, into the folder chosen. 8-bit files stay 8-bit")).clicked() {
                acts.push(Act::ImportFiles(b.folder.clone()));
            }
            if ui.button(tr("Import a folder\u{2026}")).clicked() {
                acts.push(Act::ImportFolder(b.folder.clone()));
            }
            if ui.button(tr("Add the starter instruments")).on_hover_text(tr("Limoniter's own drums, bass, leads, pads, keys, chip waves and effects, made in code and free to use. Only the ones that aren't there yet are added; none is written over")).clicked() {
                acts.push(Act::AddStarters);
            }
            if ui.button(tr("Show the library's folder")).clicked() {
                let _ = std::fs::create_dir_all(&b.lib.root);
                let _ = crate::platform::open_web_page(&b.lib.root.display().to_string());
            }
            close = ui.button(tr("Close")).clicked();
        });
        if !b.said.is_empty() {
            ui.label(egui::RichText::new(&b.said).color(theme::text_dim()));
        }
    });
    (close, shown.map(|s| s.response.rect))
}

/// Where a saved instrument came from, so the window can say it was saved there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    Sound(u64),
    Song(u64),
    /// Recorded in the synthesizer's tab with this number.
    Take(u64),
}

/// The Save to the sample library box.
pub struct SaveBox {
    pub lib: Library,
    pub origin: Origin,
    pub ins: Instrument,
    pub folder: PathBuf,
    pub new_folder: String,
    /// Whether it has a note, and the note's MIDI number.
    pub has_note: bool,
    pub note: f64,
    pub said: String,
    folders: Vec<PathBuf>,
    /// The name the box opened with.
    opened: String,
}

impl SaveBox {
    pub fn new(lib: Library, origin: Origin, mut ins: Instrument) -> SaveBox {
        let (has_note, note) = (ins.note.is_some(), ins.note.unwrap_or(60.0));
        let folders = lib.all_folders();
        // A disk-named instrument (`st-01:bassdrum`) opens with its disk's folder and its own name filled in.
        // (A sound's own title with a colon in it is left as it is until the person types one.)
        let opened = ins.name.clone();
        let folder = if matches!(origin, Origin::Song(_)) { lib.disk_target(&mut ins).unwrap_or_default() } else { PathBuf::new() };
        SaveBox { opened, lib, origin, ins, folder, new_folder: String::new(), has_note, note, said: String::new(), folders }
    }
}

impl Limoniter {
    /// The library: the folder chosen in the settings (a temporary one while testing, never the real one).
    pub(super) fn library(&self) -> Library {
        Library::new(match &self.inslib_root {
            Some(p) => p.clone(),
            None if cfg!(test) => std::env::temp_dir().join(format!("limoniter-test-library-{}", std::process::id())),
            None => crate::instrument_library::configured_root(),
        })
    }

    /// Whether the library has a place yet: until it has, any use of it asks first. (A test's own folder counts.)
    pub(super) fn library_ready(&self) -> bool {
        self.inslib_root.is_some() || (!cfg!(test) && crate::instrument_library::is_set_up())
    }

    /// True the first time it's asked in a frame (egui may run a frame again, and a click would be seen twice).
    pub(super) fn inslib_once(&mut self) -> bool {
        if self.inslib_acted == Some(self.inslib_frame) {
            return false;
        }
        self.inslib_acted = Some(self.inslib_frame);
        true
    }

    /// Opens the Set up the sample library box, to carry on with `then` after it.
    pub(super) fn ask_library_setup(&mut self, then: Then) {
        if self.inslib_setup.is_some() {
            return;
        }
        let in_use = self.library().root;
        let (documents, home) = crate::instrument_library::documents_and_home();
        let suggested = crate::instrument_library::suggested_root(&in_use, documents, home);
        self.inslib_setup = Some(Box::new(SetupBox::new(then, suggested)));
    }

    /// The box's Set up: the folder made and kept as the library's place, the starter instruments written if ticked, and
    /// what was asked carried on with. Whether it worked, and the instruments added.
    pub(super) fn library_set_up(&mut self, folder: &Path, starters: bool) -> Result<usize, String> {
        let lib = Library::new(folder.to_path_buf());
        lib.ensure()?;
        if cfg!(test) {
            self.inslib_root = Some(folder.to_path_buf());
        } else {
            crate::instrument_library::set_root(Some(folder));
        }
        if starters { lib.add_starters().map(|(added, _)| added) } else { Ok(0) }
    }

    /// A line for the tab (song or sound) at `doc`.
    fn library_say(&mut self, doc: u64, text: String) {
        match self.docs.iter_mut().find(|d| d.id == doc) {
            Some(d) if d.tracker.is_some() => {
                if let Some(t) = d.tracker.as_mut() {
                    t.said = text;
                }
            }
            Some(d) => {
                if let Some(t) = d.sound.as_mut() {
                    t.said = text;
                }
            }
            None => self.music_note = Some(text),
        }
    }

    pub(super) fn library_command(&mut self, cmd: SoundCmd) {
        let at = self.active;
        self.library_command_at(cmd, at);
    }

    pub(super) fn library_command_at(&mut self, cmd: SoundCmd, index: usize) {
        if !self.library_ready() {
            let id = self.docs.get(index).map_or(0, |d| d.id);
            self.ask_library_setup(Then::Command(cmd, id));
            return;
        }
        let lib = self.library();
        match cmd {
            SoundCmd::Library | SoundCmd::LibraryOpen => {
                let _ = lib.ensure();
                self.inslib = Some(Box::new(LibraryBox::new(lib, LibTarget::Browse)));
            }
            SoundCmd::TrackerFromLibrary => {
                let Some(id) = self.docs.get(index).filter(|d| d.tracker.is_some()).map(|d| d.id) else { return };
                let _ = lib.ensure();
                self.inslib = Some(Box::new(LibraryBox::new(lib, LibTarget::Song(id))));
            }
            SoundCmd::TrackerToLibrary => {
                let Some(d) = self.docs.get(index) else { return };
                let Some(tab) = d.tracker.as_ref() else { return };
                let n = tab.editor.sample;
                let amiga = tab.editor.module.target.is_amiga();
                let Some(slot) = tab.editor.module.slot(n).filter(|s| !s.data.is_empty()).cloned() else {
                    let id = d.id;
                    self.library_say(id, tr("There's no sample in this slot.").to_string());
                    return;
                };
                let mut ins = slots::from_slot(&slot, amiga, &d.name(), n);
                // The instrument's name in a PC song is the instrument's.
                let named = tab.editor.module.slot_name(n);
                if !named.is_empty() {
                    ins.name = named;
                }
                let id = d.id;
                self.inslib_save = Some(Box::new(SaveBox::new(lib, Origin::Song(id), ins)));
            }
            SoundCmd::TrackerAllToLibrary => self.library_add_all(index),
            _ => {}
        }
    }

    /// Every sample of the song at `index` added in a folder named after the song.
    pub(super) fn library_add_all(&mut self, index: usize) {
        let Some(d) = self.docs.get(index) else { return };
        let Some(tab) = d.tracker.as_ref() else { return };
        let id = d.id;
        let amiga = tab.editor.module.target.is_amiga();
        let song = d.name();
        let title = tab.editor.module.title_text();
        let folder_name = crate::instrument_library::file_stem_of(&if title.trim().is_empty() { Path::new(&song).file_stem().map_or_else(|| song.clone(), |s| s.to_string_lossy().into_owned()) } else { title.trim().to_string() });
        let items: Vec<Instrument> = (1..=tab.editor.module.slot_count())
            .filter_map(|n| {
                let slot = tab.editor.module.slot(n).filter(|s| !s.data.is_empty())?;
                let mut ins = slots::from_slot(slot, amiga, &song, n);
                let named = tab.editor.module.slot_name(n);
                if !named.is_empty() {
                    ins.name = named;
                }
                Some(ins)
            })
            .collect();
        if items.is_empty() {
            self.library_say(id, tr("There are no samples in this song.").to_string());
            return;
        }
        let lib = self.library();
        let mut folder = PathBuf::from(&folder_name);
        let mut k = 2;
        while lib.path(&folder).is_ok_and(|p| p.exists()) {
            folder = PathBuf::from(format!("{folder_name} {k}"));
            k += 1;
        }
        let (mut song_done, mut disk_done, mut already) = (0, 0, 0);
        let mut why = String::new();
        for mut ins in items {
            // A disk-named instrument goes to its disk's folder, unless that holds the very same one already.
            let (target, on_disk) = match lib.disk_target(&mut ins) {
                Some(f) => (f, true),
                None => (folder.clone(), false),
            };
            if on_disk && lib.holds_same(&target, &ins) {
                already += 1;
                continue;
            }
            match lib.save(&target, &ins) {
                Ok(_) if on_disk => disk_done += 1,
                Ok(_) => song_done += 1,
                Err(e) => why = e,
            }
        }
        let done = song_done + disk_done;
        let why_is_error = !why.is_empty();
        let text = if !why.is_empty() {
            why
        } else if disk_done == 0 && already == 0 {
            tf!("{} samples added to the library, in the folder {}.", done, folder.display())
        } else if song_done == 0 {
            tf!("{} samples added to the library, in their disks' folders; {} already there.", done, already)
        } else {
            tf!("{} samples added to the library: {} in the folder {}, {} in their disks' folders; {} already there.", done, song_done, folder.display(), disk_done, already)
        };
        let shown_folder = if song_done > 0 { folder.clone() } else { PathBuf::new() };
        let text = if why_is_error { text } else { tf!("{} The library is in {}.", text, lib.root.display()) };
        self.library_say(id, text.clone());
        if !why_is_error {
            self.inslib_done = Some((text, shown_folder));
        }
        if let Some(b) = self.inslib.as_mut() {
            b.refresh();
        }
    }

    /// The selection (or all) of the sound at `index`, made ready to save in the library.
    pub(super) fn library_save_selection(&mut self, index: usize) {
        if !self.library_ready() {
            let id = self.docs.get(index).map_or(0, |d| d.id);
            self.ask_library_setup(Then::SaveSelection(id));
            return;
        }
        let Some(doc) = self.docs.get(index) else { return };
        let Some(tab) = doc.sound.as_ref() else { return };
        let (a, b) = tab.range();
        if b <= a {
            let id = doc.id;
            self.library_say(id, tr("There's nothing to save there.").to_string());
            return;
        }
        let wave = &tab.sound.wave;
        let mono = wave.mixed(a, b);
        let amiga = tab.link.is_some_and(|l| l.amiga);
        let data: Vec<i16> = mono.iter().map(|v| (v.clamp(-1.0, 1.0) * 32767.0).round() as i16).collect();
        // A tracker sample on the Amiga is 8-bit already: what the editor shows is exactly its bytes.
        let (data, bits) = if amiga { (data.iter().map(|v| (v >> 8) << 8).collect(), 8) } else { (data, 16) };
        let rate = wave.rate.round() as u32;
        let meta = tab.sound.meta;
        let looped = (meta.kind != LoopKind::Off && meta.loop_end > a && meta.loop_start < b).then(|| InsLoop { pingpong: meta.kind == LoopKind::PingPong, start: meta.loop_start.max(a) - a, end: meta.loop_end.min(b) - a }).filter(|l| l.end > l.start);
        let note = pitch::detect(&mono, wave.rate).filter(|p| p.clarity > 0.5).map(|p| pitch::Note::of(p.hz).exact);
        let file = doc.name();
        let stem = Path::new(&file).file_stem().map_or_else(|| file.clone(), |s| s.to_string_lossy().into_owned());
        let title = tab.source_tags.iter().find(|(k, _)| k.eq_ignore_ascii_case("title")).map(|(_, v)| v.clone()).filter(|t| !t.is_empty());
        let mut source = Source {
            path: doc.path.as_ref().map(|p| p.display().to_string()).unwrap_or_default(),
            file: file.clone(),
            start_frame: a,
            end_frame: b,
            start_seconds: a as f64 / wave.rate.max(1.0),
            end_seconds: b as f64 / wave.rate.max(1.0),
            format: tab.format_name.clone(),
            rate: tab.settings.rate.round() as u32,
            bits: u32::from(tab.settings.bits),
            channels: wave.channels(),
            tags: tab.source_tags.clone(),
            added: Source::today(),
            ..Source::default()
        };
        let mut name = title.unwrap_or(stem);
        if let Some(link) = tab.link {
            // A sample being edited for a song: the module and slot it is, and its own name.
            if let Some(song) = self.docs.iter().find(|d| d.id == link.doc) {
                source.module = song.name();
                source.slot = link.sample;
                if let Some(t) = song.tracker.as_ref() {
                    let sample_name = t.editor.module.slot_name(link.sample);
                    if !sample_name.is_empty() {
                        name.clone_from(&sample_name);
                    }
                    source.sample_name = sample_name;
                }
            }
        }
        let ins = Instrument { name, comment: String::new(), rate, bits, data, note, looped, source };
        let id = doc.id;
        let lib = self.library();
        self.inslib_save = Some(Box::new(SaveBox::new(lib, Origin::Sound(id), ins)));
    }

    /// An instrument opened in the sound editor in a tab of its own.
    fn library_open_in_editor(&mut self, lib: &Library, rel: &Path) {
        let ins = match lib.load(rel) {
            Ok(i) => i,
            Err(why) => {
                if let Some(b) = self.inslib.as_mut() {
                    b.said = why;
                }
                return;
            }
        };
        let wave = Wave { rate: f64::from(ins.rate.max(1)), chans: vec![ins.floats()] };
        let settings = Settings { rate: wave.rate, channels: ao::Channels::Mono, bits: ins.bits, ..Settings::default() };
        let mut tab = SoundTab::new(wave, settings, tr("Sample library").to_string());
        if let Some(l) = ins.looped {
            tab.sound.meta.kind = if l.pingpong { LoopKind::PingPong } else { LoopKind::Forward };
            (tab.sound.meta.loop_start, tab.sound.meta.loop_end) = (l.start, l.end);
        }
        let name = ins.name.clone();
        tab.lib_link = Some(LibLink { root: lib.root.clone(), rel: rel.to_path_buf(), base: Instrument { data: Vec::new(), ..ins } });
        tab.said = tr("Put back into the sample library when it's done (File, Put back into the sample library, or Save).").to_string();
        // Already open: that tab comes to the front.
        if let Some(i) = self.docs.iter().position(|d| d.sound.as_ref().and_then(|s| s.lib_link.as_ref()).is_some_and(|l| l.rel == rel && l.root == lib.root)) {
            self.active = i;
            return;
        }
        self.music = None;
        self.open_sound_tab(tab, format!("{name} ({})", tr("sample library")), None);
    }

    /// The edited instrument written over its file in the library.
    pub(super) fn library_put_back(&mut self, index: usize) -> bool {
        let Some(tab) = self.docs.get(index).and_then(|d| d.sound.as_ref()) else { return false };
        let Some(link) = tab.lib_link.clone() else { return false };
        let wave = &tab.sound.wave;
        let mono = wave.mixed(0, wave.len());
        let mut ins = link.base;
        ins.rate = wave.rate.round().max(1.0) as u32;
        ins.data = mono.iter().map(|v| (v.clamp(-1.0, 1.0) * 32767.0).round() as i16).collect();
        if ins.bits == 8 {
            ins.data = ins.data.iter().map(|&v| ((i32::from(v) + 128) >> 8).clamp(-128, 127) as i16).map(|v| v << 8).collect();
        }
        let m = tab.sound.meta;
        let n = ins.data.len();
        ins.looped = (m.kind != LoopKind::Off && m.loop_end.min(n) > m.loop_start).then(|| InsLoop { pingpong: m.kind == LoopKind::PingPong, start: m.loop_start, end: m.loop_end.min(n) });
        let result = Library::new(link.root).overwrite(&link.rel, &ins);
        let tab = self.docs[index].sound.as_mut().expect("it was there");
        match result {
            Ok(()) => {
                tab.sound.mark_saved();
                tab.said = tf!("Put back into the sample library as {}.", ins.name);
                true
            }
            Err(why) => {
                tab.said = why;
                false
            }
        }
    }

    /// An instrument dragged from the library onto sample slot `n` of the song at `index`: the slot is chosen and the
    /// instrument goes in as From the sample library does.
    pub(super) fn tracker_library_drop(&mut self, index: usize, n: usize, rel: &Path) {
        if !self.inslib_once() {
            return;
        }
        let Some(doc) = self.docs.get_mut(index) else { return };
        let id = doc.id;
        let Some(tab) = doc.tracker.as_mut() else { return };
        tab.editor.select_sample(n as i32 - tab.editor.sample as i32);
        let restore = self.inslib.as_ref().is_some_and(|b| b.restore);
        let lib = self.library();
        if let Err(why) = self.library_put(&lib, rel, id, restore) {
            self.library_say(id, why);
        }
    }

    /// An instrument put into the chosen sample slot of the song with this tab number, as one undo step.
    pub(super) fn library_put(&mut self, lib: &Library, rel: &Path, song: u64, restore: bool) -> Result<String, String> {
        let ins = lib.load(rel)?;
        let Some(index) = self.docs.iter().position(|d| d.id == song && d.tracker.is_some()) else { return Err(tr("The song is closed.").into()) };
        let tab = self.docs[index].tracker.as_mut().expect("checked");
        let amiga = tab.editor.module.target.is_amiga();
        let placed = slots::to_slot(&ins, amiga, Fit { restore });
        let n = tab.editor.sample;
        let name = ins.name.clone();
        let slot = placed.slot;
        tab.editor.change_sample(|m, n| {
            m.put_slot(n, slot);
            m.set_slot_name(n, &name);
        });
        let mut said = tf!("Sample {n} is made from the instrument {}.", ins.name);
        if let Some(first) = placed.report.first() {
            said = format!("{said} {first}");
        }
        tab.said.clone_from(&said);
        Ok(said)
    }

    // ---------- Pictures ----------

    /// Steps for a picture of the library (LIMONITER_SHOT_STEPS): `inslib-demo:<folder>` makes a made-up library
    /// there and uses it; `inslib:<folder in it>;<instrument file>;<search>` opens the box; `inslib-starters:<folder>` writes the starter set there and uses it; `inslib-setup:<folder>` the first-use box; `inslib-edit:<file>` an instrument in the editor; `inslib-save` the box that
    /// saves the sound in front's selection; `inslib-song` the box for the song in front.
    pub(super) fn library_screenshot_step(&mut self, name: &str, value: &str) {
        match name {
            "inslib-demo" => {
                let root = PathBuf::from(value);
                make_demo_library(&Library::new(root.clone()));
                self.inslib_root = Some(root);
            }
            // The starter instruments written into a folder, which is then the library for the picture.
            "inslib-starters" => {
                let root = PathBuf::from(value);
                let _ = Library::new(root.clone()).add_starters();
                self.inslib_root = Some(root);
            }
            // The first-use box, suggesting the folder named.
            "inslib-setup" => self.inslib_setup = Some(Box::new(SetupBox::new(Then::Nothing, PathBuf::from(value)))),
            // An instrument opened in the sound editor, by its place in the library.
            "inslib-edit" => {
                let lib = self.library();
                self.library_open_in_editor(&lib, Path::new(value));
            }
            "inslib" | "inslib-song" => {
                let lib = self.library();
                let mut b = LibraryBox::new(lib, LibTarget::Browse);
                if name == "inslib-song"
                    && let Some(d) = self.docs.get(self.active).filter(|d| d.tracker.is_some())
                {
                    b.target = LibTarget::Song(d.id);
                }
                let mut parts = value.split(';');
                b.folder = PathBuf::from(parts.next().unwrap_or(""));
                b.selected = parts.next().filter(|s| !s.is_empty()).map(|s| b.folder.join(s));
                b.search = parts.next().unwrap_or("").to_string();
                self.inslib = Some(Box::new(b));
            }
            _ => {
                let at = self.active;
                self.library_save_selection(at);
                if let (Some(b), Some((folder, name))) = (self.inslib_save.as_mut(), value.split_once(';')) {
                    b.folder = PathBuf::from(folder);
                    b.ins.name = name.to_string();
                }
            }
        }
    }

    // ---------- The boxes ----------

    pub(super) fn library_boxes(&mut self, ctx: &egui::Context) {
        self.library_setup_box(ctx);
        self.library_done_box(ctx);
        self.library_box(ctx);
        self.library_save_box(ctx);
    }

    /// The first-use box: where the library goes, and whether to start with the starter instruments.
    fn library_setup_box(&mut self, ctx: &egui::Context) {
        let Some(mut b) = self.inslib_setup.take() else { return };
        let (mut go, mut cancel) = (false, false);
        crate::fit::Dialog::new(tr("Set up the sample library")).collapsible(false).resizable(false).show(ctx, |ui| {
            ui.set_min_width(480.0);
            ui.label(tr("The sample library keeps your instruments as ordinary sound files in a folder, ready to hear and to use in songs. Choose where that folder goes."));
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(tr("Folder"));
                ui.add(egui::TextEdit::singleline(&mut b.folder).desired_width(300.0));
                if ui.button(tr("Browse\u{2026}")).clicked() && !cfg!(test) {
                    let start = PathBuf::from(&b.folder);
                    let mut dialog = crate::sys_dialogs::folder_dialog().set_title(tr("The sample library's folder"));
                    if let Some(parent) = start.parent().filter(|p| p.is_dir()) {
                        dialog = dialog.set_directory(parent);
                    }
                    if let Some(f) = dialog.pick_folder() {
                        b.has_some = Library::new(f.clone()).has_instruments();
                        b.folder = f.display().to_string();
                    }
                }
            });
            if b.has_some {
                ui.label(egui::RichText::new(tr("This folder already has instruments in it. They stay just as they are.")).small().color(theme::text_dim()));
            }
            ui.checkbox(&mut b.starters, tr("Add Limoniter's starter instruments")).on_hover_text(tr("Drums, bass, leads, pads, keys, chip waves and effects that Limoniter makes itself, so the library isn't empty. They are original and free to use (CC0). Only ones that are missing are added; none is written over"));
            if !b.said.is_empty() {
                ui.label(egui::RichText::new(&b.said).color(theme::text_dim()));
            }
            ui.horizontal(|ui| {
                go = ui.add_enabled(!b.folder.trim().is_empty(), egui::Button::new(tr("Set up"))).clicked();
                cancel = ui.button(tr("Cancel")).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape));
            });
        });
        if go && self.inslib_once() {
            self.library_setup_go(b);
        } else if !cancel {
            self.inslib_setup = Some(b);
        }
    }

    /// The box's Set up: the folder made and kept, the starter instruments written if ticked, and what was asked for
    /// carried on with. If it can't be done the box stays, saying why.
    pub(super) fn library_setup_go(&mut self, mut b: Box<SetupBox>) {
        let folder = PathBuf::from(b.folder.trim());
        match self.library_set_up(&folder, b.starters) {
            Ok(added) => {
                let id = match b.then {
                    Then::Command(_, id) | Then::SaveSelection(id) => id,
                    Then::Nothing | Then::SaveTake => 0,
                };
                let index = self.docs.iter().position(|d| d.id == id).unwrap_or(self.active);
                match b.then {
                    Then::Nothing => {
                        let text = if added > 0 { tf!("The sample library is set up in {}, with {} starter instruments.", folder.display(), added) } else { tf!("The sample library is set up in {}.", folder.display()) };
                        self.library_say(id, text);
                    }
                    Then::Command(cmd, _) => self.library_command_at(cmd, index),
                    Then::SaveSelection(_) => self.library_save_selection(index),
                    Then::SaveTake => self.take_to_library(),
                }
            }
            Err(why) => {
                b.said = why;
                self.inslib_setup = Some(b);
            }
        }
    }

    /// The little box after SAVE ALL: where they went, and a way to look at them.
    fn library_done_box(&mut self, ctx: &egui::Context) {
        let Some((text, folder)) = self.inslib_done.take() else { return };
        let (mut show, mut close) = (false, false);
        crate::fit::Dialog::new(tr("Saved to the sample library")).collapsible(false).resizable(false).show(ctx, |ui| {
            ui.set_max_width(480.0);
            ui.label(&text);
            ui.horizontal(|ui| {
                show = ui.button(tr("Show in the library")).clicked();
                close = ui.button(tr("Close")).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape));
            });
        });
        if show && self.inslib_once() {
            self.library_show(&folder);
        } else if !show && !close {
            self.inslib_done = Some((text, folder));
        }
    }

    /// The library window, open at a folder.
    pub(super) fn library_show(&mut self, folder: &Path) {
        let lib = self.library();
        let _ = lib.ensure();
        let mut b = LibraryBox::new(lib, LibTarget::Browse);
        b.folder = folder.to_path_buf();
        self.inslib = Some(Box::new(b));
    }

    fn library_box(&mut self, ctx: &egui::Context) {
        let Some(mut b) = self.inslib.take() else { return };
        let mut acts = Vec::new();
        let (close, rect) = draw_library(ctx, &mut b, &mut acts);
        let lib = b.lib.clone();
        // A row being dragged shows what it is, and one let go outside the box (and not taken by a sample slot or a
        // folder) opens in the sound editor.
        if egui::DragAndDrop::has_payload_of_type::<PathBuf>(ctx) {
            if let Some(p) = ctx.input(|i| i.pointer.latest_pos()) {
                let name = egui::DragAndDrop::payload::<PathBuf>(ctx).and_then(|r| r.file_stem().map(|n| n.to_string_lossy().into_owned())).unwrap_or_default();
                let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::unique("lib-drag-name")));
                painter.text(p + egui::vec2(14.0, 14.0), egui::Align2::LEFT_TOP, name, egui::FontId::proportional(13.0), theme::text());
            }
            if ctx.input(|i| i.pointer.any_released())
                && ctx.input(|i| i.pointer.latest_pos()).is_some_and(|p| rect.is_none_or(|r| !r.contains(p)))
                && let Some(rel) = egui::DragAndDrop::take_payload::<PathBuf>(ctx)
                && rel.extension().is_some_and(|e| e.eq_ignore_ascii_case("wav"))
            {
                acts.push(Act::Open((*rel).clone()));
            }
        }
        // egui may run a frame again; what was done in the first run isn't done twice.
        if !acts.is_empty() && !self.inslib_once() {
            acts.clear();
        }
        for act in acts {
            match act {
                Act::Play(rel) => match lib.load(&rel) {
                    Ok(ins) => {
                        b.selected = Some(rel);
                        b.said.clear();
                        // A short preview: the first few seconds.
                        let wave = Wave { rate: f64::from(ins.rate.max(1)), chans: vec![ins.floats()] };
                        let end = (wave.rate * 5.0) as usize;
                        let player = Player::new(&wave, 0, end.min(wave.len()), false);
                        match if cfg!(test) { Ok(Playback::silent(player)) } else { Playback::start(player) } {
                            Ok(p) => b.preview = Some(p),
                            Err(why) => b.said = why,
                        }
                    }
                    Err(why) => b.said = why,
                },
                Act::Stop => b.preview = None,
                Act::Rename(rel, name) => match lib.rename(&rel, &name) {
                    Ok(now) => {
                        if b.selected.as_ref() == Some(&rel) {
                            b.selected = Some(now);
                        }
                        if b.folder == rel {
                            b.folder = rel.parent().map(|p| p.join(name.trim())).unwrap_or_default();
                        }
                        b.said = tr("Renamed.").to_string();
                        b.refresh();
                    }
                    Err(why) => b.said = why,
                },
                Act::Delete(rel) => {
                    let result = if cfg!(test) { lib.delete_with(&rel, &|p| if p.is_dir() { std::fs::remove_dir_all(p).map_err(|e| e.to_string()) } else { std::fs::remove_file(p).map_err(|e| e.to_string()) }) } else { lib.delete(&rel) };
                    match result {
                        Ok(()) => {
                            b.said = tf!("{} is in the bin.", folder_label(&rel));
                            if b.folder.starts_with(&rel) {
                                b.folder = rel.parent().map(Path::to_path_buf).unwrap_or_default();
                            }
                            b.refresh();
                        }
                        Err(why) => b.said = why,
                    }
                }
                Act::Move(from, to) => match lib.move_to(&from, &to) {
                    Ok(now) => {
                        if b.selected.as_ref() == Some(&from) {
                            b.selected = Some(now);
                        }
                        b.said = tf!("Moved to {}.", folder_path(&to));
                        b.refresh();
                    }
                    Err(why) => b.said = why,
                },
                Act::NewFolder(parent, name) => match lib.new_folder(&parent, &name) {
                    Ok(now) => {
                        b.folder = now;
                        b.new_folder.clear();
                        b.search.clear();
                        b.refresh();
                    }
                    Err(why) => b.said = why,
                },
                Act::Open(rel) => {
                    b.preview = None;
                    self.library_open_in_editor(&lib, &rel);
                }
                Act::AddStarters => match lib.add_starters() {
                    Ok((added, there)) => {
                        b.said = if added == 0 { tf!("All {} starter instruments are there already.", there) } else { tf!("{} starter instruments added; {} were there already.", added, there) };
                        b.refresh();
                    }
                    Err(why) => b.said = why,
                },
                Act::Put(rel) => {
                    if let LibTarget::Song(song) = b.target {
                        match self.library_put(&lib, &rel, song, b.restore) {
                            Ok(said) => b.said = said,
                            Err(why) => b.said = why,
                        }
                    }
                }
                Act::ImportFiles(folder) => {
                    if cfg!(test) {
                        continue;
                    }
                    if let Some(files) = crate::sys_dialogs::file_dialog().set_title(tr("Sound files for the library")).add_filter(tr("Sound files"), &crate::sound::ENDINGS).pick_files() {
                        let (n, problems) = lib.import_files(&folder, &files);
                        b.said = if problems.is_empty() { tf!("{} imported.", n) } else { tf!("{} imported; {}", n, problems.join("; ")) };
                        b.refresh();
                    }
                }
                Act::ImportFolder(folder) => {
                    if cfg!(test) {
                        continue;
                    }
                    if let Some(from) = crate::sys_dialogs::folder_dialog().set_title(tr("A folder of sound files")).pick_folder() {
                        let files = super::sound_edit_host::sound_files_in(&from);
                        let (n, problems) = lib.import_files(&folder, &files);
                        b.said = if problems.is_empty() { tf!("{} imported.", n) } else { tf!("{} imported; {}", n, problems.join("; ")) };
                        b.refresh();
                    }
                }
            }
        }
        if b.previewing() {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        if !close {
            self.inslib = Some(b);
        }
    }

    fn library_save_box(&mut self, ctx: &egui::Context) {
        let Some(mut b) = self.inslib_save.take() else { return };
        let (mut go, mut cancel) = (false, false);
        crate::fit::Dialog::new(tr("Save to the sample library")).collapsible(false).resizable(false).show(ctx, |ui| {
            ui.set_min_width(440.0);
            egui::Grid::new("lib-save-grid").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
                ui.label(tr("Name"));
                ui.add(egui::TextEdit::singleline(&mut b.ins.name).desired_width(280.0));
                ui.end_row();
                ui.label(tr("Comment"));
                ui.add(egui::TextEdit::singleline(&mut b.ins.comment).desired_width(280.0));
                ui.end_row();
                ui.label(tr("Folder"));
                ui.vertical(|ui| {
                    egui::ComboBox::from_id_salt("lib-save-folder").width(280.0).selected_text(folder_path(&b.folder)).show_ui(ui, |ui| {
                        for f in b.folders.clone() {
                            ui.selectable_value(&mut b.folder, f.clone(), folder_path(&f));
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.add(egui::TextEdit::singleline(&mut b.new_folder).desired_width(170.0).hint_text(tr("a new folder in it")));
                        if ui.add_enabled(!b.new_folder.trim().is_empty(), egui::Button::new(tr("Make folder"))).clicked() {
                            match b.lib.new_folder(&b.folder, &b.new_folder) {
                                Ok(now) => {
                                    b.folder = now;
                                    b.new_folder.clear();
                                    b.folders = b.lib.all_folders();
                                    b.said.clear();
                                }
                                Err(why) => b.said = why,
                            }
                        }
                    });
                });
                ui.end_row();
                ui.label(tr("Note"));
                ui.horizontal(|ui| {
                    ui.checkbox(&mut b.has_note, tr("it has a note"));
                    if b.has_note {
                        let mut class = (b.note.round() as i32).rem_euclid(12);
                        let mut octave = (b.note.round() as i32).div_euclid(12) - 1;
                        let mut cents = ((b.note - b.note.round()) * 100.0).round();
                        egui::ComboBox::from_id_salt("lib-save-class").width(56.0).selected_text(pitch::note_names()[class as usize]).show_ui(ui, |ui| {
                            for (i, n) in pitch::note_names().iter().enumerate() {
                                ui.selectable_value(&mut class, i as i32, *n);
                            }
                        });
                        ui.add(egui::DragValue::new(&mut octave).range(-1..=9).prefix(tr("octave ")));
                        ui.add(egui::DragValue::new(&mut cents).range(-50.0..=50.0).suffix(tr(" cents")));
                        b.note = f64::from((octave + 1) * 12 + class) + cents / 100.0;
                    }
                });
                ui.end_row();
            });
            ui.label(egui::RichText::new(tf!("{:.2} s \u{b7} {} Hz \u{b7} {}-bit \u{b7} mono{}", b.ins.seconds(), b.ins.rate, b.ins.bits, if b.ins.looped.is_some() { tr(" \u{b7} its loop is kept") } else { "" })).small().color(theme::text_dim()));
            for l in b.ins.source.lines() {
                ui.label(egui::RichText::new(l).small().color(theme::text_dim()));
            }
            if !b.said.is_empty() {
                ui.label(egui::RichText::new(&b.said).color(theme::text_dim()));
            }
            ui.horizontal(|ui| {
                go = ui.add_enabled(!b.ins.name.trim().is_empty(), egui::Button::new(tr("Save"))).clicked();
                cancel = ui.button(tr("Cancel")).clicked();
            });
        });
        if go {
            b.ins.note = b.has_note.then_some(b.note);
            b.ins.name = b.ins.name.trim().to_string();
            // A colon name typed into the box goes the same way.
            if (matches!(b.origin, Origin::Song(_)) || b.ins.name != b.opened)
                && let Some(f) = b.lib.disk_target(&mut b.ins)
            {
                b.folder = f;
            }
            match b.lib.save(&b.folder, &b.ins) {
                Ok(rel) => {
                    let said = tf!("Saved to the sample library as {}.", rel.display());
                    match b.origin {
                        Origin::Sound(d) | Origin::Song(d) => self.library_say(d, said),
                        Origin::Take(d) => {
                            self.take_box = None;
                            self.take_told(d, said);
                        }
                    }
                    if let Some(lb) = self.inslib.as_mut() {
                        lb.refresh();
                    }
                }
                Err(why) => {
                    b.said = why;
                    self.inslib_save = Some(b);
                }
            }
        } else if !cancel {
            self.inslib_save = Some(b);
        }
    }
}

/// A made-up library for pictures: tones and clicks, in folders and a subfolder, some of them 8-bit.
fn make_demo_library(lib: &Library) {
    if !lib.instruments(Path::new("Pads")).is_empty() {
        return;
    }
    let tone = |n: usize, rate: f64, hz: f64, decay: f64, bits: u8| -> Vec<i16> {
        (0..n)
            .map(|i| {
                let t = i as f64 / rate;
                let v = ((std::f64::consts::TAU * hz * t).sin() + 0.4 * (std::f64::consts::TAU * hz * 2.0 * t).sin()) * (-t * decay).exp() * 14_000.0;
                if bits == 8 { ((v as i16) >> 8) << 8 } else { v as i16 }
            })
            .collect()
    };
    let from = |file: &str, module: &str, slot: usize| Source { path: if module.is_empty() { format!("/music/{file}") } else { String::new() }, file: file.into(), module: module.into(), slot, end_frame: 20_000, end_seconds: 0.9, format: if module.is_empty() { "FLAC".into() } else { "ProTracker module".into() }, rate: 44_100, bits: 16, channels: 2, added: Source::today(), ..Source::default() };
    let items: [(&str, &str, Instrument); 6] = [
        ("Bells", "", Instrument { name: "Glass bell".into(), rate: 22_050, bits: 16, data: tone(22_050, 22_050.0, 880.0, 3.0, 16), note: Some(81.0), source: from("chimes.flac", "", 0), ..Instrument::default() }),
        ("Bells", "", Instrument { name: "Tubular bell".into(), rate: 22_050, bits: 16, data: tone(30_000, 22_050.0, 330.0, 2.0, 16), note: Some(64.1), source: from("bells.flac", "", 0), ..Instrument::default() }),
        ("Drums", "Kicks", Instrument { name: "Deep kick".into(), rate: 8287, bits: 8, data: tone(3000, 8287.0, 55.0, 14.0, 8), note: None, source: from("", "drumkit.mod", 1), ..Instrument::default() }),
        ("Drums", "Kicks", Instrument { name: "Tight kick".into(), rate: 8287, bits: 8, data: tone(2000, 8287.0, 80.0, 25.0, 8), note: None, source: from("", "drumkit.mod", 2), ..Instrument::default() }),
        ("Pads", "", Instrument { name: "Warm pad".into(), rate: 11_025, bits: 16, data: tone(8000, 11_025.0, 220.0, 0.0, 16), note: Some(57.0), looped: Some(InsLoop { pingpong: false, start: 1000, end: 7000 }), source: from("strings.flac", "", 0), ..Instrument::default() }),
        ("", "", Instrument { name: "Square lead".into(), rate: 8363, bits: 8, data: (0..2000).map(|i| if (i / 20) % 2 == 0 { 8192 } else { -8192 }).collect(), note: Some(60.0), looped: Some(InsLoop { pingpong: false, start: 0, end: 2000 }), source: from("", "chiptune.xm", 4), ..Instrument::default() }),
    ];
    for (a, b, ins) in items {
        let folder = Path::new(a).join(b);
        let _ = lib.save(&folder, &ins);
    }
}

#[cfg(test)]
#[path = "instrument_library_host_tests.rs"]
mod tests;
