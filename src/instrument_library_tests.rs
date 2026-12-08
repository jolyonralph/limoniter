use super::*;

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("limoniter-inslib-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn sine(n: usize, rate: f64, hz: f64) -> Vec<i16> {
    (0..n).map(|i| ((std::f64::consts::TAU * hz * i as f64 / rate).sin() * 12_000.0) as i16).collect()
}

fn sample() -> Instrument {
    Instrument {
        name: "Bell".into(),
        comment: "A small bell".into(),
        rate: 22_050,
        bits: 16,
        data: sine(4000, 22_050.0, 440.0),
        note: Some(69.25),
        looped: Some(InsLoop { pingpong: true, start: 100, end: 3000 }),
        source: Source { path: "/music/song.flac".into(), file: "song.flac".into(), start_frame: 44_100, end_frame: 92_100, start_seconds: 1.0, end_seconds: 2.088, format: "FLAC".into(), rate: 44_100, bits: 24, channels: 2, tags: vec![("Title".into(), "A Song".into()), ("Artist".into(), "Someone".into())], added: "2026-12-06".into(), ..Source::default() },
    }
}

#[test]
fn an_instrument_is_one_wav_that_reads_back_with_its_note_loop_name_and_source() {
    let ins = sample();
    let wav = ins.to_wav();
    assert_eq!(&wav[..4], b"RIFF");
    assert!(wav.windows(4).any(|w| w == b"smpl") && wav.windows(4).any(|w| w == b"INAM") && wav.windows(4).any(|w| w == SOURCE_CHUNK));
    let back = Instrument::from_wav(&wav, "ignored").unwrap();
    assert_eq!(back.name, "Bell");
    assert_eq!(back.comment, "A small bell");
    assert_eq!((back.rate, back.bits), (22_050, 16));
    assert_eq!(back.data, ins.data);
    assert!((back.note.unwrap() - 69.25).abs() < 1e-6);
    assert_eq!(back.looped, ins.looped);
    assert_eq!(back.source, ins.source);
    // The sound reads as an ordinary WAV to the rest of the program.
    assert_eq!(crate::tracker::import::read_wav(&wav).unwrap(), ins.data);
}

#[test]
fn an_8_bit_instrument_stays_8_bit_and_comes_back_exactly() {
    let data: Vec<i16> = (-128..128).map(|b: i16| b << 8).collect();
    let ins = Instrument { name: "Eight".into(), rate: 8287, bits: 8, data: data.clone(), ..Instrument::default() };
    let wav = ins.to_wav();
    let wav16 = Instrument { bits: 16, ..ins.clone() }.to_wav();
    assert!(wav.len() < wav16.len() - 200, "half the size");
    let back = Instrument::from_wav(&wav, "x").unwrap();
    assert_eq!((back.bits, back.data), (8, data));
    assert_eq!(back.note, None, "no note stays no note");
}

#[test]
fn a_wav_from_another_program_is_read_by_name_and_its_own_loop_and_note() {
    // Mono 16-bit PCM with only fmt, data and smpl.
    let mut body = Vec::new();
    body.extend(b"WAVE");
    let mut fmt = Vec::new();
    for v in [1u16, 1] {
        fmt.extend(v.to_le_bytes());
    }
    fmt.extend(11_025u32.to_le_bytes());
    fmt.extend(22_050u32.to_le_bytes());
    fmt.extend(2u16.to_le_bytes());
    fmt.extend(16u16.to_le_bytes());
    chunk(&mut body, b"fmt ", &fmt);
    chunk(&mut body, b"data", &[0, 0, 1, 0, 2, 0, 3, 0, 4, 0, 5, 0]);
    let mut smpl = Vec::new();
    for v in [0u32, 0, 90_000, 57, 0, 0, 0, 1, 0, 0, 0, 1, 4, 0, 0] {
        smpl.extend(v.to_le_bytes());
    }
    chunk(&mut body, b"smpl", &smpl);
    let mut wav = b"RIFF".to_vec();
    wav.extend((body.len() as u32).to_le_bytes());
    wav.extend(body);
    let ins = Instrument::from_wav(&wav, "Kick").unwrap();
    assert_eq!((ins.name.as_str(), ins.rate, ins.frames(), ins.note), ("Kick", 11_025, 6, Some(57.0)));
    assert_eq!(ins.looped, Some(InsLoop { pingpong: false, start: 1, end: 5 }));
    assert!(Instrument::from_wav(b"not a wav at all", "x").is_err());
}

#[test]
fn folders_are_made_nested_renamed_moved_and_deleted_in_a_library_of_real_folders() {
    let root = scratch("folders");
    let lib = Library::new(root.join("Instruments"));
    lib.ensure().unwrap();
    let drums = lib.new_folder(Path::new(""), "Drums").unwrap();
    let kicks = lib.new_folder(&drums, "Kicks").unwrap();
    let _ = lib.new_folder(Path::new(""), "Bells").unwrap();
    assert!(lib.new_folder(Path::new(""), "Drums").is_err(), "no two of a name");
    assert!(lib.new_folder(Path::new(""), "a/b").is_err());
    assert!(lib.new_folder(Path::new(""), "..").is_err());
    assert_eq!(lib.folders(Path::new("")), vec![PathBuf::from("Bells"), PathBuf::from("Drums")]);
    assert_eq!(lib.all_folders(), vec![PathBuf::new(), "Bells".into(), "Drums".into(), Path::new("Drums").join("Kicks")]);
    // An instrument saved in a subfolder, and a second of the same name beside it.
    let a = lib.save(&kicks, &sample()).unwrap();
    let b = lib.save(&kicks, &sample()).unwrap();
    assert_ne!(a, b);
    assert_eq!(lib.instruments(&kicks).len(), 2);
    // Rename a folder, and an instrument (its name inside the file as well).
    let hits = lib.rename(&drums, "Percussion").unwrap();
    let kicks = hits.join("Kicks");
    assert_eq!(lib.instruments(&kicks).len(), 2);
    let a = kicks.join(a.file_name().unwrap());
    let renamed = lib.rename(&a, "Big bell").unwrap();
    assert_eq!(lib.load(&renamed).unwrap().name, "Big bell");
    assert_eq!(lib.load(&renamed).unwrap().source, sample().source, "the source goes with it");
    // Move an instrument and a folder.
    let moved = lib.move_to(&renamed, Path::new("Bells")).unwrap();
    assert_eq!(lib.instruments(Path::new("Bells")).len(), 1);
    assert!(lib.path(&moved).unwrap().is_file());
    let k = lib.move_to(&kicks, Path::new("Bells")).unwrap();
    assert_eq!(k, Path::new("Bells").join("Kicks"));
    assert!(lib.move_to(Path::new("Bells"), &k).is_err(), "not into itself");
    assert!(lib.move_to(Path::new("Bells"), Path::new("Bells")).is_err());
    // Delete (here with a plain removal; the program moves to the bin).
    let remove = |p: &Path| if p.is_dir() { std::fs::remove_dir_all(p).map_err(|e| e.to_string()) } else { std::fs::remove_file(p).map_err(|e| e.to_string()) };
    lib.delete_with(&moved, &remove).unwrap();
    assert!(lib.instruments(Path::new("Bells")).is_empty());
    lib.delete_with(Path::new("Bells"), &remove).unwrap();
    assert!(!lib.path(Path::new("Bells")).unwrap().exists());
    assert!(lib.delete_with(Path::new(""), &remove).is_err(), "never the whole library");
    assert!(lib.path(Path::new("../outside")).is_err());
    assert!(lib.path(Path::new("/etc")).is_err());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn files_put_in_by_hand_show_up_and_search_finds_names_in_every_folder() {
    let root = scratch("search");
    let lib = Library::new(root.join("Instruments"));
    lib.ensure().unwrap();
    let deep = lib.new_folder(&lib.new_folder(Path::new(""), "Synths").unwrap(), "Pads").unwrap();
    lib.save(&deep, &Instrument { name: "Warm pad".into(), ..sample() }).unwrap();
    lib.save(Path::new(""), &Instrument { name: "Bell".into(), ..sample() }).unwrap();
    // A WAV copied in by hand, with no chunks of ours.
    let plain = Instrument { name: "x".into(), rate: 8000, bits: 16, data: sine(500, 8000.0, 200.0), ..Instrument::default() }.to_wav();
    std::fs::write(lib.root.join("Synths").join("hand made.wav"), plain).unwrap();
    std::fs::write(lib.root.join("Synths").join("notes.txt"), "not an instrument").unwrap();
    let in_synths = lib.instruments(Path::new("Synths"));
    assert_eq!(in_synths.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), vec!["x"], "named by the file's own name");
    assert_eq!(lib.search("pad").len(), 1);
    assert_eq!(lib.search("PAD")[0].rel, deep.join("Warm pad.wav"));
    assert_eq!(lib.search("bell").len(), 1);
    assert!(lib.search("").is_empty() && lib.search("nothing like it").is_empty());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn files_of_other_kinds_are_taken_in_and_8_bit_ones_stay_8_bit() {
    let root = scratch("import");
    let lib = Library::new(root.join("Instruments"));
    // An 8-bit WAV file from outside, and a 16-bit one.
    let eight = Instrument { name: "raw".into(), rate: 8363, bits: 8, data: sine(3000, 8363.0, 261.63).iter().map(|v| (v >> 8) << 8).collect(), ..Instrument::default() };
    let f8 = root.join("eight.wav");
    let f16 = root.join("sixteen.wav");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(&f8, eight.to_wav()).unwrap();
    std::fs::write(&f16, Instrument { bits: 16, rate: 22_050, data: sine(9000, 22_050.0, 440.0), ..eight.clone() }.to_wav()).unwrap();
    std::fs::write(root.join("junk.wav"), b"RIFFxxxx").unwrap();
    let (count, problems) = lib.import_files(Path::new("Imported"), &[f8.clone(), f16, root.join("junk.wav")]);
    assert_eq!((count, problems.len()), (2, 1));
    let list = lib.instruments(Path::new("Imported"));
    assert_eq!(list.len(), 2);
    let e = list.iter().find(|e| e.bits == 8).expect("the 8-bit one");
    let back = lib.load(&e.rel).unwrap();
    assert_eq!(back.data, eight.data, "exactly what was there");
    assert_eq!(back.source.file, "eight.wav");
    assert!((back.note.unwrap() - 60.0).abs() < 0.3, "its pitch found: middle C, got {:?}", back.note);
    let _ = std::fs::remove_dir_all(&root);
}
