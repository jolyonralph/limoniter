//! The part of the image browser's "Repair a copy" that looks for a replacement of a damaged Amiga file on other
//! disks (see `media::write::amiga_replace`): the list of damaged files, the folder of disk images to look in
//! (remembered), the search on a thread of its own, and the candidates with why each fits.

use crate::media::write::amiga_replace::{self, Candidate};
use eframe::egui::{self, RichText, Ui};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};

type Found = Result<Vec<Candidate>, String>;

pub struct ReplaceUi {
    /// The damaged files: path and size.
    files: Vec<(String, u64)>,
    folder: String,
    /// The file being looked for, and the search, if one's going.
    looking: Option<usize>,
    going: Option<(Receiver<Found>, Arc<AtomicBool>)>,
    results: Vec<Candidate>,
    problem: Option<String>,
    /// What was chosen to repair with: the file's path, the file's bytes and where they came from.
    pub chosen: Option<(String, Vec<u8>, String)>,
}

fn remembered() -> Option<PathBuf> {
    crate::settings::data_folder().map(|d| d.join("repair-set-folder.txt"))
}

impl ReplaceUi {
    /// None when no damaged file has a size to look for.
    pub fn new(files: Vec<(String, u64)>, image: &Path) -> Option<Self> {
        if files.is_empty() {
            return None;
        }
        // The folder last used, else the folder the image is in.
        let folder = remembered()
            .and_then(|f| std::fs::read_to_string(f).ok())
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
            .or_else(|| image.parent().map(|p| p.display().to_string()))
            .unwrap_or_default();
        Some(Self { files, folder, looking: None, going: None, results: Vec::new(), problem: None, chosen: None })
    }

    fn start(&mut self, ctx: &egui::Context, image: &Path, which: usize) {
        if let Some(file) = remembered() {
            if let Some(parent) = file.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let _ = std::fs::write(file, &self.folder);
        }
        self.looking = Some(which);
        self.results.clear();
        self.problem = None;
        let (path, folder, image) = (self.files[which].0.clone(), PathBuf::from(self.folder.trim()), image.to_path_buf());
        let cancel = Arc::new(AtomicBool::new(false));
        let (send, receive) = channel();
        let (cancel2, ctx2) = (cancel.clone(), ctx.clone());
        std::thread::spawn(move || {
            let found = std::fs::read(&image).map_err(|e| e.to_string()).and_then(|bytes| {
                let gaps = crate::media::damage::read_beside(&image).unwrap_or_default();
                amiga_replace::find(&bytes, &gaps, &path, &folder, &cancel2)
            });
            let _ = send.send(found);
            ctx2.request_repaint();
        });
        self.going = Some((receive, cancel));
    }

    /// Draws the list and whatever's being looked for; true when "Repair with this file" was pressed (the choice is
    /// in `chosen`).
    pub fn draw(&mut self, ui: &mut Ui, image: &Path) -> bool {
        if let Some((receive, _)) = &self.going
            && let Ok(found) = receive.try_recv()
        {
            self.going = None;
            match found {
                Ok(list) => self.results = list,
                Err(why) => self.problem = Some(why),
            }
        }
        ui.add_space(4.0);
        ui.label(RichText::new(crate::i18n::tr("Damaged files that another disk may have whole:")).size(12.0).strong());
        let busy = self.going.is_some();
        let mut ask = None;
        for (i, (path, size)) in self.files.iter().enumerate() {
            ui.horizontal(|ui| {
                ui.label(crate::i18n::tf!("{path} ({size} bytes)"));
                if ui.add_enabled(!busy, egui::Button::new(crate::i18n::tr("Find a replacement\u{2026}"))).on_hover_text(crate::i18n::tr("Looks through the folder of disk images below (and ZIPs of them) for files of the same name and ranks them by how well they fit this disk")).clicked() {
                    ask = Some(i);
                }
            });
        }
        ui.horizontal(|ui| {
            ui.label(crate::i18n::tr("Disks to look in:"));
            ui.add_enabled(!busy, egui::TextEdit::singleline(&mut self.folder).desired_width(320.0));
            if ui.add_enabled(!busy, egui::Button::new(crate::i18n::tr("Choose folder\u{2026}"))).clicked()
                && let Some(folder) = crate::sys_dialogs::folder_dialog().set_title(crate::i18n::tr("The folder of disk images to look in")).pick_folder()
            {
                self.folder = folder.display().to_string();
            }
        });
        if let Some(i) = ask {
            self.start(ui.ctx(), image, i);
        }
        if let Some((_, cancel)) = &self.going {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(crate::i18n::tr("Looking through the disks\u{2026}"));
                if ui.button(crate::i18n::tr("Cancel")).clicked() {
                    cancel.store(true, Ordering::Relaxed);
                }
            });
        }
        if let Some(why) = &self.problem {
            ui.label(RichText::new(why).color(crate::theme::rainbow_mistake()));
        }
        let mut chosen = None;
        if let Some(which) = self.looking.filter(|_| !busy && self.problem.is_none()) {
            let name = &self.files[which].0;
            if self.results.is_empty() {
                ui.label(crate::i18n::tf!("No disk in that folder has a file called {name}."));
            } else {
                ui.label(crate::i18n::tf!("Files called {name}, the best fit first:"));
            }
            for (i, c) in self.results.iter().enumerate() {
                ui.horizontal_wrapped(|ui| {
                    let colour = if c.decisive { ui.visuals().text_color() } else { crate::theme::text_dim() };
                    ui.add(egui::Label::new(RichText::new(c.describe()).size(12.0).color(colour)).wrap());
                    let label = crate::i18n::tr("Repair with this file");
                    let hover = if c.decisive { crate::i18n::tr("Writes only the damaged blocks into the repaired copy; the rest of this file is kept") } else { crate::i18n::tr("This file doesn't match what's intact of the damaged one: the whole file is replaced by it") };
                    if ui.button(label).on_hover_text(hover).clicked() {
                        chosen = Some(i);
                    }
                });
            }
        }
        if let Some(i) = chosen
            && let Some(which) = self.looking
        {
            let c = &self.results[i];
            self.chosen = Some((self.files[which].0.clone(), c.bytes.clone(), c.from[0].clone()));
            return true;
        }
        false
    }
}
