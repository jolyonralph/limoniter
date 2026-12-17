//! The Auto DJ tab's replay requests (see `autodj_request`): asked for on a track that has played, put in its place
//! once the scores of the tracks still to come are in, marked as it starts, and gone once it has played. Kept in
//! LimAmp's memory only; the player is told through the music it's given (`Music::requests`).

use super::Limoniter;
use super::limamp_host::Transport;
use crate::autodj_pairs::Scores;
use crate::autodj_request::{Request, best_place};
use crate::theme_audio::lock;
use eframe::egui::Context;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError};

/// A request waiting for the scores of the tracks still to come.
pub(super) struct Replaying {
    file: String,
    stop: Arc<AtomicBool>,
    result: Receiver<Option<Scores>>,
}

impl Limoniter {
    /// Where in LimAmp's list the track playing is: a replay playing counts as the track it follows.
    fn autodj_request_now(&self, files: &[String]) -> Option<usize> {
        let now = lock(&self.theme_music.engine.mixer).now_playing()?.about.file;
        let file = self.limamp.requests.iter().find(|r| r.started && r.file == now).map_or(now, |r| r.after.clone());
        files.iter().position(|f| *f == file)
    }

    /// "Replay request" on a track that has played: works out the scores of the tracks still to come (in the
    /// background), then puts it where it fits best.
    pub(super) fn autodj_replay(&mut self, file: String) {
        let files = self.limamp_files();
        if self.limamp.prefs.shuffle {
            self.limamp.note = crate::i18n::tr("A replay request needs shuffle off: with it on there's no order to fit the track into.").to_string();
            return;
        }
        let Some(now) = self.autodj_request_now(&files) else { return };
        if now + 1 >= files.len() {
            self.limamp.note = crate::i18n::tr("Nothing is left to play after this track, so there's no place for a request before the end.").to_string();
            return;
        }
        if self.limamp.requests.iter().any(|r| r.file == file && !r.started) {
            return;
        }
        let shelf = lock(&self.theme_music.engine.mixer).shelf();
        let mut wanted = vec![file.clone()];
        for f in &files[now..] {
            if !wanted.contains(f) {
                wanted.push(f.clone());
            }
        }
        let stop = Arc::new(AtomicBool::new(false));
        let (send, result) = std::sync::mpsc::channel();
        let halt = stop.clone();
        std::thread::spawn(move || {
            let seen = AtomicUsize::new(0);
            let stopped = || halt.load(Ordering::Relaxed);
            let _ = send.send(crate::autodj_order::score_files(&wanted, &shelf, &seen, &stopped));
        });
        if let Some(old) = self.limamp.replaying.replace(Replaying { file, stop, result }) {
            old.stop.store(true, Ordering::Relaxed);
        }
        self.limamp.note = crate::i18n::tr("Finding where it fits best\u{2026}").to_string();
    }

    /// Takes back a request that hasn't started.
    pub(super) fn autodj_replay_cancel(&mut self, file: &str) {
        self.limamp.requests.retain(|r| r.file != file || r.started);
        if self.limamp.replaying.as_ref().is_some_and(|w| w.file == file)
            && let Some(work) = self.limamp.replaying.take()
        {
            work.stop.store(true, Ordering::Relaxed);
            self.limamp.note.clear();
        }
    }

    /// Puts a request in its place, now that the scores are in (or says why there's none).
    fn autodj_replay_place(&mut self, file: &str, scores: Option<&Scores>, files: &[String]) {
        self.limamp.note.clear();
        let Some(now) = self.autodj_request_now(files) else { return };
        // A transition under way has already chosen the track after the one going out.
        let going = lock(&self.theme_music.engine.mixer).dj_view().is_some_and(|v| v.going.is_some());
        let from = if going { now + 1 } else { now };
        let taken: Vec<String> = self.limamp.requests.iter().filter(|r| !r.started).map(|r| r.after.clone()).collect();
        let cost = |a: &str, b: &str| {
            let s = scores?;
            Some(s.cost(s.index(a)?, s.index(b)?))
        };
        match best_place(files, from, file, &taken, &cost) {
            Some(j) => {
                let after = files[j].clone();
                let (name, follows) = (self.limamp.title_artist(file).0, self.limamp.title_artist(&after).0);
                self.limamp.note = crate::i18n::tf!("{name} will play again after {follows}.");
                self.limamp.requests.push(Request { file: file.to_string(), after, started: false });
            }
            None => self.limamp.note = crate::i18n::tr("There's no place for it before the end of the list.").to_string(),
        }
    }

    /// Each frame: a request's scores coming in and its place chosen; requests marked as they start, and let go of
    /// once played, passed (the list moved on past their place) or no longer possible.
    pub(super) fn autodj_requests_tick(&mut self, ctx: &Context) {
        if self.limamp.state == Transport::Stopped || self.limamp.prefs.shuffle {
            if let Some(work) = self.limamp.replaying.take() {
                work.stop.store(true, Ordering::Relaxed);
            }
            self.limamp.requests.clear();
            return;
        }
        let files = self.limamp_files();
        if let Some(work) = self.limamp.replaying.take() {
            match work.result.try_recv() {
                Ok(scores) => self.autodj_replay_place(&work.file, scores.as_ref(), &files),
                Err(TryRecvError::Empty) => {
                    self.limamp.replaying = Some(work);
                    ctx.request_repaint_after(std::time::Duration::from_millis(100));
                }
                Err(TryRecvError::Disconnected) => self.limamp.note.clear(),
            }
        }
        if self.limamp.requests.is_empty() {
            return;
        }
        let now_file = lock(&self.theme_music.engine.mixer).now_playing().map(|n| n.about.file);
        self.limamp.requests.retain(|r| files.contains(&r.file) && files.contains(&r.after));
        for r in &mut self.limamp.requests {
            if !r.started && now_file.as_deref() == Some(r.file.as_str()) {
                r.started = true;
            }
        }
        let now = self.autodj_request_now(&files);
        self.limamp.requests.retain(|r| {
            if r.started {
                now_file.as_deref() == Some(r.file.as_str())
            } else {
                files.iter().position(|f| *f == r.after).zip(now).is_some_and(|(a, n)| a >= n)
            }
        });
    }
}
