//! Spotify with fakes: no network, no secret store, no browser, no sound device.

use super::*;
use crate::spotify_api::{Problem, Resp, decode, encode, play_body, tracks_page};
use crate::spotify_auth::{CallbackError, MemorySecrets, authorise_url, base64url, challenge_of, parse_callback, serve_callback};
use crate::spotify_fake::{FakeHttp, demo_png, demo_tracks, reply};
use crate::spotify_scape::{Do, Playlist as Chosen, Saved, Scape};
use serde_json::json;

fn core_with(http: &Arc<FakeHttp>, secrets: &Arc<MemorySecrets>) -> Core {
    let http: Arc<dyn Http> = http.clone();
    let secrets: Arc<dyn Secrets> = secrets.clone();
    Core::new(Client::new(http, secrets, "client-1"))
}

/// A core signed in to the demo account.
fn signed_in() -> (Core, Arc<FakeHttp>, Arc<MemorySecrets>) {
    let http = Arc::new(FakeHttp::demo());
    let secrets = Arc::new(MemorySecrets::default());
    secrets.set("refresh-0").unwrap();
    let mut core = core_with(&http, &secrets);
    core.restore();
    (core, http, secrets)
}

// ---------- Signing in ----------

#[test]
fn pkce_matches_the_example_in_rfc_7636() {
    assert_eq!(challenge_of("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
    for (plain, coded) in [("", ""), ("f", "Zg"), ("fo", "Zm8"), ("foo", "Zm9v"), ("foob", "Zm9vYg"), ("fooba", "Zm9vYmE"), ("foobar", "Zm9vYmFy")] {
        assert_eq!(base64url(plain.as_bytes()), coded);
    }
    assert_eq!(base64url(&[0xFB, 0xFF]), "-_8", "the URL-safe alphabet, no padding");
}

#[test]
fn a_verifier_is_long_enough_and_never_the_same_twice() {
    let a = auth::begin("id");
    let b = auth::begin("id");
    assert!((43..=128).contains(&a.verifier.len()), "{}", a.verifier.len());
    assert!(a.verifier.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'));
    assert_ne!(a.verifier, b.verifier);
    assert_ne!(a.state, b.state);
}

#[test]
fn the_authorise_address_carries_what_spotify_needs() {
    let url = authorise_url("my client", "CHALLENGE", "STATE");
    let (base, query) = url.split_once('?').unwrap();
    assert_eq!(base, "https://accounts.spotify.com/authorize");
    let field = |name: &str| query.split('&').filter_map(|p| p.split_once('=')).find(|(k, _)| *k == name).map(|(_, v)| decode(v));
    assert_eq!(field("client_id").as_deref(), Some("my client"));
    assert_eq!(field("response_type").as_deref(), Some("code"));
    assert_eq!(field("redirect_uri").as_deref(), Some("http://127.0.0.1:43197/callback"));
    assert_eq!(field("code_challenge_method").as_deref(), Some("S256"));
    assert_eq!(field("code_challenge").as_deref(), Some("CHALLENGE"));
    assert_eq!(field("state").as_deref(), Some("STATE"));
    let scope = field("scope").unwrap();
    for wanted in ["user-read-playback-state", "user-modify-playback-state", "user-read-currently-playing", "playlist-read-private", "playlist-read-collaborative", "user-library-read"] {
        assert!(scope.split(' ').any(|s| s == wanted), "{wanted}");
    }
    assert!(!url.contains("localhost"), "Spotify doesn't take localhost");
}

#[test]
fn the_callback_gives_its_code_only_for_our_state() {
    let ask = |target: &str| format!("GET {target} HTTP/1.1\r\nHost: 127.0.0.1:43197\r\n\r\n");
    assert_eq!(parse_callback(&ask("/callback?code=abc%2B123&state=S"), "S"), Ok("abc+123".to_string()));
    assert_eq!(parse_callback(&ask("/callback?code=abc&state=OTHER"), "S"), Err(CallbackError::WrongState));
    assert_eq!(parse_callback(&ask("/callback?code=abc"), "S"), Err(CallbackError::WrongState));
    assert_eq!(parse_callback(&ask("/callback?error=access_denied&state=S"), "S"), Err(CallbackError::Denied("access_denied".into())));
    assert_eq!(parse_callback(&ask("/callback?state=S"), "S"), Err(CallbackError::NoCode));
    assert_eq!(parse_callback(&ask("/favicon.ico"), "S"), Err(CallbackError::NotCallback));
    assert_eq!(parse_callback("POST /callback HTTP/1.1", "S"), Err(CallbackError::NotCallback));
    assert!(CallbackError::Denied("access_denied".into()).words().contains("declined"));
}

struct Duplex {
    input: std::io::Cursor<Vec<u8>>,
    output: Vec<u8>,
}

impl std::io::Read for Duplex {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.input.read(buf)
    }
}

impl std::io::Write for Duplex {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.output.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn the_browser_is_answered_with_a_small_page() {
    let mut stream = Duplex { input: std::io::Cursor::new(b"GET /callback?code=C&state=S HTTP/1.1\r\n\r\n".to_vec()), output: Vec::new() };
    assert_eq!(serve_callback(&mut stream, "S"), Ok("C".to_string()));
    let said = String::from_utf8(stream.output).unwrap();
    assert!(said.starts_with("HTTP/1.1 200 OK"));
    assert!(said.contains("You can close this tab"));
    let mut wrong = Duplex { input: std::io::Cursor::new(b"GET /callback?code=C&state=X HTTP/1.1\r\n\r\n".to_vec()), output: Vec::new() };
    assert_eq!(serve_callback(&mut wrong, "S"), Err(CallbackError::WrongState));
    assert!(String::from_utf8(wrong.output).unwrap().starts_with("HTTP/1.1 400"));
}

#[test]
fn the_code_is_exchanged_with_the_verifier_and_the_refresh_token_is_kept_in_the_store() {
    let http = Arc::new(FakeHttp::default());
    http.with_tokens();
    http.on("GET", "/me", reply(200, &json!({ "display_name": "Lemon Grower" })));
    http.on("GET", "/me/playlists", reply(200, &json!({ "items": [], "next": null, "total": 0 })));
    http.on("GET", "/me/player", Resp { status: 204, ..Resp::default() });
    http.on("GET", "/me/player/devices", reply(200, &json!({ "devices": [] })));
    let secrets = Arc::new(MemorySecrets::default());
    let mut core = core_with(&http, &secrets);
    let pending = core.begin_sign_in().unwrap();
    assert_eq!(core.snap.account, Account::Waiting);
    // Some other state: ignored, still waiting.
    core.callback("someone else's", Ok("evil".into()));
    assert_eq!(core.snap.account, Account::Waiting);
    core.callback(&pending.state, Ok("the-code".into()));
    assert_eq!(core.snap.account, Account::SignedIn);
    assert_eq!(core.snap.name, "Lemon Grower");
    let sent = http.log.lock().unwrap().iter().find(|r| r.url == api::TOKEN_URL).cloned().unwrap();
    let form = String::from_utf8(sent.body).unwrap();
    for part in ["grant_type=authorization_code", "code=the-code", "client_id=client-1", &format!("code_verifier={}", pending.verifier), &format!("redirect_uri={}", encode(auth::REDIRECT))] {
        assert!(form.contains(part), "{part} in {form}");
    }
    assert!(!form.contains("client_secret"), "no secret");
    assert_eq!(secrets.get().as_deref(), Some("refresh-1"));
}

#[test]
fn a_declined_sign_in_says_so_and_stays_signed_out() {
    let http = Arc::new(FakeHttp::default());
    let mut core = core_with(&http, &Arc::new(MemorySecrets::default()));
    let pending = core.begin_sign_in().unwrap();
    core.callback(&pending.state, Err(CallbackError::Denied("access_denied".into())));
    assert_eq!(core.snap.account, Account::SignedOut);
    assert!(core.snap.note.as_deref().unwrap().contains("declined"));
    assert!(http.asked().is_empty(), "nothing was asked of Spotify");
    // Without a Client ID there's nothing to start.
    assert!(Core::new(Client::new(http, Arc::new(MemorySecrets::default()), "  ")).begin_sign_in().is_none());
}

#[test]
fn a_kept_refresh_token_signs_in_again_and_an_access_token_is_refreshed_before_it_runs_out() {
    let (mut core, http, secrets) = signed_in();
    assert_eq!(core.snap.name, "Lemon Grower");
    assert_eq!(http.count("POST", api::TOKEN_URL), 1);
    let refresh = String::from_utf8(http.log.lock().unwrap()[0].body.clone()).unwrap();
    assert!(refresh.contains("grant_type=refresh_token") && refresh.contains("refresh_token=refresh-0"), "{refresh}");
    assert_eq!(secrets.get().as_deref(), Some("refresh-1"), "the new refresh token replaces the old");
    // Still good: no second token request. Nearly out: a new one.
    core.client.call("GET", "/me", None).unwrap();
    assert_eq!(http.count("POST", api::TOKEN_URL), 1);
    core.client.access = core.client.access.take().map(|(t, _)| (t, Instant::now() + Duration::from_secs(30)));
    core.client.call("GET", "/me", None).unwrap();
    assert_eq!(http.count("POST", api::TOKEN_URL), 2);
    let used = http.log.lock().unwrap().last().unwrap().headers.clone();
    assert!(used.contains(&("Authorization".to_string(), "Bearer access-1".to_string())));
}

#[test]
fn a_refresh_token_that_has_gone_ends_the_sign_in_and_is_forgotten() {
    let http = Arc::new(FakeHttp::default());
    http.on("POST", api::TOKEN_URL, reply(400, &json!({ "error": "invalid_grant", "error_description": "Refresh token revoked" })));
    let secrets = Arc::new(MemorySecrets::default());
    secrets.set("old").unwrap();
    let mut core = core_with(&http, &secrets);
    core.restore();
    assert_eq!(core.snap.account, Account::SignedOut);
    assert!(core.snap.note.as_deref().unwrap().contains("Sign in again"));
    assert_eq!(secrets.get(), None);
}

#[test]
fn nothing_touches_the_store_without_a_client_id() {
    let http = Arc::new(FakeHttp::default());
    let secrets = Arc::new(MemorySecrets::default());
    secrets.set("kept").unwrap();
    let mut core = Core::new(Client::new(http.clone(), secrets, ""));
    core.restore();
    assert_eq!(core.snap.account, Account::SignedOut);
    assert!(http.asked().is_empty());
}

// ---------- What Spotify says ----------

#[test]
fn me_playlists_and_devices_are_read() {
    let (core, http, _) = signed_in();
    assert_eq!(core.snap.name, "Lemon Grower");
    let names: Vec<_> = core.snap.playlists.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["Lemon Drops", "Late night chiptunes", "Amiga modules", "Focus"]);
    assert_eq!(core.snap.playlists[0].uri, "spotify:playlist:pl1");
    assert_eq!(core.snap.playlists[0].total, 9);
    assert_eq!(core.snap.devices.iter().map(|d| (d.name.as_str(), d.active, d.volume)).collect::<Vec<_>>(), [("Kitchen speaker", true, Some(40)), ("Living room", false, Some(55))]);
    let player = core.snap.player.as_ref().unwrap();
    assert!(player.playing && !player.shuffle);
    assert_eq!(player.repeat, Repeat::Off);
    assert_eq!(player.progress_ms, 83_000);
    assert_eq!(player.track.as_ref().unwrap().name, "Lemon Drops");
    assert_eq!(player.context, "spotify:playlist:pl1");
    assert!(http.asked().iter().any(|a| a.ends_with("/me/playlists?limit=50&offset=0")));
}

#[test]
fn tracks_come_in_pages_as_spotify_pages_them() {
    let http = Arc::new(FakeHttp::default());
    http.with_tokens();
    let page = |names: &[&str], next: bool| reply(200, &json!({ "total": 4, "next": if next { json!("https://api.spotify.com/v1/next") } else { json!(null) }, "items": demo_tracks(names).into_iter().map(|t| json!({ "track": t })).collect::<Vec<_>>() }));
    http.on("GET", "/playlists/pl1/items", page(&["One", "Two"], true));
    http.on("GET", "/playlists/pl1/items", page(&["Three", "Four"], false));
    let secrets = Arc::new(MemorySecrets::default());
    secrets.set("r").unwrap();
    let mut core = core_with(&http, &secrets);
    core.snap.account = Account::SignedIn;
    core.handle(Cmd::Tracks { key: "pl1".into(), offset: 0 });
    let list = &core.snap.lists["pl1"];
    assert_eq!((list.tracks.len(), list.more, list.total, list.loading, list.loaded), (2, true, 4, false, true));
    core.handle(Cmd::Tracks { key: "pl1".into(), offset: 2 });
    let list = &core.snap.lists["pl1"];
    assert_eq!(list.tracks.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), ["One", "Two", "Three", "Four"]);
    assert!(!list.more);
    let asked = http.asked();
    assert!(asked.iter().any(|a| a.ends_with("/playlists/pl1/items?limit=50&offset=0")));
    assert!(asked.iter().any(|a| a.ends_with("/playlists/pl1/items?limit=50&offset=2")));
}

#[test]
fn the_liked_songs_and_both_shapes_of_item_are_read() {
    let old = json!({ "total": 3, "next": null, "items": [{ "track": demo_tracks(&["Old shape"])[0] }, { "track": null }, { "track": { "uri": "spotify:local:a:b:c:1", "name": "A local file" } }] });
    let page = tracks_page(&old);
    assert_eq!(page.items.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), ["Old shape"], "a gone item and a local file are skipped");
    let new = json!({ "total": 1, "next": null, "items": [{ "item": demo_tracks(&["New shape"])[0] }] });
    assert_eq!(tracks_page(&new).items[0].name, "New shape");
    let track = &page.items[0];
    assert_eq!(track.artists, "The Zesters");
    assert_eq!(track.album, "Citrus Hours");
    assert_eq!(track.length_ms, 150_000);
    assert_eq!(api::web_link("spotify:track:abc").as_deref(), Some("https://open.spotify.com/track/abc"));
    assert_eq!(api::web_link("spotify:local:a"), None);
    let (mut core, http, _) = signed_in();
    core.handle(Cmd::Tracks { key: LIKED.into(), offset: 0 });
    assert_eq!(core.snap.lists[LIKED].tracks.len(), 3);
    assert!(http.asked().iter().any(|a| a.contains("/me/tracks?limit=50")));
}

#[test]
fn nothing_playing_is_an_answer_and_not_a_problem() {
    let (mut core, http, _) = signed_in();
    http.replace("GET", "/me/player", Resp { status: 204, ..Resp::default() });
    core.poll();
    assert!(core.snap.player.is_none());
    assert!(core.snap.problem.is_none());
}

// ---------- What goes wrong ----------

#[test]
fn a_free_account_is_told_plainly_that_premium_is_needed() {
    let (mut core, http, _) = signed_in();
    http.on("PUT", "/me/player/play", reply(403, &json!({ "error": { "status": 403, "message": "Player command failed: Premium required", "reason": "PREMIUM_REQUIRED" } })));
    core.handle(Cmd::Resume);
    assert_eq!(core.snap.problem, Some(Problem::PremiumRequired));
    assert!(core.snap.trouble().unwrap().words().contains("Premium"));
}

#[test]
fn no_device_says_to_open_spotify_somewhere() {
    let (mut core, http, _) = signed_in();
    http.on("PUT", "/me/player/play", reply(404, &json!({ "error": { "status": 404, "message": "Player command failed: No active device found", "reason": "NO_ACTIVE_DEVICE" } })));
    core.handle(Cmd::Resume);
    assert_eq!(core.snap.problem, Some(Problem::NoDevice));
    assert!(core.snap.trouble().unwrap().words().starts_with("Open Spotify on a computer, phone or speaker first"));
    // No device listed at all says the same.
    let mut empty = Snapshot { account: Account::SignedIn, devices_loaded: true, ..Snapshot::default() };
    assert_eq!(empty.trouble(), Some(Problem::NoDevice));
    empty.devices.push(Device { id: "d".into(), name: "x".into(), ..Device::default() });
    assert_eq!(empty.trouble(), None);
}

#[test]
fn a_rate_limit_is_honoured_and_backed_off_from() {
    let (mut core, http, _) = signed_in();
    let limited = Resp { status: 429, headers: vec![("Retry-After".into(), "7".into())], body: json!({ "error": { "status": 429, "message": "API rate limit exceeded", "reason": "QUOTA_EXCEEDED" } }).to_string().into_bytes() };
    http.on("POST", "/me/player/next", limited);
    core.handle(Cmd::Next);
    let Some(Problem::Slow { wait, quota }) = core.snap.problem.clone() else { panic!("{:?}", core.snap.problem) };
    assert!(quota, "the reason is QUOTA_EXCEEDED");
    assert!((7..=300).contains(&wait), "at least what Retry-After asked: {wait}");
    assert!(core.snap.problem.as_ref().unwrap().words().contains("quota"));
    assert!(core.client.waiting().is_some());
    // While it waits, nothing more is sent.
    let asked = http.asked().len();
    core.handle(Cmd::Previous);
    core.poll();
    assert_eq!(http.asked().len(), asked, "left alone for {wait} seconds");
    // A second time round it waits longer than it was asked to.
    core.client.backoff = None;
    http.replace("POST", "/me/player/next", Resp { status: 429, headers: vec![("Retry-After".into(), "1".into())], body: Vec::new() });
    core.handle(Cmd::Next);
    assert!(matches!(core.snap.problem, Some(Problem::Slow { quota: false, wait }) if wait >= 4), "{:?}", core.snap.problem);
}

#[test]
fn offline_is_said_so_and_a_refused_token_is_tried_again_once() {
    let http = Arc::new(FakeHttp::default());
    let secrets = Arc::new(MemorySecrets::default());
    secrets.set("r").unwrap();
    let mut core = core_with(&http, &secrets);
    core.restore();
    // The fake has no replies: nothing could be reached.
    assert!(matches!(core.snap.problem, Some(Problem::Offline(_))));
    assert!(core.snap.problem.as_ref().unwrap().words().contains("can't be reached"));
    let http = Arc::new(FakeHttp::default());
    http.with_tokens();
    http.on("GET", "/me", Resp { status: 401, ..Resp::default() });
    http.on("GET", "/me", reply(200, &json!({ "display_name": "Back" })));
    let mut client = Client::new(http.clone(), secrets, "c");
    assert_eq!(client.call("GET", "/me", None).unwrap()["display_name"], "Back");
    assert_eq!(http.count("POST", api::TOKEN_URL), 2, "a new token for the second try");
}

// ---------- What is sent ----------

/// The last request that changed something: its address and body.
fn last_change(http: &FakeHttp, prefix: &str) -> (String, Option<serde_json::Value>) {
    let log = http.log.lock().unwrap();
    let r = log.iter().rev().find(|r| r.method != "GET" && r.url.starts_with(&api::api(prefix))).unwrap();
    (r.url.clone(), serde_json::from_slice(&r.body).ok())
}

#[test]
fn play_sends_the_playlist_as_the_context_from_the_track_on_the_chosen_device() {
    let (mut core, http, _) = signed_in();
    core.handle(Cmd::Play { context: Some("spotify:playlist:pl1".into()), uris: Vec::new(), from: Some("spotify:track:t2".into()) });
    let (url, body) = last_change(&http, "/me/player/play");
    assert!(url.ends_with("/me/player/play?device_id=dev-1"), "{url}");
    assert_eq!(body.unwrap(), json!({ "context_uri": "spotify:playlist:pl1", "offset": { "uri": "spotify:track:t2" } }));
    // Liked songs have no context: the tracks themselves are sent.
    core.handle(Cmd::Play { context: None, uris: vec!["spotify:track:a".into(), "spotify:track:b".into()], from: None });
    assert_eq!(last_change(&http, "/me/player/play").1.unwrap(), json!({ "uris": ["spotify:track:a", "spotify:track:b"] }));
    // Resume sends no body.
    core.handle(Cmd::Resume);
    assert_eq!(last_change(&http, "/me/player/play").1, None);
    assert_eq!(play_body(None, &[], None), None);
}

#[test]
fn the_controls_send_what_spotify_expects_and_the_snapshot_follows_at_once() {
    let (mut core, http, _) = signed_in();
    core.handle(Cmd::Seek(42_000));
    assert!(last_change(&http, "/me/player/seek").0.ends_with("/me/player/seek?position_ms=42000"));
    core.handle(Cmd::Volume(130));
    assert!(last_change(&http, "/me/player/volume").0.ends_with("volume_percent=100"));
    assert_eq!(core.snap.player.as_ref().unwrap().device.as_ref().unwrap().volume, Some(100));
    core.handle(Cmd::Shuffle(true));
    assert!(last_change(&http, "/me/player/shuffle").0.ends_with("shuffle?state=true"));
    assert!(core.snap.player.as_ref().unwrap().shuffle);
    core.handle(Cmd::Repeat(Repeat::Context));
    assert!(last_change(&http, "/me/player/repeat").0.ends_with("repeat?state=context"));
    core.handle(Cmd::Pause);
    assert!(!core.snap.player.as_ref().unwrap().playing);
    core.handle(Cmd::Transfer("dev-2".into()));
    let (url, body) = last_change(&http, "/me/player");
    assert!(url.ends_with("/me/player"), "{url}");
    assert_eq!(body.unwrap()["device_ids"], json!(["dev-2"]));
    assert_eq!(core.snap.chosen_device, "dev-2");
    assert_eq!(core.snap.device_to_play_on().as_deref(), Some("dev-2"));
    assert_eq!(Repeat::Off.next().next().next(), Repeat::Off);
}

#[test]
fn commands_before_signing_in_are_dropped() {
    let http = Arc::new(FakeHttp::default());
    let mut core = core_with(&http, &Arc::new(MemorySecrets::default()));
    core.handle(Cmd::Next);
    core.handle(Cmd::Tracks { key: "x".into(), offset: 0 });
    assert!(http.asked().is_empty());
}

#[test]
fn a_cover_is_fetched_without_a_token_and_made_small() {
    let (mut core, http, _) = signed_in();
    let url = "https://i.scdn.co/image/big";
    core.handle(Cmd::Cover(url.into()));
    let cover = &core.snap.covers[url];
    assert_eq!(cover.size, [64, 64]);
    assert_eq!(cover.rgba.len(), 64 * 64 * 4);
    let sent = http.log.lock().unwrap().iter().find(|r| r.url == url).cloned().unwrap();
    assert!(sent.headers.is_empty(), "the image server gets no token");
    // One that can't be had is kept as nothing, so it isn't asked for again.
    core.handle(Cmd::Cover("https://example.invalid/none".into()));
    assert_eq!(core.snap.covers["https://example.invalid/none"].size, [0, 0]);
    let wide = demo_png(300);
    let decoded = crate::geo_tiles::decode_tile(&wide).unwrap();
    assert_eq!((decoded.0, decoded.1), (300, 300));
    assert_eq!(shrink([300, 300], &decoded.2).size, [160, 160]);
}

#[test]
fn signing_out_forgets_everything_including_the_stored_token() {
    let (mut core, _, secrets) = signed_in();
    core.handle(Cmd::SignOut);
    assert_eq!(core.snap.account, Account::SignedOut);
    assert!(core.snap.playlists.is_empty() && core.snap.player.is_none());
    assert_eq!(secrets.get(), None);
    assert!(!core.client.has_refresh());
}

// ---------- What is kept, and the Audioscape ----------

#[test]
fn what_is_kept_beside_the_settings_round_trips_and_forgets_what_has_gone() {
    let mut saved = Saved { client_id: "abc".into(), open: true, ..Saved::default() };
    saved.scapes.insert("Chill".into(), Chosen { uri: "spotify:playlist:p".into(), name: "Chill mix".into() });
    saved.scapes.insert("Gone".into(), Chosen::default());
    assert_eq!(Saved::from_text(&saved.to_text()), saved);
    assert!(saved.prune(&["Chill".to_string()]));
    assert_eq!(saved.scapes.keys().collect::<Vec<_>>(), ["Chill"]);
    saved.renamed("Chill", "Calm");
    assert_eq!(saved.scapes.keys().collect::<Vec<_>>(), ["Calm"]);
    assert_eq!(Saved::from_text("not json at all"), Saved::default());
    assert_eq!(Saved::from_text(r#"{"client_id":"x","a_later_field":1}"#).client_id, "x");
    // No secret is in what's written.
    assert!(!saved.to_text().contains("refresh"));
}

#[test]
fn the_audioscape_playlist_starts_when_quiet_pauses_for_a_sound_and_carries_on() {
    let mut rule = Scape::default();
    let uri = "spotify:playlist:p";
    assert_eq!(rule.tick(None, false), None);
    // Not started over a sound of Limoniter's own.
    assert_eq!(rule.tick(Some(uri), true), None);
    assert!(!rule.active());
    assert_eq!(rule.tick(Some(uri), false), Some(Do::Start(uri.into())));
    assert!(rule.active());
    assert_eq!(rule.tick(Some(uri), false), None);
    assert_eq!(rule.tick(Some(uri), true), Some(Do::Pause));
    assert_eq!(rule.tick(Some(uri), true), None);
    assert_eq!(rule.tick(Some(uri), false), Some(Do::Resume));
    // Turned off: paused. Turned off while already paused for a sound: nothing more to pause.
    assert_eq!(rule.tick(None, false), Some(Do::Pause));
    assert!(!rule.active());
    rule.tick(Some(uri), false);
    rule.tick(Some(uri), true);
    assert_eq!(rule.tick(None, true), None);
    // Another playlist replaces it.
    rule.tick(Some(uri), false);
    assert_eq!(rule.tick(Some("spotify:playlist:q"), false), Some(Do::Start("spotify:playlist:q".into())));
}
