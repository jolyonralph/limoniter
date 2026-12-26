//! LimAmp in the window: Limoniter's music player in the style of Winamp 2, drawn as three small windows (the player,
//! the equaliser and the playlist) inside Limoniter's own, each with its place remembered. The model is `limamp`, the
//! sound is `theme_audio`'s mixer (one output, one thing playing), the looks are `limamp_skin`.

use super::Limoniter;
use crate::limamp::{self, Box2, Dock, ListOp, ListRef, Part, Prefs, Prober, PARTS};
use crate::limamp_eq;
use crate::limamp_museum;
use crate::limamp_skin::{self as skin, Sheet, Skin, Sprite};
use crate::limamp_vis::{self, Analyser, Mode};
use crate::theme_audio::{LIMAMP_LANE, lock};
use crate::theme_music::{Music, Repeat};
use eframe::egui::{self, Align2, Color32, Context, Id, Pos2, Rect, Response, Sense, TextureHandle, Ui, pos2, vec2};
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

/// What can be done to LimAmp from the menu, the command box and the status bar.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Act {
    /// Show LimAmp, or put it away.
    #[default]
    Toggle,
    Play,
    Pause,
    Stop,
    Next,
    Previous,
    Equaliser,
    Playlist,
    DoubleSize,
    AddFiles,
    AddFolder,
    ChooseSkin,
    /// Open the skin in use in Limonite Paint, to paint.
    EditSkin,
    /// A new skin in Limonite Paint, from LimAmp's own.
    NewSkin,
    Shuffle,
    Repeat,
    /// The list plays once: the last track plays out, then silence (Repeat off).
    PlayOnce,
    /// The list starts again after its last track (Repeat the list).
    LoopList,
    /// Dock LimAmp in a panel at the side it was last docked at, or put it back to floating.
    DockToggle,
    /// Dock at the side it was last docked at (View, Panels): from floating, docks; always shows.
    DockPanel,
    DockLeft,
    DockRight,
    DockBottom,
    Float,
    /// The box that gets skins from the Winamp Skin Museum.
    GetSkins,
    /// Use the skin for the window theme in force, or for the document theme in front.
    SkinForWindowTheme,
    SkinForDocumentTheme,
    /// Make the skin that matches the window theme in force and tie it to that theme.
    MakeSkinForWindowTheme,
    /// Write the skin showing as a `.wsz` file.
    SaveSkinFile,
    /// Show the Auto DJ tab: LimAmp's playlist as a mix.
    AutoDjTab,
    /// Export the playlist's mix as one file.
    AutoDjExport,
    /// Suggest a new order for the playlist.
    AutoDjSuggest,
    /// Save the playlist and what Auto DJ was told about it as a DJ set, or open one.
    AutoDjSaveSet,
    AutoDjOpenSet,
    /// Bring back the order before the last suggestion was accepted.
    AutoDjUndoOrder,
}

/// Where the status bar leaves an act, to be done at the start of the next frame.
pub(super) const ACT_KEY: &str = "limamp-act";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Transport {
    #[default]
    Stopped,
    Playing,
    Paused,
}

/// Something a window asked for, done once it's drawn.
#[derive(Clone, Debug)]
enum Do {
    Act(Act),
    /// Wear this skin: one of LimAmp's own, or a classic skin's file.
    Skin(crate::limamp_look::Look),
    PlayRow(usize),
    /// Opens a playlist entry's file in a tab of its own.
    OpenRow(usize),
    Seek(f64),
    Volume(u8),
    Balance(i8),
    Remaining,
    VisCycle,
    Close,
    Shade(Part),
    Show(Part),
    Op(ListOp),
    MoveRow(usize, usize),
    /// What a right click on a track asked: the start or end of the mix, or a swap.
    Want(super::autodj_swap_host::Want),
    AddPlaylistFile,
    /// The own playlist shown made into an Audioscape of its name, or the Audioscape of its name given its tracks.
    ToAudioscape,
    SaveList(bool),
    ShowList(ListRef),
    /// The playlist shown stops following its folders.
    StopFollowing,
    /// Auto DJ, as chosen for the playlist shown.
    AutoDj(crate::autodj::Choice),
    Ask(AskKind),
    Delete(String),
    EqOn,
    EqAuto,
    EqBand(usize, f32),
    EqPreamp(f32),
    EqPreset(limamp_eq::Preset),
    EqDeletePreset(String),
    EqSaveFile,
    EqLoadFile,
    Tiles(u8),
    MoveWindow(Part, (f32, f32)),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AskKind {
    NewList,
    RenameList,
    SavePreset,
}

struct Ask {
    kind: AskKind,
    text: String,
}

/// A window being dragged: which ones move, and where they were.
struct Drag {
    group: Vec<usize>,
    start: [Option<Box2>; 3],
    total: egui::Vec2,
}

#[derive(Default)]
pub(super) struct Runtime {
    pub prefs: Prefs,
    pub own: limamp::OwnLists,
    /// The folders playlists follow (a single folder dropped on one), and the thread that looks at them.
    pub follows: crate::limamp_follow::Follows,
    looker: Option<crate::limamp_follow::Looker>,
    loaded: bool,
    saved_prefs: String,
    saved_lists: String,
    saved_follows: String,
    /// Auto DJ's mode and ticks for each playlist, kept in a file of their own.
    pub autodj: crate::autodj::Choices,
    saved_autodj: String,
    pub state: Transport,
    /// Frames before a track that isn't sounding is taken to have ended (it has only just been started).
    pub grace: u8,
    skin: Option<Arc<Skin>>,
    skin_for: Option<Option<String>>,
    /// The window theme's colours the skin that matches it was drawn from, to draw it again when they change.
    skin_colours: Option<crate::limamp_skin::ThemeColours>,
    textures: HashMap<Sheet, TextureHandle>,
    prober: Prober,
    pub sel: BTreeSet<usize>,
    /// The playlist's order before a suggested order was accepted, and the order that put in: the list shown, the old
    /// files and the new.
    pub order_undo: Option<(ListRef, Vec<String>, Vec<String>)>,
    /// A swap being suggested for a track: the tints of the other tracks.
    pub swap: Option<super::autodj_swap_host::SwapState>,
    /// Replay requests for this run (never saved), and one waiting for its scores.
    pub requests: Vec<crate::autodj_request::Request>,
    pub replaying: Option<super::autodj_request_host::Replaying>,
    anchor: Option<usize>,
    pub(super) scroll: usize,
    analyser: Analyser,
    scope: Option<[u8; limamp_vis::SCOPE_POINTS]>,
    started: Option<Instant>,
    drag: Option<Drag>,
    row_drag: Option<usize>,
    seek_drag: Option<f32>,
    /// A LimAmp window has the keyboard (the last click was in one).
    pub focused: bool,
    jump: Option<String>,
    pub note: String,
    ask: Option<Ask>,
    pub boxes: [Option<Box2>; 3],
    todo: Vec<Do>,
    preset_name: String,
    pub frames: u32,
    /// The frame being drawn (egui's count, the same if egui runs a frame twice).
    frame_nr: u64,
    /// The frame LimAmp last moved between floating and docked in. A docked panel appearing makes egui run the frame
    /// again with the same click, and the dock button, drawn again in the panel, would see it and float LimAmp back.
    docked_in: Option<u64>,
    /// The track the equaliser's Auto last looked at.
    auto_for: String,
    /// A picture is being taken: LimAmp is drawn as if playing, with a made-up spectrum.
    pub demo: bool,
    /// For a picture: the Skin menu shown open.
    show_skin_menu: bool,
    /// For a picture: the Auto DJ menu shown open.
    show_autodj_menu: bool,
    /// For a picture: a track's right-click menu shown open.
    show_track_menu: bool,
    /// For a picture: the Auto DJ tab's made-up mix has a swap suggested.
    pub demo_swap: bool,
    /// For a picture: the Auto DJ tab shows a made-up mix in the middle of a transition (and no wider than this, if
    /// it says).
    pub demo_tab: Option<(Option<f32>, Option<f32>)>,
    pub museum: super::limamp_museum_host::State,
    /// How many times each part was drawn this frame (it should be once).
    pub drawn: [u8; 3],
}

impl Runtime {
    pub fn is_active(&self) -> bool {
        self.state != Transport::Stopped
    }

    /// The list being shown, as files.
    pub(super) fn skin(&self) -> Arc<Skin> {
        self.skin.clone().unwrap_or_else(|| Arc::new(Skin::own()))
    }
}

fn scale(prefs: &Prefs, part: Part) -> f32 {
    if prefs.double && part != Part::Playlist { 2.0 } else { 1.0 }
}

fn size_of(prefs: &Prefs, part: Part) -> egui::Vec2 {
    let s = scale(prefs, part);
    match part {
        Part::Main | Part::Equaliser => vec2(275.0 * s, if prefs.shade[part as usize] { 14.0 } else { 116.0 } * s),
        Part::Playlist => vec2(275.0, if prefs.shade[2] { 14.0 } else { 58.0 + 29.0 * f32::from(prefs.tiles) }),
    }
}

/// Where the three windows are: as kept, or (not yet moved) the player in the corner and the others under it.
fn resolve(prefs: &Prefs, screen: Rect) -> [Option<Box2>; 3] {
    let mut out = [None; 3];
    let mut below = 0.0;
    let mut x = 0.0;
    for part in PARTS {
        let i = part as usize;
        let shown = part == Part::Main || prefs.shown[i];
        let size = size_of(prefs, part);
        let (px, py) = match prefs.pos[i] {
            Some(p) => p,
            None if part == Part::Main => ((screen.right() - size.x - 24.0).max(screen.left()), screen.top() + 70.0),
            None => (x, below),
        };
        if part == Part::Main {
            x = px;
            below = py + size.y;
        } else if shown && prefs.pos[i].is_none() {
            below += size.y;
        }
        if shown {
            out[i] = Some(Box2::new(px, py, size.x, size.y));
        }
    }
    out
}

impl Limoniter {
    pub(super) fn limamp_files(&self) -> Vec<String> {
        match &self.limamp.prefs.list {
            ListRef::Audioscape(n) => self.themes.audioscapes.get(n).map(|m| m.files.clone()).unwrap_or_default(),
            ListRef::Own(n) => self.limamp.own.get(n).cloned().unwrap_or_default(),
        }
    }

    pub(super) fn limamp_files_mut(&mut self) -> Option<&mut Vec<String>> {
        match self.limamp.prefs.list.clone() {
            ListRef::Audioscape(n) => self.themes.audioscapes.get_mut(&n).map(|m| &mut m.files),
            ListRef::Own(n) => self.limamp.own.get_mut(&n),
        }
    }

    /// The names LimAmp's own playlists can't take: the Audioscapes'.
    fn limamp_taken(&self) -> Vec<String> {
        self.themes.audioscapes.names()
    }

    /// What the mixer is to play for LimAmp, if it's playing or paused.
    pub(super) fn limamp_music(&self) -> Option<Music> {
        if self.limamp.state == Transport::Stopped {
            return None;
        }
        let files = self.limamp_files();
        if files.is_empty() {
            return None;
        }
        let p = &self.limamp.prefs;
        let requests = self.limamp.requests.iter().filter(|r| !r.started).map(|r| (r.file.clone(), r.after.clone())).collect();
        Some(Music { files, shuffle: p.shuffle, looping: p.repeat == Repeat::List, repeat_one: p.repeat == Repeat::Track, volume: p.volume, requests })
    }

    /// The tracker of what's keyed in at the status bar and the menus.
    pub(super) fn limamp_run(&mut self, act: Act) {
        let fresh = !self.limamp.prefs.open;
        // Its track is playing in another player (the preview, the tracker, a sound editor): Play, Pause and Stop work that.
        if self.limamp_follows(act) {
            self.limamp_process();
            return;
        }
        match act {
            Act::Toggle => self.limamp.prefs.open = !self.limamp.prefs.open,
            Act::AutoDjTab => {
                self.limamp_ensure_list();
                self.open_autodj_tab();
            }
            Act::AutoDjExport => {
                self.limamp_ensure_list();
                self.open_autodj_export();
            }
            Act::AutoDjSuggest => {
                self.limamp_ensure_list();
                self.open_autodj_order();
            }
            Act::AutoDjUndoOrder => self.autodj_undo_order(),
            Act::AutoDjSaveSet => self.save_dj_set(),
            Act::AutoDjOpenSet => self.open_dj_set(),
            Act::Play => {
                if self.limamp.state == Transport::Paused {
                    self.limamp.state = Transport::Playing;
                } else {
                    let file = self.limamp_start_file();
                    self.limamp_play(file);
                }
            }
            Act::Pause => match self.limamp.state {
                Transport::Playing => self.limamp.state = Transport::Paused,
                // Pause pressed again while a pause is still fading out finishes it at once; it is Play that fades
                // back in.
                Transport::Paused if lock(&self.theme_music.engine.mixer).pause_fading() => lock(&self.theme_music.engine.mixer).pause_now(),
                Transport::Paused => self.limamp.state = Transport::Playing,
                Transport::Stopped => {}
            },
            Act::Stop => {
                if let Some(now) = lock(&self.theme_music.engine.mixer).now_playing() {
                    self.limamp.prefs.last = now.about.file;
                }
                self.limamp.state = Transport::Stopped;
            }
            Act::Next | Act::Previous => {
                if self.limamp.state == Transport::Stopped {
                    let files = self.limamp_files();
                    if let Some(at) = files.iter().position(|f| *f == self.limamp.prefs.last) {
                        let n = files.len();
                        let to = if act == Act::Next { (at + 1) % n } else { (at + n - 1) % n };
                        self.limamp_play(Some(files[to].clone()));
                    } else {
                        let first = self.limamp_start_file();
                        self.limamp_play(first);
                    }
                } else {
                    let mut mixer = lock(&self.theme_music.engine.mixer);
                    if act == Act::Next { mixer.skip() } else { mixer.back() }
                    drop(mixer);
                    if self.limamp.state == Transport::Paused {
                        self.limamp.state = Transport::Playing;
                    }
                }
            }
            Act::Equaliser => {
                let p = &mut self.limamp.prefs;
                p.shown[1] = !p.shown[1];
                p.open = true;
            }
            Act::Playlist => {
                let p = &mut self.limamp.prefs;
                p.shown[2] = !p.shown[2];
                p.open = true;
            }
            Act::DoubleSize => self.limamp_double(),
            Act::AddFiles => self.limamp.todo.push(Do::Act(Act::AddFiles)),
            Act::AddFolder => self.limamp.todo.push(Do::Act(Act::AddFolder)),
            Act::ChooseSkin => self.limamp_choose_skin(),
            Act::EditSkin => {
                let project = self.limamp_skin_project();
                // Saved as a skin of its own: the file in use isn't written over.
                self.paint_open_skin(project, None);
            }
            Act::NewSkin => self.paint_new_skin(false),
            Act::Shuffle => self.limamp.prefs.shuffle = !self.limamp.prefs.shuffle,
            Act::Repeat => self.limamp.prefs.repeat = self.limamp.prefs.repeat.next(),
            Act::PlayOnce => self.limamp.prefs.repeat = Repeat::None,
            Act::LoopList => self.limamp.prefs.repeat = Repeat::List,
            Act::DockToggle => {
                let p = &mut self.limamp.prefs;
                if p.dock == Dock::Floating {
                    p.dock = p.side;
                } else {
                    p.side = p.dock;
                    p.dock = Dock::Floating;
                }
            }
            Act::DockPanel => {
                let p = &mut self.limamp.prefs;
                if p.dock == Dock::Floating {
                    p.dock = p.side;
                }
            }
            Act::DockLeft | Act::DockRight | Act::DockBottom => {
                let p = &mut self.limamp.prefs;
                p.dock = match act {
                    Act::DockLeft => Dock::Left,
                    Act::DockRight => Dock::Right,
                    _ => Dock::Bottom,
                };
                p.side = p.dock;
            }
            Act::Float => {
                let p = &mut self.limamp.prefs;
                if p.dock != Dock::Floating {
                    p.side = p.dock;
                }
                p.dock = Dock::Floating;
            }
            Act::GetSkins => self.limamp.museum.open = true,
            Act::SkinForWindowTheme => self.limamp_skin_for_theme(false),
            Act::SkinForDocumentTheme => self.limamp_skin_for_theme(true),
            Act::MakeSkinForWindowTheme => self.limamp_skin_made_for_theme(),
            Act::SaveSkinFile => self.limamp_save_skin_file(),
        }
        if matches!(act, Act::Play | Act::Equaliser | Act::DockToggle | Act::DockPanel | Act::DockLeft | Act::DockRight | Act::DockBottom | Act::GetSkins | Act::Playlist | Act::AddFiles | Act::AddFolder | Act::ChooseSkin) || (act == Act::Toggle && self.limamp.prefs.open) {
            self.limamp.prefs.open = true;
        }
        if fresh && self.limamp.prefs.open {
            self.limamp_ensure_list();
        }
        // A list with the pending adds is drawn first, so these two wait for the next frame.
        self.limamp_process();
    }

    /// The track to start from: the selected row, the one last played, or the first.
    fn limamp_start_file(&self) -> Option<String> {
        let files = self.limamp_files();
        self.limamp.sel.iter().next().and_then(|&i| files.get(i).cloned()).or_else(|| files.iter().find(|f| **f == self.limamp.prefs.last).cloned()).or_else(|| files.first().cloned())
    }

    /// Plays from the start of a file of the list; with none to play, nothing happens.
    pub(super) fn limamp_play(&mut self, file: Option<String>) {
        let Some(file) = file else { return };
        lock(&self.theme_music.engine.mixer).restart_at(LIMAMP_LANE, crate::theme_music::Place { file: file.clone(), seconds: 0.0, order: 0, row: 0 });
        self.limamp.prefs.last = file;
        self.play_link.reset_limamp_file();
        self.limamp.state = Transport::Playing;
        self.limamp.grace = 4;
        self.theme_music.engine.failed = false;
        crate::tracker::enhance::choose(self.prefs.theme_music.modules);
    }

    fn limamp_double(&mut self) {
        let boxes = self.limamp.boxes;
        let before: Vec<f32> = PARTS.iter().map(|p| size_of(&self.limamp.prefs, *p).y).collect();
        self.limamp.prefs.double = !self.limamp.prefs.double;
        self.limamp_restack(boxes, &before);
    }

    /// After a window's height changed, what was docked under it goes with its new bottom edge.
    fn limamp_restack(&mut self, old: [Option<Box2>; 3], before: &[f32]) {
        // Docked, the panel lays the parts out afresh each frame.
        if self.limamp.prefs.dock != Dock::Floating {
            return;
        }
        let screen = self.limamp.boxes;
        let _ = screen;
        let mut delta = [0.0f32; 3];
        for part in PARTS {
            let i = part as usize;
            delta[i] = size_of(&self.limamp.prefs, part).y - before[i];
        }
        // Each window under another moves by the changes of every one above it that it's docked to.
        let mut moved = [0.0f32; 3];
        for i in 0..3 {
            for j in 0..3 {
                if i != j && let (Some(a), Some(b)) = (old[i], old[j]) && (b.y - a.bottom()).abs() <= 1.0 && b.x < a.right() && a.x < b.right() {
                    moved[j] += delta[i] + moved[i];
                }
            }
        }
        for i in 0..3 {
            if let Some(b) = old[i]
                && (moved[i].abs() > 0.0 || self.limamp.prefs.pos[i].is_some())
            {
                self.limamp.prefs.pos[i] = Some((b.x, b.y + moved[i]));
            }
        }
    }

    /// The skin in use as a skin to paint (LimAmp's own when none is chosen).
    pub(super) fn limamp_skin_project(&self) -> crate::paint::skin_edit::SkinProject {
        crate::paint::skin_edit::SkinProject::from_skin(&self.limamp.skin())
    }

    /// Switches LimAmp to the skin file at once, reading it again if it is the one already in use.
    pub(super) fn limamp_use_skin(&mut self, path: &std::path::Path) {
        self.limamp_skin_chosen(Some(path.to_string_lossy().into_owned()));
    }

    /// A skin chosen in LimAmp itself (its Skin menu, a skin file, the museum, Paint) shows at once. The document theme
    /// in front, or else the window theme, can bring a skin of its own, which is shown instead of LimAmp's choice;
    /// left as it was, the choice would seem to do nothing. So that theme now brings the one chosen.
    pub(super) fn limamp_skin_chosen(&mut self, setting: Option<String>) {
        self.limamp.prefs.skin = setting.clone();
        self.limamp.skin_for = None;
        self.limamp.prefs.open = true;
        let document = self.document_theme_of(self.active).name.clone();
        let window = self.window_theme_wanted().name.clone();
        let in_force = if self.themes.skins.get(crate::theme_skins::Kind::Document, &document).is_some() {
            Some((crate::theme_skins::Kind::Document, document))
        } else if self.themes.skins.get(crate::theme_skins::Kind::Window, &window).is_some() {
            Some((crate::theme_skins::Kind::Window, window))
        } else {
            None
        };
        let Some((kind, name)) = in_force else { return };
        let choice = match setting {
            Some(s) if s.starts_with("limamp:") => if crate::limamp_look::Look::from_setting(Some(&s)) == crate::limamp_look::Look::Theme { crate::theme_skins::Choice::Own } else { crate::theme_skins::Choice::Fixed(s) },
            Some(path) => crate::theme_skins::Choice::File(path),
            None => crate::theme_skins::Choice::Own,
        };
        self.themes.skins.set(kind, &name, Some(choice));
        self.save_settings_if_changed();
    }

    /// Switches LimAmp to a skin of its own or a classic one, as the Skin menu chooses.
    pub(super) fn limamp_set_look(&mut self, look: &crate::limamp_look::Look) {
        self.limamp_skin_chosen(look.setting());
    }

    fn limamp_choose_skin(&mut self) {
        if let Some(path) = crate::sys_dialogs::file_dialog().add_filter(crate::i18n::tr("Winamp classic skins"), &["wsz", "zip"]).pick_file() {
            self.limamp_skin_chosen(Some(path.to_string_lossy().into_owned()));
        }
    }

    /// A playlist is always there to show: the one kept, or the first of LimAmp's own (made if there isn't one).
    pub(super) fn limamp_ensure_list(&mut self) {
        let ok = match &self.limamp.prefs.list {
            ListRef::Audioscape(n) => self.themes.audioscapes.get(n).is_some(),
            ListRef::Own(n) => self.limamp.own.get(n).is_some(),
        };
        if ok {
            return;
        }
        if self.limamp.own.lists.is_empty() {
            let taken = self.limamp_taken();
            self.limamp.own.add(crate::i18n::tr("My playlist"), &taken);
        }
        let first = self.limamp.own.lists[0].0.clone();
        self.limamp.prefs.list = ListRef::Own(first);
    }

    /// Each frame, before the music is decided: what's kept, the keys, the end of a track, the picture of the sound.
    pub(super) fn limamp_tick(&mut self, ctx: &Context) {
        self.limamp.drawn = [0; 3];
        if !self.limamp.loaded {
            self.limamp.loaded = true;
            // A picture starts from nothing kept: neither read nor written.
            let shot = self.screenshot.is_some() && !cfg!(test);
            if !shot
                && let Some(text) = limamp::prefs_file().and_then(|f| std::fs::read_to_string(f).ok())
            {
                self.limamp.saved_prefs.clone_from(&text);
                self.limamp.prefs = Prefs::from_text(&text);
                // LimAmp never starts by itself: it's there, stopped, as it was left.
            }
            if !shot && let Some(text) = limamp::lists_file().and_then(|f| std::fs::read_to_string(f).ok()) {
                self.limamp.saved_lists.clone_from(&text);
                self.limamp.own = limamp::OwnLists::from_text(&text);
            }
            if !shot && let Some(text) = crate::limamp_follow::follows_file().and_then(|f| std::fs::read_to_string(f).ok()) {
                self.limamp.saved_follows.clone_from(&text);
                self.limamp.follows = crate::limamp_follow::Follows::from_text(&text);
            }
            if !shot && let Some(text) = crate::autodj::choices_file().and_then(|f| std::fs::read_to_string(f).ok()) {
                self.limamp.saved_autodj.clone_from(&text);
                self.limamp.autodj = crate::autodj::Choices::from_text(&text);
            }
            if self.limamp.prefs.open {
                self.limamp_ensure_list();
            }
        }
        if let Some(act) = ctx.data_mut(|d| d.remove_temp::<Act>(Id::unique(ACT_KEY))) {
            self.limamp_run(act);
        }
        // The sound's settings, and the skin.
        {
            let p = &self.limamp.prefs;
            let mut mixer = lock(&self.theme_music.engine.mixer);
            mixer.set_limamp(&p.eq, f32::from(p.balance) / 100.0);
            // Auto DJ as chosen for the list LimAmp plays (its lane follows a change at once).
            mixer.set_autodj(self.limamp.autodj.of(&p.list));
        }
        self.limamp_load_skin(ctx);
        self.autodj_swap_tick(ctx);
        self.autodj_requests_tick(ctx);
        self.limamp_follow_tick(ctx);
        // A track that has played through (and a list that has) leaves LimAmp stopped.
        if self.limamp.state == Transport::Playing {
            if self.limamp.grace > 0 {
                self.limamp.grace -= 1;
            } else if !lock(&self.theme_music.engine.mixer).is_playing(LIMAMP_LANE) {
                self.limamp.state = Transport::Stopped;
            }
        }
        self.limamp_auto_preset();
        self.limamp_keys(ctx);
        self.limamp_see(ctx);
        self.limamp_save();
    }

    /// The equaliser's Auto: when a new track starts, a preset named in its file's name (or title) is taken up.
    fn limamp_auto_preset(&mut self) {
        if !self.limamp.prefs.eq.auto || self.limamp.state != Transport::Playing {
            return;
        }
        let Some(now) = lock(&self.theme_music.engine.mixer).now_playing() else { return };
        if self.limamp.auto_for == now.about.file {
            return;
        }
        self.limamp.auto_for.clone_from(&now.about.file);
        let name = format!("{} {}", limamp::plain_title(&now.about.file), now.about.title).to_lowercase();
        let all: Vec<limamp_eq::Preset> = self.limamp.prefs.presets.iter().cloned().chain(limamp_eq::builtin_presets()).collect();
        if let Some(p) = all.into_iter().filter(|p| p.name != "Flat").find(|p| name.contains(&p.name.to_lowercase())) {
            self.limamp.prefs.eq.gains = p.gains;
            self.limamp.prefs.eq.preamp = p.preamp;
        }
    }

    fn limamp_load_skin(&mut self, ctx: &Context) {
        let want = self.limamp_skin_wanted();
        let look = crate::limamp_look::Look::from_setting(want.as_deref());
        let colours = crate::limamp_look::colours_of(&self.window_theme_wanted());
        // The skin that matches the theme is drawn again when the theme's colours change, not only when its name does.
        if self.limamp.skin_for.as_ref() == Some(&want) && self.limamp.skin.is_some() && (look != crate::limamp_look::Look::Matched || self.limamp.skin_colours == Some(colours)) {
            return;
        }
        let mut loaded = Skin::own();
        self.limamp.note.clear();
        self.limamp.skin_colours = Some(colours);
        if let Some(own) = look.drawn_for(&colours) {
            loaded = own;
        } else if let Some(path) = &want {
            let name = std::path::Path::new(path).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            match std::fs::read(path).map_err(|e| crate::i18n::tf!("The skin couldn't be read ({e}).")).and_then(|b| Skin::from_wsz(b, &name)) {
                Ok(s) => loaded = s,
                Err(why) => self.limamp.note = why,
            }
        }
        self.limamp.textures.clear();
        for (sheet, image) in &loaded.sheets {
            let bytes: Vec<u8> = image.px.iter().flat_map(|p| *p).collect();
            let colour = egui::ColorImage::from_rgba_unmultiplied([image.w, image.h], &bytes);
            self.limamp.textures.insert(*sheet, ctx.load_texture(format!("limamp-{sheet:?}"), colour, egui::TextureOptions::NEAREST));
        }
        self.limamp.skin = Some(Arc::new(loaded));
        self.limamp.skin_for = Some(want);
    }

    /// The visualiser: what's being played, as bars or a wave (or letting go of them when nothing plays).
    fn limamp_see(&mut self, ctx: &Context) {
        if !self.limamp.prefs.open {
            return;
        }
        let follow = self.play_link.limamp_follow.clone();
        let playing = match &follow {
            Some(p) => p.sounding,
            None => self.limamp.state == Transport::Playing && self.theme_music.engine.is_open(),
        };
        let tap = lock(&self.theme_music.engine.mixer).tap();
        if playing {
            // What LimAmp's track is playing in another player is what the visualiser looks at, where that makes a tap.
            let followed = follow.as_ref().and_then(|p| self.music.as_ref().filter(|m| Some(m.doc) == p.doc || (p.doc.is_none() && m.doc == super::music_host::PREVIEW)).and_then(|m| m.tap_samples()));
            let (samples, rate) = match (&follow, followed) {
                (_, Some((samples, rate))) => (samples, rate.max(8000)),
                (Some(_), None) => (Vec::new(), 44_100),
                (None, None) => {
                    let t = lock(&tap);
                    (t.latest(1024), t.rate.max(8000))
                }
            };
            self.limamp.analyser.update(&samples, rate);
            self.limamp.scope = Some(limamp_vis::scope(&samples));
        } else {
            self.limamp.analyser.fall();
            self.limamp.scope = None;
        }
        if playing || !self.limamp.analyser.is_still() || self.limamp.prober.waiting() {
            ctx.request_repaint_after(std::time::Duration::from_millis(33));
        }
        self.limamp.prober.collect();
    }

    fn limamp_save(&mut self) {
        if self.screenshot.is_some() && !cfg!(test) {
            return;
        }
        let (text, lists) = (self.limamp.prefs.to_text(), self.limamp.own.to_text());
        if text != self.limamp.saved_prefs {
            if let Some(file) = limamp::prefs_file() {
                if let Some(dir) = file.parent() {
                    let _ = std::fs::create_dir_all(dir);
                }
                let _ = std::fs::write(file, &text);
            }
            self.limamp.saved_prefs = text;
        }
        if lists != self.limamp.saved_lists {
            if let Some(file) = limamp::lists_file() {
                if let Some(dir) = file.parent() {
                    let _ = std::fs::create_dir_all(dir);
                }
                let _ = std::fs::write(file, &lists);
            }
            self.limamp.saved_lists = lists;
        }
        let follows = self.limamp.follows.to_text();
        if follows != self.limamp.saved_follows {
            if let Some(file) = crate::limamp_follow::follows_file() {
                if let Some(dir) = file.parent() {
                    let _ = std::fs::create_dir_all(dir);
                }
                let _ = std::fs::write(file, &follows);
            }
            self.limamp.saved_follows = follows;
        }
        let autodj = self.limamp.autodj.to_text();
        if autodj != self.limamp.saved_autodj {
            if let Some(file) = crate::autodj::choices_file() {
                if let Some(dir) = file.parent() {
                    let _ = std::fs::create_dir_all(dir);
                }
                let _ = std::fs::write(file, &autodj);
            }
            self.limamp.saved_autodj = autodj;
        }
    }

    /// Winamp's keys, while a LimAmp window has the keyboard: Z previous, X play, C pause, V stop, B next, L open
    /// files, J jump to a track by typing; Delete removes the selected; arrows move and seek.
    fn limamp_keys(&mut self, ctx: &Context) {
        if !self.limamp.prefs.open {
            self.limamp.focused = false;
            return;
        }
        // Where the last click was decides who has the keyboard.
        let pressed = ctx.input(|i| i.pointer.any_pressed().then(|| i.pointer.interact_pos()).flatten());
        if let Some(at) = pressed {
            self.limamp.focused = self.limamp.boxes.iter().flatten().any(|b| Rect::from_min_size(pos2(b.x, b.y), vec2(b.w, b.h)).contains(at));
            if self.limamp.focused {
                // The editor lets go of the keyboard, so that the keys are LimAmp's.
                ctx.memory_mut(|m| {
                    if let Some(id) = m.focused() {
                        m.surrender_focus(id);
                    }
                });
            }
        }
        if !self.limamp.focused || self.limamp.ask.is_some() {
            return;
        }
        use egui::Key;
        let typed: String = ctx.input(|i| i.events.iter().filter_map(|e| if let egui::Event::Text(t) = e { Some(t.clone()) } else { None }).collect());
        let (keys, ctrl) = ctx.input(|i| (i.events.iter().filter_map(|e| if let egui::Event::Key { key, pressed: true, modifiers, .. } = e { Some((*key, *modifiers)) } else { None }).collect::<Vec<_>>(), i.modifiers.command));
        let files = self.limamp_files();
        if let Some(text) = self.limamp.jump.clone() {
            // Typing a title: the first that matches is selected; Enter plays it, Escape lets it go.
            let mut text = text;
            text.push_str(&typed.chars().filter(|c| !c.is_control()).collect::<String>());
            for (key, _) in &keys {
                match key {
                    Key::Backspace => {
                        text.pop();
                    }
                    Key::Escape => self.limamp.jump = None,
                    Key::Enter => {
                        let at = self.limamp.sel.iter().next().copied();
                        if let Some(i) = at.and_then(|i| files.get(i)) {
                            self.limamp_play(Some(i.clone()));
                        }
                        self.limamp.jump = None;
                    }
                    _ => {}
                }
            }
            if self.limamp.jump.is_some() {
                let titles: Vec<String> = files.iter().map(|f| self.limamp.prober_title(f)).collect();
                if let Some(i) = limamp::jump_match(&titles, &text, None) {
                    self.limamp.sel = [i].into();
                    self.limamp.scroll = i.saturating_sub(3);
                }
                self.limamp.jump = Some(text);
            }
            ctx.input_mut(|i| i.events.retain(|e| !matches!(e, egui::Event::Text(_) | egui::Event::Key { .. })));
            return;
        }
        let mut handled = false;
        for (key, mods) in keys {
            if mods.command || mods.alt {
                if mods.command && key == Key::A {
                    self.limamp.sel = (0..files.len()).collect();
                    handled = true;
                }
                continue;
            }
            handled = true;
            match key {
                Key::Z => self.limamp_run(Act::Previous),
                Key::X => self.limamp_run(Act::Play),
                Key::C => self.limamp_run(Act::Pause),
                Key::V => self.limamp_run(Act::Stop),
                Key::B => self.limamp_run(Act::Next),
                Key::L => self.limamp.todo.push(Do::Act(Act::AddFiles)),
                Key::J => self.limamp.jump = Some(String::new()),
                Key::Delete => self.limamp.todo.push(Do::Op(ListOp::RemoveSelected)),
                Key::Enter => {
                    if let Some(f) = self.limamp.sel.iter().next().and_then(|&i| files.get(i)).cloned() {
                        self.limamp_play(Some(f));
                    }
                }
                Key::ArrowLeft => lock(&self.theme_music.engine.mixer).seek((self.limamp_heard() - 5.0).max(0.0)),
                Key::ArrowRight => lock(&self.theme_music.engine.mixer).seek(self.limamp_heard() + 5.0),
                Key::ArrowUp | Key::ArrowDown => {
                    let down = key == Key::ArrowDown;
                    let at = self.limamp.sel.iter().next().copied().map_or(0, |i| if down { (i + 1).min(files.len().saturating_sub(1)) } else { i.saturating_sub(1) });
                    self.limamp.sel = [at].into();
                    self.limamp.anchor = Some(at);
                }
                Key::Escape => self.limamp.focused = false,
                _ => handled = false,
            }
        }
        if handled || !typed.is_empty() {
            // Keys LimAmp took aren't typed into the document.
            ctx.input_mut(|i| i.events.retain(|e| !matches!(e, egui::Event::Text(_) | egui::Event::Key { .. })));
        }
        let _ = ctrl;
        self.limamp_process();
    }

    fn limamp_heard(&self) -> f64 {
        lock(&self.theme_music.engine.mixer).now_playing().map_or(0.0, |n| n.heard)
    }

    /// Files dropped on a LimAmp window go into the playlist shown.
    pub(super) fn drop_on_limamp(&mut self, ctx: &Context, paths: &[PathBuf]) -> bool {
        if !self.limamp.prefs.open || paths.is_empty() {
            return false;
        }
        let Some(at) = ctx.input(|i| i.pointer.hover_pos().or(i.pointer.latest_pos())) else { return false };
        if !self.limamp.boxes.iter().flatten().any(|b| Rect::from_min_size(pos2(b.x, b.y), vec2(b.w, b.h)).contains(at)) {
            return false;
        }
        self.limamp_add_dropped(paths);
        true
    }

    /// Auto DJ as chosen for the playlist shown (from the tab's dial), told to the mixer at once.
    pub(super) fn limamp_set_autodj(&mut self, choice: crate::autodj::Choice) {
        let list = self.limamp.prefs.list.clone();
        self.limamp.autodj.set(&list, choice);
        lock(&self.theme_music.engine.mixer).set_autodj(choice);
    }

    /// Files put on the playlist shown, from a drop on LimAmp or on the Auto DJ tab: the music in them is added, and a
    /// single folder is followed from then on.
    pub(super) fn limamp_add_dropped(&mut self, paths: &[PathBuf]) {
        if let Some(set) = limamp::dj_set_in(paths) {
            self.open_dj_set_from(&set);
            return;
        }
        let found = limamp::expand(paths);
        let added = self.limamp_files_mut().map_or(0, |f| limamp::add_files(f, found));
        self.limamp.note = if added == 0 { crate::i18n::tr("None of those is music LimAmp can play.").to_string() } else { String::new() };
        // A single folder is followed: what's put in it later joins the playlist.
        if let [folder] = paths
            && folder.is_dir()
        {
            self.limamp_follow(folder.clone());
        }
        self.save_settings_if_changed();
    }

    /// The playlist shown follows `folder` from now: music put in it joins the list, music taken away leaves it.
    fn limamp_follow(&mut self, folder: PathBuf) {
        let Some(seen) = crate::limamp_follow::music_names(&folder) else { return };
        let list = self.limamp.prefs.list.clone();
        let name = folder.file_name().map_or_else(|| folder.to_string_lossy().into_owned(), |n| n.to_string_lossy().into_owned());
        self.limamp.follows.follow(list, folder, seen);
        self.limamp.note = crate::i18n::tf!("Following the folder \u{201C}{name}\u{201D}: what's put in it joins this playlist.");
    }

    /// A playlist by its reference, to change: one of LimAmp's own, or an Audioscape's.
    fn limamp_list_mut(&mut self, list: &ListRef) -> Option<&mut Vec<String>> {
        match list {
            ListRef::Audioscape(n) => self.themes.audioscapes.get_mut(n).map(|m| &mut m.files),
            ListRef::Own(n) => self.limamp.own.get_mut(n),
        }
    }

    /// Each frame: the followed folders looked at on a thread of their own (started when there are some, stopped
    /// when there are none), and what it found in them taken into their playlists.
    fn limamp_follow_tick(&mut self, ctx: &Context) {
        let folders = self.limamp.follows.folders();
        if folders.is_empty() {
            self.limamp.looker = None;
            return;
        }
        // Tests look when they choose to, with limamp_follow_now.
        if cfg!(test) {
            return;
        }
        match &self.limamp.looker {
            Some(looker) => looker.set(&folders),
            None => {
                let wake = ctx.clone();
                self.limamp.looker = Some(crate::limamp_follow::Looker::start(folders, move || wake.request_repaint()));
            }
        }
        let found: Vec<crate::limamp_follow::Seen> = self.limamp.looker.as_ref().map(|l| l.found.try_iter().collect()).unwrap_or_default();
        for (folder, names) in found {
            self.limamp_folder_now(&folder, &names);
        }
    }

    /// What's in a followed folder now, taken into each playlist that follows it. A playlist that isn't there any
    /// more stops following.
    fn limamp_folder_now(&mut self, folder: &Path, names: &BTreeSet<String>) {
        let mut follows = std::mem::take(&mut self.limamp.follows);
        let mut changed = false;
        follows.all.retain_mut(|f| {
            if f.folder != folder {
                return true;
            }
            let Some(files) = self.limamp_list_mut(&f.list) else { return false };
            changed |= crate::limamp_follow::bring_up_to_date(files, folder, &mut f.seen, names.clone());
            true
        });
        self.limamp.follows = follows;
        if changed {
            // The selection is by place, and the rows have moved.
            self.limamp.sel.clear();
            self.save_settings_if_changed();
        }
    }

    /// Looks at every followed folder now (for the tests, which run no thread).
    #[cfg(test)]
    pub(super) fn limamp_follow_now(&mut self) {
        for folder in self.limamp.follows.folders() {
            if let Some(names) = crate::limamp_follow::music_names(&folder) {
                self.limamp_folder_now(&folder, &names);
            }
        }
    }

    /// The entries of LimAmp's lists (its own and the Audioscapes) that are the file at `path`, however they're spelt.
    fn limamp_entries_of(&self, path: &Path) -> Vec<String> {
        let key = path.to_string_lossy();
        let name = path.file_name();
        let canon = crate::platform::canonical(path).ok();
        let own = self.limamp.own.lists.iter().flat_map(|(_, f)| f.iter());
        let scapes = self.themes.audioscapes.list.iter().flat_map(|(_, m)| m.files.iter());
        let mut out: Vec<String> = own
            .chain(scapes)
            .filter(|f| **f == key || (Path::new(f.as_str()).file_name() == name && canon.is_some() && crate::platform::canonical(Path::new(f.as_str())).ok() == canon))
            .cloned()
            .collect();
        out.sort();
        out.dedup();
        out
    }

    /// A file's tags edited in a tab: LimAmp's list and its playing track take the title and artist at once.
    pub(super) fn limamp_retitle(&mut self, path: &Path, title: &str, artist: &str) {
        for file in self.limamp_entries_of(path) {
            if self.limamp.prober.renamed(&file).is_none_or(|(t, a)| t != title.trim() || a != artist.trim()) {
                self.limamp.prober.retitle(&file, title, artist);
            }
        }
    }

    /// What LimAmp's list calls a file (for the tests).
    #[cfg(test)]
    pub(super) fn limamp_list_title(&mut self, file: &str) -> String {
        self.limamp.prober_title(file)
    }

    /// A file's tab closed: what was edited of its title and artist goes, and LimAmp reads the file again (unsaved
    /// edits aren't in it).
    pub(super) fn limamp_forget_retitle(&mut self, path: &Path) {
        let entries = self.limamp_entries_of(path);
        for file in self.limamp.prober.renamed_files() {
            if entries.contains(&file) {
                self.limamp.prober.forget(&file);
            }
        }
    }

    /// Does what the windows asked for.
    fn limamp_process(&mut self) {
        let todo = std::mem::take(&mut self.limamp.todo);
        let mut changed_list = false;
        for d in todo {
            match d {
                Do::Act(Act::AddFiles) => {
                    if let Some(paths) = crate::sys_dialogs::file_dialog().add_filter(crate::i18n::tr("Music"), &crate::theme_music::ENDINGS).add_filter(crate::i18n::tr("Playlists"), &["m3u", "m3u8", "pls"]).pick_files() {
                        if let Some(set) = limamp::dj_set_in(&paths) {
                            self.open_dj_set_from(&set);
                            continue;
                        }
                        let found = limamp::expand(&paths);
                        changed_list |= self.limamp_files_mut().is_some_and(|f| limamp::add_files(f, found) > 0);
                    }
                }
                Do::Act(Act::AddFolder) => {
                    if let Some(folder) = crate::sys_dialogs::folder_dialog().pick_folder() {
                        let found = limamp::expand(std::slice::from_ref(&folder));
                        changed_list |= self.limamp_files_mut().is_some_and(|f| limamp::add_files(f, found) > 0);
                        self.limamp_follow(folder);
                    }
                }
                // One move between floating and docked a frame, whatever egui replays.
                Do::Act(a @ (Act::DockToggle | Act::DockPanel | Act::DockLeft | Act::DockRight | Act::DockBottom | Act::Float)) => {
                    if self.limamp.docked_in != Some(self.limamp.frame_nr) {
                        self.limamp.docked_in = Some(self.limamp.frame_nr);
                        self.limamp_run(a);
                    }
                }
                Do::Act(a) => self.limamp_run(a),
                Do::PlayRow(i) => {
                    let f = self.limamp_files().get(i).cloned();
                    self.limamp_play(f);
                }
                Do::OpenRow(i) => {
                    if let Some(file) = self.limamp_files().get(i).cloned() {
                        let path = std::path::PathBuf::from(&file);
                        if path.is_file() {
                            self.open_path(&path);
                        } else {
                            self.message("LimAmp", crate::i18n::tf!("{file} isn't a file on this computer, so it can't be opened."));
                        }
                    }
                }
                Do::Seek(seconds) => match self.play_link.limamp_follow.clone() {
                    Some(p) => self.link_do(&p, crate::play_link::Ctl::Seek(seconds)),
                    None => lock(&self.theme_music.engine.mixer).seek(seconds),
                },
                Do::Volume(v) => self.limamp.prefs.volume = v.min(100),
                Do::Balance(b) => self.limamp.prefs.balance = b.clamp(-100, 100),
                Do::Remaining => self.limamp.prefs.remaining = !self.limamp.prefs.remaining,
                Do::VisCycle => self.limamp.prefs.vis = self.limamp.prefs.vis.next(),
                Do::Skin(look) => self.limamp_set_look(&look),
                Do::Close => self.limamp.prefs.open = false,
                Do::Show(part) => self.limamp.prefs.shown[part as usize] = !self.limamp.prefs.shown[part as usize],
                Do::Shade(part) => {
                    let boxes = self.limamp.boxes;
                    let before: Vec<f32> = PARTS.iter().map(|p| size_of(&self.limamp.prefs, *p).y).collect();
                    self.limamp.prefs.shade[part as usize] = !self.limamp.prefs.shade[part as usize];
                    self.limamp_restack(boxes, &before);
                }
                Do::Op(op) => {
                    let mut sel = std::mem::take(&mut self.limamp.sel);
                    let seed = self.limamp.started.map_or(7, |s| s.elapsed().as_nanos() as u64);
                    let infos: HashMap<String, String> = self.limamp_files().into_iter().map(|f| { let t = self.limamp.prober_title(&f); (f, t) }).collect();
                    if let Some(files) = self.limamp_files_mut() {
                        limamp::apply(op, files, &mut sel, &|f| infos.get(f).cloned().unwrap_or_else(|| limamp::plain_title(f)), seed);
                        changed_list = true;
                    }
                    // Sorting, reversing or randomising keeps the mix's chosen first and last tracks where they are.
                    if matches!(op, ListOp::SortTitle | ListOp::SortFile | ListOp::SortPath | ListOp::Reverse | ListOp::Randomise) {
                        let ends = self.autodj_ends();
                        if let Some(files) = self.limamp_files_mut() {
                            limamp::keep_ends(files, ends.start.as_deref(), ends.end.as_deref());
                        }
                    }
                    self.limamp.sel = sel;
                }
                Do::Want(want) => self.autodj_want(want),
                Do::MoveRow(from, to) => {
                    let mut at = to;
                    if let Some(files) = self.limamp_files_mut() {
                        at = limamp::move_row(files, from, to);
                        changed_list = true;
                    }
                    self.limamp.sel = [at].into();
                }
                Do::ToAudioscape => changed_list |= self.limamp_to_audioscape(),
                Do::AddPlaylistFile => {
                    if let Some(path) = crate::sys_dialogs::file_dialog().add_filter(crate::i18n::tr("Playlists"), &["m3u", "m3u8", "pls"]).pick_file() {
                        if limamp::dj_set_in(std::slice::from_ref(&path)).is_some() {
                            self.open_dj_set_from(&path);
                            continue;
                        }
                        match limamp::read_playlist_file(&path) {
                            Ok(found) => {
                                let found: Vec<String> = found.into_iter().filter(|f| limamp::playable(std::path::Path::new(f))).collect();
                                changed_list |= self.limamp_files_mut().is_some_and(|f| limamp::add_files(f, found) > 0);
                            }
                            Err(why) => self.limamp.note = why,
                        }
                    }
                }
                Do::SaveList(pls) => {
                    let name = self.limamp.prefs.list.name().to_string();
                    let ending = if pls { "pls" } else { "m3u8" };
                    if let Some(path) = crate::sys_dialogs::file_dialog().set_file_name(format!("{name}.{ending}")).add_filter(crate::i18n::tr("Playlists"), &["m3u", "m3u8", "pls"]).save_file() {
                        let entries: Vec<(String, Option<f64>, String)> = self.limamp_files().into_iter().map(|f| (f.clone(), self.limamp.prober.get(&f).and_then(|i| i.seconds), self.limamp.prober_title(&f))).collect();
                        if let Err(why) = limamp::write_playlist_file(&path, &entries) {
                            self.limamp.note = why;
                        }
                    }
                }
                Do::ShowList(list) => {
                    self.limamp.prefs.list = list;
                    self.limamp.sel.clear();
                    self.limamp.scroll = 0;
                }
                Do::Ask(kind) => {
                    let text = match kind {
                        AskKind::RenameList => self.limamp.prefs.list.name().to_string(),
                        AskKind::NewList => crate::i18n::tr("New playlist").to_string(),
                        AskKind::SavePreset => self.limamp.preset_name.clone(),
                    };
                    self.limamp.ask = Some(Ask { kind, text });
                }
                Do::AutoDj(choice) => {
                    let list = self.limamp.prefs.list.clone();
                    self.limamp.autodj.set(&list, choice);
                }
                Do::StopFollowing => {
                    let list = self.limamp.prefs.list.clone();
                    self.limamp.follows.stop(&list);
                }
                Do::Delete(name) => {
                    let was = self.limamp.prefs.list.clone();
                    self.limamp.follows.stop(&ListRef::Own(name.clone()));
                    self.limamp.autodj.forget(&ListRef::Own(name.clone()));
                    self.limamp.own.delete(&name);
                    if was == ListRef::Own(name) {
                        self.limamp_ensure_list();
                    }
                }
                Do::EqOn => self.limamp.prefs.eq.on = !self.limamp.prefs.eq.on,
                Do::EqAuto => self.limamp.prefs.eq.auto = !self.limamp.prefs.eq.auto,
                Do::EqBand(i, g) => self.limamp.prefs.eq.gains[i.min(9)] = g.clamp(-limamp_eq::RANGE, limamp_eq::RANGE),
                Do::EqPreamp(g) => self.limamp.prefs.eq.preamp = g.clamp(-limamp_eq::RANGE, limamp_eq::RANGE),
                Do::EqPreset(p) => {
                    self.limamp.prefs.eq.gains = p.gains;
                    self.limamp.prefs.eq.preamp = p.preamp;
                }
                Do::EqDeletePreset(name) => self.limamp.prefs.presets.retain(|p| p.name != name),
                Do::EqSaveFile => {
                    if let Some(path) = crate::sys_dialogs::file_dialog().set_file_name("preset.txt").save_file() {
                        let p = limamp_eq::Preset { name: "Saved".into(), preamp: self.limamp.prefs.eq.preamp, gains: self.limamp.prefs.eq.gains };
                        if let Err(e) = std::fs::write(path, limamp_eq::preset_to_line(&p)) {
                            self.limamp.note = crate::i18n::tf!("The preset couldn't be saved ({e}).");
                        }
                    }
                }
                Do::EqLoadFile => {
                    if let Some(path) = crate::sys_dialogs::file_dialog().pick_file() {
                        match std::fs::read_to_string(path).ok().and_then(|t| t.lines().find_map(limamp_eq::preset_from_line)) {
                            Some(p) => {
                                self.limamp.prefs.eq.gains = p.gains;
                                self.limamp.prefs.eq.preamp = p.preamp;
                            }
                            None => self.limamp.note = crate::i18n::tr("That file holds no equaliser preset.").to_string(),
                        }
                    }
                }
                Do::Tiles(n) => self.limamp.prefs.tiles = n.clamp(2, 12),
                Do::MoveWindow(part, to) => self.limamp.prefs.pos[part as usize] = Some(to),
            }
        }
        if changed_list {
            self.save_settings_if_changed();
        }
    }

    /// The own playlist shown made into an Audioscape of its name, or, when that Audioscape is there already, given this
    /// playlist's tracks (its shuffle, repeat and volume kept). Whether anything changed.
    fn limamp_to_audioscape(&mut self) -> bool {
        let ListRef::Own(name) = self.limamp.prefs.list.clone() else { return false };
        let Some(files) = self.limamp.own.get(&name).cloned() else { return false };
        let n = files.len();
        if let Some(music) = self.themes.audioscapes.get_mut(&name) {
            music.files = files;
            self.limamp.note = crate::i18n::tf!("The Audioscape \"{name}\" now has this playlist's {n} tracks.");
        } else {
            let made = self.themes.audioscapes.add(&name, Music { files, ..Music::default() });
            self.limamp.note = crate::i18n::tf!("Made the Audioscape \"{made}\" with {n} tracks: give it to a theme on the Audioscapes page.");
        }
        true
    }

    /// The little box that asks for a name.
    fn limamp_ask(&mut self, ctx: &Context) {
        let Some(mut ask) = self.limamp.ask.take() else { return };
        let title = match ask.kind {
            AskKind::NewList => crate::i18n::tr("New playlist"),
            AskKind::RenameList => crate::i18n::tr("Rename the playlist"),
            AskKind::SavePreset => crate::i18n::tr("Save the equaliser as a preset"),
        };
        let (mut done, mut cancel) = (false, false);
        crate::fit::Dialog::new(title).collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            let edit = ui.add(egui::TextEdit::singleline(&mut ask.text).desired_width(240.0));
            edit.request_focus();
            ui.horizontal(|ui| {
                if ui.button(crate::i18n::tr("OK")).clicked() || (edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))) {
                    done = true;
                }
                if ui.button(crate::i18n::tr("Cancel")).clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    cancel = true;
                }
            });
        });
        if cancel {
            return;
        }
        if !done {
            self.limamp.ask = Some(ask);
            return;
        }
        let taken = self.limamp_taken();
        match ask.kind {
            AskKind::NewList => {
                let name = self.limamp.own.add(&ask.text, &taken);
                self.limamp.prefs.list = ListRef::Own(name);
                self.limamp.sel.clear();
            }
            AskKind::RenameList => {
                if let ListRef::Own(old) = self.limamp.prefs.list.clone() {
                    let new = ask.text.trim().to_string();
                    if self.limamp.own.rename(&old, &new, &taken) {
                        self.limamp.follows.renamed(&ListRef::Own(old.clone()), &ListRef::Own(new.clone()));
                        self.limamp.autodj.renamed(&ListRef::Own(old), &ListRef::Own(new.clone()));
                        self.limamp.prefs.list = ListRef::Own(new);
                    } else {
                        self.limamp.note = crate::i18n::tr("That name is empty or already used.").to_string();
                    }
                } else if let ListRef::Audioscape(old) = self.limamp.prefs.list.clone() {
                    let new = ask.text.trim().to_string();
                    if !new.is_empty() && self.limamp.own.get(&new).is_none() && self.themes.audioscapes.rename(&old, &new) {
                        self.limamp.follows.renamed(&ListRef::Audioscape(old.clone()), &ListRef::Audioscape(new.clone()));
                        self.limamp.autodj.renamed(&ListRef::Audioscape(old), &ListRef::Audioscape(new.clone()));
                        self.limamp.prefs.list = ListRef::Audioscape(new);
                        self.save_settings_if_changed();
                    }
                }
            }
            AskKind::SavePreset => {
                let name = ask.text.trim().to_string();
                if !name.is_empty() {
                    let eq = &self.limamp.prefs.eq;
                    let preset = limamp_eq::Preset { name: name.clone(), preamp: eq.preamp, gains: eq.gains };
                    self.limamp.prefs.presets.retain(|p| p.name != name);
                    self.limamp.prefs.presets.push(preset);
                    self.limamp.preset_name = name;
                }
            }
        }
    }

    /// What a picture of LimAmp can be told to do first (LIMONITER_SHOT_STEPS, `limamp:` and a word).
    pub(super) fn limamp_screenshot_step(&mut self, value: &str) {
        let (word, rest) = value.split_once('=').unwrap_or((value, ""));
        self.limamp.prefs.open = true;
        match word {
            "files" => {
                let paths: Vec<PathBuf> = rest.split(';').map(PathBuf::from).collect();
                self.limamp_ensure_list();
                let found = limamp::expand(&paths);
                if let Some(files) = self.limamp_files_mut() {
                    limamp::add_files(files, found);
                }
            }
            "demo" => self.limamp.demo = true,
            "skin-menu" => self.limamp.show_skin_menu = true,
            "autodj-menu" => self.limamp.show_autodj_menu = true,
            // A swap or move suggested for the second track (`limamp:swap` or `limamp:swap=move`), and a track's menu.
            "swap" => self.autodj_swap_screenshot(if rest == "move" { crate::autodj_swap::Mode::Move } else { crate::autodj_swap::Mode::Swap }),
            "track-menu" => self.limamp.show_track_menu = true,
            // Auto DJ's mode for the list shown (`limamp:autodj=radio`), with the title saying a crossfade is coming.
            "autodj" => {
                self.limamp_ensure_list();
                let list = self.limamp.prefs.list.clone();
                let mode = crate::autodj::Mode::from_word(rest).unwrap_or(crate::autodj::Mode::Radio);
                self.limamp.autodj.set(&list, crate::autodj::Choice { mode, ..crate::autodj::Choice::default() });
            }
            "double" => self.limamp.prefs.double = true,
            "scope" => self.limamp.prefs.vis = Mode::Scope,
            "off" => self.limamp.prefs.vis = Mode::Off,
            "skin" => self.limamp.prefs.skin = Some(rest.to_string()),
            "shade" => self.limamp.prefs.shade = [true; 3],
            "stack" => self.limamp.prefs.shown = [true; 3],
            "preset" => {
                if let Some(p) = limamp_eq::builtin_presets().into_iter().find(|p| p.name.eq_ignore_ascii_case(rest)) {
                    self.limamp.prefs.eq.gains = p.gains;
                    self.limamp.prefs.eq.preamp = 2.0;
                }
            }
            "dock" => {
                self.limamp.prefs.dock = Dock::from_id(rest);
                self.limamp.prefs.side = self.limamp.prefs.dock;
            }
            // The Get skins box on a made-up museum (nothing is fetched).
            "museum" => {
                self.limamp.museum.museum = Some(limamp_museum::Museum { fetch: Arc::new(limamp_museum::Demo), cache: limamp_museum::Cache::default() });
                self.limamp.museum.open = true;
                self.limamp.museum.folder = None;
            }
            "nsfw" => self.limamp.prefs.nsfw = limamp_museum::Nsfw::from_id(rest),
            "chosen" => self.limamp.museum.chosen = Some(limamp_museum::Demo::md5(rest.parse().unwrap_or(0))),
            "select" => self.limamp.sel = rest.split(',').filter_map(|n| n.parse().ok()).collect(),
            _ => {}
        }
    }

    /// Draws LimAmp's floating windows, and does what they ask. Docked, `limamp_panel` draws it.
    pub(super) fn limamp_windows(&mut self, ctx: &Context) {
        if !self.limamp.prefs.open {
            self.limamp.boxes = [None; 3];
            return;
        }
        if self.limamp.show_skin_menu {
            super::limamp_skin_menu::shown_open(ctx, &crate::limamp_look::Look::from_setting(self.limamp.prefs.skin.as_deref()));
        }
        if self.limamp.show_autodj_menu {
            let rt = &mut self.limamp;
            egui::Area::new(Id::unique("limamp-autodj-menu-shown")).order(egui::Order::Foreground).fixed_pos(pos2(40.0, 60.0)).show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_min_width(200.0);
                    autodj_items(rt, ui);
                });
            });
            rt.todo.clear();
        }
        if self.limamp.show_track_menu {
            let file = self.limamp_files().get(1).cloned().unwrap_or_default();
            let (ends, wishes) = (self.autodj_ends(), self.autodj_wishes());
            egui::Area::new(Id::unique("limamp-track-menu-shown")).order(egui::Order::Foreground).fixed_pos(pos2(300.0, 60.0)).show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_min_width(220.0);
                    let info = super::autodj_swap_host::MenuInfo { ends: &ends, wishes: &wishes, together: Some(vec![file.clone(), file.clone()]), swapping: None, tint: None };
                    super::autodj_swap_host::menu_items(ui, &file, &info, &mut Vec::new());
                });
            });
        }
        if self.limamp.prefs.dock != Dock::Floating {
            return;
        }
        let screen = ctx.content_rect();
        self.limamp.boxes = resolve(&self.limamp.prefs, screen);
        self.limamp_frame(ctx, |rt, view| {
            for part in PARTS {
                if rt.boxes[part as usize].is_some() {
                    draw_window(rt, view, part);
                }
            }
        });
        // Windows are kept on the screen.
        let boxes = resolve(&self.limamp.prefs, screen);
        for part in PARTS {
            let i = part as usize;
            if let (Some(b), Some(_)) = (boxes[i], self.limamp.prefs.pos[i]) {
                let (x, y) = limamp::on_screen(b, Box2::new(screen.left(), screen.top(), screen.width(), screen.height()), 40.0);
                if (x, y) != (b.x, b.y) {
                    self.limamp.prefs.pos[i] = Some((x, y));
                }
            }
        }
    }

    /// LimAmp docked in a panel (before the middle of the window is laid out), and what it asks for done.
    pub(super) fn limamp_panel(&mut self, ui: &mut Ui) {
        if !self.limamp.prefs.open || self.limamp.prefs.dock == Dock::Floating {
            return;
        }
        let ctx = ui.ctx().clone();
        self.limamp_frame(&ctx, |rt, view| docked_panel(rt, view, ui));
    }

    /// What drawing LimAmp needs ready, the drawing itself, and then what was asked for.
    fn limamp_frame(&mut self, ctx: &Context, draw: impl FnOnce(&mut Runtime, &View)) {
        if self.limamp.started.is_none() {
            self.limamp.started = Some(Instant::now());
        }
        self.limamp_ensure_list();
        let screen = ctx.content_rect();
        let skin = self.limamp.skin();
        let files = self.limamp_files();
        let lists: Vec<(ListRef, usize)> = self.themes.audioscapes.list.iter().map(|(n, m)| (ListRef::Audioscape(n.clone()), m.files.len())).chain(self.limamp.own.lists.iter().map(|(n, f)| (ListRef::Own(n.clone()), f.len()))).collect();
        let demo = self.limamp.demo;
        let now = if demo {
            // With Auto DJ on, the title says a crossfade is coming.
            let coming = (self.limamp.autodj.of(&self.limamp.prefs.list).mode != crate::autodj::Mode::Off).then_some((crate::autodj::Kind::Crossfade, 12.0));
            files.first().map(|f| crate::theme_audio::Now { about: crate::theme_audio::About { title: crate::i18n::tr("Lemon Drops").into(), artist: crate::i18n::tr("The Zesters").into(), seconds: Some(213.0), file: f.clone(), rate: 44_100, channels: 2, ..Default::default() }, heard: 83.0, coming })
        } else if self.limamp.state != Transport::Stopped {
            lock(&self.theme_music.engine.mixer).now_playing()
        } else {
            None
        };
        // Its track is playing in another player: the time, the bar and the song are that one's.
        let follow = if demo { None } else { self.play_link.limamp_follow.clone() };
        let mut now = now;
        // Its tags edited in a tab: the title and artist as they are now, not as the track was opened with.
        if let Some(n) = now.as_mut()
            && let Some((title, artist)) = self.limamp.prober.renamed(&n.about.file)
        {
            n.about.title = if title.is_empty() { limamp::plain_title(&n.about.file) } else { title.clone() };
            n.about.artist.clone_from(artist);
        }
        if let (Some(p), Some(n)) = (&follow, now.as_mut()) {
            n.heard = p.seconds;
            n.about.seconds = p.length.or(n.about.seconds);
            if let Some(song) = p.song {
                n.about.title = crate::i18n::tf!("{} (song {})", n.about.title, song + 1);
            }
        }
        let playing_file = now.as_ref().map(|n| n.about.file.clone());
        let current = playing_file.as_ref().and_then(|f| files.iter().position(|x| x == f));
        self.limamp.frame_nr = ctx.cumulative_frame_nr();
        let mut rt = std::mem::take(&mut self.limamp);
        {
            if demo {
                for b in 0..limamp_vis::BARS {
                    let t = b as f32;
                    rt.analyser.bars[b] = (9.0 + 6.0 * (t * 0.55 + 1.0).sin() - t * 0.25).clamp(1.0, 16.0);
                    rt.analyser.peaks[b] = (rt.analyser.bars[b] + 2.0).min(16.0);
                }
                rt.scope = Some(std::array::from_fn(|i| (8.0 + 6.0 * (i as f32 * 0.35).sin() * (1.0 - (i as f32 / 75.0 - 0.5).abs())).round() as u8));
            }
            let state = match &follow {
                Some(p) if !demo => if p.sounding { Transport::Playing } else { Transport::Paused },
                _ => if demo { Transport::Playing } else { rt.state },
            };
            let view = View { ctx, skin: &skin, files: &files, lists: &lists, now: now.as_ref(), current, state, screen };
            draw(&mut rt, &view);
        }
        // The sizes drawing found out (the list's rows have been looked at), and what's dragged.
        self.limamp = rt;
        self.limamp_ask(ctx);
        self.limamp_process();
        if self.limamp.frames < 3 {
            self.limamp.frames += 1;
        }
    }
}

impl Runtime {
    /// A file's title, artist and length as the playlist knows them (its name, and no artist, until its tags are read).
    pub(super) fn title_artist(&mut self, file: &str) -> (String, String, Option<f64>) {
        let seconds = self.prober.get(file).and_then(|i| i.seconds);
        if let Some((title, artist)) = self.prober.renamed(file) {
            let title = if title.is_empty() { limamp::plain_title(file) } else { title.clone() };
            return (title, artist.clone(), seconds);
        }
        match self.prober.get(file) {
            Some(i) => (if i.title.is_empty() { limamp::plain_title(file) } else { i.title.clone() }, i.artist.clone(), i.seconds),
            None => (limamp::plain_title(file), String::new(), None),
        }
    }

    /// The playlist's tracks as a DJ set writes them: each with its length and the title the list shows.
    pub(super) fn dj_entries(&mut self, files: &[String]) -> Vec<crate::autodj_set::Entry> {
        files.iter().map(|f| crate::autodj_set::Entry { file: f.clone(), seconds: self.prober.get(f).and_then(|i| i.seconds), title: self.prober_title(f) }).collect()
    }

    /// What a file is called in the list: its tags if they're known, else its name.
    fn prober_title(&mut self, file: &str) -> String {
        if let Some((title, artist)) = self.prober.renamed(file) {
            let title = if title.is_empty() { limamp::plain_title(file) } else { title.clone() };
            return limamp::TrackInfo { title, artist: artist.clone(), seconds: None, kbps: 0, khz: 0, stereo: true }.display();
        }
        self.prober.get(file).map_or_else(|| limamp::plain_title(file), |i| i.display())
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Drawing

struct View<'a> {
    ctx: &'a Context,
    skin: &'a Skin,
    files: &'a [String],
    lists: &'a [(ListRef, usize)],
    now: Option<&'a crate::theme_audio::Now>,
    current: Option<usize>,
    state: Transport,
    screen: Rect,
}

/// A window being drawn: where it is, how big a point of the skin is, and the means to paint and press.
struct Win<'a> {
    ui: &'a Ui,
    textures: &'a HashMap<Sheet, TextureHandle>,
    skin: &'a Skin,
    origin: Pos2,
    s: f32,
    painter: egui::Painter,
    part: Part,
}

impl Win<'_> {
    fn rect(&self, x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::from_min_size(self.origin + vec2(x, y) * self.s, vec2(w, h) * self.s)
    }

    /// A sprite with its top left at (x, y) of the window.
    fn put(&self, sp: Sprite, x: f32, y: f32) {
        self.put_part(sp, x, y, sp.w, sp.h);
    }

    /// The left `w` by top `h` of a sprite (a tile cut short).
    fn put_part(&self, sp: Sprite, x: f32, y: f32, w: u16, h: u16) {
        if !self.skin.has(sp) {
            return;
        }
        let (Some(image), Some(tex)) = (self.skin.sheets.get(&sp.sheet), self.textures.get(&sp.sheet)) else { return };
        let (iw, ih) = (image.w as f32, image.h as f32);
        let uv = Rect::from_min_max(pos2(f32::from(sp.x) / iw, f32::from(sp.y) / ih), pos2(f32::from(sp.x + w.min(sp.w)) / iw, f32::from(sp.y + h.min(sp.h)) / ih));
        self.painter.image(tex.id(), self.rect(x, y, f32::from(w.min(sp.w)), f32::from(h.min(sp.h))), uv, Color32::WHITE);
    }

    /// A sprite repeated along from `x0` to `x1`.
    fn tile_across(&self, sp: Sprite, x0: f32, x1: f32, y: f32) {
        let mut x = x0;
        while x < x1 {
            let w = (x1 - x).min(f32::from(sp.w));
            self.put_part(sp, x, y, w as u16, sp.h);
            x += f32::from(sp.w);
        }
    }

    fn tile_down(&self, sp: Sprite, x: f32, y0: f32, y1: f32) {
        let mut y = y0;
        while y < y1 {
            let h = (y1 - y).min(f32::from(sp.h));
            self.put_part(sp, x, y, sp.w, h as u16);
            y += f32::from(sp.h);
        }
    }

    /// Text in the skin's small letters, from (x, y), no wider than `max` points of the skin.
    fn text(&self, text: &str, x: f32, y: f32, max: f32) {
        for (i, ch) in text.chars().enumerate() {
            let cx = x + 5.0 * i as f32;
            if cx + 5.0 > x + max + 5.0 {
                break;
            }
            self.put_clipped(skin::glyph_sprite(ch), cx, y, self.rect(x, y, max, 6.0));
        }
    }

    fn put_clipped(&self, sp: Sprite, x: f32, y: f32, clip: Rect) {
        if !self.skin.has(sp) {
            return;
        }
        let (Some(image), Some(tex)) = (self.skin.sheets.get(&sp.sheet), self.textures.get(&sp.sheet)) else { return };
        let (iw, ih) = (image.w as f32, image.h as f32);
        let full = self.rect(x, y, f32::from(sp.w), f32::from(sp.h));
        let shown = full.intersect(clip);
        if shown.width() <= 0.0 || shown.height() <= 0.0 {
            return;
        }
        let (fx0, fx1) = ((shown.min.x - full.min.x) / full.width(), (shown.max.x - full.min.x) / full.width());
        let (u0, u1) = (f32::from(sp.x) + fx0 * f32::from(sp.w), f32::from(sp.x) + fx1 * f32::from(sp.w));
        let uv = Rect::from_min_max(pos2(u0 / iw, f32::from(sp.y) / ih), pos2(u1 / iw, f32::from(sp.y + sp.h) / ih));
        self.painter.image(tex.id(), shown, uv, Color32::WHITE);
    }

    fn fill(&self, x: f32, y: f32, w: f32, h: f32, c: [u8; 3]) {
        self.painter.rect_filled(self.rect(x, y, w, h), 0.0, Color32::from_rgb(c[0], c[1], c[2]));
    }

    fn hit(&self, name: &str, x: f32, y: f32, w: f32, h: f32) -> Response {
        self.ui.interact(self.rect(x, y, w, h), Id::unique("limamp").with(self.part as u8).with(name), Sense::click_and_drag())
    }

    /// A press button: its picture, and whether it was clicked.
    fn button(&self, name: &str, x: f32, y: f32, w: f32, h: f32, normal: Sprite, down: Sprite) -> Response {
        let r = self.hit(name, x, y, w, h);
        self.put(if r.is_pointer_button_down_on() { down } else { normal }, x, y);
        r
    }

    /// Where along (x, y, w) the pointer is, as 0 to 1, with `margin` points of the thumb either side.
    fn along(&self, r: &Response, x: f32, w: f32, margin: f32) -> Option<f32> {
        let at = r.interact_pointer_pos()?;
        Some(((at.x - self.origin.x) / self.s - x - margin).max(0.0) / (w - 2.0 * margin).max(1.0)).map(|v| v.clamp(0.0, 1.0))
    }

    fn down(&self, r: &Response) -> bool {
        r.is_pointer_button_down_on() || r.dragged()
    }
}

fn draw_window(rt: &mut Runtime, view: &View, part: Part) {
    let Some(b) = rt.boxes[part as usize] else { return };
    let rect = Rect::from_min_size(pos2(b.x, b.y), vec2(b.w, b.h));
    egui::Area::new(Id::unique("limamp-window").with(part as u8)).order(egui::Order::Foreground).fixed_pos(rect.min).constrain(false).show(view.ctx, |ui| {
        let (_, _) = ui.allocate_exact_size(rect.size(), Sense::hover());
        paint_part(rt, view, ui, part, rect);
    });
}

/// One of the parts drawn inside `rect` of `ui`, a floating window's or a panel's.
fn paint_part(rt: &mut Runtime, view: &View, ui: &Ui, part: Part, rect: Rect) {
    rt.drawn[part as usize] += 1;
    let s = scale(&rt.prefs, part);
    let textures = std::mem::take(&mut rt.textures);
    let win = Win { ui, textures: &textures, skin: view.skin, origin: rect.min, s, painter: ui.painter().with_clip_rect(rect.intersect(ui.clip_rect())), part };
    match part {
        Part::Main => main_window(rt, view, &win),
        Part::Equaliser => equaliser_window(rt, view, &win),
        Part::Playlist => playlist_window(rt, view, &win),
    }
    rt.textures = textures;
}

/// The panel LimAmp docks in at a side: exactly the skin's width, all of it for the windows. egui's panel reserves room
/// for its separator line inside the size it's given (which pushed the windows' edge out of the panel), so the line is
/// off, and the width is whole screen pixels so that rounding can't take a part of a pixel back.
fn side_panel(dock: Dock, content: f32, pixels_per_point: f32) -> egui::Panel {
    let wide = limamp::panel_width(content, pixels_per_point);
    let panel = if dock == Dock::Left { egui::Panel::left("limamp-panel") } else { egui::Panel::right("limamp-panel") };
    panel.exact_size(wide).resizable(false).show_separator_line(false)
}

/// LimAmp docked in a panel at a side or the bottom: the parts laid out by the panel's size.
fn docked_panel(rt: &mut Runtime, view: &View, ui: &mut Ui) {
    let dock = rt.prefs.dock;
    let sizes: [Option<(f32, f32)>; 3] = PARTS.map(|part| (part == Part::Main || rt.prefs.shown[part as usize]).then(|| size_of(&rt.prefs, part)).map(|v| (v.x, v.y)));
    let wide = size_of(&rt.prefs, Part::Main).x;
    let tall = sizes.iter().take(2).flatten().fold(0.0f32, |a, b| a.max(b.1));
    let frame = egui::Frame::new().fill(crate::theme::window());
    // At a side the panel is exactly LimAmp's width (its windows don't stretch, so a wider panel was only space); at the
    // bottom it spans the window and its height can be dragged.
    let panel = match dock {
        Dock::Left | Dock::Right => side_panel(dock, wide, ui.ctx().pixels_per_point()),
        _ => egui::Panel::bottom("limamp-panel").default_size(tall).size_range(tall.min(14.0)..=900.0).resizable(true),
    };
    panel.frame(frame).show(ui, |ui| {
        match dock {
            Dock::Left | Dock::Right => ui.set_min_width(limamp::panel_width(wide, ui.ctx().pixels_per_point())),
            _ => ui.set_min_height(tall),
        }
        let r = ui.max_rect();
        let boxes = limamp::dock_layout(dock, Box2::new(r.min.x, r.min.y, r.width(), r.height()), sizes, rt.prefs.shade[2]);
        rt.boxes = boxes;
        for part in PARTS {
            if let Some(b) = boxes[part as usize] {
                paint_part(rt, view, ui, part, Rect::from_min_size(pos2(b.x, b.y), vec2(b.w, b.h)));
            }
        }
    });
}

/// The drag of a window's title bar: its group moves, snapping to the others and to the screen.
fn title_drag(rt: &mut Runtime, view: &View, win: &Win, r: &Response, part: Part) {
    let i = part as usize;
    // Docked, the title bar doesn't move anything; a double click still shades.
    if rt.prefs.dock != Dock::Floating {
        if r.double_clicked() {
            rt.todo.push(Do::Shade(part));
        }
        return;
    }
    if r.drag_started() {
        let group = limamp::group(&rt.boxes, i);
        rt.drag = Some(Drag { group, start: rt.boxes, total: vec2(0.0, 0.0) });
    }
    if r.dragged()
        && let Some(drag) = &mut rt.drag
    {
        drag.total += r.drag_delta();
        let moving: Vec<Box2> = drag.group.iter().filter_map(|&g| drag.start[g]).collect();
        let others: Vec<Box2> = (0..3).filter(|g| !drag.group.contains(g)).filter_map(|g| drag.start[g]).collect();
        let bounds = Box2::new(view.screen.left(), view.screen.top(), view.screen.width(), view.screen.height());
        let (dx, dy) = limamp::snap(&moving, &others, bounds, (drag.total.x, drag.total.y), 10.0);
        for &g in &drag.group {
            if let Some(b) = drag.start[g] {
                rt.todo.push(Do::MoveWindow(PARTS[g], (b.x + dx, b.y + dy)));
            }
        }
        // Every window's place is kept once it's been moved, so the others don't jump when they were stacked by default.
        for g in 0..3 {
            if let Some(b) = drag.start[g]
                && !drag.group.contains(&g)
            {
                rt.todo.push(Do::MoveWindow(PARTS[g], (b.x, b.y)));
            }
        }
    }
    if r.drag_stopped() {
        rt.drag = None;
    }
    if r.double_clicked() {
        rt.todo.push(Do::Shade(part));
    }
    let _ = win;
}

fn clock_digits(win: &Win, seconds: f64, minus: bool) {
    let total = seconds.max(0.0) as u64;
    let (m, s) = ((total / 60) % 100, total % 60);
    win.put(if minus { skin::MINUS } else { skin::NO_MINUS }, 36.0, 32.0);
    for (x, d) in [(48.0, m / 10), (60.0, m % 10), (78.0, s / 10), (90.0, s % 10)] {
        win.put(skin::digit(d as u16), x, 26.0);
    }
}

fn main_window(rt: &mut Runtime, view: &View, win: &Win) {
    let shade = rt.prefs.shade[0];
    let active = rt.focused || rt.drag.is_some();
    let length = view.now.and_then(|n| n.about.seconds).or_else(|| view.now.and_then(|n| rt.prober.get(&n.about.file).and_then(|i| i.seconds)));
    let heard = view.now.map_or(0.0, |n| n.heard);
    let playing = view.state != Transport::Stopped;
    if shade {
        win.put(if active { skin::SHADE_ON } else { skin::SHADE_OFF }, 0.0, 0.0);
    } else {
        win.put(skin::MAIN_BG, 0.0, 0.0);
        win.put(if active { skin::TITLE_ON } else { skin::TITLE_OFF }, 0.0, 0.0);
    }
    // A right click anywhere on the main window that isn't a control opens its menu (skins, docking, windows), as
    // Winamp's does; the controls are made after this, so they're on top of it.
    let back = win.hit("back", 0.0, 0.0, 275.0, if shade { 14.0 } else { 116.0 });
    crate::fit::context_menu(&back, |ui| main_menu(rt, view, ui));
    // The title bar: dragging it moves LimAmp, a double click shades it, a right click opens the menu.
    let bar = win.hit("title", 14.0, 0.0, if shade { 228.0 } else { 217.0 }, 14.0);
    crate::fit::context_menu(&bar, |ui| main_menu(rt, view, ui));
    title_drag(rt, view, win, &bar, Part::Main);
    if !shade {
        dock_button(rt, win);
    }
    let menu = win.button("menu", 6.0, 3.0, 9.0, 9.0, skin::BTN_MENU, skin::pressed(skin::BTN_MENU));
    crate::fit::popup_menu(&menu, |ui| main_menu(rt, view, ui));
    if win.button("minimise", 244.0, 3.0, 9.0, 9.0, skin::BTN_MINIMISE, skin::pressed(skin::BTN_MINIMISE)).clicked() {
        rt.todo.push(Do::Show(Part::Playlist));
        rt.todo.push(Do::Show(Part::Equaliser));
    }
    if win.button("shade", 254.0, 3.0, 9.0, 9.0, skin::BTN_SHADE, skin::pressed(skin::BTN_SHADE)).clicked() {
        rt.todo.push(Do::Shade(Part::Main));
    }
    if win.button("close", 264.0, 3.0, 9.0, 9.0, skin::BTN_CLOSE, skin::pressed(skin::BTN_CLOSE)).clicked() {
        rt.todo.push(Do::Close);
    }
    let title = main_title(rt, view);
    let shown_time = if rt.prefs.remaining { length.map_or(heard, |l| l - heard) } else { heard };
    if shade {
        let seconds = shown_time.max(0.0) as u64;
        win.text(&marquee(&title, 9, win.ui.input(|i| i.time)), 79.0, 4.0, 46.0);
        win.text(&format!("{}{:02}:{:02}", if rt.prefs.remaining && length.is_some() { "-" } else { "" }, seconds / 60, seconds % 60), 127.0, 4.0, 36.0);
        for (name, x, act) in [("sprev", 169.0, Act::Previous), ("splay", 177.0, Act::Play), ("spause", 185.0, Act::Pause), ("sstop", 193.0, Act::Stop), ("snext", 208.0, Act::Next)] {
            if win.hit(name, x, 3.0, 8.0, 9.0).clicked() {
                rt.todo.push(Do::Act(act));
            }
        }
        if win.hit("seject", 216.0, 3.0, 9.0, 9.0).clicked() {
            rt.todo.push(Do::Act(Act::AddFiles));
        }
        return;
    }
    // The time, the play indicator and the scrolling title.
    clock_digits(win, shown_time, rt.prefs.remaining && length.is_some() && playing);
    win.put(match view.state { Transport::Playing => skin::IND_PLAY, Transport::Paused => skin::IND_PAUSE, Transport::Stopped => skin::IND_STOP }, 26.0, 28.0);
    if win.hit("time", 36.0, 26.0, 70.0, 13.0).clicked() {
        rt.todo.push(Do::Remaining);
    }
    win.text(&marquee(&title, 30, win.ui.input(|i| i.time)), 111.0, 24.0, 154.0);
    // Bit rate, rate and channels of the track.
    let info = view.now.and_then(|n| rt.prober.get(&n.about.file).cloned());
    if let Some(i) = &info {
        win.text(&format!("{:>3}", i.kbps), 111.0, 43.0, 15.0);
        win.text(&format!("{:>2}", i.khz), 156.0, 43.0, 10.0);
    }
    let stereo_on = info.as_ref().is_some_and(|i| i.stereo);
    win.put(skin::mono(info.as_ref().is_some_and(|i| !i.stereo)), 212.0, 41.0);
    win.put(skin::stereo(stereo_on), 239.0, 41.0);
    // The visualiser, a click changes it.
    visualiser(rt, win, view);
    if win.hit("vis", 24.0, 43.0, 76.0, 16.0).clicked() {
        rt.todo.push(Do::VisCycle);
    }
    // Volume and balance.
    let vol = win.hit("volume", 107.0, 57.0, 68.0, 13.0);
    if let Some(v) = win.along(&vol, 107.0, 68.0, 7.0).filter(|_| vol.dragged() || vol.clicked()) {
        rt.todo.push(Do::Volume((v * 100.0).round() as u8));
    }
    let frame = (f32::from(rt.prefs.volume) * 27.0 / 100.0).round() as u16;
    win.put(skin::volume_bg(frame), 107.0, 57.0);
    win.put(skin::slider_thumb(Sheet::Volume, win.down(&vol)), 107.0 + 54.0 * f32::from(rt.prefs.volume) / 100.0, 58.0);
    let bal = win.hit("balance", 177.0, 57.0, 38.0, 13.0);
    if let Some(v) = win.along(&bal, 177.0, 38.0, 7.0).filter(|_| bal.dragged() || bal.clicked()) {
        // A little of the middle is the middle.
        let b = ((v * 2.0 - 1.0) * 100.0).round() as i8;
        rt.todo.push(Do::Balance(if b.abs() < 8 { 0 } else { b }));
    }
    win.put(skin::balance_bg((f32::from(rt.prefs.balance.abs()) * 27.0 / 100.0).round() as u16), 177.0, 57.0);
    win.put(skin::slider_thumb(Sheet::Balance, win.down(&bal)), 177.0 + 24.0 * (f32::from(rt.prefs.balance) + 100.0) / 200.0, 58.0);
    // EQ and PL.
    for (name, x, which, on, part) in [("eq", 219.0, 0u16, rt.prefs.shown[1], Part::Equaliser), ("pl", 242.0, 1, rt.prefs.shown[2], Part::Playlist)] {
        let r = win.hit(name, x, 58.0, 23.0, 12.0);
        win.put(skin::toggle(which, on, win.down(&r)), x, 58.0);
        if r.clicked() {
            rt.todo.push(Do::Show(part));
        }
    }
    // The position bar, with its thumb while there's a track.
    let pos = win.hit("position", 16.0, 72.0, 248.0, 10.0);
    win.put(skin::POS_BG, 16.0, 72.0);
    if playing && let Some(len) = length.filter(|l| *l > 0.0) {
        if pos.dragged() || pos.clicked() {
            rt.seek_drag = win.along(&pos, 16.0, 248.0, 14.5);
        }
        let frac = rt.seek_drag.unwrap_or((heard / len).clamp(0.0, 1.0) as f32);
        win.put(if pos.dragged() { skin::POS_THUMB_DOWN } else { skin::POS_THUMB }, 16.0 + 219.0 * frac, 72.0);
        if (pos.drag_stopped() || pos.clicked()) && let Some(f) = rt.seek_drag.take() {
            rt.todo.push(Do::Seek(f64::from(f) * len));
        }
    } else {
        rt.seek_drag = None;
    }
    // The transport buttons.
    for (i, (name, act)) in [("prev", Act::Previous), ("play", Act::Play), ("pause", Act::Pause), ("stop", Act::Stop), ("next", Act::Next)].into_iter().enumerate() {
        let x = 16.0 + 23.0 * i as f32;
        if win.button(name, x, 88.0, 23.0, 18.0, skin::cbutton(i as u16, false), skin::cbutton(i as u16, true)).clicked() {
            rt.todo.push(Do::Act(act));
        }
    }
    if win.button("eject", 136.0, 89.0, 22.0, 16.0, skin::eject(false), skin::eject(true)).clicked() {
        rt.todo.push(Do::Act(Act::AddFiles));
    }
    for (name, x, w, on, is_shuffle) in [("shuffle", 164.0, 47.0, rt.prefs.shuffle, true), ("repeat", 210.0, 28.0, rt.prefs.repeat != Repeat::None, false)] {
        let r = win.hit(name, x, 89.0, w, 15.0);
        let down = win.down(&r);
        win.put(if is_shuffle { skin::shuffle(on, down) } else { skin::repeat(on, down) }, x, 89.0);
        if r.clicked() {
            rt.todo.push(Do::Act(if is_shuffle { Act::Shuffle } else { Act::Repeat }));
        }
    }
    // One track on repeat is shown by a dot, as the sprite alone can't say it.
    if rt.prefs.repeat == Repeat::Track {
        win.fill(233.0, 91.0, 3.0, 3.0, [244, 213, 60]);
    }
    if !rt.note.is_empty() {
        win.text(&rt.note.clone(), 8.0, 108.0, 240.0);
    }
}

/// "1. Artist - Title (3:07)", or nothing playing.
/// The small button on the title bar that docks LimAmp in a panel or sets it floating again: a window with a bar at the
/// side it would go to (or, docked, at the side it is).
fn dock_button(rt: &mut Runtime, win: &Win) {
    let r = win.hit("dock", 233.0, 3.0, 9.0, 9.0);
    let docked = rt.prefs.dock != Dock::Floating;
    let side = if docked { rt.prefs.dock } else { rt.prefs.side };
    let hot = r.hovered();
    win.fill(233.0, 3.0, 9.0, 9.0, if hot { [90, 90, 90] } else { [40, 40, 40] });
    let ink = [230, 230, 230];
    let (bx, by, bw, bh) = match side {
        Dock::Left => (234.0, 4.0, 3.0, 7.0),
        Dock::Bottom => (234.0, 8.0, 7.0, 3.0),
        _ => (238.0, 4.0, 3.0, 7.0),
    };
    win.painter.rect_stroke(win.rect(233.5, 3.5, 8.0, 8.0), 0.0, egui::Stroke::new(1.0, Color32::from_rgb(ink[0], ink[1], ink[2])), egui::StrokeKind::Inside);
    if docked {
        win.fill(bx, by, bw, bh, ink);
    } else {
        win.fill(bx, by, bw, bh, [120, 120, 120]);
    }
    let tip = if docked { crate::i18n::tr("Float LimAmp in its own windows") } else { crate::i18n::tr("Dock LimAmp in a panel") };
    r.clone().on_hover_text(tip);
    if r.clicked() {
        rt.todo.push(Do::Act(Act::DockToggle));
    }
}

fn main_title(rt: &mut Runtime, view: &View) -> String {
    let Some(now) = view.now else { return crate::i18n::tr("LimAmp").to_string() };
    let number = view.current.map_or(String::new(), |i| format!("{}. ", i + 1));
    let name = if now.about.artist.trim().is_empty() { now.about.title.clone() } else { format!("{} - {}", now.about.artist.trim(), now.about.title) };
    let len = now.about.seconds.or_else(|| rt.prober.get(&now.about.file).and_then(|i| i.seconds));
    // While Auto DJ's next transition is coming, the title says so after the song's name (in characters a skin's
    // font has).
    let coming = now.coming.filter(|_| view.state == Transport::Playing).map_or(String::new(), |(kind, seconds)| format!("  -  {}", kind.coming(seconds)));
    format!("{number}{name}{}{coming}", len.map_or(String::new(), |l| format!(" ({})", limamp::clock(l))))
}

/// A line of `width` characters of it: the whole if it fits, otherwise a window that slides along, with a gap before
/// it comes round again.
fn marquee(text: &str, width: usize, time: f64) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= width {
        return text.to_string();
    }
    let cycle: Vec<char> = chars.iter().copied().chain("  ***  ".chars()).collect();
    let start = (time * 6.0) as usize % cycle.len();
    (0..width).map(|i| cycle[(start + i) % cycle.len()]).collect()
}

fn visualiser(rt: &Runtime, win: &Win, view: &View) {
    let colours = win.skin.vis;
    win.fill(24.0, 43.0, 76.0, 16.0, colours[0]);
    match rt.prefs.vis {
        Mode::Off => {}
        Mode::Analyser => {
            for b in 0..limamp_vis::BARS {
                let h = rt.analyser.bars[b].round() as i32;
                for d in 0..h {
                    // The bottom row is the last of the 16 colours.
                    win.fill(24.0 + 4.0 * b as f32, 43.0 + 15.0 - d as f32, 3.0, 1.0, colours[(17 - d.min(15)) as usize]);
                }
                let peak = rt.analyser.peaks[b].round() as i32;
                if peak > 0 {
                    win.fill(24.0 + 4.0 * b as f32, 43.0 + 16.0 - peak as f32, 3.0, 1.0, colours[23]);
                }
            }
        }
        Mode::Scope => {
            let rows = rt.scope.unwrap_or([8; limamp_vis::SCOPE_POINTS]);
            let mut last = i32::from(rows[0]);
            for (x, &row) in rows.iter().enumerate() {
                let row = i32::from(row);
                let (a, z) = (last.min(row), last.max(row));
                for y in a..=z {
                    // Colours by distance from the middle.
                    let k = ((y - 8).abs() * 4 / 8).clamp(0, 4) as usize;
                    win.fill(24.0 + x as f32, 43.0 + y as f32, 1.0, 1.0, colours[18 + k]);
                }
                last = row;
            }
        }
    }
    let _ = view;
}

fn main_menu(rt: &mut Runtime, view: &View, ui: &mut Ui) {
    let _ = view;
    if ui.button(crate::i18n::tr("Add files\u{2026}")).clicked() {
        rt.todo.push(Do::Act(Act::AddFiles));
    }
    if ui.button(crate::i18n::tr("Add a folder\u{2026}")).clicked() {
        rt.todo.push(Do::Act(Act::AddFolder));
    }
    ui.separator();
    if ui.checkbox(&mut rt.prefs.shown[2].clone(), crate::i18n::tr("Playlist editor")).clicked() {
        rt.todo.push(Do::Show(Part::Playlist));
    }
    if ui.checkbox(&mut rt.prefs.shown[1].clone(), crate::i18n::tr("Equaliser")).clicked() {
        rt.todo.push(Do::Show(Part::Equaliser));
    }
    if ui.checkbox(&mut rt.prefs.double.clone(), crate::i18n::tr("Double size")).clicked() {
        rt.todo.push(Do::Act(Act::DoubleSize));
    }
    ui.separator();
    let docked = rt.prefs.dock;
    for (label, act, at) in [("Dock at the left", Act::DockLeft, Dock::Left), ("Dock at the right", Act::DockRight, Dock::Right), ("Dock at the bottom", Act::DockBottom, Dock::Bottom), ("Float in its own windows", Act::Float, Dock::Floating)] {
        if ui.radio(docked == at, crate::i18n::tr(label)).clicked() {
            rt.todo.push(Do::Act(act));
            ui.close();
        }
    }
    ui.separator();
    let current = crate::limamp_look::Look::from_setting(rt.prefs.skin.as_deref());
    let installed = super::limamp_skin_menu::listed();
    let mut ask = None;
    crate::fit::menu_button(ui, crate::i18n::tr("Skin"), |ui| ask = super::limamp_skin_menu::skin_items(ui, &current, &installed));
    match ask {
        Some(super::limamp_skin_menu::Ask::Look(look)) => rt.todo.push(Do::Skin(look)),
        Some(super::limamp_skin_menu::Ask::Act(act)) => rt.todo.push(Do::Act(act)),
        None => {}
    }
    // The DJ routing's presets, and cueing the player (the rest is under Settings, Sound, DJ routing).
    crate::fit::menu_button(ui, crate::i18n::tr("DJ routing"), crate::audio_bus::panel::menu_items);
    ui.separator();
    if ui.button(crate::i18n::tr("Close LimAmp")).clicked() {
        rt.todo.push(Do::Close);
    }
}

fn equaliser_window(rt: &mut Runtime, view: &View, win: &Win) {
    let shade = rt.prefs.shade[1];
    let active = rt.focused;
    if !shade {
        win.put(skin::EQ_BG, 0.0, 0.0);
    }
    win.put(if active { skin::EQ_TITLE_ON } else { skin::EQ_TITLE_OFF }, 0.0, 0.0);
    let bar = win.hit("title", 0.0, 0.0, 250.0, 14.0);
    title_drag(rt, view, win, &bar, Part::Equaliser);
    if win.button("shade", 254.0, 3.0, 9.0, 9.0, skin::BTN_SHADE, skin::pressed(skin::BTN_SHADE)).clicked() {
        rt.todo.push(Do::Shade(Part::Equaliser));
    }
    if win.button("close", 264.0, 3.0, 9.0, 9.0, skin::BTN_CLOSE, skin::pressed(skin::BTN_CLOSE)).clicked() {
        rt.todo.push(Do::Show(Part::Equaliser));
    }
    if shade {
        return;
    }
    let eq = rt.prefs.eq.clone();
    let on = win.hit("on", 14.0, 18.0, 26.0, 12.0);
    win.put(skin::eq_on(eq.on, win.down(&on)), 14.0, 18.0);
    if on.clicked() {
        rt.todo.push(Do::EqOn);
    }
    let auto = win.hit("auto", 39.0, 18.0, 32.0, 12.0);
    win.put(skin::eq_auto(eq.auto, win.down(&auto)), 39.0, 18.0);
    if auto.clicked() {
        rt.todo.push(Do::EqAuto);
    }
    let presets = win.hit("presets", 217.0, 18.0, 44.0, 12.0);
    win.put(skin::eq_presets(win.down(&presets)), 217.0, 18.0);
    crate::fit::popup_menu(&presets, |ui| presets_menu(rt, ui));
    // The curve the sliders make.
    win.put(skin::EQ_GRAPH, 86.0, 17.0);
    let preamp_row = (9.0 - eq.preamp / limamp_eq::RANGE * 9.0).round().clamp(0.0, 18.0);
    win.put(skin::EQ_PREAMP_LINE, 86.0, 17.0 + preamp_row);
    let curve = limamp_eq::curve(&eq, 44_100, 113);
    let colours = win.skin.sheets.get(&Sheet::EqMain);
    for (x, db) in curve.iter().enumerate() {
        let y = (9.0 - db / limamp_eq::RANGE * 9.0).round().clamp(0.0, 18.0);
        let c = colours.and_then(|i| i.get(115, 294 + y as usize)).unwrap_or([244, 213, 60, 255]);
        win.fill(86.0 + x as f32, 17.0 + y, 1.0, 1.0, [c[0], c[1], c[2]]);
    }
    // The sliders: the preamp, then the ten bands.
    let all: Vec<(f32, f32, f32)> = std::iter::once((21.0, eq.preamp, 0.0)).chain((0..10).map(|i| (78.0 + 18.0 * i as f32, eq.gains[i], i as f32 + 1.0))).collect();
    for (n, (x, gain, _)) in all.into_iter().enumerate() {
        let r = win.hit(&format!("slider{n}"), x, 38.0, 14.0, 63.0);
        if (r.dragged() || r.clicked())
            && let Some(at) = r.interact_pointer_pos()
        {
            let y = ((at.y - win.origin.y) / win.s - 38.0 - 5.5) / 52.0;
            let g = (1.0 - y.clamp(0.0, 1.0) * 2.0) * limamp_eq::RANGE;
            let g = if g.abs() < 0.6 { 0.0 } else { (g * 2.0).round() / 2.0 };
            rt.todo.push(if n == 0 { Do::EqPreamp(g) } else { Do::EqBand(n - 1, g) });
        }
        if r.double_clicked() {
            rt.todo.push(if n == 0 { Do::EqPreamp(0.0) } else { Do::EqBand(n - 1, 0.0) });
        }
        let frame = ((limamp_eq::RANGE - gain) / (2.0 * limamp_eq::RANGE) * 27.0).round().clamp(0.0, 27.0) as u16;
        win.put(skin::eq_slider(frame), x, 38.0);
        let top = (limamp_eq::RANGE - gain) / (2.0 * limamp_eq::RANGE) * 52.0;
        win.put(skin::eq_thumb(win.down(&r)), x + 1.5, 38.0 + top);
    }
}

fn presets_menu(rt: &mut Runtime, ui: &mut Ui) {
    for p in limamp_eq::builtin_presets() {
        if ui.button(crate::i18n::tr(&p.name)).clicked() {
            rt.todo.push(Do::EqPreset(p));
        }
    }
    if !rt.prefs.presets.is_empty() {
        ui.separator();
        for p in rt.prefs.presets.clone() {
            ui.horizontal(|ui| {
                if ui.button(&p.name).clicked() {
                    rt.todo.push(Do::EqPreset(p.clone()));
                }
                if ui.small_button("\u{2715}").on_hover_text(crate::i18n::tr("Delete this preset")).clicked() {
                    rt.todo.push(Do::EqDeletePreset(p.name.clone()));
                }
            });
        }
    }
    ui.separator();
    if ui.button(crate::i18n::tr("Save as a preset\u{2026}")).clicked() {
        rt.todo.push(Do::Ask(AskKind::SavePreset));
    }
    if ui.button(crate::i18n::tr("Load from a file\u{2026}")).clicked() {
        rt.todo.push(Do::EqLoadFile);
    }
    if ui.button(crate::i18n::tr("Save to a file\u{2026}")).clicked() {
        rt.todo.push(Do::EqSaveFile);
    }
}

const ROW: f32 = 13.0;

fn playlist_window(rt: &mut Runtime, view: &View, win: &Win) {
    let (w, h) = rt.boxes[2].map_or_else(|| (275.0, size_of(&rt.prefs, Part::Playlist).y), |b| (b.w, b.h));
    let docked = rt.prefs.dock != Dock::Floating;
    let active = rt.focused;
    let shade = rt.prefs.shade[2];
    if shade {
        win.put(skin::PL_SHADE_L, 0.0, 0.0);
        win.tile_across(skin::PL_SHADE_TILE, 25.0, w - 50.0, 0.0);
        win.put(skin::PL_SHADE_R, w - 50.0, 0.0);
        let bar = win.hit("title", 0.0, 0.0, w - 24.0, 14.0);
        title_drag(rt, view, win, &bar, Part::Playlist);
        let title = main_title(rt, view);
        win.text(&marquee(&title, 40, win.ui.input(|i| i.time)), 6.0, 4.0, 200.0);
        if win.hit("shade", w - 21.0, 3.0, 9.0, 9.0).clicked() {
            rt.todo.push(Do::Shade(Part::Playlist));
        }
        if win.hit("close", w - 11.0, 3.0, 9.0, 9.0).clicked() {
            rt.todo.push(Do::Show(Part::Playlist));
        }
        return;
    }
    // The frame: the top with its title, the sides, the bottom.
    let top = |s: Sprite| skin::pl_top(s, active);
    win.put(top(skin::PL_CORNER_L), 0.0, 0.0);
    let title_at = ((w - 100.0) / 2.0).floor();
    win.tile_across(top(skin::PL_TOP_TILE), 25.0, title_at, 0.0);
    win.put(top(skin::PL_TITLE), title_at, 0.0);
    win.tile_across(top(skin::PL_TOP_TILE), title_at + 100.0, w - 25.0, 0.0);
    win.put(top(skin::PL_CORNER_R), w - 25.0, 0.0);
    win.tile_down(skin::PL_LEFT, 0.0, 20.0, h - 38.0);
    win.tile_down(skin::PL_RIGHT, w - 20.0, 20.0, h - 38.0);
    let bottom = h - 38.0;
    win.put(skin::PL_BOTTOM_L, 0.0, bottom);
    win.tile_across(skin::PL_BOTTOM_TILE, 125.0, w - 150.0, bottom);
    win.put(skin::PL_BOTTOM_R, w - 150.0, bottom);
    let bar = win.hit("title", 25.0, 0.0, w - 50.0, 20.0);
    title_drag(rt, view, win, &bar, Part::Playlist);
    if win.hit("shade", w - 21.0, 3.0, 9.0, 9.0).clicked() {
        rt.todo.push(Do::Shade(Part::Playlist));
    }
    if win.hit("close", w - 11.0, 3.0, 9.0, 9.0).clicked() {
        rt.todo.push(Do::Show(Part::Playlist));
    }
    // The list.
    let pl = win.skin.pl;
    let (lx, ly, lw, lh) = (12.0, 20.0, w - 32.0, h - 58.0);
    win.fill(lx, ly, lw, lh, pl.normal_bg);
    let visible = (lh / ROW).floor() as usize;
    let most = view.files.len().saturating_sub(visible);
    rt.scroll = rt.scroll.min(most);
    let list_rect = win.rect(lx, ly, lw, lh);
    if win.ui.rect_contains_pointer(list_rect) {
        let wheel = win.ui.input(|i| i.smooth_scroll_delta.y);
        if wheel != 0.0 {
            rt.scroll = (rt.scroll as f32 - wheel.signum() * 3.0).clamp(0.0, most as f32) as usize;
        }
    }
    let font = egui::FontId::proportional(9.5 * win.s.max(1.0));
    let list_painter = win.painter.with_clip_rect(list_rect);
    let mut total_len = Vec::new();
    for f in view.files {
        total_len.push(rt.prober.get(f).and_then(|i| i.seconds));
    }
    // The tracks the mix starts and ends with, and the tints of a swap being suggested.
    let ends = rt.autodj.ends_of(&rt.prefs.list).kept_in(view.files);
    let wishes = rt.autodj.wishes_of(&rt.prefs.list).kept_in(view.files);
    let swap_show = rt.swap.as_ref().filter(|s| s.order == view.files).and_then(|s| s.show());
    for row in 0..visible {
        let i = rt.scroll + row;
        let Some(file) = view.files.get(i) else { break };
        let y = ly + ROW * row as f32;
        let r = win.hit(&format!("row{row}"), lx, y, lw, ROW);
        let (title, length) = rt.prober.get(file).map_or_else(|| (limamp::plain_title(file), None), |t| (t.display(), t.seconds));
        let selected = rt.sel.contains(&i);
        if selected {
            win.fill(lx, y, lw, ROW, pl.selected_bg);
        }
        let tint = swap_show.as_ref().and_then(|s| s.tint(i).copied());
        if let Some(t) = &tint {
            if let Some(c) = t.colour() {
                list_painter.rect_filled(win.rect(lx, y, lw, ROW), 0.0, Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), 120));
            }
            if t.kind == crate::autodj_swap::Kind::Chosen {
                list_painter.rect_stroke(win.rect(lx, y, lw, ROW), 0.0, egui::Stroke::new(1.0, Color32::from_rgb(pl.current[0], pl.current[1], pl.current[2])), egui::StrokeKind::Inside);
            }
        }
        if swap_show.is_some() && r.hovered() && let Some(s) = rt.swap.as_mut() {
            s.touched = true;
        }
        let colour = if view.current == Some(i) { pl.current } else { pl.normal };
        let c = Color32::from_rgb(colour[0], colour[1], colour[2]);
        let text_at = win.rect(lx + 2.0, y + 1.0, 0.0, 0.0).min;
        let mark = crate::autodj_swap::place_mark(&ends, &wishes, file);
        let tag = tint.map_or("", |t| t.mark());
        let mark = if tag.is_empty() { mark } else { format!("{mark} {tag}").trim().to_string() };
        list_painter.text(text_at, Align2::LEFT_TOP, format!("{}. {}", i + 1, title), font.clone(), c);
        let mut right = lx + lw - 2.0;
        if let Some(l) = length {
            list_painter.text(win.rect(right, y + 1.0, 0.0, 0.0).min, Align2::RIGHT_TOP, limamp::clock(l), font.clone(), c);
            right -= 34.0;
        }
        if !mark.is_empty() {
            let dim = Color32::from_rgb(pl.current[0], pl.current[1], pl.current[2]);
            list_painter.text(win.rect(right, y + 1.0, 0.0, 0.0).min, Align2::RIGHT_TOP, format!("[{mark}]"), egui::FontId::proportional(8.5 * win.s.max(1.0)), dim);
        }
        if let Some(s) = &swap_show {
            r.clone().on_hover_text(s.words(i));
        }
        let swap_click = swap_show.as_ref().and_then(|s| s.click(i));
        if r.clicked() && let Some((a, b)) = swap_click {
            let move_mode = swap_show.as_ref().is_some_and(|s| s.mode == crate::autodj_swap::Mode::Move);
            rt.todo.push(Do::Want(if move_mode { super::autodj_swap_host::Want::MoveTo(a, b) } else { super::autodj_swap_host::Want::SwapWith(a, b) }));
        } else if r.clicked() {
            let (shift, ctrl) = win.ui.input(|inp| (inp.modifiers.shift, inp.modifiers.command));
            if shift && let Some(a) = rt.anchor {
                rt.sel = (a.min(i)..=a.max(i)).collect();
            } else if ctrl {
                if !rt.sel.remove(&i) {
                    rt.sel.insert(i);
                }
                rt.anchor = Some(i);
            } else {
                rt.sel = [i].into();
                rt.anchor = Some(i);
            }
        }
        if r.double_clicked() {
            rt.todo.push(Do::PlayRow(i));
        }
        // The right button: the row chosen (as in a file list) and what can be done with it.
        if r.secondary_clicked() && !rt.sel.contains(&i) {
            rt.sel = [i].into();
            rt.anchor = Some(i);
        }
        crate::fit::context_menu(&r, |ui| {
            if ui.button(crate::i18n::tr("Play")).clicked() {
                rt.todo.push(Do::PlayRow(i));
                ui.close();
            }
            if ui.button(crate::i18n::tr("Open this file in Limoniter")).on_hover_text(crate::i18n::tr("In a tab of its own, as File, Open opens it")).clicked() {
                rt.todo.push(Do::OpenRow(i));
                ui.close();
            }
            ui.separator();
            let chosen = swap_show.as_ref().map(|s| (s.order[s.chosen].clone(), s.mode));
            let chosen_name = chosen.as_ref().map(|(c, _)| rt.prober.get(c).map_or_else(|| limamp::plain_title(c), |t| t.display()));
            let together = (rt.sel.len() >= 2 && rt.sel.contains(&i)).then(|| rt.sel.iter().filter_map(|k| view.files.get(*k).cloned()).collect::<Vec<_>>());
            let mut wants = Vec::new();
            let info = super::autodj_swap_host::MenuInfo { ends: &ends, wishes: &wishes, together, swapping: chosen.as_ref().zip(chosen_name.as_deref()).map(|((c, m), n)| (c.as_str(), n, *m)), tint: tint.as_ref() };
            super::autodj_swap_host::menu_items(ui, file, &info, &mut wants);
            rt.todo.extend(wants.into_iter().map(Do::Want));
        });
        if r.drag_started() {
            rt.row_drag = Some(i);
        }
        if r.drag_stopped()
            && let Some(from) = rt.row_drag.take()
            && let Some(at) = r.interact_pointer_pos().or(win.ui.input(|i| i.pointer.latest_pos()))
        {
            let to = (rt.scroll as f32 + ((at.y - win.origin.y) / win.s - ly) / ROW).floor().max(0.0) as usize;
            if to != from && !view.files.is_empty() {
                rt.todo.push(Do::MoveRow(from, to.min(view.files.len() - 1)));
            }
        }
        if r.dragged() && win.ui.input(|i| i.pointer.latest_pos()).is_some() && rt.row_drag.is_some() {
            // A line shows where the row would go.
            if let Some(at) = win.ui.input(|i| i.pointer.latest_pos()) {
                let to = ((at.y - win.origin.y) / win.s - ly) / ROW;
                list_painter.hline(list_rect.x_range(), win.origin.y + (ly + (to.round() * ROW)) * win.s, egui::Stroke::new(1.0, c));
            }
        }
    }
    if let Some(s) = &swap_show {
        // The legend: green is easy, red is hard.
        let (y, small) = (ly + lh - ROW, egui::FontId::proportional(8.5 * win.s.max(1.0)));
        win.fill(lx, y, lw, ROW, [0, 0, 0]);
        let edge = crate::autodj_swap::Tint { kind: crate::autodj_swap::Kind::Swap, delta: 0.0, heat: 0.0 };
        let hard = crate::autodj_swap::Tint { heat: 1.0, ..edge };
        for (k, (t, words)) in [(edge, crate::i18n::tr("+ easy")), (hard, crate::i18n::tr("x hard"))].into_iter().enumerate() {
            let x = lx + 2.0 + 70.0 * k as f32;
            list_painter.rect_filled(win.rect(x, y + 2.0, 10.0, ROW - 4.0), 1.0, t.colour().unwrap_or(Color32::GRAY));
            list_painter.text(win.rect(x + 13.0, y + 1.0, 0.0, 0.0).min, Align2::LEFT_TOP, words, small.clone(), Color32::from_gray(210));
        }
        let _ = s;
    } else if let Some(text) = &rt.jump {
        win.fill(lx, ly + lh - ROW, lw, ROW, [0, 0, 0]);
        list_painter.text(win.rect(lx + 2.0, ly + lh - ROW + 1.0, 0.0, 0.0).min, Align2::LEFT_TOP, crate::i18n::tf!("Jump to: {text}"), font.clone(), Color32::from_rgb(pl.current[0], pl.current[1], pl.current[2]));
    }
    // The scroll bar in the right side.
    let track = (ly + 2.0, lh - 4.0 - 18.0);
    let bar_r = win.hit("scroll", w - 15.0, ly, 8.0, lh);
    if (bar_r.dragged() || bar_r.clicked()) && most > 0 && let Some(at) = bar_r.interact_pointer_pos() {
        let f = (((at.y - win.origin.y) / win.s - track.0 - 9.0) / track.1).clamp(0.0, 1.0);
        rt.scroll = (f * most as f32).round() as usize;
    }
    let handle = if most == 0 { 0.0 } else { rt.scroll as f32 / most as f32 };
    win.put(if win.down(&bar_r) { skin::PL_SCROLL_DOWN } else { skin::PL_SCROLL }, w - 15.0, track.0 + track.1 * handle);
    // Resizing from the bottom right corner.
    let grip = win.hit("grip", w - 18.0, h - 18.0, 18.0, 18.0);
    if !docked && grip.dragged() && let Some(at) = grip.interact_pointer_pos() {
        let height = (at.y - win.origin.y) / win.s;
        rt.todo.push(Do::Tiles(((height - 58.0) / 29.0).round().clamp(2.0, 12.0) as u8));
    }
    // The buttons along the bottom.
    for (i, name) in ["add", "rem", "sel", "misc"].into_iter().enumerate() {
        let r = win.hit(name, 11.0 + 29.0 * i as f32, bottom + 10.0, 25.0, 18.0);
        crate::fit::popup_menu(&r, |ui| list_menu(rt, view, ui, i));
    }
    let list = win.hit("list", w - 46.0, bottom + 10.0, 25.0, 18.0);
    crate::fit::popup_menu(&list, |ui| list_menu(rt, view, ui, 4));
    // The time of the track on, and of the whole list.
    let (known, unknown) = limamp::total(&total_len);
    let heard = view.now.map_or(0.0, |n| n.heard);
    win.text(&format!("{}/{}{}", limamp::clock(heard), limamp::clock(known), if unknown > 0 { "+" } else { "" }), w - 150.0 + 8.0, bottom + 15.0, 88.0);
    let _ = view.lists;
}

/// MISC's Auto DJ menu, for the playlist shown.
fn autodj_menu(rt: &mut Runtime, ui: &mut Ui) {
    crate::fit::menu_button(ui, crate::i18n::tr("Auto DJ"), |ui| autodj_items(rt, ui));
}

/// The Auto DJ menu's items: the modes, and the two ticks.
fn autodj_items(rt: &mut Runtime, ui: &mut Ui) {
    let now = rt.autodj.of(&rt.prefs.list);
    {
        for mode in crate::autodj::Mode::ALL {
            if ui.radio(now.mode == mode, mode.label()).on_hover_text(mode.about()).clicked() {
                rt.todo.push(Do::AutoDj(crate::autodj::Choice { mode, ..now }));
                ui.close();
            }
        }
        ui.separator();
        if ui.checkbox(&mut now.level.clone(), crate::i18n::tr("Level the loudness")).on_hover_text(crate::i18n::tr("Every track is brought to one level (an album as an album), and the mix is kept under -1 dBTP")).clicked() {
            rt.todo.push(Do::AutoDj(crate::autodj::Choice { level: !now.level, ..now }));
        }
        if ui.checkbox(&mut now.whole.clone(), crate::i18n::tr("Keep songs whole")).on_hover_text(crate::i18n::tr("A transition never cuts into a song: it overlaps only the song's own fade-out or its final silence")).clicked() {
            rt.todo.push(Do::AutoDj(crate::autodj::Choice { whole: !now.whole, ..now }));
        }
        crate::fit::menu_button(ui, crate::i18n::tr("Largest tempo change"), |ui| {
            for percent in crate::autodj::TEMPO_CHANGES {
                if ui.radio((now.tempo - percent).abs() < 0.05, crate::i18n::tf!("{percent}%", percent = percent)).on_hover_text(crate::i18n::tr("DJ and Club speed a track up or down by no more than this to match the beat of the one before it (taking half or double time if that is nearer). Beyond it, the tracks are faded instead")).clicked() {
                    rt.todo.push(Do::AutoDj(crate::autodj::Choice { tempo: percent, ..now }));
                    ui.close();
                }
            }
        });
        ui.separator();
        if ui.button(crate::i18n::tr("Show the Auto DJ tab")).on_hover_text(crate::i18n::tr("The playlist as a mix: the two decks, the crossfader, what comes next, and each transition to change")).clicked() {
            rt.todo.push(Do::Act(Act::AutoDjTab));
            ui.close();
        }
        if ui.button(crate::i18n::tr("Export the mix\u{2026}")).on_hover_text(crate::i18n::tr("The playlist mixed as Auto DJ plays it, saved as one WAV, FLAC or MP3 file")).clicked() {
            rt.todo.push(Do::Act(Act::AutoDjExport));
            ui.close();
        }
        if ui.button(crate::i18n::tr("Suggest an order\u{2026}")).on_hover_text(crate::i18n::tr("A new order by tempo, key and loudness, shown beside the old one to accept or not")).clicked() {
            rt.todo.push(Do::Act(Act::AutoDjSuggest));
            ui.close();
        }
        ui.separator();
        if ui.button(crate::i18n::tr("Save the DJ set\u{2026}")).on_hover_text(crate::i18n::tr("The playlist saved as an ordinary M3U8 file any player can play, with what Auto DJ was told about it (start, end, kept places, groups, shape) and what you set by hand for each track")).clicked() {
            rt.todo.push(Do::Act(Act::AutoDjSaveSet));
            ui.close();
        }
        if ui.button(crate::i18n::tr("Open a DJ set\u{2026}")).on_hover_text(crate::i18n::tr("A saved DJ set becomes a playlist of its own, with its Auto DJ choice and rules and the settings you made by hand for its tracks")).clicked() {
            rt.todo.push(Do::Act(Act::AutoDjOpenSet));
            ui.close();
        }
        if rt.order_undo.as_ref().is_some_and(|(l, _, _)| *l == rt.prefs.list) && ui.button(crate::i18n::tr("Undo the new order")).on_hover_text(crate::i18n::tr("Put the playlist back in the order it had before the suggested one was accepted")).clicked() {
            rt.todo.push(Do::Act(Act::AutoDjUndoOrder));
            ui.close();
        }
    }
}

fn list_menu(rt: &mut Runtime, view: &View, ui: &mut Ui, which: usize) {
    match which {
        0 => {
            if ui.button(crate::i18n::tr("Add files\u{2026}")).clicked() {
                rt.todo.push(Do::Act(Act::AddFiles));
            }
            if ui.button(crate::i18n::tr("Add a folder\u{2026}")).on_hover_text(crate::i18n::tr("Its music is added, and the playlist follows the folder: music put in it later joins, music taken away leaves")).clicked() {
                rt.todo.push(Do::Act(Act::AddFolder));
            }
            if ui.button(crate::i18n::tr("Add a playlist file (M3U, PLS)\u{2026}")).clicked() {
                rt.todo.push(Do::AddPlaylistFile);
            }
        }
        1 => {
            for (label, op) in [("Remove selected", ListOp::RemoveSelected), ("Crop to the selected", ListOp::Crop), ("Remove missing files", ListOp::RemoveMissing), ("Remove duplicates", ListOp::RemoveDuplicates), ("Remove all", ListOp::Clear)] {
                if ui.button(crate::i18n::tr(label)).clicked() {
                    rt.todo.push(Do::Op(op));
                }
            }
        }
        2 => {
            for (label, op) in [("Select all", ListOp::SelectAll), ("Select none", ListOp::SelectNone), ("Invert the selection", ListOp::Invert)] {
                if ui.button(crate::i18n::tr(label)).clicked() {
                    rt.todo.push(Do::Op(op));
                }
            }
        }
        3 => {
            for (label, op) in [("Sort by title", ListOp::SortTitle), ("Sort by file name", ListOp::SortFile), ("Sort by path", ListOp::SortPath), ("Reverse the list", ListOp::Reverse), ("Randomise the list", ListOp::Randomise)] {
                if ui.button(crate::i18n::tr(label)).clicked() {
                    rt.todo.push(Do::Op(op));
                }
            }
            ui.separator();
            autodj_menu(rt, ui);
            ui.separator();
            match &rt.prefs.list {
                // One of LimAmp's own: made into an Audioscape of its name, or that Audioscape brought up to date.
                ListRef::Own(name) => {
                    let made = view.lists.iter().any(|(l, _)| matches!(l, ListRef::Audioscape(a) if a == name));
                    let (label, hover) = if made {
                        (crate::i18n::tf!("Update the Audioscape \"{name}\" with this playlist"), crate::i18n::tr("The Audioscape's tracks become this playlist's; its shuffle, repeat and volume stay as they are"))
                    } else {
                        (crate::i18n::tr("Make this playlist into an Audioscape").to_string(), crate::i18n::tr("An Audioscape of this playlist's name and tracks, to give to a theme on the Audioscapes page; the playlist stays as it is"))
                    };
                    if ui.button(label).on_hover_text(hover).clicked() {
                        rt.todo.push(Do::ToAudioscape);
                    }
                }
                ListRef::Audioscape(_) => {
                    ui.label(egui::RichText::new(crate::i18n::tr("This playlist is an Audioscape: changes go straight into it.")).weak());
                }
            }
        }
        _ => {
            ui.label(crate::i18n::tr("Audioscapes"));
            for (list, n) in view.lists.iter().filter(|(l, _)| matches!(l, ListRef::Audioscape(_))) {
                let here = *list == rt.prefs.list;
                if ui.selectable_label(here, format!("{} ({n})", list.name())).clicked() {
                    rt.todo.push(Do::ShowList(list.clone()));
                }
            }
            ui.separator();
            ui.label(crate::i18n::tr("LimAmp's playlists"));
            for (list, n) in view.lists.iter().filter(|(l, _)| matches!(l, ListRef::Own(_))) {
                let here = *list == rt.prefs.list;
                if ui.selectable_label(here, format!("{} ({n})", list.name())).clicked() {
                    rt.todo.push(Do::ShowList(list.clone()));
                }
            }
            ui.separator();
            if ui.button(crate::i18n::tr("New playlist\u{2026}")).clicked() {
                rt.todo.push(Do::Ask(AskKind::NewList));
            }
            if ui.button(crate::i18n::tr("Rename this playlist\u{2026}")).clicked() {
                rt.todo.push(Do::Ask(AskKind::RenameList));
            }
            if let ListRef::Own(name) = rt.prefs.list.clone()
                && ui.button(crate::i18n::tr("Delete this playlist")).clicked()
            {
                rt.todo.push(Do::Delete(name));
            }
            let followed: Vec<PathBuf> = rt.follows.of(&rt.prefs.list).map(|f| f.folder.clone()).collect();
            if !followed.is_empty() {
                ui.separator();
                for folder in &followed {
                    ui.label(egui::RichText::new(crate::i18n::tf!("Following {}", folder.display())).weak());
                }
                let label = if followed.len() == 1 { crate::i18n::tr("Stop following the folder") } else { crate::i18n::tr("Stop following the folders") };
                if ui.button(label).on_hover_text(crate::i18n::tr("The playlist keeps its tracks; music put in the folder no longer joins it")).clicked() {
                    rt.todo.push(Do::StopFollowing);
                }
            }
            ui.separator();
            if ui.button(crate::i18n::tr("Save as M3U\u{2026}")).clicked() {
                rt.todo.push(Do::SaveList(false));
            }
            if ui.button(crate::i18n::tr("Save as PLS\u{2026}")).clicked() {
                rt.todo.push(Do::SaveList(true));
            }
        }
    }
}

#[cfg(test)]
#[path = "limamp_host_tests.rs"]
mod tests;
