//! The window's side of keeping a track in the first, middle or last third of the mix: moving it there now, and
//! keeping the wish with this playlist's other wishes. It belongs to the playlist: the same track may open one set
//! and close another. The rule and the search that keeps it are in `autodj_rules`.

use super::Limoniter;
use super::autodj_swap_host::Want;
use crate::autodj_rules::{self as rules, Wishes};
use crate::theme_audio::lock;

impl Limoniter {
    /// What a right click asked for the third a track is kept in: the rule, the move into the third when the track is
    /// outside it (`move_now`). Says why in the note when it can't be done.
    pub(super) fn autodj_third(&mut self, file: &str, third: Option<u8>, move_now: bool) {
        let list = self.limamp.prefs.list.clone();
        let (files, wishes, ends) = (self.limamp_files(), self.autodj_wishes(), self.autodj_ends());
        let n = files.len();
        let Some(k) = third else {
            self.limamp.autodj.set_wishes(&list, wishes.without_third(file));
            self.limamp.note.clear();
            self.limamp.swap = None;
            return;
        };
        let new = match wishes.with_third(file, k, &ends, n) {
            Ok(w) => w,
            Err(why) => {
                self.limamp.note = why;
                return;
            }
        };
        let Some(from) = files.iter().position(|f| f == file) else { return };
        let places = rules::third_places(k, n).unwrap_or(0..0);
        let outside = !places.contains(&from);
        let mut to = from;
        if move_now && outside {
            to = places.start + places.len() / 2;
            if wishes.group_of(file).is_some() {
                self.limamp.note = crate::i18n::tr("This track is kept together with others, so it can't be moved out on its own. Let that group go first.").to_string();
                return;
            }
            let frozen = self.autodj_played();
            if from.min(to) < frozen {
                self.limamp.note = crate::i18n::tr("The tracks already played stay where they are, so this one can't be moved there.").to_string();
                return;
            }
            let rules = crate::autodj_rules::Rules { ends: ends.clone(), wishes: wishes.clone(), frozen: 0 };
            if let Some(why) = crate::autodj_list::refused(&rules, &files, from, to) {
                self.limamp.note = why;
                return;
            }
        }
        self.limamp.autodj.set_wishes(&list, new);
        self.limamp.note.clear();
        self.limamp.swap = None;
        if to != from {
            let target = files[to].clone();
            self.autodj_move_do(file, &target);
        }
    }

    /// How many tracks at the front of the playlist have been played, with the one playing (none when stopped).
    fn autodj_played(&self) -> usize {
        if self.limamp.state == super::limamp_host::Transport::Stopped {
            return 0;
        }
        let playing = lock(&self.theme_music.engine.mixer).now_playing().map(|n| n.about.file.clone());
        playing.and_then(|p| self.limamp_files().iter().position(|f| *f == p)).map_or(0, |i| i + 1)
    }
}

/// The items of a track's right-click menu for its third: each third (the one it is kept in ticked), and a way to let
/// it go. `item` adds one button.
pub(super) fn menu_items(ui: &mut eframe::egui::Ui, file: &str, wishes: &Wishes, item: &mut impl FnMut(&mut eframe::egui::Ui, String, String, Want)) {
    let now = wishes.third_of(file);
    for (k, text) in [(0u8, crate::i18n::tr("Keep in the first third")), (1, crate::i18n::tr("Keep in the middle third")), (2, crate::i18n::tr("Keep in the last third"))] {
        let text = if now == Some(k) { format!("\u{2713} {text}") } else { text.to_string() };
        item(ui, text, crate::i18n::tr("Moves the track there if it isn't, and Suggest an order keeps it there. Any playlist it is in later starts out the same").to_string(), Want::Third(file.to_string(), Some(k)));
    }
    if now.is_some() {
        item(ui, crate::i18n::tr("Anywhere in the mix").to_string(), crate::i18n::tr("Suggest an order may put it anywhere again, and the track forgets its third").to_string(), Want::Third(file.to_string(), None));
    }
}
