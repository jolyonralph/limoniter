//! The box for Limoniter's own ambient tracks: the list by style, ticks, a preview, and Download, with progress and
//! Stop. Everything that goes to the web happens on a thread, and only when asked for.

use crate::ambient::{self, Track};
use crate::theme;
use eframe::egui::{self, Context, RichText, Ui};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::sync::Arc;

/// Where the list is fetched from: the real one, unless the person's own copy is named (to try a list out).
pub(super) fn list_address_from(published: &str, own: Option<String>) -> Option<String> {
    own.filter(|a| !a.trim().is_empty()).or_else(|| Some(published.to_string()).filter(|a| !a.is_empty()))
}

enum Listing {
    Loading(Receiver<Result<Vec<Track>, String>>),
    Ready(Vec<Track>),
    Failed(String),
}

enum Event {
    Started(usize),
    Finished(usize, Result<PathBuf, String>),
}

struct Job {
    events: Receiver<Event>,
    stop: Arc<AtomicBool>,
    bytes: Arc<AtomicU64>,
    /// The track being fetched, and how many are to come after it.
    current: Option<usize>,
    open_after: bool,
}

pub(super) struct AmbientBox {
    listing: Listing,
    folder: Option<PathBuf>,
    ticked: HashSet<usize>,
    job: Option<Job>,
    /// What went wrong with a track, by its place in the list.
    problems: HashMap<usize, String>,
    /// A downloaded track to preview, left for the Themes box to play.
    pub open: Option<PathBuf>,
    /// The track a preview is playing, for its button to say Stop.
    pub playing: Option<PathBuf>,
}

impl AmbientBox {
    /// Starts fetching the list; nothing has been asked of the web before this.
    pub fn new(address: Option<String>, folder: Option<PathBuf>) -> AmbientBox {
        let listing = match address {
            None => Listing::Failed(crate::i18n::tr("Limoniter's ambient tracks aren't published yet.").to_string()),
            Some(address) => {
                let (send, receive) = channel();
                // A thread that can't be made leaves the box saying it's waiting; closing it is all there is to do.
                let _ = std::thread::Builder::new().name("ambient-list".into()).spawn(move || {
                    let _ = send.send(ambient::fetch_list(&address));
                });
                Listing::Loading(receive)
            }
        };
        AmbientBox { listing, folder, ticked: HashSet::new(), job: None, problems: HashMap::new(), open: None, playing: None }
    }

    /// A box with the list already read (the tests).
    #[cfg(test)]
    pub fn with_tracks(tracks: Vec<Track>, folder: Option<PathBuf>) -> AmbientBox {
        AmbientBox { listing: Listing::Ready(tracks), folder, ticked: HashSet::new(), job: None, problems: HashMap::new(), open: None, playing: None }
    }

    #[cfg(test)]
    pub fn tick_all(&mut self) {
        if let Listing::Ready(tracks) = &self.listing {
            self.ticked = (0..tracks.len()).collect();
        }
    }

    pub fn busy(&self) -> bool {
        self.job.is_some()
    }

    /// Hears from the list's thread and the download's.
    pub fn poll(&mut self) {
        if let Listing::Loading(receive) = &self.listing {
            match receive.try_recv() {
                Ok(Ok(tracks)) => self.listing = Listing::Ready(tracks),
                Ok(Err(why)) => self.listing = Listing::Failed(why),
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => self.listing = Listing::Failed(crate::i18n::tr("The list of tracks couldn't be fetched.").to_string()),
            }
        }
        let Some(job) = &mut self.job else { return };
        let mut finished = false;
        loop {
            match job.events.try_recv() {
                Ok(Event::Started(i)) => job.current = Some(i),
                Ok(Event::Finished(i, result)) => match result {
                    Ok(path) => {
                        self.problems.remove(&i);
                        if job.open_after {
                            self.open = Some(path);
                        }
                    }
                    Err(why) => {
                        self.problems.insert(i, why);
                    }
                },
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    finished = true;
                    break;
                }
            }
        }
        if finished {
            self.job = None;
        }
    }

    /// Downloads these tracks one after another, on a thread.
    pub fn download(&mut self, wanted: Vec<usize>, open_after: bool) {
        let (Listing::Ready(tracks), Some(folder)) = (&self.listing, self.folder.clone()) else { return };
        if self.job.is_some() {
            return;
        }
        // A preview of a track that's already here plays it at once.
        if open_after
            && let [i] = wanted[..]
            && let Some(track) = tracks.get(i)
            && ambient::is_downloaded(&folder, track)
        {
            self.open = Some(ambient::path_of(&folder, track));
            return;
        }
        let queue: Vec<(usize, Track)> = wanted.into_iter().filter_map(|i| tracks.get(i).cloned().map(|t| (i, t))).filter(|(_, t)| !ambient::is_downloaded(&folder, t) || open_after).collect();
        let (send, events) = channel();
        let (stop, bytes) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicU64::new(0)));
        let (stopping, counting) = (stop.clone(), bytes.clone());
        let started = std::thread::Builder::new().name("ambient-download".into()).spawn(move || {
            for (i, track) in queue {
                if stopping.load(Ordering::Relaxed) {
                    break;
                }
                let _ = send.send(Event::Started(i));
                let result = if ambient::is_downloaded(&folder, &track) { Ok(ambient::path_of(&folder, &track)) } else { ambient::download(&track, &folder, &counting, &stopping) };
                let _ = send.send(Event::Finished(i, result));
            }
        });
        if started.is_ok() {
            self.job = Some(Job { events, stop, bytes, current: None, open_after });
        }
    }

    pub fn stop(&self) {
        if let Some(job) = &self.job {
            job.stop.store(true, Ordering::Relaxed);
        }
    }

    /// The downloaded files among the ticked tracks, grouped by style, in the order the list first gives each style.
    pub fn ticked_files_by_style(&self) -> Vec<(String, Vec<PathBuf>)> {
        let (Listing::Ready(tracks), Some(folder)) = (&self.listing, &self.folder) else { return Vec::new() };
        ambient::by_style(tracks)
            .into_iter()
            .map(|(style, members)| (style, members.into_iter().filter(|i| self.ticked.contains(i)).map(|i| &tracks[i]).filter(|t| ambient::is_downloaded(folder, t)).map(|t| ambient::path_of(folder, t)).collect::<Vec<_>>()))
            .filter(|(_, files)| !files.is_empty())
            .collect()
    }

    /// The downloaded files among the ticked tracks, in the list's order.
    pub fn ticked_files(&self) -> Vec<PathBuf> {
        let (Listing::Ready(tracks), Some(folder)) = (&self.listing, &self.folder) else { return Vec::new() };
        let mut places: Vec<usize> = self.ticked.iter().copied().collect();
        places.sort_unstable();
        places.into_iter().filter_map(|i| tracks.get(i)).filter(|t| ambient::is_downloaded(folder, t)).map(|t| ambient::path_of(folder, t)).collect()
    }
}

fn size_words(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / 1_000_000.0)
}

/// What the box asks of the Themes box.
#[derive(Default)]
pub(super) struct Outcome {
    pub close: bool,
    /// Downloaded tracks to put in the theme's Audioscape.
    pub add: Vec<PathBuf>,
    /// Downloaded tracks by style, each style to be made an Audioscape of (or added to the one it has).
    pub add_by_style: Vec<(String, Vec<PathBuf>)>,
    /// Stop the preview playing.
    pub stop_preview: bool,
}

/// Draws the box. `theme_ok` says whether there's a theme to take the tracks in an Audioscape.
pub(super) fn show(ctx: &Context, state: &mut AmbientBox, theme_ok: bool) -> Outcome {
    state.poll();
    let mut outcome = Outcome { close: ctx.input(|i| i.key_pressed(egui::Key::Escape)), ..Outcome::default() };
    let mut want: Option<(Vec<usize>, bool)> = None;
    let mut stop = false;
    let most = (ctx.content_rect().height() - 120.0).max(300.0);
    crate::fit::Dialog::new(crate::i18n::tr("Limoniter's ambient tracks")).id(egui::Id::unique("ambient-box")).collapsible(false).resizable(true).default_width(640.0).max_height(most).show(ctx, |ui| {
        match &state.listing {
            Listing::Loading(_) => {
                ui.label(crate::i18n::tr("Fetching the list of tracks\u{2026}"));
                ctx.request_repaint_after(std::time::Duration::from_millis(200));
            }
            Listing::Failed(why) => {
                ui.colored_label(theme::rainbow_mistake(), why);
            }
            Listing::Ready(_) => list(ui, state, &mut want, &mut outcome.stop_preview),
        }
        ui.separator();
        if let Some(job) = &state.job {
            ui.horizontal(|ui| {
                ui.spinner();
                let words = match (&state.listing, job.current) {
                    (Listing::Ready(tracks), Some(i)) => crate::i18n::tf!("Downloading {}: {}", tracks[i].name, size_words(job.bytes.load(Ordering::Relaxed))),
                    _ => crate::i18n::tr("Starting\u{2026}").to_string(),
                };
                ui.label(words);
                if ui.button(crate::i18n::tr("Stop")).clicked() {
                    stop = true;
                }
            });
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        ui.horizontal(|ui| {
            let ready = matches!(state.listing, Listing::Ready(_)) && state.folder.is_some() && state.job.is_none();
            let ticked: Vec<usize> = { let mut t: Vec<usize> = state.ticked.iter().copied().collect(); t.sort_unstable(); t };
            if ui.add_enabled(ready && !ticked.is_empty(), egui::Button::new(crate::i18n::tr("Download"))).on_hover_text(crate::i18n::tr("Saves the ticked tracks in Limoniter's sounds folder, checking each one")).clicked() {
                want = Some((ticked, false));
            }
            let files = state.ticked_files();
            if ui.add_enabled(theme_ok && !files.is_empty() && state.job.is_none(), egui::Button::new(crate::i18n::tr("Add to this Audioscape"))).on_hover_text(crate::i18n::tr("Puts the ticked tracks that are downloaded into this theme's Audioscape, making one if it has none")).clicked() {
                outcome.add = files;
            }
            let by_style = state.ticked_files_by_style();
            if ui.add_enabled(!by_style.is_empty() && state.job.is_none(), egui::Button::new(crate::i18n::tr("Make an Audioscape of each style"))).on_hover_text(crate::i18n::tr("Makes an Audioscape for each style among the ticked tracks that are downloaded, named after the style. They aren't linked to any theme.")).clicked() {
                outcome.add_by_style = by_style;
            }
            if ui.button(crate::i18n::tr("Close")).clicked() {
                outcome.close = true;
            }
            if state.folder.is_none() {
                ui.colored_label(theme::rainbow_mistake(), crate::i18n::tr("Limoniter has no folder for sounds."));
            }
        });
    });
    if stop {
        state.stop();
    }
    if let Some((wanted, open_after)) = want {
        state.download(wanted, open_after);
    }
    outcome
}

fn list(ui: &mut Ui, state: &mut AmbientBox, want: &mut Option<(Vec<usize>, bool)>, stop_preview: &mut bool) {
    let Listing::Ready(tracks) = &state.listing else { return };
    let folder = state.folder.clone();
    ui.label(RichText::new(crate::i18n::tr("Tick the ones to keep, then Download. They're saved in Limoniter's sounds folder, and play without the internet once they're there.")).color(theme::text_dim()));
    egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
        for (style, members) in ambient::by_style(tracks) {
            ui.add_space(4.0);
            ui.label(RichText::new(style).strong());
            for i in members {
                let track = &tracks[i];
                let there = folder.as_deref().is_some_and(|f| ambient::is_downloaded(f, track));
                ui.horizontal(|ui| {
                    let mut on = state.ticked.contains(&i);
                    if ui.checkbox(&mut on, "").changed() {
                        if on {
                            state.ticked.insert(i);
                        } else {
                            state.ticked.remove(&i);
                        }
                    }
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(&track.name).strong());
                            if there {
                                ui.label(RichText::new(crate::i18n::tr("downloaded")).color(theme::accent()).small());
                            }
                        });
                        ui.label(RichText::new(crate::i18n::tf!("{} \u{B7} {} \u{B7} {} \u{B7} {} \u{B7} {}", crate::sound::clock(track.seconds as f64), size_words(track.bytes), track.licence, track.credit, track.style)).color(theme::text_faint()).small());
                        if let Some(problem) = state.problems.get(&i) {
                            ui.colored_label(theme::rainbow_mistake(), problem);
                        }
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let this = folder.as_deref().map(|f| ambient::path_of(f, track));
                        if this.is_some() && state.playing == this {
                            if ui.button(crate::i18n::tr("\u{25A0} Stop")).on_hover_text(crate::i18n::tr("Stops the preview")).clicked() {
                                *stop_preview = true;
                            }
                        } else if ui.add_enabled(state.job.is_none() && folder.is_some(), egui::Button::new(crate::i18n::tr("\u{25B6} Preview"))).on_hover_text(crate::i18n::tr("Plays it here, downloading it first if it isn't here yet")).clicked() {
                            *want = Some((vec![i], true));
                        }
                    });
                });
            }
        }
    });
}

#[cfg(test)]
#[path = "ambient_host_tests.rs"]
mod tests;
