use super::*;
use crate::ffmpeg::tests::{Folder, counting, here, make as video, numbered};
use crate::gif::{Composer, Gif, read};
use crate::gif_fit::How;
use crate::moving::Moving;
use std::path::Path;
use std::sync::Arc;

fn open(tools: &ffmpeg::Tools, path: &Path) -> Video {
    Video { tools: tools.clone(), path: path.to_path_buf(), info: Arc::new(ffmpeg::probe(tools, path).unwrap()) }
}

fn wanted(width: usize, height: usize) -> Wanted {
    Wanted { width, height, how: How::Fill, at: [0.5; 2], sharp: false, spare: None, join: false, clip: None, one_palette: false }
}

fn choices(start: f64, end: f64, rate: f64) -> Choices {
    Choices { start, end, rate, own_colours: false, dither: Dither::None, loops: Some(0) }
}

fn gif(video: &Video, wanted: &Wanted, choices: &Choices) -> Gif {
    let gif = read(make(video, wanted, choices, &Progress::default(), &Guard::new()).unwrap()).unwrap();
    assert_eq!(gif.trouble, None);
    gif
}

fn shown(gif: &Gif) -> Vec<Vec<[u8; 4]>> {
    let mut c = Composer::new(gif.clone());
    (0..gif.frames.len()).map(|n| c.draw(n).as_chunks::<4>().0.to_vec()).collect()
}

#[test]
fn the_part_asked_for_becomes_a_gif_at_its_rate() {
    let Some(tools) = here() else { return };
    let folder = Folder::new("gif");
    let path = video(&tools, &folder, "count.mp4", &format!("{} -c:v mpeg4 -qscale:v 1 -g 600", counting("64x48", 10, 4.0)));
    let v = open(&tools, &path);
    for own_colours in [false, true] {
        let made = gif(&v, &wanted(64, 48), &Choices { own_colours, ..choices(1.0, 2.0, 10.0) });
        let numbers: Vec<usize> = shown(&made).iter().map(|f| numbered(f[1000][0])).collect();
        assert_eq!(numbers, (10..20).collect::<Vec<_>>(), "colours of their own: {own_colours}");
        assert!(made.frames.iter().all(|f| f.delay == 10) && made.loops == Some(0));
    }
    // Fifteen a second don't fit in hundredths, so their lengths take turns and the whole is right.
    let made = gif(&v, &wanted(32, 24), &Choices { loops: None, ..choices(0.0, 4.0, 15.0) });
    assert!((made.length() as i64 - 400).abs() <= 1 && made.loops.is_none() && (made.width, made.height) == (32, 24), "{}", made.length());
}

#[test]
fn a_still_part_is_one_long_frame_and_begins_with_what_was_on_the_screen() {
    let Some(tools) = here() else { return };
    let folder = Folder::new("gif-still");
    let path = video(&tools, &folder, "uneven.webm", "-f lavfi -i color=black:s=64x48:r=10:d=1,format=yuv420p,geq=lum=16+N*20:cb=128:cr=128,setpts='if(lt(N,5),N*0.1,7+N*0.1)/TB' -vsync vfr -c:v libvpx -b:v 2M");
    let made = gif(&open(&tools, &path), &wanted(64, 48), &choices(5.0, 7.8, 10.0));
    let all = shown(&made);
    assert_eq!(all.iter().map(|f| (numbered(f[1000][0]) + 2) / 5).collect::<Vec<_>>(), [4, 5, 6, 7]);
    assert_eq!((made.frames[0].delay, made.length()), (250, 280));
}

#[test]
fn it_is_cropped_and_placed_as_the_gif_tool_does_it() {
    let g = |w: &Wanted| geometry((200, 100), w).map(|g| (g.scaled, g.taken, g.at)).unwrap();
    let tool = |width, height, how, at| Wanted { how, at, ..wanted(width, height) };
    assert_eq!(g(&tool(50, 50, How::Fill, [1.0, 0.5])), ((100, 50), [50, 0, 50, 50], (0, 0)));
    assert_eq!(g(&tool(50, 50, How::Fit, [0.5, 0.5])), ((50, 25), [0, 0, 50, 25], (0, 12)));
    assert_eq!(g(&tool(50, 50, How::Crop, [0.0, 1.0])), ((200, 100), [0, 50, 50, 50], (0, 0)));
    assert_eq!(g(&tool(30, 70, How::Stretch, [0.5, 0.5])), ((30, 70), [0, 0, 30, 70], (0, 0)));
    assert!(geometry((200, 100), &wanted(0, 5)).is_err());
    let Some(tools) = here() else { return };
    let folder = Folder::new("gif-place");
    let path = video(&tools, &folder, "two.mp4", "-f lavfi -i color=red:s=64x64:d=1:r=5 -f lavfi -i color=blue:s=64x64:d=1:r=5 -filter_complex [0][1]hstack -c:v mpeg4 -qscale:v 1");
    let v = open(&tools, &path);
    let made = shown(&gif(&v, &tool(40, 40, How::Fill, [1.0, 0.5]), &choices(0.0, 1.0, 5.0)));
    assert!(made.len() == 1 && made[0].iter().all(|p| p[2] > 200 && p[0] < 60), "the right half");
    let fit = Wanted { spare: Some([0, 255, 0]), ..tool(40, 40, How::Fit, [0.5, 0.5]) };
    let made = shown(&gif(&v, &fit, &choices(0.0, 1.0, 5.0)));
    let near = |p: [u8; 4], c: [u8; 3]| (0..3).all(|n| p[n].abs_diff(c[n]) < 20);
    assert!(near(made[0][0], [0, 255, 0]) && near(made[0][39 * 40], [0, 255, 0]) && made[0][20 * 40 + 5][0] > 200, "space of the colour chosen round it");
}

#[test]
fn a_see_through_webm_makes_a_see_through_gif() {
    let Some(tools) = here() else { return };
    let folder = Folder::new("gif-clear");
    // A solid square going across nothing.
    let args = "-f lavfi -i color=black@0:s=64x48:d=1:r=5,format=rgba,geq=r=255:g=0:b=0:a='255*between(X\\,N*8\\,N*8+15)' -c:v libvpx-vp9 -pix_fmt yuva420p -auto-alt-ref 0 -crf 10 -b:v 0";
    let v = open(&tools, &video(&tools, &folder, "square.webm", args));
    if !ffmpeg::abilities(&tools).decoders.contains("libvpx-vp9") {
        return eprintln!("SKIPPED: this FFmpeg doesn't read what's see-through");
    }
    for dither in Dither::ALL {
        let made = gif(&v, &wanted(64, 48), &Choices { dither, ..choices(0.0, 1.0, 5.0) });
        let all = shown(&made);
        assert_eq!(all.len(), 5);
        for (n, frame) in all.iter().enumerate() {
            let (inside, before, after) = (frame[20 * 64 + n * 8 + 7], (n > 0).then(|| frame[20 * 64 + n * 8 - 4]), frame[20 * 64 + n * 8 + 20]);
            assert!(inside[0] > 200 && inside[3] == 255, "frame {n}: {inside:?}");
            assert!(after[3] == 0 && before.is_none_or(|p| p[3] == 0), "frame {n} leaves nothing behind");
        }
    }
}

#[test]
fn it_tells_how_big_before_and_stops_when_told() {
    let c = choices(0.0, 10.0, 15.0);
    assert_eq!(c.frames(), 150);
    assert!(guess(&wanted(480, 270), &c) < HUGE && guess(&wanted(1920, 1080), &c) > HUGE);
    let Some(tools) = here() else { return };
    let folder = Folder::new("gif-stop");
    let v = open(&tools, &video(&tools, &folder, "test.mp4", "-f lavfi -i testsrc2=s=320x240:r=25:d=10 -c:v mpeg4"));
    let progress = Progress::default();
    progress.stop.store(true, Ordering::Relaxed);
    assert!(make(&v, &wanted(320, 240), &c, &progress, &Guard::new()).is_err());
    let guard = Guard::new();
    guard.end();
    assert!(make(&v, &wanted(320, 240), &c, &Progress::default(), &guard).is_err());
}

/// How far colours are from the original's, in Oklab, over all frames: the mean, and after a little blur, as the eye
/// sees a dither.
fn error(gif: &Gif, source: &[Vec<[u8; 4]>]) -> (f32, f32) {
    let time = |n: usize| gif.frames[..n].iter().map(|f| u32::from(f.delay)).sum::<u32>();
    let all = shown(gif);
    let blur = |p: &[[u8; 4]]| -> Vec<[f32; 3]> {
        let w = gif.width;
        (0..p.len())
            .map(|at| {
                let (x, y) = (at % w, at / w);
                let mut sum = [0f32; 4];
                for v in y.saturating_sub(1)..(y + 2).min(gif.height) {
                    for u in x.saturating_sub(1)..(x + 2).min(w) {
                        (0..3).for_each(|c| sum[c] += f32::from(p[v * w + u][c]));
                        sum[3] += 1.0;
                    }
                }
                [sum[0] / sum[3], sum[1] / sum[3], sum[2] / sum[3]]
            })
            .collect()
    };
    let (mut plain, mut soft, mut count) = (0.0, 0.0, 0);
    for (n, real) in source.iter().enumerate() {
        let at = (0..gif.frames.len()).rfind(|&f| f64::from(time(f)) <= n as f64 * 100.0 / 12.5 + 0.5).unwrap();
        let off = |a: &[[f32; 3]], b: &[[f32; 3]]| a.iter().zip(b).map(|(a, b)| crate::quantise::distance(oklab(*a), oklab(*b)).sqrt()).sum::<f32>() / a.len() as f32;
        let flat = |p: &[[u8; 4]]| p.iter().map(|p| as_f32([p[0], p[1], p[2]])).collect::<Vec<_>>();
        plain += off(&flat(&all[at]), &flat(real));
        soft += off(&blur(&all[at]), &blur(real));
        count += 1;
    }
    // In hundredths of the way from black to white.
    (plain * 100.0 / count as f32, soft * 100.0 / count as f32)
}

/// Ours beside FFmpeg's palettegen and paletteuse: LIMONITER_VIDEO is a folder of videos to compare them on.
#[test]
#[ignore = "compares GIF makers on the videos in a folder"]
fn ours_beside_ffmpegs_own() {
    let tools = here().expect("FFmpeg");
    let folder = Folder::new("gif-compare");
    for file in std::fs::read_dir(std::env::var_os("LIMONITER_VIDEO").expect("LIMONITER_VIDEO")).unwrap().flatten() {
        let v = open(&tools, &file.path());
        let (w, h) = v.info.picture.as_ref().unwrap().shown_size();
        let want = wanted(400, (400 * h / w) & !1);
        let c = choices(0.0, v.info.seconds.min(4.0), 12.5);
        let mut source = Vec::new();
        frames(&v, &want, &c, c.rate, c.frames(), &Guard::new(), &mut |_, p| {
            source.push(p.to_vec());
            Ok(())
        })
        .unwrap();
        let tell = |name: &str, gif: &Gif, took: std::time::Duration| {
            let (plain, soft) = error(gif, &source);
            println!("{} {name}: {} KB, {plain:.2} off, {soft:.2} blurred, {took:.1?}", file.file_name().to_string_lossy(), gif.bytes.len() / 1024);
        };
        for own_colours in [false, true] {
            for dither in Dither::ALL {
                let began = std::time::Instant::now();
                let made = gif(&v, &want, &Choices { own_colours, dither, ..c.clone() });
                tell(&format!("ours, {dither:?}, own {own_colours}"), &made, began.elapsed());
            }
        }
        for (stats, uses) in [("full", "dither=bayer:bayer_scale=3"), ("full", "dither=floyd_steinberg"), ("full", "dither=sierra2_4a:diff_mode=rectangle"), ("full", "dither=none"), ("single", "dither=sierra2_4a:new=1")] {
            let began = std::time::Instant::now();
            let args = format!("-t {} -i {} -vf fps=12.5:start_time=0,scale={}:{}:flags=lanczos+accurate_rnd+full_chroma_int,split[a][b];[a]palettegen=stats_mode={stats}[p];[b][p]paletteuse={uses}", c.end, file.path().display(), want.width, want.height);
            let path = video(&tools, &folder, "theirs.gif", &args);
            tell(&format!("FFmpeg's, {stats}, {uses}"), &read(std::fs::read(path).unwrap()).unwrap(), began.elapsed());
        }
    }
}
