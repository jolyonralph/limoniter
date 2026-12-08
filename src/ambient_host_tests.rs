use super::super::tests::input;
use super::*;
use sha2::{Digest, Sha256};

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("limoniter-ambient-host-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A list of tracks whose "web addresses" are local files.
fn tracks_in(dir: &std::path::Path, files: &[(&str, &[u8], &str)]) -> Vec<Track> {
    files
        .iter()
        .map(|(name, bytes, style)| {
            let source = dir.join(format!("source-{name}"));
            std::fs::write(&source, bytes).unwrap();
            Track { file: name.to_string(), url: source.to_string_lossy().into_owned(), name: format!("Track {name}"), style: style.to_string(), seconds: 90, bytes: bytes.len() as u64, sha256: Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect(), licence: "CC0".into(), credit: "Made with Suno".into() }
        })
        .collect()
}

fn wait(state: &mut AmbientBox) {
    let began = std::time::Instant::now();
    while state.busy() {
        assert!(began.elapsed() < std::time::Duration::from_secs(10), "the download never finished");
        std::thread::sleep(std::time::Duration::from_millis(10));
        state.poll();
    }
}

#[test]
fn with_no_list_address_it_says_the_tracks_arent_published() {
    assert_eq!(list_address_from("", None), None);
    assert_eq!(list_address_from("https://x/list.json", None).as_deref(), Some("https://x/list.json"));
    assert_eq!(list_address_from("https://x/list.json", Some("/mine.json".into())).as_deref(), Some("/mine.json"), "a list of your own is tried first");
    assert_eq!(list_address_from("", Some("  ".into())), None);
    let ctx = Context::default();
    let mut state = AmbientBox::new(None, None);
    let mut shown = String::new();
    ctx.run_ui(input(Vec::new()), |ui| {
        let _ = show(ui.ctx(), &mut state, true);
    }).textures_delta.clear();
    if let Listing::Failed(why) = &state.listing {
        shown.clone_from(why);
    }
    assert!(shown.contains("aren't published yet"), "{shown}");
}

#[test]
fn the_list_is_fetched_from_a_local_file_on_a_thread() {
    let dir = temp("list");
    let tracks = tracks_in(&dir, &[("a.ogg", b"aaa", "Rain")]);
    let json = format!(r#"{{"version":1,"tracks":[{{"file":"a.ogg","url":"{}","name":"A","style":"Rain","seconds":1,"bytes":3,"sha256":"{}","licence":"CC0","credit":"c"}}]}}"#, tracks[0].url.replace('\\', "/"), tracks[0].sha256);
    std::fs::write(dir.join("sounds.json"), json).unwrap();
    let mut state = AmbientBox::new(Some(dir.join("sounds.json").to_string_lossy().into_owned()), Some(dir.join("sounds")));
    let began = std::time::Instant::now();
    while matches!(state.listing, Listing::Loading(_)) {
        assert!(began.elapsed() < std::time::Duration::from_secs(10));
        std::thread::sleep(std::time::Duration::from_millis(10));
        state.poll();
    }
    assert!(matches!(&state.listing, Listing::Ready(t) if t.len() == 1));
}

#[test]
fn ticked_tracks_download_to_the_sounds_folder_and_then_add_to_a_theme() {
    let dir = temp("get");
    let sounds = dir.join("sounds");
    let tracks = tracks_in(&dir, &[("one.ogg", b"first track", "Rain"), ("two.ogg", b"second track", "Space")]);
    let mut state = AmbientBox::with_tracks(tracks, Some(sounds.clone()));
    assert!(state.ticked_files().is_empty());
    state.tick_all();
    assert!(state.ticked_files().is_empty(), "nothing's downloaded yet, so there's nothing to add");
    state.download(vec![0, 1], false);
    assert!(state.busy());
    wait(&mut state);
    assert_eq!(std::fs::read(sounds.join("one.ogg")).unwrap(), b"first track");
    assert_eq!(state.ticked_files(), [sounds.join("one.ogg"), sounds.join("two.ogg")]);
    // Drawn, it shows them, marked as downloaded, and Add to this theme hands them over.
    let ctx = Context::default();
    let mut outcome = Outcome::default();
    ctx.run_ui(input(Vec::new()), |ui| outcome = show(ui.ctx(), &mut state, true)).textures_delta.clear();
    assert!(outcome.add.is_empty() && !outcome.close, "nothing is added until it's asked for");
}

#[test]
fn a_track_whose_checksum_differs_is_refused_and_the_box_says_so() {
    let dir = temp("refuse");
    let sounds = dir.join("sounds");
    let mut tracks = tracks_in(&dir, &[("one.ogg", b"first track", "Rain")]);
    tracks[0].sha256 = "0".repeat(64);
    let mut state = AmbientBox::with_tracks(tracks, Some(sounds.clone()));
    state.download(vec![0], false);
    wait(&mut state);
    assert!(!sounds.join("one.ogg").exists(), "refused, so not kept");
    assert!(state.problems[&0].contains("checksum"), "{:?}", state.problems);
}

#[test]
fn stop_ends_the_download_and_keeps_nothing_half_done() {
    let dir = temp("stop");
    let sounds = dir.join("sounds");
    let big = vec![1u8; 4_000_000];
    let tracks = tracks_in(&dir, &[("one.ogg", &big, "Rain"), ("two.ogg", &big, "Rain")]);
    let mut state = AmbientBox::with_tracks(tracks, Some(sounds.clone()));
    state.download(vec![0, 1], false);
    state.stop();
    wait(&mut state);
    let left: Vec<String> = std::fs::read_dir(&sounds).map(|d| d.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.ends_with(".part")).collect()).unwrap_or_default();
    assert!(left.is_empty(), "no half-file: {left:?}");
}

#[test]
fn a_preview_downloads_the_track_and_leaves_it_to_be_opened() {
    let dir = temp("preview");
    let tracks = tracks_in(&dir, &[("one.ogg", b"first track", "Rain")]);
    let mut state = AmbientBox::with_tracks(tracks, Some(dir.join("sounds")));
    state.download(vec![0], true);
    wait(&mut state);
    assert_eq!(state.open, Some(dir.join("sounds").join("one.ogg")));
}

#[test]
fn an_audioscape_is_made_of_each_style_among_the_ticked_downloaded_tracks() {
    let dir = temp("styles");
    let tracks = tracks_in(&dir, &[("rain1.ogg", b"r1", "Rain"), ("wind.ogg", b"w", "Wind"), ("rain2.ogg", b"r2", "Rain"), ("skipped.ogg", b"s", "Fire")]);
    let mut state = AmbientBox::with_tracks(tracks, Some(dir.join("sounds")));
    state.tick_all();
    state.ticked.remove(&3);
    state.download(vec![0, 1, 2], false);
    wait(&mut state);
    let groups = state.ticked_files_by_style();
    let names: Vec<(&str, usize)> = groups.iter().map(|(s, f)| (s.as_str(), f.len())).collect();
    assert_eq!(names, [("Rain", 2), ("Wind", 1)], "only the ticked styles, with their downloaded tracks");
    let mut all = crate::theme_music::Audioscapes::default();
    assert_eq!(all.add_by_style(&groups), 2);
    assert_eq!(all.get("Rain").unwrap().files.len(), 2);
    assert!(all.links.is_empty(), "none is linked to a theme");
    // Again: they're extended, not made twice.
    assert_eq!(all.add_by_style(&groups), 2);
    assert_eq!(all.list.len(), 2);
    assert_eq!(all.get("Rain").unwrap().files.len(), 2, "tracks already in are not added twice");
    // The button hands them over.
    let ctx = Context::default();
    let mut got = Vec::new();
    ctx.run_ui(input(Vec::new()), |ui| {
        got = show(ui.ctx(), &mut state, true).add_by_style;
    }).textures_delta.clear();
    assert!(got.is_empty(), "nothing is handed over until the button is pressed");
}

#[test]
fn adding_ambient_tracks_makes_an_audioscape_for_a_theme_that_has_none() {
    let dir = temp("add-link");
    let file = dir.join("a.ogg");
    std::fs::write(&file, b"x").unwrap();
    let mut all = crate::theme_music::Audioscapes::default();
    assert_eq!(all.add_files_for("Calm", std::slice::from_ref(&file)), 1);
    assert_eq!(all.linked("Calm"), Some("Calm"));
    assert_eq!(all.get("Calm").unwrap().files.len(), 1);
    let other = dir.join("b.ogg");
    std::fs::write(&other, b"y").unwrap();
    assert_eq!(all.add_files_for("Calm", &[other]), 1);
    assert_eq!(all.list.len(), 1, "the linked one is added to");
}

#[test]
fn a_preview_of_a_track_already_here_plays_it_at_once_without_downloading() {
    let dir = temp("preview-here");
    let sounds = dir.join("sounds");
    let tracks = tracks_in(&dir, &[("one.ogg", b"first track", "Rain")]);
    std::fs::create_dir_all(&sounds).unwrap();
    std::fs::write(sounds.join("one.ogg"), b"first track").unwrap();
    let mut state = AmbientBox::with_tracks(tracks, Some(sounds.clone()));
    state.download(vec![0], true);
    assert!(!state.busy(), "nothing to fetch");
    assert_eq!(state.open, Some(sounds.join("one.ogg")));
}
