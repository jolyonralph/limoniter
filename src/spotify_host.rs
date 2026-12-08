//! Spotify in the window: the panel (docked at a side or the bottom, or floating) for your playlists, what's playing and
//! the controls; the courtesy and the Now playing strip going through Spotify's Web API when signed in; and the
//! Audioscape that is a Spotify playlist. Spotify plays the sound; this is its remote. Every web call is on the
//! thread in `spotify`; the window only reads its last snapshot and sends it commands.

use super::Limoniter;
use super::theme_music_host::{Icon, transport_button};
use crate::now_playing::{Art, Courtesy, Track, clock};
use crate::one_sound::Kind;
use crate::spotify::{self, Account, Cmd, LIKED, Snapshot, Spotify};
use crate::spotify_api::{self as api, Repeat};
use crate::spotify_scape::{self as scape, Dock, Saved, Scape};
use crate::theme;
use eframe::egui::{self, Context, RichText, Ui, vec2};
use std::sync::Arc;
use std::time::Duration;

/// A try without an account: `LIMONITER_FAKE_SPOTIFY=1` starts the panel signed in to a pretend one.
const FAKE: &str = "LIMONITER_FAKE_SPOTIFY";

/// What the Audioscapes page is given each frame while the Themes box is open: the playlists to pick from
/// (address, name), and the Audioscapes that are playlists (Audioscape, address, name).
pub(super) const PLAYLISTS_KEY: &str = "spotify-playlists";
pub(super) const SCAPES_KEY: &str = "spotify-scapes";
/// What the page gives back: Audioscapes just made from a playlist, and ones renamed (old, new).
pub(super) const NEW_KEY: &str = "spotify-scape-new";
pub(super) const RENAMED_KEY: &str = "spotify-scape-renamed";

pub(super) type Scapes = Vec<(String, String, String)>;

/// What a menu asks the panel for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    /// Shows it (docked where it was last), or hides it.
    Toggle,
    /// Shows it docked: where it was docked, or at the right if it was floating.
    DockPanel,
    DockLeft,
    DockRight,
    DockBottom,
    Float,
    Settings,
}

/// What the panel's own widgets keep.
#[derive(Default)]
pub(super) struct PanelState {
    /// The list shown: `liked` or a playlist's id.
    pub selected: String,
    chosen_track: String,
    /// A slider being dragged keeps its value here, so that it doesn't jump back to what was last read.
    seeking: Option<f64>,
    volume: Option<f64>,
}

pub(super) struct Runtime {
    pub service: Spotify,
    pub saved: Saved,
    kept: Saved,
    loaded: bool,
    pub scape: Scape,
    pub courtesy: Courtesy,
    pub ui: PanelState,
    /// The panel was drawn this frame, so the player is looked at often.
    shown: bool,
    frame_nr: u64,
    docked_in: Option<u64>,
}

impl Default for Runtime {
    fn default() -> Runtime {
        Runtime { service: Spotify::idle(), saved: Saved::default(), kept: Saved::default(), loaded: false, scape: Scape::default(), courtesy: Courtesy::default(), ui: PanelState::default(), shown: false, frame_nr: 0, docked_in: None }
    }
}

/// What a click in the panel asks the window for, once the snapshot isn't being read.
#[derive(Debug, PartialEq, Eq)]
enum Todo {
    Send(Cmd),
    /// The next page of a list.
    Want(String),
    Reload(String),
    Cover(String),
    Open(String),
    Copy(String),
    Dock(Dock),
    Close,
    Settings,
    SignIn,
    CancelSignIn,
    SignOut,
}

impl Limoniter {
    /// Each frame, with what's being heard from Limoniter: starts the account's thread when it's wanted, keeps what's
    /// kept, and runs the Audioscape that is a playlist.
    pub(super) fn spotify_tick(&mut self, ctx: &Context, heard: &[Kind]) {
        let shot = self.screenshot.is_some() && !cfg!(test);
        let fake = std::env::var(FAKE).is_ok_and(|v| !v.is_empty());
        if !self.spotify.loaded {
            self.spotify.loaded = true;
            if !shot && let Some(text) = scape::file().and_then(|f| std::fs::read_to_string(f).ok()) {
                self.spotify.saved = Saved::from_text(&text);
            }
            if fake {
                self.spotify.saved.client_id = "demo-client-id".to_string();
            }
            self.spotify.kept = self.spotify.saved.clone();
            // With a Client ID kept, the account is signed in again quietly (from the refresh token in the secret store).
            if !cfg!(test) && (!shot || fake) && !self.spotify.saved.client_id.trim().is_empty() {
                self.spotify_start(ctx);
            }
        }
        self.spotify_audioscape_page(ctx);
        let svc = &self.spotify.service;
        let shown = std::mem::take(&mut self.spotify.shown);
        svc.set_every(if shown { spotify::FAST } else { spotify::SLOW });
        if shown && svc.signed_in() {
            ctx.request_repaint_after(Duration::from_millis(500));
        }
        // The cover of what's playing, for the panel and the strip.
        if let Some(url) = svc.view(|s| s.player.as_ref().and_then(|p| p.track.as_ref()).and_then(|t| api::pick_image(&t.images, 200).map(|i| i.url.clone()))) {
            svc.want_cover(&url);
        }
        // The Audioscape that is a playlist.
        let wanted = if svc.signed_in() && self.prefs.theme_music.on && !self.theme_music.paused && !shot {
            let theme = self.document_theme_of(self.active);
            self.themes.audioscapes.for_theme(&theme.name).and_then(|(name, _)| self.spotify.saved.scapes.get(name)).map(|p| p.uri.clone())
        } else {
            None
        };
        if let Some(step) = self.spotify.scape.tick(wanted.as_deref(), !heard.is_empty()) {
            let svc = &self.spotify.service;
            match step {
                scape::Do::Start(uri) => {
                    svc.send(Cmd::Shuffle(true));
                    svc.send(Cmd::Play { context: Some(uri), uris: Vec::new(), from: None });
                }
                scape::Do::Pause => svc.send(Cmd::Pause),
                scape::Do::Resume => svc.send(Cmd::Resume),
            }
        }
        self.spotify_save();
    }

    fn spotify_save(&mut self) {
        if (self.screenshot.is_some() && !cfg!(test)) || self.spotify.saved == self.spotify.kept {
            return;
        }
        if let Some(file) = scape::file() {
            if let Some(dir) = file.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let _ = std::fs::write(file, self.spotify.saved.to_text());
        }
        self.spotify.kept = self.spotify.saved.clone();
    }

    /// Starts the thread that talks to Spotify, if it isn't running.
    pub(super) fn spotify_start(&mut self, ctx: &Context) {
        if self.spotify.service.is_running() {
            return;
        }
        let wake = ctx.clone();
        let opener: spotify::Opener = Arc::new(|url: &str| crate::platform::open_web_page(url));
        let id = self.spotify.saved.client_id.clone();
        self.spotify.service = if std::env::var(FAKE).is_ok_and(|v| !v.is_empty()) {
            let secrets = crate::spotify_auth::MemorySecrets::default();
            let _ = crate::spotify_auth::Secrets::set(&secrets, "refresh-1");
            Spotify::start(Arc::new(crate::spotify_fake::FakeHttp::demo()), Arc::new(secrets), Arc::new(|_: &str| Ok(())), &id, move || wake.request_repaint())
        } else {
            Spotify::start(Arc::new(api::UreqHttp), Arc::new(crate::spotify_auth::SystemSecrets), opener, &id, move || wake.request_repaint())
        };
    }

    /// Settings' Sign in: with the Client ID typed.
    pub(super) fn spotify_sign_in(&mut self, ctx: &Context) {
        self.spotify_start(ctx);
        let id = self.spotify.saved.client_id.trim().to_string();
        self.spotify.saved.client_id.clone_from(&id);
        self.spotify.service.send(Cmd::ClientId(id));
        self.spotify.service.send(Cmd::SignIn);
    }

    /// What the Settings section shows of the account: whether it's signed in, who, and what's wrong.
    pub(super) fn spotify_account_facts(&self) -> (Account, String, Option<String>) {
        self.spotify.service.view(|s| (s.account, s.name.clone(), s.note.clone().or_else(|| s.problem.as_ref().map(api::Problem::words))))
    }

    /// What Settings' buttons asked for.
    pub(super) fn spotify_settings_outcome(&mut self, ctx: &Context, outcome: crate::settings::Outcome) {
        use crate::settings::Outcome;
        match outcome {
            Outcome::SpotifySignIn => self.spotify_sign_in(ctx),
            Outcome::SpotifyCancel => self.spotify.service.send(Cmd::CancelSignIn),
            Outcome::SpotifySignOut => self.spotify.service.send(Cmd::SignOut),
            _ => {}
        }
    }

    /// Spotify's own session as a track, the same shape as another program's, for the strip and the courtesy.
    pub(super) fn spotify_track(&self) -> Option<Track> {
        self.spotify.service.view(|s| {
            let player = s.player.as_ref()?;
            let track = player.track.as_ref()?;
            let cover = spotify::cover_for(s, track).map(|(url, c)| crate::now_playing::Cover { key: url.to_string(), art: Art::Pixels(c.size, Arc::clone(&c.rgba)) });
            Some(Track {
                app: "Spotify".to_string(),
                title: track.name.clone(),
                artist: track.artists.clone(),
                album: track.album.clone(),
                playing: player.playing,
                position: Some(Duration::from_millis(s.progress_ms())),
                length: Some(Duration::from_millis(track.length_ms)),
                cover,
            })
        })
    }

    // ---------- The Audioscapes page ----------

    /// What the Audioscapes page has: gives it the playlists to choose from, and takes in what it made or renamed.
    fn spotify_audioscape_page(&mut self, ctx: &Context) {
        let renamed: Vec<(String, String)> = ctx.data_mut(|d| d.remove_temp(egui::Id::unique(RENAMED_KEY))).unwrap_or_default();
        for (old, new) in renamed {
            self.spotify.saved.renamed(&old, &new);
        }
        let made: Scapes = ctx.data_mut(|d| d.remove_temp(egui::Id::unique(NEW_KEY))).unwrap_or_default();
        for (audioscape, uri, name) in made {
            self.spotify.saved.scapes.insert(audioscape, scape::Playlist { uri, name });
        }
        // An Audioscape that has gone doesn't keep its playlist.
        let names = self.themes.audioscapes.names();
        self.spotify.saved.prune(&names);
        if matches!(self.dialog, super::Dialog::Themes(_)) {
            let playlists: Vec<(String, String)> = self.spotify.service.view(|s| s.playlists.iter().map(|p| (p.uri.clone(), p.name.clone())).collect());
            let scapes: Scapes = self.spotify.saved.scapes.iter().map(|(a, p)| (a.clone(), p.uri.clone(), p.name.clone())).collect();
            ctx.data_mut(|d| {
                d.insert_temp(egui::Id::unique(PLAYLISTS_KEY), playlists);
                d.insert_temp(egui::Id::unique(SCAPES_KEY), scapes);
            });
        }
    }

    // ---------- The panel ----------

    /// Menus' and the panel's own way of changing where it is.
    pub(super) fn spotify_run(&mut self, ctx: &Context, act: Act) {
        let s = &mut self.spotify.saved;
        match act {
            Act::Toggle => s.open = !s.open,
            Act::DockPanel => {
                s.open = true;
                if s.dock == Dock::Floating {
                    s.dock = Dock::Right;
                }
            }
            Act::DockLeft => (s.open, s.dock) = (true, Dock::Left),
            Act::DockRight => (s.open, s.dock) = (true, Dock::Right),
            Act::DockBottom => (s.open, s.dock) = (true, Dock::Bottom),
            Act::Float => (s.open, s.dock) = (true, Dock::Floating),
            Act::Settings => self.dialog = super::Dialog::Settings(crate::settings::WindowState { section: crate::settings::section_with("Spotify"), ..crate::settings::WindowState::default() }),
        }
        ctx.request_repaint();
    }

    pub(super) fn spotify_panel_on(&self) -> bool {
        self.spotify.saved.open && self.spotify.saved.dock != Dock::Floating
    }

    /// Docked at a side or the bottom (before the middle of the window is laid out).
    pub(super) fn spotify_panel(&mut self, ui: &mut Ui) {
        if !self.spotify_panel_on() {
            return;
        }
        let ctx = ui.ctx().clone();
        let dock = self.spotify.saved.dock;
        self.spotify.shown = true;
        self.spotify.frame_nr = ctx.cumulative_frame_nr();
        let Runtime { service, saved, ui: st, .. } = &mut self.spotify;
        let mut todo = Vec::new();
        match dock {
            Dock::Left | Dock::Right => {
                let mut open = true;
                crate::panels::dock(ui, dock == Dock::Right, "spotify-panel", "Spotify", 320.0, &mut open, |ui| todo = body(ui, service, st, saved, false));
                if !open {
                    todo.push(Todo::Close);
                }
            }
            _ => {
                egui::Panel::bottom("spotify-panel").default_size(230.0).size_range(120.0..=700.0).resizable(true).frame(egui::Frame::new().fill(theme::window()).inner_margin(egui::Margin::symmetric(6, 4))).show(ui, |ui| {
                    todo = body(ui, service, st, saved, true);
                });
            }
        }
        self.spotify_apply(&ctx, todo);
    }

    /// Floating in a window of its own.
    pub(super) fn spotify_window(&mut self, ctx: &Context) {
        if !(self.spotify.saved.open && self.spotify.saved.dock == Dock::Floating) {
            return;
        }
        self.spotify.shown = true;
        self.spotify.frame_nr = ctx.cumulative_frame_nr();
        let Runtime { service, saved, ui: st, .. } = &mut self.spotify;
        let mut todo = Vec::new();
        let mut open = true;
        crate::fit::Dialog::new(crate::i18n::tr("Spotify")).id(egui::Id::unique("spotify-window")).default_size([340.0, 560.0]).min_width(260.0).resizable(true).open(&mut open).show(ctx, |ui| todo = body(ui, service, st, saved, false));
        if !open {
            todo.push(Todo::Close);
        }
        self.spotify_apply(ctx, todo);
    }

    fn spotify_apply(&mut self, ctx: &Context, todo: Vec<Todo>) {
        for item in todo {
            match item {
                Todo::Send(cmd) => self.spotify.service.send(cmd),
                Todo::Want(key) => self.spotify.service.want_tracks(&key),
                Todo::Reload(key) => self.spotify.service.reload_tracks(&key),
                Todo::Cover(url) => self.spotify.service.want_cover(&url),
                Todo::Open(url) => {
                    if url.starts_with("https://open.spotify.com/") {
                        let _ = crate::platform::open_web_page(&url);
                    }
                }
                Todo::Copy(text) => ctx.copy_text(text),
                // One move between docks a frame, whatever egui replays: the panel appearing makes it run the frame again with the same click.
                Todo::Dock(dock) => {
                    if self.spotify.docked_in != Some(self.spotify.frame_nr) {
                        self.spotify.docked_in = Some(self.spotify.frame_nr);
                        self.spotify_run(
                            ctx,
                            match dock {
                                Dock::Left => Act::DockLeft,
                                Dock::Right => Act::DockRight,
                                Dock::Bottom => Act::DockBottom,
                                Dock::Floating => Act::Float,
                            },
                        );
                    }
                }
                Todo::Close => self.spotify.saved.open = false,
                Todo::Settings => self.spotify_run(ctx, Act::Settings),
                Todo::SignIn => self.spotify_sign_in(ctx),
                Todo::CancelSignIn => self.spotify.service.send(Cmd::CancelSignIn),
                Todo::SignOut => self.spotify.service.send(Cmd::SignOut),
            }
        }
    }

    /// A picture's steps (`spotify:` and one of these): `panel=left|right|bottom|float`, `list=ID` (a playlist, or `liked`),
    /// `client=ID` and `settings`.
    pub(super) fn spotify_screenshot_step(&mut self, value: &str) {
        let (word, rest) = value.split_once('=').unwrap_or((value, ""));
        match word {
            "panel" => {
                self.spotify.saved.open = true;
                self.spotify.saved.dock = match rest {
                    "left" => Dock::Left,
                    "bottom" => Dock::Bottom,
                    "float" => Dock::Floating,
                    _ => Dock::Right,
                };
            }
            "list" => self.spotify.ui.selected = rest.to_string(),
            // A Client ID typed in, without being signed in.
            "client" => self.spotify.saved.client_id = rest.to_string(),
            // Settings at the Spotify section, with only it listed.
            "settings" => self.dialog = super::Dialog::Settings(crate::settings::WindowState { section: crate::settings::section_with("Spotify"), find: "spotify account".into(), ..crate::settings::WindowState::default() }),
            _ => {}
        }
    }
}

// ---------- Drawing ----------

/// The panel's contents. What is read from the snapshot is read while it's locked; what is asked for is collected and sent after.
fn body(ui: &mut Ui, service: &Spotify, st: &mut PanelState, saved: &Saved, wide: bool) -> Vec<Todo> {
    let mut todo = Vec::new();
    service.view(|snap| {
        header(ui, snap, saved, &mut todo);
        if !snap.signed_in() {
            signed_out(ui, snap, saved, &mut todo);
            return;
        }
        if let Some(problem) = snap.trouble() {
            ui.add(egui::Label::new(RichText::new(problem.words()).color(theme::problem_mark())).wrap());
        }
        if wide {
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(300.0);
                    now_playing(ui, snap, st, &mut todo);
                });
                ui.separator();
                ui.vertical(|ui| browse(ui, snap, st, &mut todo));
            });
        } else {
            now_playing(ui, snap, st, &mut todo);
            ui.separator();
            browse(ui, snap, st, &mut todo);
        }
    });
    todo
}

fn header(ui: &mut Ui, snap: &Snapshot, saved: &Saved, todo: &mut Vec<Todo>) {
    ui.horizontal(|ui| {
        if snap.signed_in() {
            ui.label(RichText::new(crate::i18n::tf!("Signed in as {name}", name = snap.name)).color(theme::text_faint()).size(11.5));
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let more = ui.add(egui::Button::new(RichText::new("\u{22EE}").color(theme::text_dim())).frame(false)).on_hover_text(crate::i18n::tr("Where the panel is, and the account"));
            crate::fit::popup_menu(&more, |ui| {
                for (label, dock) in [("Dock at the left", Dock::Left), ("Dock at the right", Dock::Right), ("Dock at the bottom", Dock::Bottom), ("Float in its own window", Dock::Floating)] {
                    if ui.radio(saved.dock == dock, crate::i18n::tr(label)).clicked() {
                        todo.push(Todo::Dock(dock));
                        ui.close();
                    }
                }
                ui.separator();
                if snap.signed_in() && ui.button(crate::i18n::tr("Read playlists and devices again")).clicked() {
                    todo.push(Todo::Send(Cmd::Refresh));
                    ui.close();
                }
                if ui.button(crate::i18n::tr("Spotify settings\u{2026}")).clicked() {
                    todo.push(Todo::Settings);
                    ui.close();
                }
                if snap.signed_in() && ui.button(crate::i18n::tr("Sign out")).clicked() {
                    todo.push(Todo::SignOut);
                    ui.close();
                }
            });
        });
    });
}

fn signed_out(ui: &mut Ui, snap: &Snapshot, saved: &Saved, todo: &mut Vec<Todo>) {
    ui.add_space(6.0);
    if let Some(note) = &snap.note {
        ui.add(egui::Label::new(RichText::new(note).color(theme::problem_mark())).wrap());
        ui.add_space(4.0);
    }
    if saved.client_id.trim().is_empty() {
        ui.add(egui::Label::new(crate::i18n::tr("To use Spotify here, make a free Spotify app of your own and paste its Client ID in Settings. Spotify Premium is needed to control playback.")).wrap());
        if ui.button(crate::i18n::tr("Open Spotify settings")).clicked() {
            todo.push(Todo::Settings);
        }
        return;
    }
    match snap.account {
        Account::Waiting => {
            ui.label(RichText::new(crate::i18n::tr("Waiting for the browser\u{2026}")).color(theme::accent()));
            if ui.button(crate::i18n::tr("Cancel")).clicked() {
                todo.push(Todo::CancelSignIn);
            }
        }
        _ => {
            ui.add(egui::Label::new(RichText::new(crate::i18n::tr("Not signed in to Spotify.")).color(theme::text_dim())).wrap());
            if ui.button(crate::i18n::tr("Sign in")).on_hover_text(crate::i18n::tr("Opens Spotify's page in your browser, where you agree to let Limoniter control playback")).clicked() {
                todo.push(Todo::SignIn);
            }
        }
    }
}

/// A cover as a texture, made once for each picture and kept for as long as it's shown.
fn cover_texture(ctx: &Context, key: &str, cover: &spotify::Cover) -> egui::TextureHandle {
    let slot = egui::Id::unique("spotify-cover");
    if let Some((have, texture)) = ctx.data(|d| d.get_temp::<(String, egui::TextureHandle)>(slot))
        && have == key
    {
        return texture;
    }
    let texture = ctx.load_texture("spotify-cover", egui::ColorImage::from_rgba_unmultiplied(cover.size, &cover.rgba), egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(slot, (key.to_string(), texture.clone())));
    texture
}

/// Tests find a widget by where it was drawn.
#[cfg(test)]
fn note(ui: &Ui, name: &str, rect: egui::Rect) {
    ui.ctx().data_mut(|d| d.insert_temp(egui::Id::unique(name), rect));
}

#[cfg(not(test))]
fn note(_: &Ui, _: &str, _: egui::Rect) {}

fn link_button(ui: &mut Ui, label: &str, url: &str, todo: &mut Vec<Todo>) {
    if !url.is_empty() && ui.add(egui::Button::new(RichText::new(label).small().color(theme::accent())).frame(false)).on_hover_text(url).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
        todo.push(Todo::Open(url.to_string()));
    }
}

fn now_playing(ui: &mut Ui, snap: &Snapshot, st: &mut PanelState, todo: &mut Vec<Todo>) {
    let Some(player) = &snap.player else {
        ui.add_space(4.0);
        ui.add(egui::Label::new(RichText::new(crate::i18n::tr("Nothing is playing. Double-click a track to play it.")).color(theme::text_dim())).wrap());
        devices(ui, snap, todo);
        return;
    };
    if let Some(track) = &player.track {
        ui.horizontal_top(|ui| {
            if let Some(image) = api::pick_image(&track.images, 200) {
                match spotify::cover_for(snap, track) {
                    Some((key, cover)) => {
                        let texture = cover_texture(ui.ctx(), key, cover);
                        ui.add(egui::Image::new((texture.id(), vec2(64.0, 64.0))).fit_to_exact_size(vec2(64.0, 64.0)));
                    }
                    None => {
                        ui.allocate_space(vec2(64.0, 64.0));
                        todo.push(Todo::Cover(image.url.clone()));
                    }
                }
            }
            ui.vertical(|ui| {
                ui.add(egui::Label::new(RichText::new(&track.name).strong().color(if player.playing { theme::text() } else { theme::text_dim() })).truncate());
                ui.add(egui::Label::new(RichText::new(&track.artists).color(theme::text_dim())).truncate());
                ui.add(egui::Label::new(RichText::new(&track.album).small().color(theme::text_faint())).truncate());
                link_button(ui, crate::i18n::tr("Open in Spotify"), &if track.link.is_empty() { api::web_link(&track.uri).unwrap_or_default() } else { track.link.clone() }, todo);
            });
        });
    }
    ui.add_space(4.0);
    // The buttons.
    ui.horizontal(|ui| {
        let small = vec2(30.0, 24.0);
        if transport_button(ui, small, Icon::Shuffle, false, player.shuffle).on_hover_text(crate::i18n::tr("Shuffle")).clicked() {
            todo.push(Todo::Send(Cmd::Shuffle(!player.shuffle)));
        }
        if transport_button(ui, small, Icon::Previous, false, false).on_hover_text(crate::i18n::tr("Previous track")).clicked() {
            todo.push(Todo::Send(Cmd::Previous));
        }
        let (icon, words) = if player.playing { (Icon::Pause, crate::i18n::tr("Pause")) } else { (Icon::Play, crate::i18n::tr("Play")) };
        let play = transport_button(ui, vec2(38.0, 26.0), icon, true, false).on_hover_text(words);
        note(ui, "test-spotify-play", play.rect);
        if play.clicked() {
            todo.push(Todo::Send(if player.playing { Cmd::Pause } else { Cmd::Resume }));
        }
        if transport_button(ui, small, Icon::Next, false, false).on_hover_text(crate::i18n::tr("Next track")).clicked() {
            todo.push(Todo::Send(Cmd::Next));
        }
        let (mode, words) = match player.repeat {
            Repeat::Off => (crate::theme_music::Repeat::None, crate::i18n::tr("Repeat: off")),
            Repeat::Context => (crate::theme_music::Repeat::List, crate::i18n::tr("Repeat: the playlist")),
            Repeat::Track => (crate::theme_music::Repeat::Track, crate::i18n::tr("Repeat: this track")),
        };
        if transport_button(ui, small, Icon::Repeat(mode), false, player.repeat != Repeat::Off).on_hover_text(words).clicked() {
            todo.push(Todo::Send(Cmd::Repeat(player.repeat.next())));
        }
    });
    // Where it has got to.
    let length = player.track.as_ref().map_or(0, |t| t.length_ms) as f64 / 1000.0;
    if length > 0.0 {
        let here = snap.progress_ms() as f64 / 1000.0;
        let mut value = st.seeking.unwrap_or(here).min(length);
        ui.horizontal(|ui| {
            ui.label(RichText::new(clock(Duration::from_secs_f64(value))).small().color(theme::text_dim()));
            ui.spacing_mut().slider_width = (ui.available_width() - 44.0).max(40.0);
            let slider = ui.add(egui::Slider::new(&mut value, 0.0..=length).show_value(false));
            ui.label(RichText::new(clock(Duration::from_secs_f64(length))).small().color(theme::text_dim()));
            if slider.dragged() {
                st.seeking = Some(value);
            }
            if slider.drag_stopped() || (slider.changed() && !slider.dragged()) {
                st.seeking = None;
                todo.push(Todo::Send(Cmd::Seek((value * 1000.0) as u64)));
            }
        });
    }
    // The volume of the device it plays on.
    if let Some(volume) = player.device.as_ref().and_then(|d| d.volume) {
        let mut value = st.volume.unwrap_or(f64::from(volume));
        ui.horizontal(|ui| {
            ui.label(RichText::new(crate::i18n::tr("Volume")).small().color(theme::text_dim()));
            let slider = ui.add(egui::Slider::new(&mut value, 0.0..=100.0).suffix("%").integer());
            if slider.dragged() {
                st.volume = Some(value);
            }
            if slider.drag_stopped() || (slider.changed() && !slider.dragged()) {
                st.volume = None;
                todo.push(Todo::Send(Cmd::Volume(value.round() as u8)));
            }
        });
    }
    devices(ui, snap, todo);
}

fn devices(ui: &mut Ui, snap: &Snapshot, todo: &mut Vec<Todo>) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(crate::i18n::tr("Play on")).small().color(theme::text_dim()));
        let current = snap.player.as_ref().and_then(|p| p.device.as_ref()).map(|d| d.name.clone()).or_else(|| snap.devices.iter().find(|d| d.id == snap.chosen_device).map(|d| d.name.clone()));
        let shown = current.unwrap_or_else(|| crate::i18n::tr("No device").to_string());
        egui::ComboBox::from_id_salt("spotify-device").selected_text(shown).width((ui.available_width() - 34.0).max(80.0)).show_ui(ui, |ui| {
            for device in &snap.devices {
                let on = snap.player.as_ref().and_then(|p| p.device.as_ref()).is_some_and(|d| d.id == device.id);
                if ui.selectable_label(on, format!("{} ({})", device.name, device.kind)).clicked() && !device.id.is_empty() {
                    todo.push(Todo::Send(Cmd::Transfer(device.id.clone())));
                }
            }
            if snap.devices.is_empty() {
                ui.label(RichText::new(crate::i18n::tr("Open Spotify on a computer, phone or speaker first")).color(theme::text_faint()));
            }
        });
        if ui.add(egui::Button::new("\u{21BB}").frame(false)).on_hover_text(crate::i18n::tr("Look for devices again")).clicked() {
            todo.push(Todo::Send(Cmd::Devices));
        }
    });
}

/// "m:ss" for a length in milliseconds.
pub(super) fn length_words(ms: u64) -> String {
    clock(Duration::from_millis(ms))
}

fn browse(ui: &mut Ui, snap: &Snapshot, st: &mut PanelState, todo: &mut Vec<Todo>) {
    if st.selected.is_empty() {
        st.selected = LIKED.to_string();
    }
    let playlist = snap.playlists.iter().find(|p| p.id == st.selected);
    let name = if st.selected == LIKED { crate::i18n::tr("Liked Songs").to_string() } else { playlist.map_or_else(|| crate::i18n::tr("Choose a playlist").to_string(), |p| p.name.clone()) };
    ui.horizontal(|ui| {
        egui::ComboBox::from_id_salt("spotify-list").selected_text(name).width((ui.available_width() - 4.0).max(100.0)).show_ui(ui, |ui| {
            if ui.selectable_label(st.selected == LIKED, crate::i18n::tr("Liked Songs")).clicked() {
                st.selected = LIKED.to_string();
            }
            for p in &snap.playlists {
                if ui.selectable_label(st.selected == p.id, format!("{} ({})", p.name, p.total)).clicked() {
                    st.selected.clone_from(&p.id);
                }
            }
        });
    });
    let key = st.selected.clone();
    let list = snap.lists.get(&key);
    if list.is_none_or(|l| !l.loaded && !l.loading) {
        todo.push(Todo::Want(key.clone()));
    }
    let empty = spotify::TrackList::default();
    let list = list.unwrap_or(&empty);
    ui.horizontal(|ui| {
        let play = ui.button(crate::i18n::tr("Play")).on_hover_text(crate::i18n::tr("Plays the whole list from its start, on the device chosen"));
        note(ui, "test-spotify-play-list", play.rect);
        if play.clicked() {
            match playlist {
                Some(p) => todo.push(Todo::Send(Cmd::Play { context: Some(p.uri.clone()), uris: Vec::new(), from: None })),
                None => todo.push(Todo::Send(Cmd::Play { context: None, uris: list.tracks.iter().take(100).map(|t| t.uri.clone()).collect(), from: None })),
            }
        }
        if let Some(p) = playlist {
            link_button(ui, crate::i18n::tr("Open in Spotify"), &if p.link.is_empty() { api::web_link(&p.uri).unwrap_or_default() } else { p.link.clone() }, todo);
        }
        if ui.add(egui::Button::new("\u{21BB}").frame(false)).on_hover_text(crate::i18n::tr("Read this list again")).clicked() {
            todo.push(Todo::Reload(key.clone()));
        }
        if list.loading {
            ui.label(RichText::new(crate::i18n::tr("Loading\u{2026}")).small().color(theme::text_faint()));
        } else if list.total > 0 {
            ui.label(RichText::new(crate::i18n::tf!("{n} tracks", n = list.total)).small().color(theme::text_faint()));
        }
    });
    if list.loaded && list.tracks.is_empty() && !list.loading {
        ui.add_space(4.0);
        ui.label(RichText::new(crate::i18n::tr("No tracks to show here.")).color(theme::text_faint()));
        return;
    }
    let row = 20.0;
    let playing = snap.player.as_ref().and_then(|p| p.track.as_ref()).map(|t| t.uri.as_str());
    egui::ScrollArea::vertical().id_salt("spotify-tracks").auto_shrink([false, false]).show_rows(ui, row, list.tracks.len(), |ui, range| {
        if range.end >= list.tracks.len() && list.more && !list.loading {
            todo.push(Todo::Want(key.clone()));
        }
        for i in range {
            let track = &list.tracks[i];
            let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), row), egui::Sense::click());
            note(ui, &format!("test-spotify-row-{i}"), rect);
            let selected = st.chosen_track == track.uri;
            if selected {
                ui.painter().rect_filled(rect, 3.0, theme::selected());
            } else if response.hovered() {
                ui.painter().rect_filled(rect, 3.0, theme::selected().gamma_multiply(0.5));
            }
            let length = ui.painter().layout_no_wrap(length_words(track.length_ms), egui::FontId::proportional(12.0), theme::text_faint());
            let room = (rect.width() - length.size().x - 14.0).max(20.0);
            let mut job = egui::text::LayoutJob { wrap: egui::text::TextWrapping { max_width: room, max_rows: 1, break_anywhere: true, overflow_character: Some('\u{2026}') }, ..Default::default() };
            let font = egui::FontId::proportional(13.0);
            job.append(&track.name, 0.0, egui::TextFormat::simple(font.clone(), if playing == Some(track.uri.as_str()) { theme::accent() } else { theme::text() }));
            job.append(&format!("  {}", track.artists), 0.0, egui::TextFormat::simple(font, theme::text_dim()));
            let galley = ui.painter().layout_job(job);
            ui.painter().galley(egui::pos2(rect.left() + 4.0, rect.center().y - galley.size().y / 2.0), galley, theme::text());
            ui.painter().galley(egui::pos2(rect.right() - length.size().x - 4.0, rect.center().y - length.size().y / 2.0), length, theme::text_faint());
            let play = || match playlist {
                Some(p) => Cmd::Play { context: Some(p.uri.clone()), uris: Vec::new(), from: Some(track.uri.clone()) },
                None => Cmd::Play { context: None, uris: list.tracks[i..].iter().take(100).map(|t| t.uri.clone()).collect(), from: None },
            };
            if response.clicked() {
                st.chosen_track.clone_from(&track.uri);
            }
            if response.double_clicked() {
                todo.push(Todo::Send(play()));
            }
            let link = if track.link.is_empty() { api::web_link(&track.uri).unwrap_or_default() } else { track.link.clone() };
            crate::fit::context_menu(&response, |ui| {
                if ui.button(crate::i18n::tr("Play")).clicked() {
                    todo.push(Todo::Send(play()));
                    ui.close();
                }
                if !link.is_empty() {
                    if ui.button(crate::i18n::tr("Open in Spotify")).clicked() {
                        todo.push(Todo::Open(link.clone()));
                        ui.close();
                    }
                    if ui.button(crate::i18n::tr("Copy link")).clicked() {
                        todo.push(Todo::Copy(link.clone()));
                        ui.close();
                    }
                }
            });
            response.on_hover_text(format!("{}\n{}\n{}", track.name, track.artists, track.album));
        }
    });
}

#[cfg(test)]
#[path = "spotify_host_tests.rs"]
mod tests;
