//! The window's side of Install NextSync on the Next's SD card: one box that finds the card in this computer, shows
//! what will be written and what's there already, and on Install downloads `.sync` and `.sync5` and writes them with
//! the file that holds this computer's address. The logic is in `next_install`.

use super::{Limoniter, theme};
use crate::deploy::{self, Drive};
use crate::next_install::{self as install, Dots, FILES};
use eframe::egui::{self, Button, Context, Key, RichText};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};

/// What the job did: the version of `.sync5`, and the files written.
type Finished = Result<(String, Vec<install::Done>), String>;

pub(super) struct InstallBox {
    /// A folder chosen by hand, offered with the drives.
    folder: Option<Drive>,
    /// The root of the card chosen.
    chosen: Option<PathBuf>,
    address: String,
    tick: [bool; 6],
    /// What's on the card for each of the files, as last looked.
    present: [Option<deploy::Stamp>; 6],
    /// The card `present` and the ticks were worked out for.
    looked_at: Option<PathBuf>,
    job: Option<Receiver<Finished>>,
    done: Option<Finished>,
    note: String,
}

/// The names the files are listed under.
fn what(index: usize) -> String {
    match index {
        0 => crate::i18n::tr(".sync (NextSync 1.2): fetches what Limoniter sends").into(),
        1 => crate::i18n::tr(".syncfast: the same, at a faster speed").into(),
        2 => crate::i18n::tr(".syncslow: the same, at the standard speed, if the fast one doesn't work").into(),
        3 => crate::i18n::tr(".sync5 (the newest ZX-Next-Unite): the live connection").into(),
        4 => crate::i18n::tr("This computer's address, for them to find Limoniter by").into(),
        _ => crate::i18n::tr("syncrun: LOAD \"/limoniter/syncrun\" does .sync and then starts what Send and run sent").into(),
    }
}

/// Downloads (through `fetch`) and writes: what the job does once Install is pressed. The download is given in so
/// a test can stand in for it.
fn install_job(root: &std::path::Path, address: &str, tick: &[bool; 6], fetch: impl FnOnce() -> Result<Dots, String>) -> Finished {
    // The address is looked at first, so a bad one doesn't cost two downloads.
    if tick[4] {
        install::config_bytes(address)?;
    }
    let dots = fetch()?;
    let done = install::write_all(root, &dots, address, tick)?;
    Ok((dots.version, done))
}

impl Limoniter {
    pub(super) fn open_next_install(&mut self) {
        self.sends.look_again();
        let _ = self.sends.drives();
        let address = deploy::local_address().unwrap_or_default();
        self.running.next_install = Some(Box::new(InstallBox { folder: None, chosen: None, address, tick: [true; 6], present: Default::default(), looked_at: None, job: None, done: None, note: String::new() }));
    }

    pub(super) fn next_install_dialog(&mut self, ctx: &Context) {
        let Some(mut state) = self.running.next_install.take() else {
            return;
        };
        let mut drives = self.sends.drives().unwrap_or_default();
        if let Some(folder) = &state.folder
            && !drives.iter().any(|d| d.root == folder.root)
        {
            drives.push(folder.clone());
        }
        let cards = install::order_cards(&drives);
        // The card chosen, or the first that's the Next's.
        if !state.chosen.as_ref().is_some_and(|root| cards.iter().any(|(d, _)| d.root == *root)) {
            state.chosen = cards.first().filter(|(_, next)| *next).map(|(d, _)| d.root.clone());
        }
        // A job that has finished.
        if let Some(result) = state.job.as_ref().and_then(|job| job.try_recv().ok()) {
            state.job = None;
            state.done = Some(result);
            state.looked_at = None;
        }
        if state.job.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
        // What's on the card, looked at when the card changes: files there are left alone unless ticked.
        if state.looked_at != state.chosen {
            state.looked_at.clone_from(&state.chosen);
            if let Some(root) = &state.chosen {
                for (i, file) in FILES.iter().enumerate() {
                    state.present[i] = install::there(root, file);
                    state.tick[i] = i == 4 || i == 5 || state.present[i].is_none();
                }
            } else {
                state.present = Default::default();
            }
        }
        if state.chosen.is_none() {
            ctx.request_repaint_after(std::time::Duration::from_secs(2));
        }
        let busy = state.job.is_some();
        let mut close = ctx.input(|i| i.key_pressed(Key::Escape));
        let (mut look, mut pick_folder, mut start, mut eject) = (false, false, false, false);
        let mut chosen = state.chosen.clone();
        crate::fit::Dialog::new(crate::i18n::tr("Install NextSync on the Next's SD card")).collapsible(false).resizable(true).default_width(600.0).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show_with_buttons(ctx, |ui, part| match part {
            crate::fit::Part::Body => {
                ui.set_max_width(640.0);
                ui.add(egui::Label::new(crate::i18n::tr("Puts the dot commands that fetch what Limoniter sends on the Next's SD card, with this computer's address, so a plain .sync or .sync5 on the Next finds Limoniter. They are downloaded when Install is pressed.")).wrap());
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(crate::i18n::tr("The Next's card:"));
                    let name = |d: &Drive, next: bool| {
                        let place = if d.label.is_empty() { d.root.display().to_string() } else { format!("{} ({})", d.label, d.root.display()) };
                        if next { crate::i18n::tf!("{place}, a Next's card") } else { place }
                    };
                    let shown = cards.iter().find(|(d, _)| Some(&d.root) == chosen.as_ref()).map_or_else(|| crate::i18n::tr("None found").to_string(), |(d, next)| name(d, *next));
                    ui.add_enabled_ui(!busy, |ui| {
                        egui::ComboBox::from_id_salt("next-install-card").width(380.0).selected_text(shown).show_ui(ui, |ui| {
                            for (drive, next) in &cards {
                                ui.selectable_value(&mut chosen, Some(drive.root.clone()), name(drive, *next));
                            }
                        });
                        look |= ui.button(crate::i18n::tr("Look again")).on_hover_text(crate::i18n::tr("Looks at the drives again, after the card is put in")).clicked();
                        pick_folder |= ui.button(crate::i18n::tr("Choose a folder\u{2026}")).on_hover_text(crate::i18n::tr("For a card that isn't recognised: the folder that is the card's top")).clicked();
                    });
                });
                if cards.iter().all(|(_, next)| !next) {
                    ui.add(egui::Label::new(RichText::new(crate::i18n::tr("No Next card found. Put the Next's SD card in this computer, then Look again. Any other drive, or a folder, can be chosen if the card isn't recognised (a Next's card has nextzxos on it, or sys and dot folders).")).color(theme::text_dim())).wrap());
                }
                ui.add_space(6.0);
                ui.label(crate::i18n::tr("To be written:"));
                let root = chosen.clone();
                egui::Grid::new("next-install-files").num_columns(3).spacing([12.0, 4.0]).show(ui, |ui| {
                    for (i, file) in FILES.iter().enumerate() {
                        ui.add_enabled(!busy && root.is_some(), egui::Checkbox::new(&mut state.tick[i], file.to_string()));
                        ui.label(what(i));
                        match &state.present[i] {
                            Some(stamp) => ui.label(RichText::new(crate::i18n::tf!("there now: {} bytes, {}; the old one is kept as .bak", stamp.size, install::date_text(stamp.modified))).color(theme::text_faint()).size(12.0)),
                            None => ui.label(RichText::new(crate::i18n::tr("not there")).color(theme::text_faint()).size(12.0)),
                        };
                        ui.end_row();
                    }
                });
                ui.horizontal(|ui| {
                    ui.label(crate::i18n::tr("This computer's address:"));
                    ui.add_enabled(!busy, egui::TextEdit::singleline(&mut state.address).desired_width(180.0).hint_text("192.168.1.20")).on_hover_text(crate::i18n::tr("Written alone in sys/config/nextsync.cfg: no port, no new line"));
                });
                ui.add_space(6.0);
                if state.job.is_some() {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(crate::i18n::tr("Downloading and writing\u{2026}"));
                    });
                }
                match &state.done {
                    Some(Ok((version, done))) => {
                        let names: Vec<&str> = done.iter().map(|d| d.file).collect();
                        ui.add(egui::Label::new(RichText::new(crate::i18n::tf!("Written to the card: {}. .sync5 is {version}.", names.join(", "))).color(theme::text_dim())).wrap());
                        ui.add(egui::Label::new(crate::i18n::tr("Put the card back in the Next. Set up its Wi-Fi once (run /demos/esp/wifi.bas). Then type .sync5 for the live connection, or .sync to fetch what Limoniter sends. For Send and run, type LOAD \"/limoniter/syncrun\" instead of .sync.")).wrap());
                    }
                    Some(Err(problem)) => {
                        ui.add(egui::Label::new(RichText::new(problem.as_str()).color(theme::problem_mark())).wrap());
                    }
                    None => {}
                }
                if !state.note.is_empty() {
                    ui.add(egui::Label::new(RichText::new(state.note.as_str()).color(theme::text_dim())).wrap());
                }
                ui.separator();
                ui.add(egui::Label::new(RichText::new(crate::i18n::tr("NextSync (.sync, .syncfast, .syncslow) is by Jari Komppa, released into the public domain under the Unlicense. .sync5 is by Julien Clauzel, from ZX-Next-Unite, built on NextSync, under the MIT licence.")).color(theme::text_faint()).size(12.0)).wrap());
            }
            crate::fit::Part::Buttons => {
                ui.separator();
                let something = state.tick.iter().any(|t| *t) && chosen.is_some();
                let can_eject = matches!(&state.done, Some(Ok(_))) && cards.iter().any(|(d, _)| Some(&d.root) == chosen.as_ref() && d.removable);
                ui.horizontal(|ui| {
                    if ui.add_enabled(!busy && something, Button::new(crate::i18n::tr("Install"))).on_hover_text(crate::i18n::tr("Downloads the two dot commands and writes what's ticked to the card")).clicked() {
                        start = true;
                    }
                    if ui.add_enabled(!busy && can_eject, Button::new(crate::i18n::tr("Eject"))).on_hover_text(crate::i18n::tr("Gets the card ready to be taken out")).clicked() {
                        eject = true;
                    }
                    close |= ui.button(crate::i18n::tr("Close")).clicked();
                });
            }
        });
        state.chosen = chosen;
        if look {
            self.sends.look_again();
            state.note.clear();
        }
        if pick_folder
            && let Some(path) = crate::sys_dialogs::file_dialog().set_title(crate::i18n::tr("The top folder of the Next's card")).pick_folder()
        {
            let drive = install::folder_drive(path);
            state.chosen = Some(drive.root.clone());
            state.folder = Some(drive);
        }
        if eject
            && let Some((drive, _)) = cards.iter().find(|(d, _)| Some(&d.root) == state.chosen.as_ref())
        {
            state.note = match deploy::eject(drive) {
                Ok(()) => crate::i18n::tr("The card can be taken out.").into(),
                Err(problem) => crate::i18n::tf!("The card couldn't be ejected: {problem}"),
            };
        }
        if start && let Some(root) = state.chosen.clone() {
            let (address, tick) = (state.address.clone(), state.tick);
            let (send, receive) = channel();
            let ctx2 = ctx.clone();
            std::thread::spawn(move || {
                let _ = send.send(install_job(&root, &address, &tick, install::fetch));
                ctx2.request_repaint();
            });
            state.job = Some(receive);
            state.done = None;
            state.note.clear();
        }
        if !close || busy {
            self.running.next_install = Some(state);
        }
    }

    /// For a screenshot: the box opened with a hand-made card folder chosen.
    pub(super) fn next_install_screenshot_step(&mut self, value: &str) {
        self.open_next_install();
        if let Some(state) = self.running.next_install.as_mut()
            && !value.is_empty()
        {
            let drive = install::folder_drive(PathBuf::from(value));
            state.chosen = Some(drive.root.clone());
            state.folder = Some(drive);
            state.address = "192.168.1.20".into();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_job_writes_what_the_stand_in_download_gives_and_refuses_a_bad_address_before_downloading() {
        let card = std::env::temp_dir().join(format!("limoniter-nextinstall-host-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&card);
        std::fs::create_dir_all(card.join("nextzxos")).unwrap();
        let dots = || Ok(Dots { sync: vec![1; 9], syncfast: vec![2; 9], syncslow: vec![3; 9], sync5: vec![4; 9], version: "NextSync 5.9.19".into() });
        assert!(install_job(&card, "1.2.3.4:2048", &[true; 6], || panic!("not downloaded")).is_err());
        let (version, done) = install_job(&card, "10.1.1.7", &[true; 6], dots).unwrap();
        assert_eq!((version.as_str(), done.len()), ("NextSync 5.9.19", 6));
        assert_eq!(std::fs::read(card.join("sys/config/nextsync.cfg")).unwrap(), b"10.1.1.7");
        assert!(install_job(&card, "10.1.1.7", &[true; 6], || Err("offline".into())).is_err());
        let _ = std::fs::remove_dir_all(card);
    }
}
