use super::*;
use crate::ffmpeg::tests::{Folder, counting, here, make};
use std::time::Duration;

/// An FFmpeg that can make all of these.
fn able(encoders: &[&str]) -> Abilities {
    Abilities { encoders: encoders.iter().map(|e| (*e).to_string()).collect(), ..Abilities::default() }
}

const FULL: [&str; 6] = ["libx264", "aac", "libvpx-vp9", "libopus", "libsvtav1", "libaom-av1"];

fn info(codec: &str, sound: &str) -> Info {
    let json = serde_json::json!({
        "streams": [
            {"index": 0, "codec_type": "video", "codec_name": codec, "width": 1920, "height": 1080, "pix_fmt": "yuv420p", "avg_frame_rate": "30/1", "r_frame_rate": "30/1"},
            {"index": 1, "codec_type": "audio", "codec_name": sound, "sample_rate": "48000", "channels": 2}
        ],
        "format": {"duration": "60"}
    });
    ffmpeg::read_probe(&json)
}

fn planned(info: &Info, choices: &Choices) -> (Plan, String) {
    let plan = plan(Path::new("/v/-a.mp4"), info, choices, &able(&FULL), true, 0.0).unwrap();
    let text = plan.args.iter().map(|a| a.to_string_lossy().into_owned()).collect::<Vec<_>>().join(" ");
    (plan, text)
}

#[test]
fn what_fits_is_copied_and_the_rest_made_to_play_everywhere() {
    let copied = (Track::Copied, Track::Copied);
    for (codec, sound, to, wanted) in [
        ("h264", "aac", To::Mp4, copied.clone()),
        ("vp9", "opus", To::WebM, copied.clone()),
        ("av1", "vorbis", To::WebM, copied),
        ("h264", "aac", To::WebM, (Track::Made("VP9"), Track::Made("Opus"))),
        ("vp9", "opus", To::Mp4, (Track::Made("H.264"), Track::Made("AAC"))),
        ("h264", "opus", To::Mp4, (Track::Copied, Track::Made("AAC"))),
        ("hevc", "aac", To::Mp4, (Track::Made("H.264"), Track::Copied)),
    ] {
        let (plan, _) = planned(&info(codec, sound), &Choices::quick(to));
        assert_eq!((plan.picture, plan.sound), wanted, "{codec} and {sound} to {to:?}");
    }
    let (_, text) = planned(&info("vp9", "opus"), &Choices::quick(To::Mp4));
    assert!(text.contains("-c:v libx264") && text.contains("format=yuv420p") && text.contains("+faststart") && text.contains("-protocol_whitelist file,pipe") && text.contains("-i file:"), "{text}");
    // A change that can't be made to a copy makes it again: a start, a size, a turn, a depth few players know.
    let h264 = info("h264", "aac");
    let start = Choices { start: Some(2.0), end: Some(5.0), ..Choices::quick(To::Mp4) };
    let (plan, text) = planned(&h264, &start);
    assert_eq!((plan.picture, plan.sound, plan.seconds), (Track::Made("H.264"), Track::Made("AAC"), 3.0));
    assert!(text.contains("-ss 2.000000 -t 3.000000") && text.find("-ss") < text.find("-i "), "{text}");
    assert_eq!(planned(&h264, &Choices { side: Some(720), ..Choices::quick(To::Mp4) }).0.picture, Track::Made("H.264"));
    assert_eq!(planned(&h264, &Choices { side: Some(1080), ..Choices::quick(To::Mp4) }).0.picture, Track::Copied, "it's no bigger already");
    let mut deep = h264.clone();
    deep.picture.as_mut().unwrap().format = "yuv420p10le".into();
    assert_eq!(planned(&deep, &Choices::quick(To::Mp4)).0.picture, Track::Made("H.264"));
    let mut turned = info("vp9", "opus");
    turned.picture.as_mut().unwrap().rotation = 90;
    assert_eq!(planned(&turned, &Choices::quick(To::WebM)).0.picture, Track::Made("VP9"));
    // Without its sound.
    let (plan, text) = planned(&h264, &Choices { sound: false, ..Choices::quick(To::Mp4) });
    assert!(plan.sound == Track::None && !text.contains("0:1"));
}

#[test]
fn choices_that_cant_be_met_say_why() {
    let video = info("h264", "aac");
    let no = |choices: Choices, abilities: &Abilities| plan(Path::new("/v/a.mp4"), &video, &choices, abilities, true, 0.0).unwrap_err();
    assert!(no(Choices { start: Some(70.0), ..Choices::quick(To::WebM) }, &able(&FULL)).contains("1:00.00 long"));
    assert!(no(Choices { start: Some(5.0), end: Some(4.0), ..Choices::quick(To::WebM) }, &able(&FULL)).contains("ends before"));
    assert!(no(Choices::quick(To::WebM), &able(&["libx264"])).contains("can't make VP9"));
    let mut quiet = video.clone();
    quiet.picture = None;
    assert!(plan(Path::new("/v/a.mp4"), &quiet, &Choices { sound: false, ..Choices::quick(To::Mp4) }, &able(&FULL), true, 0.0).is_err());
    // The older SVT-AV1 is told its quality another way.
    let (_, text) = planned(&video, &Choices { av1: true, ..Choices::quick(To::WebM) });
    assert!(text.contains("libsvtav1") && text.contains("-qp 35"), "{text}");
}

#[test]
fn sizes_are_even_square_and_never_made_larger() {
    let mut p = info("vp9", "opus").picture.unwrap();
    assert_eq!(new_size(&p, None), None);
    assert_eq!(new_size(&p, Some(2160)), None);
    assert_eq!(new_size(&p, Some(720)), Some((1280, 720)));
    p.rotation = 90;
    assert_eq!(new_size(&p, Some(720)), Some((720, 1280)), "the short side, whichever way it's held");
    (p.width, p.height, p.rotation) = (101, 51, 0);
    assert_eq!(new_size(&p, None), Some((102, 52)));
    (p.width, p.height, p.pixel) = (720, 576, (16, 15));
    assert_eq!(new_size(&p, None), Some((768, 576)));
}

#[test]
fn names_are_free_ones() {
    let folder = Folder::new("names");
    assert_eq!(free_name(&folder.0, "clip", "webm"), folder.0.join("clip.webm"));
    std::fs::write(folder.0.join("clip.webm"), "mine").unwrap();
    let part = Part::new(&folder.0, "clip").unwrap();
    std::fs::write(&part.0, "new").unwrap();
    assert_eq!(part.keep("clip", "webm").unwrap(), folder.0.join("clip-2.webm"));
    assert_eq!(std::fs::read(folder.0.join("clip.webm")).unwrap(), b"mine");
    assert_eq!(std::fs::read_dir(&folder.0).unwrap().count(), 2);
    drop(Part::new(&folder.0, "clip").unwrap());
    assert_eq!(std::fs::read_dir(&folder.0).unwrap().count(), 2, "nothing's left of one that isn't kept");
}

/// Whether this FFmpeg can do the real thing.
fn ready(tools: &Tools, needs: &[&str]) -> bool {
    let abilities = ffmpeg::abilities(tools);
    let all = needs.iter().all(|n| abilities.encoders.contains(*n));
    if !all {
        eprintln!("SKIPPED: this FFmpeg can't make {needs:?}");
    }
    all
}

fn done(tools: &Tools, path: &Path, choices: &Choices) -> (Made, Info) {
    let reached = std::cell::Cell::new(0.0);
    let made = convert(tools, path, choices, &Guard::new(), &|share| reached.set(share)).unwrap();
    assert!(reached.get() > 0.5, "it told how far it was");
    let info = ffmpeg::probe(tools, &made.path).unwrap();
    (made, info)
}

#[test]
fn an_mp4_becomes_a_webm_and_comes_back() {
    let Some(tools) = here() else { return };
    if !ready(&tools, &["libx264", "libvpx-vp9", "libopus"]) {
        return;
    }
    let folder = Folder::new("convert");
    let path = make(&tools, &folder, "-clip.mp4", &format!("{} -f lavfi -i sine=d=3 -c:v libx264 -c:a aac", counting("64x48", 10, 3.0)));
    let original = std::fs::read(&path).unwrap();
    let (made, webm) = done(&tools, &path, &Choices::quick(To::WebM));
    assert_eq!(made.path, folder.0.join("-clip.webm"));
    assert_eq!((webm.picture.as_ref().unwrap().codec.as_str(), webm.sound.as_ref().unwrap().codec.as_str()), ("vp9", "opus"));
    assert!((webm.seconds - 3.0).abs() < 0.2, "{}", webm.seconds);
    let (back, mp4) = done(&tools, &made.path, &Choices::quick(To::Mp4));
    assert_eq!(back.path, folder.0.join("-clip-2.mp4"), "never over the original");
    assert_eq!((mp4.picture.as_ref().unwrap().codec.as_str(), mp4.picture.as_ref().unwrap().format.as_str(), mp4.sound.as_ref().unwrap().codec.as_str()), ("h264", "yuv420p", "aac"));
    // Fast start: the table of contents comes before the pictures.
    let bytes = std::fs::read(&back.path).unwrap();
    let find = |what: &[u8]| bytes.windows(4).position(|w| w == what).unwrap();
    assert!(find(b"moov") < find(b"mdat"));
    assert_eq!(std::fs::read(&path).unwrap(), original);
    assert_eq!(std::fs::read_dir(&folder.0).unwrap().count(), 3, "and nothing else is left");
    // A Matroska of the same streams goes over without being made again.
    let mkv = make(&tools, &folder, "box.mkv", &format!("-i {} -c copy", ffmpeg::file_argument(&path).to_string_lossy()));
    let (made, _) = done(&tools, &mkv, &Choices::quick(To::Mp4));
    assert!(made.words.contains("nothing was lost"), "{}", made.words);
    // A part, smaller, with no sound.
    let (_, part) = done(&tools, &path, &Choices { start: Some(1.0), end: Some(2.0), side: Some(24), sound: false, ..Choices::quick(To::WebM) });
    assert!((part.seconds - 1.0).abs() < 0.15 && part.sound.is_none() && part.picture.unwrap().shown_size() == (32, 24), "{}", part.seconds);
}

#[test]
fn turned_uneven_see_through_and_hdr_videos_convert_as_they_look() {
    let Some(tools) = here() else { return };
    if !ready(&tools, &["libx264", "libvpx-vp9"]) {
        return;
    }
    let folder = Folder::new("looks");
    let first = |path: &Path| -> Vec<[u8; 4]> {
        // Its first frame as FFmpeg itself shows it.
        let out = ffmpeg::command(&tools).args(["-loglevel", "error"]).args(ffmpeg::input(path)).args(["-frames:v", "1", "-f", "rawvideo", "-pix_fmt", "rgba", "pipe:1"]).output().unwrap();
        out.stdout.as_chunks::<4>().0.to_vec()
    };
    let flat = make(&tools, &folder, "flat.mp4", "-f lavfi -i color=red:s=32x48:d=1:r=5 -f lavfi -i color=blue:s=32x48:d=1:r=5 -filter_complex [0][1]hstack -c:v libx264 -pix_fmt yuv420p");
    let turned = make(&tools, &folder, "turned.mp4", &format!("-i {} -c copy -metadata:s:v:0 rotate=90", flat.display()));
    let (made, info) = done(&tools, &turned, &Choices::quick(To::WebM));
    let p = info.picture.unwrap();
    assert_eq!((p.shown_size(), p.rotation), ((48, 64), 0), "upright for good");
    let pixels = first(&made.path);
    assert!(pixels[8 * 48 + 24][2] > 200 && pixels[56 * 48 + 24][0] > 200);
    // Frames that don't come evenly keep their times.
    let uneven = make(&tools, &folder, "uneven.webm", &format!("{},setpts='if(lt(N,5),N*0.1,3+N*0.1)/TB' -vsync vfr -c:v libvpx", counting("64x48", 10, 1.0)));
    let (made, info) = done(&tools, &uneven, &Choices::quick(To::Mp4));
    let out = crate::platform::command(&tools.ffprobe).args(["-v", "error", "-show_entries", "frame=pkt_pts_time,pts_time", "-of", "csv=p=0"]).arg(ffmpeg::file_argument(&made.path)).output().unwrap();
    let times: Vec<f64> = String::from_utf8_lossy(&out.stdout).lines().filter_map(|l| l.split(',').next()?.parse().ok()).collect();
    assert!(times.len() == 10 && (times[5] - times[4] - 3.1).abs() < 0.02, "{times:?} in {}", info.seconds);
    // A part that begins while the picture stands still begins with that picture, and its sound is in step.
    let still = make(&tools, &folder, "still.mkv", &format!("{} -f lavfi -i aevalsrc=if(gte(t\\,3)\\,0.5*sin(2764*t)\\,0):s=44100:d=5 -filter_complex [0]setpts='if(lt(N,5),N*0.1,3.5+N*0.1)/TB'[v] -map [v] -map 1 -vsync vfr -c:v libvpx -c:a libvorbis", counting("64x48", 10, 1.0)));
    let (made, info) = done(&tools, &still, &Choices { start: Some(2.0), end: Some(4.6), ..Choices::quick(To::Mp4) });
    let out = crate::platform::command(&tools.ffprobe).args(["-v", "error", "-select_streams", "v", "-show_entries", "packet=pts_time", "-of", "csv=p=0"]).arg(ffmpeg::file_argument(&made.path)).output().unwrap();
    let mut times: Vec<f64> = String::from_utf8_lossy(&out.stdout).lines().filter_map(|l| l.split(',').next()?.parse().ok()).collect();
    times.sort_by(f64::total_cmp);
    assert!(times.len() >= 2 && times[0] < 0.03 && (times[1] - 2.0).abs() < 0.03, "{times:?} in {}", info.seconds);
    assert!((ffmpeg::tests::numbered(first(&made.path)[1000][0]) as i64 - 4).abs() <= 1);
    let sound = ffmpeg::command(&tools).args(["-loglevel", "error"]).args(ffmpeg::input(&made.path)).args(["-vn", "-ac", "1", "-ar", "8000", "-f", "u8", "pipe:1"]).output().unwrap().stdout;
    let begins = sound.iter().position(|v| v.abs_diff(128) > 30).unwrap() as f64 / 8000.0;
    assert!((begins - 1.0).abs() < 0.04, "the sound begins at {begins}");
    // See-through green has black behind it in an MP4, and what's hidden stays hidden.
    let clear = make(&tools, &folder, "clear.webm", "-f lavfi -i color=lime@0.0:s=64x48:d=1:r=5,format=yuva420p -c:v libvpx-vp9 -pix_fmt yuva420p -auto-alt-ref 0");
    if ffmpeg::abilities(&tools).decoders.contains("libvpx-vp9") {
        let (made, _) = done(&tools, &clear, &Choices::quick(To::Mp4));
        assert!(made.words.contains("black"), "{}", made.words);
        assert!(first(&made.path)[1000][..3].iter().all(|v| *v < 12), "{:?}", first(&made.path)[1000]);
    }
    if ready(&tools, &["libx265"]) {
        let level = 64 + (0.58 * 876.0) as u32;
        let hdr = make(&tools, &folder, "hdr.mp4", &format!("-f lavfi -i color=black:s=64x48:d=1:r=5,format=yuv420p10le,geq=lum={level}:cb=512:cr=512 -c:v libx265 -x265-params log-level=none:colorprim=bt2020:transfer=smpte2084:colormatrix=bt2020nc -pix_fmt yuv420p10le"));
        let (made, info) = done(&tools, &hdr, &Choices::quick(To::Mp4));
        assert_eq!(info.picture.unwrap().hdr, None);
        assert!((225..250).contains(&first(&made.path)[1000][0]), "{:?}", first(&made.path)[1000]);
    }
}

#[test]
fn several_go_one_after_another_and_a_cancelled_or_failed_one_leaves_nothing() {
    let Some(tools) = here() else { return };
    if !ready(&tools, &["libvpx-vp9"]) {
        return;
    }
    let folder = Folder::new("queue");
    let long = make(&tools, &folder, "long.mp4", "-f lavfi -i testsrc2=s=1280x720:r=30:d=60 -c:v mpeg4");
    let short = make(&tools, &folder, "short.mp4", &format!("{} -c:v mpeg4", counting("64x48", 10, 1.0)));
    let broken = folder.0.join("broken.mp4");
    std::fs::write(&broken, "not a video").unwrap();
    let ctx = eframe::egui::Context::default();
    let mut queue = Queue::default();
    for path in [&long, &broken, &short] {
        queue.add(&tools, path, &Choices::quick(To::WebM), &ctx);
    }
    let jobs = queue.jobs();
    let wait = |what: &dyn Fn() -> bool| {
        for _ in 0..6000 {
            if what() {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("it never happened: {:?}", jobs.iter().map(|j| j.state()).collect::<Vec<_>>());
    };
    wait(&|| matches!(jobs[0].state(), State::Working(share, _) if share > 0.0));
    assert!(matches!(jobs[2].state(), State::Waiting));
    jobs[0].cancel();
    wait(&|| !queue.working());
    assert!(matches!(jobs[0].state(), State::Cancelled));
    assert!(matches!(jobs[1].state(), State::Failed(why) if why.contains("couldn't read it")));
    assert!(matches!(jobs[2].state(), State::Done(made) if made.path == folder.0.join("short.webm")));
    let mut names: Vec<String> = std::fs::read_dir(&folder.0).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    names.sort();
    assert_eq!(names, ["broken.mp4", "long.mp4", "short.mp4", "short.webm"]);
    // As Limoniter closes, what's at work is stopped and taken away before it goes.
    queue.add(&tools, &long, &Choices::quick(To::WebM), &ctx);
    let job = queue.jobs().pop().unwrap();
    wait(&|| matches!(job.state(), State::Working(share, _) if share > 0.0));
    queue.close();
    assert_eq!(std::fs::read_dir(&folder.0).unwrap().count(), 4);
}
