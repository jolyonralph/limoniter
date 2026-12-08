//! The panel, the strip, the courtesy and the Audioscape playlist in the window, with a fake account (no web, no secret
//! store, no browser) and the arbiter's input used directly (no sound device).

use super::super::tests::{app_with, draw};
use super::*;
use crate::now_playing::{Command, NowPlaying};
use crate::spotify::TrackList;
use crate::spotify_api::{Device, Image, Player, Playlist, Track as ApiTrack};
use crate::theme_music::Music;
use std::sync::mpsc::Receiver;
use std::time::Instant;

fn api_track(name: &str) -> ApiTrack {
    ApiTrack {
        uri: format!("spotify:track:{}", name.to_lowercase().replace(' ', "")),
        name: name.into(),
        artists: "The Zesters".into(),
        album: "Citrus Hours".into(),
        length_ms: 200_000,
        link: format!("https://open.spotify.com/track/{}", name.len()),
        images: vec![Image { url: "https://i.scdn.co/image/a".into(), width: 300 }],
    }
}

fn device() -> Device {
    Device { id: "dev-1".into(), name: "Kitchen speaker".into(), kind: "Speaker".into(), active: true, volume: Some(40) }
}

fn player(playing: bool) -> Player {
    Player { device: Some(device()), playing, track: Some(api_track("Lemon Drops")), progress_ms: 83_000, ..Player::default() }
}

/// An app signed in to a pretend account with one playlist of two tracks, the panel open at the right.
fn with_panel() -> (Limoniter, Context, Receiver<Cmd>) {
    let (mut app, ctx) = app_with("");
    let (service, commands) = Spotify::for_test();
    service.set(|s| {
        s.account = Account::SignedIn;
        s.name = "Lemon Grower".into();
        s.playlists = vec![Playlist { id: "pl1".into(), uri: "spotify:playlist:pl1".into(), name: "Lemon Drops".into(), owner: "me".into(), total: 2, link: String::new() }];
        s.playlists_loaded = true;
        s.devices = vec![device()];
        s.devices_loaded = true;
        s.lists.insert("pl1".into(), TrackList { tracks: vec![api_track("Citrus Sunrise"), api_track("Peel Away")], total: 2, more: false, loading: false, loaded: true });
        s.player = Some(player(true));
        s.player_at = Some(Instant::now());
    });
    app.spotify.service = service;
    app.spotify.saved.open = true;
    app.spotify.saved.dock = Dock::Right;
    app.spotify.saved.client_id = "client".into();
    app.spotify.ui.selected = "pl1".into();
    (app, ctx, commands)
}

fn painted(ctx: &Context, app: &mut Limoniter) -> Vec<String> {
    fn walk(shape: &egui::Shape, out: &mut Vec<String>) {
        match shape {
            egui::Shape::Text(text) => out.push(text.galley.text().to_string()),
            egui::Shape::Vec(inner) => inner.iter().for_each(|s| walk(s, out)),
            _ => {}
        }
    }
    let output = draw(app, ctx, Vec::new());
    let mut out = Vec::new();
    output.shapes.iter().for_each(|clipped| walk(&clipped.shape, &mut out));
    out
}

fn rect(ctx: &Context, name: &str) -> Option<egui::Rect> {
    ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::unique(name)))
}

fn click(app: &mut Limoniter, ctx: &Context, at: egui::Pos2) {
    let button = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
    draw(app, ctx, vec![egui::Event::PointerMoved(at)]);
    draw(app, ctx, vec![button(true)]);
    draw(app, ctx, vec![button(false)]);
    draw(app, ctx, Vec::new());
}

fn double_click(app: &mut Limoniter, ctx: &Context, at: egui::Pos2) {
    let button = |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
    draw(app, ctx, vec![egui::Event::PointerMoved(at)]);
    draw(app, ctx, vec![button(true), button(false), button(true), button(false)]);
    draw(app, ctx, Vec::new());
}

/// The next command, leaving out the cover being fetched (asked for by itself whenever something plays).
fn next(commands: &Receiver<Cmd>) -> Option<Cmd> {
    let until = Instant::now() + Duration::from_secs(5);
    loop {
        match commands.recv_timeout(until.saturating_duration_since(Instant::now())) {
            Ok(Cmd::Cover(_)) => {}
            other => return other.ok(),
        }
    }
}

fn quiet(commands: &Receiver<Cmd>) -> bool {
    let until = Instant::now() + Duration::from_millis(200);
    loop {
        match commands.recv_timeout(until.saturating_duration_since(Instant::now())) {
            Ok(Cmd::Cover(_)) => {}
            Ok(_) => return false,
            Err(_) => return true,
        }
    }
}

#[test]
fn the_panel_lists_the_playlist_and_its_tracks_and_what_is_playing() {
    let (mut app, ctx, _) = with_panel();
    draw(&mut app, &ctx, Vec::new());
    let words = painted(&ctx, &mut app);
    for wanted in ["Lemon Drops", "Citrus Sunrise  The Zesters", "Peel Away  The Zesters", "Kitchen speaker", "3:20", "1:23"] {
        assert!(words.iter().any(|t| t.contains(wanted)), "{wanted} in {words:?}");
    }
    assert!(words.iter().any(|t| t == "Open in Spotify"), "a link back to Spotify");
    assert!(!words.iter().any(|t| t.contains("Spotify Premium is needed")), "no trouble to report");
}

#[test]
fn play_on_a_playlist_sends_its_context() {
    let (mut app, ctx, commands) = with_panel();
    draw(&mut app, &ctx, Vec::new());
    draw(&mut app, &ctx, Vec::new());
    let at = rect(&ctx, "test-spotify-play-list").expect("the Play button is drawn").center();
    click(&mut app, &ctx, at);
    assert_eq!(next(&commands), Some(Cmd::Play { context: Some("spotify:playlist:pl1".into()), uris: Vec::new(), from: None }));
}

#[test]
fn a_double_click_on_a_track_plays_it_in_the_playlists_context() {
    let (mut app, ctx, commands) = with_panel();
    draw(&mut app, &ctx, Vec::new());
    draw(&mut app, &ctx, Vec::new());
    let at = rect(&ctx, "test-spotify-row-1").expect("the second track is drawn").center();
    double_click(&mut app, &ctx, at);
    assert_eq!(next(&commands), Some(Cmd::Play { context: Some("spotify:playlist:pl1".into()), uris: Vec::new(), from: Some("spotify:track:peelaway".into()) }));
}

#[test]
fn liked_songs_play_as_a_list_of_tracks_from_the_one_chosen() {
    let (mut app, ctx, commands) = with_panel();
    app.spotify.service.set(|s| {
        s.lists.insert(LIKED.into(), TrackList { tracks: vec![api_track("A"), api_track("B"), api_track("C")], total: 3, loaded: true, ..TrackList::default() });
    });
    app.spotify.ui.selected = LIKED.into();
    draw(&mut app, &ctx, Vec::new());
    draw(&mut app, &ctx, Vec::new());
    double_click(&mut app, &ctx, rect(&ctx, "test-spotify-row-1").unwrap().center());
    assert_eq!(next(&commands), Some(Cmd::Play { context: None, uris: vec!["spotify:track:b".into(), "spotify:track:c".into()], from: None }));
}

#[test]
fn the_play_button_pauses_and_resumes() {
    let (mut app, ctx, commands) = with_panel();
    draw(&mut app, &ctx, Vec::new());
    draw(&mut app, &ctx, Vec::new());
    click(&mut app, &ctx, rect(&ctx, "test-spotify-play").unwrap().center());
    assert_eq!(next(&commands), Some(Cmd::Pause));
    app.spotify.service.set(|s| s.player = Some(player(false)));
    draw(&mut app, &ctx, Vec::new());
    click(&mut app, &ctx, rect(&ctx, "test-spotify-play").unwrap().center());
    assert_eq!(next(&commands), Some(Cmd::Resume));
}

#[test]
fn a_list_not_read_yet_is_asked_for_once() {
    let (mut app, ctx, commands) = with_panel();
    app.spotify.service.set(|s| {
        s.lists.remove("pl1");
    });
    draw(&mut app, &ctx, Vec::new());
    draw(&mut app, &ctx, Vec::new());
    assert_eq!(next(&commands), Some(Cmd::Tracks { key: "pl1".into(), offset: 0 }));
    assert!(quiet(&commands), "asked once while it loads");
    assert!(app.spotify.service.view(|s| s.lists["pl1"].loading));
}

#[test]
fn messages_say_what_to_do() {
    // No Client ID: where to get one.
    let (mut app, ctx) = app_with("");
    app.spotify.saved.open = true;
    draw(&mut app, &ctx, Vec::new());
    let words = painted(&ctx, &mut app);
    assert!(words.iter().any(|t| t.contains("make a free Spotify app of your own")), "{words:?}");
    // A Client ID but not signed in.
    app.spotify.saved.client_id = "abc".into();
    let words = painted(&ctx, &mut app);
    assert!(words.iter().any(|t| t == "Not signed in to Spotify."));
    // Signed in with nothing to play on.
    let (mut app, ctx, _) = with_panel();
    app.spotify.service.set(|s| {
        s.devices.clear();
        s.player = None;
    });
    draw(&mut app, &ctx, Vec::new());
    let words = painted(&ctx, &mut app);
    assert!(words.iter().any(|t| t.starts_with("Open Spotify on a computer, phone or speaker first")), "{words:?}");
    // A free account.
    app.spotify.service.set(|s| s.problem = Some(api::Problem::PremiumRequired));
    let words = painted(&ctx, &mut app);
    assert!(words.iter().any(|t| t.contains("Spotify Premium is needed")));
    // Offline.
    app.spotify.service.set(|s| s.problem = Some(api::Problem::Offline("x".into())));
    let words = painted(&ctx, &mut app);
    assert!(words.iter().any(|t| t.contains("can't be reached")));
}

#[test]
fn the_panel_can_be_docked_three_ways_floated_and_closed_and_moves_once_a_frame() {
    let (mut app, ctx, _) = with_panel();
    for (act, dock) in [(Act::DockLeft, Dock::Left), (Act::DockBottom, Dock::Bottom), (Act::Float, Dock::Floating), (Act::DockPanel, Dock::Right)] {
        app.spotify_run(&ctx, act);
        assert_eq!(app.spotify.saved.dock, dock);
        draw(&mut app, &ctx, Vec::new());
    }
    app.spotify_run(&ctx, Act::Toggle);
    assert!(!app.spotify.saved.open);
    app.spotify_run(&ctx, Act::Toggle);
    // The panel appearing replays the frame with the same click: the second move in a frame is ignored.
    app.spotify.frame_nr = 7;
    app.spotify_apply(&ctx, vec![Todo::Dock(Dock::Left), Todo::Dock(Dock::Bottom)]);
    assert_eq!(app.spotify.saved.dock, Dock::Left);
    app.spotify.frame_nr = 8;
    app.spotify_apply(&ctx, vec![Todo::Dock(Dock::Bottom)]);
    assert_eq!(app.spotify.saved.dock, Dock::Bottom);
    app.spotify_apply(&ctx, vec![Todo::Close]);
    assert!(!app.spotify.saved.open);
}

#[test]
fn only_spotify_links_are_opened() {
    let (mut app, ctx, _) = with_panel();
    // Nothing opens in a test; this only has to not panic and to refuse a foreign address silently.
    app.spotify_apply(&ctx, vec![Todo::Open("https://example.com/".into()), Todo::Open("https://open.spotify.com/track/1".into())]);
}

// ---------- With part 1: the strip and the courtesy ----------

fn session(app: &mut Limoniter, app_name: &str, playing: bool) -> Receiver<Command> {
    let (np, commands) = NowPlaying::for_test();
    np.set(Some(Track { app: app_name.into(), title: "Blue Monday".into(), artist: "New Order".into(), album: String::new(), playing, position: None, length: None, cover: None }));
    app.now_playing = np;
    commands
}

fn tick(app: &mut Limoniter, ctx: &Context, sounding: bool) {
    let heard: Vec<Kind> = if sounding { vec![Kind::TabMusic] } else { Vec::new() };
    app.now_playing_tick(ctx, &heard);
}

#[test]
fn signed_in_the_courtesy_pauses_and_resumes_spotify_through_the_web_api() {
    let (mut app, ctx, commands) = with_panel();
    // The system's media session also shows Spotify: it isn't used for it.
    let system = session(&mut app, "Spotify", true);
    tick(&mut app, &ctx, true);
    assert_eq!(next(&commands), Some(Cmd::Pause));
    assert!(system.recv_timeout(Duration::from_millis(200)).is_err(), "not through the media session");
    app.spotify.service.set(|s| s.player = Some(player(false)));
    tick(&mut app, &ctx, true);
    tick(&mut app, &ctx, false);
    assert_eq!(next(&commands), Some(Cmd::Resume));
    assert!(system.recv_timeout(Duration::from_millis(200)).is_err());
}

#[test]
fn signed_in_other_programs_still_go_through_the_media_session() {
    let (mut app, ctx, commands) = with_panel();
    app.spotify.service.set(|s| s.player = None);
    let system = session(&mut app, "Firefox", true);
    tick(&mut app, &ctx, true);
    assert_eq!(system.recv_timeout(Duration::from_secs(5)), Ok(Command::Pause));
    assert!(quiet(&commands), "Spotify wasn't playing");
}

#[test]
fn not_signed_in_nothing_changes_and_spotify_is_paused_through_the_media_session() {
    let (mut app, ctx) = app_with("");
    let system = session(&mut app, "Spotify", true);
    tick(&mut app, &ctx, true);
    assert_eq!(system.recv_timeout(Duration::from_secs(5)), Ok(Command::Pause));
}

#[test]
fn the_courtesy_can_be_turned_off_for_spotify_too() {
    let (mut app, ctx, commands) = with_panel();
    app.prefs.theme_music.pause_others = false;
    tick(&mut app, &ctx, true);
    tick(&mut app, &ctx, false);
    assert!(quiet(&commands));
}

#[test]
fn the_strip_prefers_spotifys_own_state_and_its_buttons_go_to_the_web_api() {
    let (mut app, ctx, commands) = with_panel();
    let system = session(&mut app, "Spotify", true);
    draw(&mut app, &ctx, Vec::new());
    draw(&mut app, &ctx, Vec::new());
    let words = painted(&ctx, &mut app);
    assert!(words.iter().any(|t| t == "Lemon Drops \u{B7} The Zesters"), "{words:?}");
    assert!(!words.iter().any(|t| t.contains("Blue Monday")));
    let at = rect(&ctx, "test-now-playing-next").expect("the strip's next button").center();
    click(&mut app, &ctx, at);
    assert_eq!(next(&commands), Some(Cmd::Next));
    assert!(system.recv_timeout(Duration::from_millis(200)).is_err());
    // Another program playing while Spotify is paused is the one shown, and it's told through the media session.
    app.spotify.service.set(|s| s.player = Some(player(false)));
    let other = session(&mut app, "Firefox", true);
    draw(&mut app, &ctx, Vec::new());
    let words = painted(&ctx, &mut app);
    assert!(words.iter().any(|t| t == "Blue Monday \u{B7} New Order"), "{words:?}");
    click(&mut app, &ctx, rect(&ctx, "test-now-playing-next").unwrap().center());
    assert_eq!(other.recv_timeout(Duration::from_secs(5)), Ok(Command::Next));
}

#[test]
fn the_cover_from_spotify_is_the_strips() {
    let (app, _, _) = with_panel();
    assert!(app.spotify_track().unwrap().cover.is_none(), "not fetched yet");
    app.spotify.service.set(|s| {
        s.covers.insert("https://i.scdn.co/image/a".into(), spotify::Cover { size: [2, 2], rgba: Arc::new(vec![9; 16]) });
    });
    let track = app.spotify_track().unwrap();
    assert_eq!(track.cover.as_ref().map(|c| c.key.as_str()), Some("https://i.scdn.co/image/a"));
    assert_eq!((track.title.as_str(), track.app.as_str(), track.playing), ("Lemon Drops", "Spotify", true));
    assert_eq!(track.length, Some(Duration::from_secs(200)));
}

// ---------- The Audioscape that is a playlist ----------

fn with_playlist_audioscape() -> (Limoniter, Context, Receiver<Cmd>) {
    let (mut app, ctx, commands) = with_panel();
    let theme = app.document_theme_of(app.active).name.clone();
    app.themes.audioscapes.add("Chill", Music::default());
    app.themes.audioscapes.link(&theme, "Chill");
    app.spotify.saved.scapes.insert("Chill".into(), scape::Playlist { uri: "spotify:playlist:chill".into(), name: "Chill mix".into() });
    app.prefs.theme_music.on = true;
    app.theme_music.paused = false;
    (app, ctx, commands)
}

#[test]
fn choosing_a_theme_with_a_playlist_audioscape_starts_it_shuffled_and_it_pauses_for_a_sound() {
    let (mut app, ctx, commands) = with_playlist_audioscape();
    tick(&mut app, &ctx, false);
    assert_eq!(next(&commands), Some(Cmd::Shuffle(true)));
    assert_eq!(next(&commands), Some(Cmd::Play { context: Some("spotify:playlist:chill".into()), uris: Vec::new(), from: None }));
    tick(&mut app, &ctx, false);
    assert!(quiet(&commands), "started once");
    // Limoniter plays something: paused once (the one-sound courtesy leaves it to this rule), and carried on after.
    tick(&mut app, &ctx, true);
    assert_eq!(next(&commands), Some(Cmd::Pause));
    assert!(quiet(&commands), "paused once, not twice");
    tick(&mut app, &ctx, false);
    assert_eq!(next(&commands), Some(Cmd::Resume));
    // Theme music turned off: paused.
    app.prefs.theme_music.on = false;
    tick(&mut app, &ctx, false);
    assert_eq!(next(&commands), Some(Cmd::Pause));
    assert!(quiet(&commands));
}

#[test]
fn an_audioscape_playlist_waits_while_not_signed_in_or_when_the_person_paused_the_music() {
    let (mut app, ctx, commands) = with_playlist_audioscape();
    app.theme_music.paused = true;
    tick(&mut app, &ctx, false);
    assert!(quiet(&commands), "the person paused the Audioscape");
    app.theme_music.paused = false;
    app.spotify.service.set(|s| s.account = Account::SignedOut);
    tick(&mut app, &ctx, false);
    assert!(quiet(&commands), "not signed in");
}

#[test]
fn a_theme_without_a_playlist_audioscape_does_nothing() {
    let (mut app, ctx, commands) = with_playlist_audioscape();
    app.spotify.saved.scapes.clear();
    tick(&mut app, &ctx, false);
    assert!(quiet(&commands));
}

#[test]
fn the_audioscapes_page_hands_over_playlists_and_what_it_made_and_renamed() {
    let (mut app, ctx, _) = with_playlist_audioscape();
    // The page, while the Themes box is open, is given the playlists and the Audioscapes that are playlists.
    app.open_theme_box(super::super::theme_host::ThemePage::Window);
    app.spotify_audioscape_page(&ctx);
    let playlists: Vec<(String, String)> = ctx.data(|d| d.get_temp(egui::Id::unique(PLAYLISTS_KEY))).unwrap();
    assert_eq!(playlists, [("spotify:playlist:pl1".to_string(), "Lemon Drops".to_string())]);
    let scapes: Scapes = ctx.data(|d| d.get_temp(egui::Id::unique(SCAPES_KEY))).unwrap();
    assert_eq!(scapes, [("Chill".to_string(), "spotify:playlist:chill".to_string(), "Chill mix".to_string())]);
    // One just made from a playlist is kept, with the Audioscape it was made as.
    app.themes.audioscapes.add("Lemon Drops", Music::default());
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique(NEW_KEY), vec![("Lemon Drops".to_string(), "spotify:playlist:pl1".to_string(), "Lemon Drops".to_string())]));
    app.spotify_audioscape_page(&ctx);
    assert_eq!(app.spotify.saved.scapes["Lemon Drops"].uri, "spotify:playlist:pl1");
    // A rename keeps it; a delete forgets it.
    app.themes.audioscapes.rename("Chill", "Calm");
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique(RENAMED_KEY), vec![("Chill".to_string(), "Calm".to_string())]));
    app.spotify_audioscape_page(&ctx);
    assert!(app.spotify.saved.scapes.contains_key("Calm") && !app.spotify.saved.scapes.contains_key("Chill"));
    app.themes.audioscapes.delete("Calm");
    app.spotify_audioscape_page(&ctx);
    assert!(!app.spotify.saved.scapes.contains_key("Calm"));
}

// ---------- Settings ----------

#[test]
fn settings_show_the_guide_the_redirect_address_and_a_client_id_box() {
    fn shown(view: &mut crate::spotify_settings::View<'_>) -> Vec<String> {
        fn walk(shape: &egui::Shape, out: &mut Vec<String>) {
            match shape {
                egui::Shape::Text(text) => out.push(text.galley.text().to_string()),
                egui::Shape::Vec(inner) => inner.iter().for_each(|s| walk(s, out)),
                _ => {}
            }
        }
        let ctx = Context::default();
        let mut outcome = None;
        let output = ctx.run_ui(super::super::tests::input(Vec::new()), |ui| crate::spotify_settings::draw(ui, view, &mut outcome));
        let mut out = Vec::new();
        output.shapes.iter().for_each(|clipped| walk(&clipped.shape, &mut out));
        out
    }
    let mut id = String::new();
    let mut view = crate::spotify_settings::View { client_id: &mut id, account: Account::SignedOut, name: String::new(), trouble: None };
    let words = shown(&mut view);
    for wanted in ["How to get a Client ID", "http://127.0.0.1:43197/callback", "Client ID", "Sign in", "Not signed in", "developer dashboard", "Redirect URIs", "Copy", "no secret"] {
        assert!(words.iter().any(|t| t.contains(wanted)), "{wanted} in {words:?}");
    }
    // Signed in: who, and Sign out.
    let mut id = "abc".to_string();
    let mut view = crate::spotify_settings::View { client_id: &mut id, account: Account::SignedIn, name: "Lemon Grower".into(), trouble: Some("Spotify can't be reached.".into()) };
    let words = shown(&mut view);
    for wanted in ["Signed in as Lemon Grower", "Sign out", "Spotify can't be reached."] {
        assert!(words.iter().any(|t| t.contains(wanted)), "{wanted} in {words:?}");
    }
    // The section is on the Sound page of Settings.
    assert_eq!(crate::settings::section_with("Spotify"), crate::settings::section_with("Other programs' music"));
}

#[test]
fn signing_in_from_settings_sends_the_client_id_and_then_the_sign_in() {
    let (mut app, ctx) = app_with("");
    let (service, commands) = Spotify::for_test();
    app.spotify.service = service;
    app.spotify.saved.client_id = "  abc123  ".into();
    app.spotify_settings_outcome(&ctx, crate::settings::Outcome::SpotifySignIn);
    assert_eq!(next(&commands), Some(Cmd::ClientId("abc123".into())));
    assert_eq!(next(&commands), Some(Cmd::SignIn));
    assert_eq!(app.spotify.saved.client_id, "abc123");
    app.spotify_settings_outcome(&ctx, crate::settings::Outcome::SpotifyCancel);
    assert_eq!(next(&commands), Some(Cmd::CancelSignIn));
    app.spotify_settings_outcome(&ctx, crate::settings::Outcome::SpotifySignOut);
    assert_eq!(next(&commands), Some(Cmd::SignOut));
}

#[test]
fn the_account_facts_for_settings_say_who_is_signed_in() {
    let (app, _, _) = with_panel();
    let (account, name, trouble) = app.spotify_account_facts();
    assert_eq!((account, name.as_str(), trouble), (Account::SignedIn, "Lemon Grower", None));
}
