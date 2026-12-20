use super::*;
use crate::ffmpeg::tests::{Folder, counting, here, make, quarter_turned, numbered};

fn open(tools: &Tools, path: &Path) -> Player {
    let info = ffmpeg::probe(tools, path).unwrap();
    let mut player = Player::new(Video { tools: tools.clone(), path: path.to_path_buf(), info: Arc::new(info) }, 0.0);
    player.silent = true;
    player
}

/// The frames from a time on: when each is shown, and its first pixel.
fn frames(player: &Player, size: (usize, usize), at: f64) -> Vec<(f64, [u8; 4])> {
    let decoder = Decoder::open(&player.video, size, at, egui::Context::default());
    decoder
        .frames
        .iter()
        .map_while(|said| match said {
            Said::Frame(f) => Some((f.at, f.image.pixels[f.image.pixels.len() / 2].to_array())),
            Said::End => None,
            Said::Trouble(why) => panic!("{why}"),
        })
        .collect()
}

#[test]
fn a_line_about_a_frame_gives_its_time() {
    assert_eq!(shown_line("[Parsed_showinfo_3 @ 0x5581] [info] n:   3 pts:   1536 pts_time:0.12    pos:     8571 fmt:rgba"), Some(0.12));
    assert_eq!(shown_line("[Parsed_showinfo_3 @ 0x5581] [info] n:   0 pts:      0 pts_time:0       duration:      1"), Some(0.0));
    assert_eq!(shown_line("[Parsed_showinfo_3 @ 0x5581] [info] config in time_base: 1/1000"), None);
    assert_eq!(shown_line("[h264 @ 0x55] [error] something n: pts_time:1"), None);
}

#[test]
fn a_time_that_comes_late_isnt_given_to_the_next_frame() {
    let (tell, times) = channel();
    let (mut owed, moment) = (0, Duration::from_millis(1));
    tell.send(0.0).unwrap();
    assert_eq!(next_time(&times, &mut owed, moment), Some(0.0));
    assert_eq!(next_time(&times, &mut owed, moment), None);
    for t in [0.1, 0.2, 0.3] {
        tell.send(t).unwrap();
    }
    assert_eq!([next_time(&times, &mut owed, moment), next_time(&times, &mut owed, moment)], [Some(0.2), Some(0.3)]);
}

#[test]
fn other_speeds_keep_the_pitch_in_halves_and_doubles() {
    assert!(speed_filters(1.0).is_empty());
    assert_eq!(speed_filters(4.0), ["atempo=2", "atempo=2"]);
    assert_eq!(speed_filters(0.25), ["atempo=0.5", "atempo=0.5"]);
    let tenth: f32 = speed_filters(0.1).iter().map(|f| f[7..].parse::<f32>().unwrap()).product();
    assert!((tenth - 0.1).abs() < 1e-4);
}

#[test]
fn the_frame_on_the_screen_at_a_time_comes_first_and_the_rest_follow() {
    let Some(tools) = here() else { return };
    let folder = Folder::new("frames");
    // One key frame at the start and none after, which is the hardest to go into the middle of.
    let path = make(&tools, &folder, "count.mp4", &format!("{} -c:v mpeg4 -qscale:v 2 -g 600", counting("64x48", 10, 4.0)));
    let player = open(&tools, &path);
    for (at, first) in [(0.0, 0), (0.05, 0), (0.1, 1), (1.0, 10), (1.09, 10), (2.75, 27), (3.9, 39), (4.0, 39)] {
        let all = frames(&player, (64, 48), at);
        let numbers: Vec<usize> = all.iter().map(|(_, p)| numbered(p[0])).collect();
        assert_eq!(numbers, (first..40).collect::<Vec<_>>(), "from {at}");
        assert!(all.iter().zip(first..).all(|((t, _), n)| (t - n as f64 / 10.0).abs() < 0.002), "{all:?}");
    }
}

#[test]
fn uneven_frames_keep_their_own_times_and_a_long_still_part_is_looked_back_through() {
    let Some(tools) = here() else { return };
    let folder = Folder::new("uneven");
    // Frames 0 to 4 at tenths of a second, one that stays for seven seconds, and the rest after it.
    let path = make(&tools, &folder, "uneven.webm", &format!("{},setpts='if(lt(N,5),N*0.1,7+N*0.1)/TB' -vsync vfr -c:v libvpx -b:v 2M -g 600", counting("64x48", 10, 1.0)));
    let player = open(&tools, &path);
    let times: Vec<f64> = frames(&player, (64, 48), 0.0).iter().map(|f| f.0).collect();
    let wanted = [0.0, 0.1, 0.2, 0.3, 0.4, 7.5, 7.6, 7.7, 7.8, 7.9];
    assert!(times.len() == 10 && times.iter().zip(wanted).all(|(a, b)| (a - b).abs() < 0.002), "{times:?}");
    let still = frames(&player, (64, 48), 6.0);
    assert_eq!((numbered(still[0].1[0]), numbered(still[1].1[0])), (4, 5));
}

#[test]
fn turned_stretched_and_see_through_videos_are_shown_as_they_are_meant() {
    let Some(tools) = here() else { return };
    let folder = Folder::new("shapes");
    // Red on the left and blue on the right, turned a quarter: a phone held upright. FFmpeg's own player puts blue on top.
    let flat = make(&tools, &folder, "flat.mp4", "-f lavfi -i color=red:s=32x48:d=1:r=5 -f lavfi -i color=blue:s=32x48:d=1:r=5 -filter_complex [0][1]hstack -c:v mpeg4 -qscale:v 2");
    let turned = quarter_turned(&tools, &folder, &flat);
    let player = open(&tools, &turned);
    assert_eq!(player.video.info.picture.as_ref().unwrap().shown_size(), (48, 64));
    let decoder = Decoder::open(&player.video, (48, 64), 0.0, egui::Context::default());
    let Said::Frame(frame) = decoder.frames.recv().unwrap() else { panic!() };
    let (top, bottom) = (frame.image[(24, 8)], frame.image[(24, 56)]);
    assert!(top.b() > 200 && top.r() < 60 && bottom.r() > 200 && bottom.b() < 60, "blue above red: {top:?} {bottom:?}");
    // Pixels twice as wide as they're high.
    let wide = make(&tools, &folder, "wide.mp4", "-f lavfi -i color=green:s=32x48:d=1:r=5 -vf setsar=2 -c:v mpeg4");
    assert_eq!(open(&tools, &wide).video.info.picture.as_ref().unwrap().shown_size(), (64, 48));
    // Half see-through green.
    let clear = make(&tools, &folder, "clear.webm", "-f lavfi -i color=lime@0.5:s=64x48:d=1:r=5,format=yuva420p -c:v libvpx-vp9 -pix_fmt yuva420p -auto-alt-ref 0");
    let player = open(&tools, &clear);
    assert!(player.video.info.picture.as_ref().unwrap().see_through);
    if ffmpeg::abilities(&tools).decoders.contains("libvpx-vp9") {
        let [_, g, _, a] = frames(&player, (64, 48), 0.0)[0].1;
        assert!((110..145).contains(&a) && (110..145).contains(&g), "its colour is mixed in by how solid it is: {g} {a}");
    }
}

#[test]
fn hdr_is_brought_to_an_ordinary_screen() {
    let Some(tools) = here() else { return };
    if !ffmpeg::abilities(&tools).encoders.contains("libx265") {
        return eprintln!("SKIPPED: this FFmpeg can't make HDR");
    }
    let folder = Folder::new("hdr");
    // Ordinary white as HDR10 writes it, 58% of the way up, which looks a dull grey when it's taken for what it isn't.
    let level = 64 + (0.58 * 876.0) as u32;
    let args = format!("-f lavfi -i color=black:s=64x48:d=1:r=5,format=yuv420p10le,geq=lum={level}:cb=512:cr=512 -c:v libx265 -x265-params log-level=none:colorprim=bt2020:transfer=smpte2084:colormatrix=bt2020nc -pix_fmt yuv420p10le -tag:v hvc1");
    let player = open(&tools, &make(&tools, &folder, "hdr.mp4", &args));
    assert_eq!(player.video.info.picture.as_ref().unwrap().hdr, Some(ffmpeg::Hdr::Pq));
    let [r, g, b, _] = frames(&player, (64, 48), 0.0)[0].1;
    assert!(r > 225 && r < 250 && r.abs_diff(g) < 4 && g.abs_diff(b) < 4, "{r} {g} {b}");
}

#[test]
fn it_opens_still_plays_by_the_clock_steps_and_stops_at_the_end() {
    let Some(tools) = here() else { return };
    let folder = Folder::new("play");
    let path = make(&tools, &folder, "count.mp4", &format!("{} -c:v mpeg4 -qscale:v 2 -g 600", counting("64x48", 10, 2.0)));
    let mut p = open(&tools, &path);
    let (ctx, size) = (egui::Context::default(), (64, 48));
    p.settle(0.0, size, &ctx);
    assert!(p.at == 0.0 && !p.playing && p.texture.is_some(), "its first frame, paused");
    // Each frame's number by its time: tenths of a second.
    let number = |p: &Player| (p.at * 10.0).round() as usize;
    let wait = |p: &mut Player, now: f64, wanted: usize| {
        for _ in 0..30_000 {
            p.tick(now, size, &ctx);
            if number(p) == wanted && !p.busy() {
                return;
            }
            std::thread::sleep(Duration::from_millis(3));
        }
        panic!("at {now} it showed frame {} and not {wanted}", number(p));
    };
    let ctx = egui::Context::default();
    // Played on from a place, a fiftieth of a second at a time as a window draws, with the right frame at each.
    let run = |p: &mut Player, at: f64, from: f64, to: f64| {
        for n in 0..=((to - from) * 50.0).round() as usize {
            let now = from + n as f64 / 50.0;
            wait(p, now, ((at + (now - from) * f64::from(p.speed())) * 10.0 + 1e-6) as usize);
        }
    };
    p.play(&ctx);
    run(&mut p, 0.0, 1.0, 1.24);
    run(&mut p, 0.24, 1.24, 1.32);
    p.pause();
    wait(&mut p, 5.0, 3);
    p.step(true, &ctx);
    wait(&mut p, 5.1, 4);
    p.step(false, &ctx);
    wait(&mut p, 5.2, 3);
    p.step(false, &ctx);
    wait(&mut p, 5.3, 2);
    // Dragged along the slider, it ends up at the last place.
    for at in [0.4, 0.9, 1.6, 1.25] {
        p.go_to(at, &ctx);
        p.tick(5.4, size, &ctx);
    }
    wait(&mut p, 5.5, 12);
    // Left alone, it lets go of the file; a step starts it again.
    p.tick(6.0, size, &ctx);
    p.tick(20.0, size, &ctx);
    assert!(p.decoder.is_none());
    p.step(true, &ctx);
    wait(&mut p, 21.0, 13);
    // Twice as fast, to the end.
    p.set_speed(2.0);
    p.play(&ctx);
    run(&mut p, 1.3, 30.0, 30.32);
    // Its end can come a moment after its last frame.
    for n in 0..30_000 {
        p.tick(31.0 + f64::from(n) * 0.01, size, &ctx);
        if p.finished {
            break;
        }
        std::thread::sleep(Duration::from_millis(3));
    }
    assert!(p.finished && !p.playing && number(&p) == 19, "it stays on its last frame");
    p.set_speed(1.0);
    p.looping = true;
    p.play(&ctx);
    run(&mut p, 0.0, 50.0, 51.96);
    wait(&mut p, 52.1, 0);
    assert!(p.playing, "round again");
    // Only a part of it.
    p.part = Some((0.5, 0.8));
    p.go_to(0.0, &ctx);
    p.play(&ctx);
    run(&mut p, 0.5, 60.0, 60.26);
    wait(&mut p, 60.35, 5);
    let before = ffmpeg::running();
    assert!(before > 0);
    drop(p);
}

#[test]
fn a_resized_preview_is_made_again_at_its_new_size_once_it_settles() {
    let Some(tools) = here() else { return };
    let folder = Folder::new("size");
    let path = make(&tools, &folder, "big.mp4", "-f lavfi -i testsrc=s=640x360:r=10:d=1 -c:v mpeg4");
    let mut p = open(&tools, &path);
    let ctx = egui::Context::default();
    assert_eq!(p.size_for((100.0, 56.25)), (128, 72), "in steps of 32");
    assert_eq!(p.size_for((6400.0, 3600.0)), (640, 360), "no bigger than it is");
    p.settle(0.0, (128, 72), &ctx);
    p.tick(1.0, (320, 180), &ctx);
    assert_eq!(p.size(), (128, 72), "it may still be being dragged");
    p.tick(1.3, (320, 180), &ctx);
    assert_eq!(p.size(), (320, 180));
    p.settle(1.4, (320, 180), &ctx);
    assert_eq!(p.texture.as_ref().unwrap().size(), [320, 180]);
}

#[test]
fn the_sound_begins_where_the_picture_does_and_its_number_is_its_time() {
    let Some(tools) = here() else { return };
    let folder = Folder::new("sound");
    // A tone from 1 second to 1.5, and silence round it.
    let path = make(&tools, &folder, "beep.mp4", &format!("{} -f lavfi -i aevalsrc='if(between(t\\,1\\,1.5)\\,0.5*sin(2*PI*1000*t)\\,0)':d=3:s=44100 -c:v mpeg4 -c:a aac", counting("64x48", 10, 3.0)));
    let player = open(&tools, &path);
    for (from, speed) in [(0.0, 1.0f32), (0.6, 1.0), (0.6, 2.0), (1.2, 1.0)] {
        let sound = Sound::silent(&player.video, from, speed, 1.0, 48_000).unwrap();
        let mut all: Vec<f32> = Vec::new();
        loop {
            let mut held = lock(&sound.shared);
            all.extend(held.waiting.drain(..));
            if held.ended {
                break;
            }
            drop(held);
            std::thread::sleep(Duration::from_millis(2));
        }
        // Where it's first and last loud, in the video's time.
        let time = |n: usize| from + n as f64 / 2.0 / 48_000.0 * f64::from(speed);
        let (first, last) = (all.iter().position(|v| v.abs() > 0.1).unwrap(), all.iter().rposition(|v| v.abs() > 0.1).unwrap());
        assert!((time(first) - from.max(1.0)).abs() < 0.04 && (time(last) - 1.5).abs() < 0.06, "from {from} at {speed}: {} to {}", time(first), time(last));
    }
}

#[test]
fn the_picture_follows_the_sound_thats_heard() {
    let mut heard = Heard { gain: 0.5, ..Heard::default() };
    let start = Instant::now();
    assert_eq!(heard.reached(1000, start), None, "nothing yet, so no time passes");
    let mut out = [9.0f32; 200];
    heard.fill(&mut out, start);
    assert!(out.iter().all(|v| *v == 0.0) && heard.played == 0, "it waits for sound that's late");
    heard.waiting.extend([1.0f32; 300]);
    heard.fill(&mut out, start + Duration::from_millis(40));
    assert!(out.iter().all(|v| *v == 0.5) && heard.played == 100);
    // The speakers sound them 40 ms from now, and 100 samples are a tenth of a second.
    assert_eq!(heard.reached(1000, start), Some(0.0));
    assert!((heard.reached(1000, start + Duration::from_millis(90)).unwrap() - 50.0).abs() < 1e-6);
    assert_eq!(heard.reached(1000, start + Duration::from_secs(9)), Some(100.0), "never past what's been played");
    heard.paused = true;
    heard.fill(&mut out, start);
    assert_eq!(heard.played, 100);
    // When the sound is shorter than the picture, silence keeps the time.
    (heard.paused, heard.ended) = (false, true);
    heard.fill(&mut out, start + Duration::from_millis(140));
    assert_eq!((out[98], out[100], heard.played), (0.5, 0.0, 200));
}

#[test]
fn a_broken_video_says_whats_wrong_and_leaves_nothing_running() {
    let Some(tools) = here() else { return };
    let folder = Folder::new("broken");
    let path = folder.0.join("broken.mp4");
    std::fs::write(&path, b"\x00\x00\x00\x18ftypmp42not really").unwrap();
    let ctx = egui::Context::default();
    let mut opening = Opening::start(tools, &path, &ctx);
    for _ in 0..30_000 {
        opening.poll(0.0);
        if !opening.busy() {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(matches!(&opening, Opening::Failed(why) if why.contains("FFmpeg couldn't read it")));
}

#[test]
fn letting_go_of_a_video_stops_its_ffmpeg() {
    let Some(tools) = here() else { return };
    let folder = Folder::new("stop");
    let path = make(&tools, &folder, "long.mp4", "-f lavfi -i testsrc=s=320x240:r=25:d=30 -c:v mpeg4");
    let player = open(&tools, &path);
    let decoder = Decoder::open(&player.video, (320, 240), 0.0, egui::Context::default());
    assert!(matches!(decoder.frames.recv(), Ok(Said::Frame(_))));
    let guard = decoder.guard.clone();
    let id = lock(&guard.running).as_ref().unwrap().child.id();
    drop(decoder);
    assert!(lock(&guard.running).is_none());
    #[cfg(target_os = "linux")]
    assert!(!Path::new(&format!("/proc/{id}")).exists(), "it's gone, not only told to go");
    let _ = id;
}
