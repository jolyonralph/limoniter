//! The courtesy's rules, the choice of player and the polling thread, with a fake backend: no D-Bus, no Windows, no
//! sound device.

use super::*;
use std::sync::mpsc::channel;

fn track(title: &str, playing: bool) -> Track {
    Track { app: "Spotify".into(), title: title.into(), artist: "Artist".into(), playing, ..Track::default() }
}

fn later(t: Instant, ms: u64) -> Instant {
    t + Duration::from_millis(ms)
}

#[test]
fn it_pauses_only_what_was_playing() {
    let t = Instant::now();
    let mut c = Courtesy::default();
    assert_eq!(c.tick(t, true, true, Some(&track("A", false))), None, "already paused: nothing to do");
    assert!(!c.holding());
    let mut c = Courtesy::default();
    assert_eq!(c.tick(t, true, true, None), None, "nothing open: nothing to do");
    let mut c = Courtesy::default();
    assert_eq!(c.tick(t, true, true, Some(&track("A", true))), Some(Command::Pause));
    assert_eq!(c.tick(later(t, 50), true, true, Some(&track("A", true))), None, "asked once, not every frame");
}

#[test]
fn it_resumes_what_it_paused_and_that_is_still_paused() {
    let t = Instant::now();
    let mut c = Courtesy::default();
    assert_eq!(c.tick(t, true, true, Some(&track("A", true))), Some(Command::Pause));
    assert_eq!(c.tick(later(t, 600), true, true, Some(&track("A", false))), None, "paused, and Limoniter still sounds");
    assert_eq!(c.tick(later(t, 5000), true, false, Some(&track("A", false))), Some(Command::Play));
    assert!(!c.holding());
    assert_eq!(c.tick(later(t, 5500), true, false, Some(&track("A", false))), None, "only once");
}

#[test]
fn a_short_sound_waits_for_the_session_to_say_it_paused() {
    let t = Instant::now();
    let mut c = Courtesy::default();
    assert_eq!(c.tick(t, true, true, Some(&track("A", true))), Some(Command::Pause));
    // Silent again at once, but the session still says playing, a moment after the command.
    assert_eq!(c.tick(later(t, 100), true, false, Some(&track("A", true))), None);
    assert!(c.holding(), "kept: it may not have heard the command yet");
    assert_eq!(c.tick(later(t, 700), true, false, Some(&track("A", false))), Some(Command::Play));
}

#[test]
fn it_does_not_resume_when_the_person_has_changed_it() {
    let t = Instant::now();
    // They pressed play themselves.
    let mut c = Courtesy::default();
    c.tick(t, true, true, Some(&track("A", true)));
    assert_eq!(c.tick(later(t, 3000), true, true, Some(&track("A", true))), None);
    assert!(!c.holding());
    assert_eq!(c.tick(later(t, 3500), true, false, Some(&track("A", true))), None);
    // They chose another track.
    let mut c = Courtesy::default();
    c.tick(t, true, true, Some(&track("A", true)));
    assert_eq!(c.tick(later(t, 3000), true, true, Some(&track("B", false))), None);
    assert_eq!(c.tick(later(t, 4000), true, false, Some(&track("B", false))), None);
    // They closed it.
    let mut c = Courtesy::default();
    c.tick(t, true, true, Some(&track("A", true)));
    assert_eq!(c.tick(later(t, 3000), true, false, None), None);
    assert!(!c.holding());
}

#[test]
fn it_does_nothing_when_the_setting_is_off_and_forgets_what_it_held() {
    let t = Instant::now();
    let mut c = Courtesy::default();
    assert_eq!(c.tick(t, false, true, Some(&track("A", true))), None);
    let mut c = Courtesy::default();
    c.tick(t, true, true, Some(&track("A", true)));
    assert_eq!(c.tick(later(t, 3000), false, false, Some(&track("A", false))), None, "turned off meanwhile: no resume");
    assert!(!c.holding());
}

#[test]
fn a_sound_already_going_when_music_starts_does_not_pause_it() {
    let t = Instant::now();
    let mut c = Courtesy::default();
    assert_eq!(c.tick(t, true, true, None), None);
    // The other program starts playing during Limoniter's sound: the person's choice, left alone.
    assert_eq!(c.tick(later(t, 500), true, true, Some(&track("A", true))), None);
}

#[test]
fn spotify_is_picked_among_several_players_then_one_playing() {
    let players = |v: &[(&str, bool)]| v.iter().map(|(n, p)| (n.to_string(), *p)).collect::<Vec<_>>();
    assert_eq!(pick_player(&players(&[("vlc", true), ("spotify", false)])), Some(1), "Spotify even paused");
    assert_eq!(pick_player(&players(&[("firefox.instance123", false), ("vlc", true)])), Some(1));
    assert_eq!(pick_player(&players(&[("firefox.instance123", false), ("vlc", false)])), Some(0));
    assert_eq!(pick_player(&players(&[("Spotify", false)])), Some(0));
    assert_eq!(pick_player(&[]), None);
}

#[test]
fn the_title_line_and_times_read_well() {
    let mut t = track("Song", true);
    assert_eq!(t.line(), "Song \u{B7} Artist");
    t.artist.clear();
    assert_eq!(t.line(), "Song");
    assert_eq!(clock(Duration::from_secs(83)), "1:23");
    assert_eq!(clock(Duration::from_secs(3723)), "1:02:03");
    assert_eq!(friendly_app("SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify"), "Spotify");
    assert_eq!(friendly_app("chrome.exe"), "Chrome");
}

/// A backend with a track that can be changed from the test, and a record of the commands it was sent.
struct Fake {
    state: Arc<Mutex<Option<Track>>>,
    sent: Sender<Command>,
}

impl Backend for Fake {
    fn poll(&mut self) -> Option<Track> {
        self.state.lock().unwrap().clone()
    }

    fn send(&mut self, command: Command) {
        if let Some(t) = self.state.lock().unwrap().as_mut() {
            match command {
                Command::Play => t.playing = true,
                Command::Pause => t.playing = false,
                _ => {}
            }
        }
        let _ = self.sent.send(command);
    }
}

fn wait_for(what: &str, mut done: impl FnMut() -> bool) {
    let until = Instant::now() + Duration::from_secs(5);
    while !done() {
        assert!(Instant::now() < until, "waited for {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn the_polling_thread_shows_the_fakes_track_takes_commands_and_wakes_the_window() {
    let state = Arc::new(Mutex::new(None));
    let (sent, commands) = channel();
    let (woken, wakes) = channel();
    let backend = Fake { state: Arc::clone(&state), sent };
    let np = NowPlaying::start(move || Box::new(backend), move || {
            let _ = woken.send(());
        }, Duration::from_millis(10));
    assert!(np.is_running());
    assert!(np.current().is_none(), "no session, nothing shown");
    *state.lock().unwrap() = Some(track("Hello", true));
    wait_for("the track", || np.current().is_some());
    assert_eq!(np.current().unwrap().title, "Hello");
    // The thread shows the track and then wakes the window: wait for the wake rather than catch it between the two.
    assert!(wakes.recv_timeout(Duration::from_secs(5)).is_ok(), "the window is woken when the track appears");
    np.send(Command::Pause);
    assert_eq!(commands.recv_timeout(Duration::from_secs(5)), Ok(Command::Pause));
    wait_for("the pause to show", || np.current().is_some_and(|t| !t.playing));
    *state.lock().unwrap() = None;
    wait_for("the session to go", || np.current().is_none());
}

#[test]
fn an_idle_one_shows_nothing_and_ignores_commands() {
    let np = NowPlaying::idle();
    np.send(Command::Next);
    assert!(!np.is_running() && np.current().is_none());
}

#[test]
fn a_cover_is_made_small() {
    let mut rgba = Vec::new();
    for y in 0..256usize {
        for x in 0..128usize {
            rgba.extend_from_slice(&[x as u8, y as u8, 7, 255]);
        }
    }
    let Art::Pixels([w, h], pixels) = shrink([128, 256], &rgba) else { panic!("pixels") };
    assert_eq!((w, h), (32, 64));
    assert_eq!(pixels.len(), w * h * 4);
}
