use super::*;
use crate::autodj::{Choice, Mode};
use crate::audio_out::Dither;

/// A folder for one test's sounds and files, made new and left for the system to tidy.
fn folder(test: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("limoniter-test-data-autodj-export-{test}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A WAV of a tone that lasts `seconds`, with a fade-out of `fade` seconds at its end.
fn tone(dir: &Path, name: &str, hertz: f32, seconds: f64, fade: f64, level: f32) -> String {
    let rate = RATE;
    let frames: Vec<f32> = (0..(seconds * f64::from(rate)) as u32)
        .flat_map(|i| {
            let t = f64::from(i) / f64::from(rate);
            let envelope = if fade > 0.0 && t > seconds - fade { ((seconds - t) / fade) as f32 } else { 1.0 };
            let v = (i as f32 * hertz / rate as f32 * std::f32::consts::TAU).sin() * level * envelope;
            [v, v * 0.8]
        })
        .collect();
    let path = dir.join(name);
    std::fs::write(&path, crate::music_export::wav(&frames, rate)).unwrap();
    path.to_string_lossy().into_owned()
}

/// Three made tracks of different lengths and loudness.
fn three(dir: &Path) -> Vec<String> {
    vec![tone(dir, "a.wav", 220.0, 9.0, 3.0, 0.6), tone(dir, "b.wav", 330.0, 7.0, 0.0, 0.2), tone(dir, "c.wav", 440.0, 6.0, 2.0, 0.4)]
}

fn request(files: Vec<String>, mode: Mode, format: Format, path: PathBuf) -> Request {
    let mut settings = ao::Settings { format, dither: Dither::None, ..ao::Settings::default() };
    settings.fix();
    Request { files, names: HashMap::new(), choice: Choice { mode, ..Choice::default() }, settings, path, cue: true }
}

fn read_wav(bytes: &[u8]) -> Vec<[i16; 2]> {
    assert_eq!(&bytes[..4], b"RIFF");
    bytes[44..].as_chunks::<4>().0.iter().map(|c| [i16::from_le_bytes([c[0], c[1]]), i16::from_le_bytes([c[2], c[3]])]).collect()
}

/// What ffprobe says of a file: its duration, rate and channels; None if there's no ffprobe here.
fn probe(path: &Path) -> Option<(f64, u32, u32)> {
    let out = crate::platform::command("ffprobe").args(["-v", "error", "-show_entries", "stream=sample_rate,channels:format=duration", "-of", "default=nw=1"]).arg(path).output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    let value = |key: &str| text.lines().find_map(|l| l.strip_prefix(key)?.strip_prefix('=')?.trim().parse::<f64>().ok());
    Some((value("duration")?, value("sample_rate")? as u32, value("channels")? as u32))
}

#[test]
fn an_exported_wav_is_the_mix_the_lane_makes_sample_for_sample() {
    let dir = folder("wav");
    let files = three(&dir);
    for mode in [Mode::Smooth, Mode::Radio, Mode::Album] {
        let out = dir.join(format!("{mode:?}.wav"));
        let request = request(files.clone(), mode, Format::Wav, out.clone());
        let shelf = Shelf::new(None);
        let shared = Shared::default();
        let Outcome::Done(done) = run(&request, &crate::theme_audio::real_opener(), &shelf, &shared) else { panic!("not done") };
        assert_eq!(done.path, out);
        // The same mix from the lane's own feeder, each track analysed first as the export does.
        let mut made: Vec<[f32; 2]> = Vec::new();
        let mixed = render_mix(&files, request.choice, &crate::theme_audio::real_opener(), &shelf, RATE, LONGEST, &|| false, &mut |_| {}, &mut |c| made.extend_from_slice(c)).unwrap();
        let wav = read_wav(&std::fs::read(&out).unwrap());
        assert_eq!(wav.len(), made.len(), "{mode:?}");
        let quantised = |x: f32| (x * 32768.0).round().clamp(-32768.0, 32767.0) as i16;
        assert!(wav.iter().zip(&made).all(|(w, m)| w[0] == quantised(m[0]) && w[1] == quantised(m[1])), "{mode:?}");
        assert!((done.seconds - mixed.seconds).abs() < 1e-3);
        // Mixed, not played one after another: the overlap makes it shorter than the three tracks together.
        if mode != Mode::Album {
            assert!(mixed.seconds < 22.0 - 1.0, "{mode:?} {}", mixed.seconds);
        }
        assert!(mixed.seconds > 15.0, "{mode:?} {}", mixed.seconds);
        // And it's under the limiter's ceiling.
        let peak = wav.iter().flat_map(|f| f.iter()).map(|s| s.unsigned_abs()).max().unwrap();
        assert!(f64::from(peak) / 32767.0 <= 1.0, "{peak}");
    }
}

#[test]
fn tracks_not_yet_analysed_are_analysed_first_and_the_file_reads_back() {
    let dir = folder("analyse");
    let files = three(&dir);
    let shelf = Shelf::new(None);
    assert!(files.iter().all(|f| shelf.peek(f).is_none()));
    let shared = Shared::default();
    let out = dir.join("mix.flac");
    let Outcome::Done(done) = run(&request(files.clone(), Mode::Smooth, Format::Flac, out.clone()), &crate::theme_audio::real_opener(), &shelf, &shared) else { panic!("not done") };
    assert!(files.iter().all(|f| shelf.peek(f).is_some()), "each track was analysed");
    assert_eq!(shared.phase(), Phase::Writing);
    assert!(done.bytes > 1000 && done.skipped.is_empty());
    let bytes = std::fs::read(&out).unwrap();
    assert_eq!(&bytes[..4], b"fLaC");
    if let Some((seconds, rate, channels)) = probe(&out) {
        assert_eq!((rate, channels), (44_100, 2));
        assert!((seconds - done.seconds).abs() < 0.05, "{seconds} {}", done.seconds);
    } else {
        eprintln!("ffprobe isn't here: the file wasn't checked by it");
    }
    let mp3 = dir.join("mix.mp3");
    let Outcome::Done(done) = run(&request(files, Mode::Smooth, Format::Mp3, mp3.clone()), &crate::theme_audio::real_opener(), &shelf, &shared) else { panic!("not done") };
    if let Some((seconds, rate, channels)) = probe(&mp3) {
        assert_eq!((rate, channels), (44_100, 2));
        assert!((seconds - done.seconds).abs() < 0.15, "{seconds} {}", done.seconds);
    }
    assert!(std::fs::metadata(&mp3).unwrap().len() > 1000);
}

#[test]
fn the_cue_sheet_says_where_each_track_starts() {
    let dir = folder("cue");
    let files = three(&dir);
    let mut request = request(files.clone(), Mode::Smooth, Format::Wav, dir.join("My mix.wav"));
    request.names = files.iter().enumerate().map(|(i, f)| (f.clone(), (format!("Song {}", i + 1), if i == 1 { String::new() } else { "The \"Band\"".to_string() }))).collect();
    let shelf = Shelf::new(None);
    let Outcome::Done(done) = run(&request, &crate::theme_audio::real_opener(), &shelf, &Shared::default()) else { panic!("not done") };
    assert_eq!(done.cue.as_deref(), Some(dir.join("My mix.cue").as_path()));
    let text = std::fs::read_to_string(dir.join("My mix.cue")).unwrap();
    assert!(text.contains("FILE \"My mix.wav\" WAVE"), "{text}");
    assert_eq!(text.matches("TRACK ").count(), 3);
    assert!(text.contains("TITLE \"Song 2\"") && text.contains("PERFORMER \"The 'Band'\""), "{text}");
    assert_eq!(text.matches("PERFORMER").count(), 2, "no artist, no line");
    // The times are the lane's own starts: the first at 0, the others where the title would change.
    let mut made = Vec::new();
    let mixed = render_mix(&files, request.choice, &crate::theme_audio::real_opener(), &shelf, RATE, LONGEST, &|| false, &mut |_| {}, &mut |c| made.push(c.len())).unwrap();
    let times: Vec<&str> = text.lines().filter_map(|l| l.trim().strip_prefix("INDEX 01 ")).collect();
    assert_eq!(times.len(), 3);
    for (t, (_, at)) in times.iter().zip(&mixed.starts) {
        assert_eq!(*t, cue_time(*at));
    }
    assert_eq!(times[0], "00:00:00");
    // Each next starts before the one before it would have ended on its own, as they're mixed.
    assert!(mixed.starts[1].1 < 9.0 && mixed.starts[2].1 < 9.0 + 7.0, "{:?}", mixed.starts);
    // Without the cue box ticked there's none.
    request.cue = false;
    request.path = dir.join("plain.wav");
    let Outcome::Done(done) = run(&request, &crate::theme_audio::real_opener(), &shelf, &Shared::default()) else { panic!("not done") };
    assert!(done.cue.is_none() && !dir.join("plain.cue").exists());
}

#[test]
fn cue_times_are_in_75ths_of_a_second() {
    assert_eq!(cue_time(0.0), "00:00:00");
    assert_eq!(cue_time(61.5), "01:01:38");
    assert_eq!(cue_time(3599.999), "60:00:00");
    assert_eq!(cue_time(-4.0), "00:00:00");
    let names = HashMap::new();
    let sheet = cue_sheet("x.mp3", Format::Mp3, &[("/a/one.mp3".into(), 0.0), ("/a/two.mp3".into(), 90.0)], &names);
    assert!(sheet.contains("FILE \"x.mp3\" MP3") && sheet.contains("TITLE \"one\"") && sheet.contains("INDEX 01 01:30:00"), "{sheet}");
}

#[test]
fn cancel_stops_it_and_saves_nothing() {
    let dir = folder("cancel");
    let files = three(&dir);
    let out = dir.join("never.wav");
    let shared = Shared::default();
    shared.cancel();
    assert_eq!(run(&request(files.clone(), Mode::Smooth, Format::Wav, out.clone()), &crate::theme_audio::real_opener(), &Shelf::new(None), &shared), Outcome::Cancelled);
    assert!(!out.exists() && !dir.join("never.cue").exists());
    // Cancelled from the window's side while it works on its thread: it ends as cancelled or, if it got there first,
    // done; and when cancelled nothing is left.
    let job = start(request(files, Mode::Smooth, Format::Wav, dir.join("raced.wav")), || {});
    job.shared.cancel();
    let began = std::time::Instant::now();
    let outcome = loop {
        if let Some(o) = job.poll() {
            break o;
        }
        assert!(began.elapsed() < std::time::Duration::from_secs(30), "it never ended");
        std::thread::sleep(std::time::Duration::from_millis(10));
    };
    match outcome {
        Outcome::Cancelled => assert!(!dir.join("raced.wav").exists()),
        Outcome::Done(_) => assert!(dir.join("raced.wav").exists()),
        Outcome::Failed(why) => panic!("{why}"),
    }
}

#[test]
fn a_list_none_of_which_plays_says_so() {
    let dir = folder("missing");
    let out = dir.join("no.wav");
    let missing = vec![dir.join("nothing.wav").to_string_lossy().into_owned(), dir.join("nor.wav").to_string_lossy().into_owned()];
    let Outcome::Failed(why) = run(&request(missing, Mode::Smooth, Format::Wav, out.clone()), &crate::theme_audio::real_opener(), &Shelf::new(None), &Shared::default()) else { panic!("should fail") };
    assert!(why.contains("no sound"), "{why}");
    assert!(!out.exists());
}

#[test]
fn a_track_that_cant_be_opened_is_left_out_and_said() {
    let dir = folder("skip");
    let mut files = three(&dir);
    files.insert(1, dir.join("gone.wav").to_string_lossy().into_owned());
    let out = dir.join("skip.wav");
    let Outcome::Done(done) = run(&request(files.clone(), Mode::Smooth, Format::Wav, out), &crate::theme_audio::real_opener(), &Shelf::new(None), &Shared::default()) else { panic!("not done") };
    assert_eq!(done.skipped, vec![files[1].clone()]);
    assert!(done.seconds > 15.0);
}
