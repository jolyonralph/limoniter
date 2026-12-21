//! The bar that offers to move or copy a ROM, disk image or tape image into the curated archive, when it has been
//! opened from Downloads, the Desktop, a temporary folder, a CD-ROM or a USB key. The archive folder is set in
//! Settings, Opening; with none set the bar never shows.

use super::*;
use crate::curated_archive as archive;
use std::collections::HashSet;
use std::sync::mpsc::{Receiver, channel};

#[derive(Default)]
pub(super) struct ArchiveState {
    /// The file looked at last, so each file is looked at once.
    pub seen: Option<PathBuf>,
    /// The look being taken, in the background: a CD-ROM or a card can be slow.
    looking: Option<(PathBuf, Receiver<Option<archive::Offer>>)>,
    /// What's on offer for the file open now.
    pub offer: Option<(PathBuf, archive::Offer)>,
    /// Files the person said not to ask about again.
    pub declined: HashSet<PathBuf>,
}

impl ArchiveState {
    pub(super) fn from_settings(settings: &str) -> ArchiveState {
        ArchiveState { declined: settings.lines().filter_map(|l| l.strip_prefix("archive_declined=")).map(PathBuf::from).collect(), ..ArchiveState::default() }
    }

    pub(super) fn to_settings(&self) -> String {
        let mut files: Vec<_> = self.declined.iter().collect();
        files.sort();
        files.into_iter().map(|f| format!("archive_declined={}\n", f.display())).collect()
    }
}

impl Limoniter {
    /// The archive folder, if one is set.
    pub(super) fn archive_folder(&self) -> Option<PathBuf> {
        Some(self.gw_prefs.archive.trim()).filter(|a| !a.is_empty()).map(PathBuf::from)
    }

    /// Looks at the file that's open when it changes, and takes the answer when it's come.
    pub(super) fn archive_tick(&mut self) {
        let path = self.docs.get(self.active).and_then(|doc| doc.path.clone()).filter(|_| !self.no_file());
        if self.archive.seen != path {
            self.archive.seen.clone_from(&path);
            self.archive.offer = None;
            self.archive.looking = None;
            if let (Some(path), Some(folder)) = (path, self.archive_folder())
                && !self.archive.declined.contains(&path)
                && archive::might_be_media(&path)
            {
                let (send, receive) = channel();
                let looked = path.clone();
                std::thread::spawn(move || {
                    let _ = send.send(archive::plan(&looked, &folder, &archive::temporary_places(), &crate::deploy::drives()));
                });
                self.archive.looking = Some((path, receive));
            }
        }
        if let Some((path, receiver)) = &self.archive.looking {
            match receiver.try_recv() {
                Ok(found) => {
                    self.archive.offer = found.map(|offer| (path.clone(), offer));
                    self.archive.looking = None;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => self.archive.looking = None,
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
        }
    }

    /// Whether the archive tick is waiting for a look (so the window keeps drawing to see it).
    pub(super) fn archive_waiting(&self) -> bool {
        self.archive.looking.is_some()
    }

    /// Does what the bar offered: moves or copies the file, and a move takes the open tab along.
    pub(super) fn archive_carry_out(&mut self, moving: bool) {
        let (Some((path, offer)), Some(folder)) = (self.archive.offer.take(), self.archive_folder()) else {
            return;
        };
        match archive::transfer(&path, &folder, &offer, moving) {
            Ok(new) => {
                if moving && let Some(doc) = self.docs.iter_mut().find(|d| d.path.as_deref() == Some(path.as_path())) {
                    doc.path = Some(new.clone());
                    self.archive.seen = Some(new);
                }
            }
            Err(problem) => self.message("Keep in the archive", problem),
        }
    }

    /// The bar.
    pub(super) fn archive_bar(&mut self, ui: &mut Ui) {
        let (Some((path, offer)), Some(folder)) = (self.archive.offer.clone(), self.archive_folder()) else {
            return;
        };
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let to = archive::target(&folder, &offer.machine, &offer.kind, &name);
        let (mut moving, mut copying, mut later, mut never) = (false, false, false, false);
        Panel::top("archive-offer").frame(egui::Frame::new().fill(theme::selected()).inner_margin(egui::Margin::symmetric(8, 4))).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                let there = to.display().to_string();
                ui.label(RichText::new(crate::i18n::tf!("Keep \u{201C}{name}\u{201D} in your archive, as {there}?")).strong()).on_hover_text(crate::i18n::tr("The curated archive folder (Settings, Opening) keeps ROMs and disk and tape images sorted by machine and kind of file. Files beside it with the same name and more on the end, such as a .missing list, go with it."));
                if offer.can_move {
                    moving = ui.button(crate::i18n::tr("Move")).on_hover_text(crate::i18n::tr("Puts the file in the archive, and this tab follows it")).clicked();
                }
                copying = ui.button(crate::i18n::tr("Copy")).on_hover_text(crate::i18n::tr("Puts a copy in the archive; the file stays where it is")).clicked();
                if !offer.can_move {
                    ui.label(RichText::new(crate::i18n::tr("It's on a disk that can't be written to, so it can only be copied.")).color(theme::text_dim()));
                }
                later = ui.button(crate::i18n::tr("Not now")).clicked();
                never = ui.button(crate::i18n::tr("Don't ask for this file")).clicked();
            });
        });
        if moving || copying {
            self.archive_carry_out(moving);
        } else if later {
            self.archive.offer = None;
        } else if never {
            self.archive.offer = None;
            self.archive.declined.insert(path);
            self.save_settings_if_changed();
        }
    }
}
