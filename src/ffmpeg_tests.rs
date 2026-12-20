use super::*;

/// FFmpeg, or a plain word that the test was skipped.
pub fn here() -> Option<Tools> {
    let tools = find();
    if tools.is_none() {
        eprintln!("SKIPPED: FFmpeg isn't installed here, so nothing was made or played");
    }
    tools
}

/// A folder of a test's own, gone when the test ends.
pub struct Folder(pub PathBuf);

impl Folder {
    pub fn new(name: &str) -> Folder {
        let path = std::env::temp_dir().join(format!("limoniter-video-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Folder(path)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A little video made with these arguments.
pub fn make(tools: &Tools, folder: &Folder, name: &str, args: &str) -> PathBuf {
    let path = folder.0.join(name);
    // Said as this FFmpeg has it: 9 no longer knows `-vsync`.
    let args = if args.contains("-vsync") && abilities(tools).fps_mode { args.replace("-vsync", "-fps_mode") } else { args.to_string() };
    // Arguments are parted by spaces, with "~" for a space inside one.
    let out = command(tools).args(["-loglevel", "error", "-y"]).args(args.split_whitespace().map(|a| a.replace('~', " "))).arg(file_argument(&path)).output().unwrap();
    assert!(out.status.success(), "{args}: {}", String::from_utf8_lossy(&out.stderr));
    path
}

/// The same video marked as turned a quarter, as a phone held upright does.
pub fn quarter_turned(tools: &Tools, folder: &Folder, flat: &Path) -> PathBuf {
    let path = folder.0.join("turned.mp4");
    // The first way came with FFmpeg 6, and the second went with it.
    let well = [(["-display_rotation", "90"], ["-c", "copy"]), (["-loglevel", "error"], ["-metadata:s:v:0", "rotate=90"])].into_iter().any(|(before, after)| {
        let out = command(tools).arg("-y").args(before).arg("-i").arg(file_argument(flat)).args(["-c", "copy"]).args(after).arg(file_argument(&path)).output().unwrap();
        out.status.success()
    });
    assert!(well, "a turned video couldn't be made");
    path
}

/// A picture whose brightness says which frame it is, up to 50 of them: `numbered` reads it back.
pub fn counting(size: &str, rate: u32, seconds: f64) -> String {
    format!("-f lavfi -i color=black:s={size}:r={rate}:d={seconds},format=yuv420p,geq=lum=16+N*4:cb=128:cr=128")
}

/// Which frame of `counting` a pixel is from.
pub fn numbered(grey: u8) -> usize {
    (f64::from(grey) * 219.0 / 255.0 / 4.0).round() as usize
}

#[test]
fn names_and_times_are_read() {
    assert!(is_video_name("a.MP4") && is_video_name("-b.webm") && is_video_name("c.d.mkv") && !is_video_name("mp4") && !is_video_name("a.mp3"));
    assert_eq!([read_time("12.5"), read_time("1:02,5"), read_time("1:00:00"), read_time("x"), read_time("-1")], [Some(12.5), Some(62.5), Some(3600.0), None, None]);
    assert_eq!([time_text(0.0), time_text(62.5), time_text(59.999), time_text(3723.25)], ["0:00.00", "1:02.50", "1:00.00", "1:02:03.25"]);
    assert_eq!(progress_seconds("out_time_us=1500000"), Some(1.5));
    assert_eq!(progress_seconds("out_time_ms=1500000"), Some(1.5), "its name is wrong: these are microseconds too");
    assert_eq!((progress_seconds("out_time=00:00:01.5"), progress_seconds("out_time_us=N/A")), (None, None));
}

#[test]
fn what_it_can_do_is_read_from_its_lists() {
    let list = "Encoders:\n V..... = Video\n ------\n V..... libx264              libx264 H.264 / AVC (codec h264)\n A....D aac                  AAC (Advanced Audio Coding)\n";
    assert_eq!(coders(list), HashSet::from(["libx264".to_string(), "aac".to_string()]));
    assert_eq!(version("ffmpeg version 8.0-full_build-www.gyan.dev Copyright (c) 2000-2025 the FFmpeg developers"), "8.0-full_build-www.gyan.dev");
    let old = Abilities::default();
    assert_eq!(old.own_times("vfr"), ["-vsync", "vfr"].map(OsString::from));
    assert_eq!(Abilities { fps_mode: true, ..old }.own_times("vfr"), ["-fps_mode", "vfr"].map(OsString::from));
}

#[test]
fn a_file_is_one_argument_whatever_its_name_and_only_files_are_read() {
    let args = input(Path::new("/videos/-i http:%d $(x).mp4"));
    let text: Vec<String> = args.iter().map(|a| a.to_string_lossy().into_owned()).collect();
    assert_eq!(text[..2], ["-protocol_whitelist", "file,pipe"]);
    assert_eq!(text[4], "-i");
    assert!(text[5].starts_with("file:") && text[5].ends_with("-i http:%d $(x).mp4") && text.len() == 6);
    assert!(!file_argument(Path::new("-y.mp4")).to_string_lossy().starts_with("file:-"), "a whole path");
}

#[test]
fn a_probe_is_read_turned_stretched_and_hdr() {
    let json = serde_json::json!({
        "streams": [
            {"index": 0, "codec_type": "video", "codec_name": "mjpeg", "width": 500, "height": 500, "disposition": {"attached_pic": 1}},
            {"index": 1, "codec_type": "audio", "codec_name": "aac", "sample_rate": "48000", "channels": 2, "bit_rate": "128000", "disposition": {"default": 0}},
            {"index": 2, "codec_type": "video", "codec_name": "hevc", "profile": "Main 10", "width": 1440, "height": 1080, "sample_aspect_ratio": "4:3",
             "pix_fmt": "yuv420p10le", "color_transfer": "arib-std-b67", "avg_frame_rate": "30000/1001", "r_frame_rate": "60/1", "duration": "12.5",
             "side_data_list": [{"side_data_type": "Display Matrix", "rotation": -90}]},
            {"index": 3, "codec_type": "audio", "codec_name": "opus", "sample_rate": "48000", "channels": 6, "disposition": {"default": 1}}
        ],
        "format": {"format_long_name": "QuickTime / MOV", "duration": "12.600000", "bit_rate": "9000000", "tags": {"title": "Beach"}}
    });
    let info = read_probe(&json);
    let p = info.picture.clone().unwrap();
    assert_eq!((p.index, p.rotation, p.shown_size(), p.hdr, p.uneven), (2, 270, (1080, 1920), Some(Hdr::Hlg), true), "the cover isn't the video");
    assert!((p.rate - 29.97).abs() < 0.01 && info.seconds == 12.6 && info.others == 2);
    assert_eq!(info.sound.as_ref().unwrap().index, 3, "the sound that's marked to be heard");
    let rows = info.rows();
    assert_eq!(rows[0], ("Size", "1080 \u{D7} 1920 (stored as 1440 \u{D7} 1080)".into()));
    assert!(rows.iter().any(|(k, v)| *k == "Video" && v == "H.265 (HEVC), Main 10, HDR (HLG)"), "{rows:?}");
    assert!(rows.iter().any(|(k, v)| *k == "Sound" && v == "Opus, 48 kHz, 6 channels"), "{rows:?}");
    // Matroska's lengths are tags, and so is VP9's see-through part.
    let json = serde_json::json!({"streams": [{"index": 0, "codec_type": "video", "codec_name": "vp9", "width": 5, "height": 4, "avg_frame_rate": "0/0", "r_frame_rate": "10/1", "pix_fmt": "yuv420p", "tags": {"ALPHA_MODE": "1", "DURATION": "00:01:02.500000000"}}], "format": {}});
    let info = read_probe(&json);
    let p = info.picture.unwrap();
    assert_eq!((info.seconds, p.see_through, p.rate, p.shown_size()), (62.5, true, 10.0, (5, 4)));
    assert_eq!(read_probe(&serde_json::json!({})), Info::default());
}

#[test]
fn what_went_wrong_is_said_plainly() {
    let path = Path::new("/a/b.mp4");
    let said = format!("[mov,mp4 @ 0x55] [error] moov atom not found\n{}: Invalid data found when processing input\n", file_argument(path).to_string_lossy());
    assert_eq!(why(&said, path), "FFmpeg couldn't read it: Invalid data found when processing input");
    assert_eq!(why("[h264 @ 0x55] [error] no frame!", path), "FFmpeg couldn't read it: no frame!");
    assert!(why("", path).contains("didn't say why"));
}

#[test]
fn it_is_found_where_each_installer_puts_it() {
    let folder = Folder::new("find");
    let name = |program: &str| if cfg!(windows) { format!("{program}.exe") } else { program.to_string() };
    let put = |place: &str| {
        let bin = folder.0.join(place);
        std::fs::create_dir_all(&bin).unwrap();
        for program in ["ffmpeg", "ffprobe"] {
            std::fs::write(bin.join(name(program)), "x").unwrap();
        }
        bin
    };
    let var = |n: &str| match n {
        "LOCALAPPDATA" => Some(folder.0.join("local")),
        "USERPROFILE" => Some(folder.0.join("home")),
        "ProgramData" => Some(folder.0.join("data")),
        _ => None,
    };
    assert!(both(&windows_folders(&var)).is_none());
    // Each is put in turn, the one looked at last first.
    for place in ["data/chocolatey/lib/ffmpeg/tools/ffmpeg/bin", "home/scoop/apps/ffmpeg/current/bin", "local/Microsoft/WinGet/Packages/Gyan.FFmpeg_Source_8wekyb/ffmpeg-8.0-full_build/bin"] {
        let bin = put(place);
        let found = both(&windows_folders(&var)).unwrap();
        assert_eq!((found.ffmpeg, found.ffprobe), (bin.join(name("ffmpeg")), bin.join(name("ffprobe"))));
        // Chosen in Settings: the program, its folder, or the folder above.
        for chosen in [bin.join(name("ffmpeg")), bin.clone(), bin.parent().unwrap().to_path_buf()] {
            assert_eq!(look(Some(&chosen), &[], &[]).unwrap().ffmpeg, bin.join(name("ffmpeg")));
        }
    }
    assert!(stands_in(Path::new(r"C:\ProgramData\chocolatey\bin\ffmpeg.exe")) && stands_in(Path::new(r"C:\Users\me\scoop\shims\ffmpeg.exe")) && !stands_in(Path::new("/usr/bin/ffmpeg")));
    assert!(at(&folder.0).is_none());
    // Another program's own copy, without ffprobe, comes first on the PATH and isn't mixed with the real pair after it.
    let other = folder.0.join("ImageMagick");
    std::fs::create_dir_all(&other).unwrap();
    std::fs::write(other.join(name("ffmpeg")), "x").unwrap();
    let pair = put("pair");
    for (path, usual) in [(vec![other.clone(), pair.clone()], vec![]), (vec![other.clone()], vec![pair.clone()])] {
        assert_eq!(look(None, &path, &usual).unwrap().ffmpeg, pair.join(name("ffmpeg")));
    }
    // Apart is better than not at all.
    std::fs::remove_file(pair.join(name("ffmpeg"))).unwrap();
    assert_eq!(look(None, &[other.clone(), pair.clone()], &[]).unwrap(), Tools { ffmpeg: other.join(name("ffmpeg")), ffprobe: pair.join(name("ffprobe")) });
}

#[test]
fn the_installing_command_is_the_computers_own() {
    let has = |these: &'static [&'static str]| move |p: &str| these.contains(&p);
    assert_eq!(install_for(true, false, &has(&["winget", "choco"])).as_deref(), Some("winget install --id Gyan.FFmpeg --exact"));
    assert_eq!(install_for(true, false, &has(&["choco"])).as_deref(), Some("choco install ffmpeg"));
    assert_eq!(install_for(false, true, &has(&["/opt/homebrew/bin/brew"])).as_deref(), Some("/opt/homebrew/bin/brew install ffmpeg"));
    assert_eq!(install_for(false, false, &has(&["dnf"])).as_deref(), Some("sudo dnf install ffmpeg-free"));
    assert_eq!(install_for(false, false, &has(&[])), None);
}

#[test]
fn hdr_comes_out_watchable() {
    for hdr in [Hdr::Pq, Hdr::Hlg] {
        let grey = |v: f64| to_ordinary(hdr, [v; 3]);
        assert!(grey(0.0).iter().all(|v| *v < 0.01));
        // Brighter in, brighter out, all the way, and grey stays grey.
        let steps: Vec<[f64; 3]> = (0..=64).map(|n| grey(f64::from(n) / 64.0)).collect();
        assert!(steps.windows(2).all(|w| w[1][0] >= w[0][0] - 1e-9));
        assert!(steps.iter().all(|c| (c[0] - c[1]).abs() < 0.01 && (c[1] - c[2]).abs() < 0.01), "{steps:?}");
        assert!(grey(1.0)[0] > 0.97);
    }
    // White on paper is 58% of the way up PQ and 75% up HLG: bright, with room above it for what's brighter.
    for (hdr, white) in [(Hdr::Pq, 0.58), (Hdr::Hlg, 0.75)] {
        let v = to_ordinary(hdr, [white; 3])[0];
        assert!((0.88..0.97).contains(&v), "{hdr:?}: {v}");
    }
    let red = to_ordinary(Hdr::Pq, [0.58, 0.1, 0.1]);
    assert!(red[0] > 0.9 && red[1] < 0.1 && red[2] < 0.1, "{red:?}");
}

#[test]
fn real_videos_are_probed_whatever_they_are_called() {
    let Some(tools) = here() else { return };
    let folder = Folder::new("probe");
    let name = if cfg!(windows) { "-y a %03d 'q' \u{E9}\u{65E5}.mp4" } else { "-y a:b %03d 'q' \"x\" \u{E9}\u{65E5}.mp4" };
    let path = make(&tools, &folder, name, &format!("{} -f lavfi -i sine=d=2 -shortest -c:v mpeg4 -c:a aac", counting("64x48", 10, 2.0)));
    let info = probe(&tools, &path).unwrap();
    let p = info.picture.clone().unwrap();
    assert_eq!((p.shown_size(), p.rate, p.uneven), ((64, 48), 10.0, false));
    assert!((info.seconds - 2.0).abs() < 0.1 && info.sound.is_some() && info.bytes > 0);
    let report = report(&path);
    assert!(report.summary.iter().any(|(k, v)| k == "Size" && v == "64 \u{D7} 48"), "{report:?}");
    // A list of other files that calls itself a video isn't followed.
    let list = folder.0.join("list.mp4");
    std::fs::write(&list, "#EXTM3U\n#EXT-X-TARGETDURATION:1\n#EXTINF:1,\n/etc/passwd\n#EXT-X-ENDLIST\n").unwrap();
    let said = probe(&tools, &list).unwrap_err();
    assert!(said.contains("whatever its name says") || said.contains("couldn't read it"), "{said}");
    assert!(probe(&tools, &folder.0.join("none.mp4")).is_err());
}

#[test]
fn a_recording_that_doesnt_say_its_length_is_counted() {
    let Some(tools) = here() else { return };
    let folder = Folder::new("live");
    // Written down a pipe, as a browser does, so the length is never filled in.
    let out = command(&tools).args(["-loglevel", "error"]).args(counting("64x48", 10, 3.0).split_whitespace()).args(["-c:v", "libvpx", "-f", "webm", "-live", "1", "pipe:1"]).output().unwrap();
    let path = folder.0.join("live.webm");
    std::fs::write(&path, out.stdout).unwrap();
    let info = probe(&tools, &path).unwrap();
    assert!((info.seconds - 3.0).abs() < 0.2, "{}", info.seconds);
}
