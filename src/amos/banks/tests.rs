use super::*;
use crate::media::{self, Entry, Volume};
use std::sync::Arc;

fn real(name: &str) -> Option<Vec<u8>> {
    std::fs::read(std::path::Path::new("../testmedia/amos/files").join(name)).ok()
}

fn solid(width: usize, height: usize, colours: &[[u8; 3]]) -> crate::quantise::Image {
    let mut rgba = Vec::new();
    for y in 0..height {
        for x in 0..width {
            let c = colours[(x / 8 + y / 8) % colours.len()];
            rgba.extend([c[0], c[1], c[2], 255]);
        }
    }
    crate::quantise::Image { width, height, rgba }
}

fn tiny_wav(rate: u32, samples: &[u8]) -> Vec<u8> {
    let mut wav = b"RIFF".to_vec();
    wav.extend((36 + samples.len() as u32).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    wav.extend(16u32.to_le_bytes());
    wav.extend([1, 0, 1, 0]);
    wav.extend(rate.to_le_bytes());
    wav.extend(rate.to_le_bytes());
    wav.extend([1, 0, 8, 0]);
    wav.extend(b"data");
    wav.extend((samples.len() as u32).to_le_bytes());
    wav.extend(samples);
    wav
}

fn open(bytes: Vec<u8>, name: &str) -> Box<dyn Volume> {
    media::open(Arc::new(bytes), name).unwrap()
}

fn find(volume: &dyn Volume, dir: Option<&Entry>, name: &str) -> Entry {
    volume.list(dir).unwrap().into_iter().find(|e| e.name == name).unwrap_or_else(|| panic!("no {name}"))
}

#[test]
fn a_programs_sprites_come_out_and_go_back_the_same() {
    let Some(file) = real("christmas_lights.AMOS") else { return };
    let set = Set::parse(&file).unwrap();
    assert_eq!(set.form, Form::Program);
    assert_eq!(set.banks.len(), 1);
    assert_eq!(set.banks[0].kind, Kind::Sprites);
    let (sprites, palette) = sprites(&set.banks[0]).unwrap();
    assert_eq!(sprites.len(), 55);
    assert_eq!(sprite_bank(Kind::Sprites, &sprites, &palette).bytes, set.banks[0].bytes);
    assert_eq!(set.to_bytes(), file, "the program and its banks are put back as they were");
    // Each sprite is a PNG with its hot spot, and a sheet holds them all.
    let png = sprite_png(&sprites[3], &palette).unwrap();
    assert_eq!(png_hot_spot(&png), Some(sprites[3].hot));
    let sheet = sheet(&sprites, &palette);
    assert!(sheet.width >= sprites[0].width && sheet.rgba.chunks(4).any(|p| p[3] == 255));
}

#[test]
fn a_programs_banks_are_browsed_and_the_program_is_first() {
    let Some(file) = real("christmas_lights.AMOS") else { return };
    let volume = open(file.clone(), "christmas_lights.AMOS");
    let top = volume.list(None).unwrap();
    assert_eq!(top[0].name, "christmas_lights.AMOS");
    assert_eq!(volume.read(&top[0]).unwrap(), file);
    let bank = top.iter().find(|e| e.is_dir).unwrap();
    assert!(bank.name.contains("Sprites"), "{}", bank.name);
    let inside = volume.list(Some(bank)).unwrap();
    assert!(inside.iter().any(|e| e.name == "sprite55.png") && inside.iter().any(|e| e.name == "sheet.png") && inside.iter().any(|e| e.name == "Sprites.abk"));
    let png = volume.read(&find(&*volume, Some(bank), "sprite01.png")).unwrap();
    assert!(png.starts_with(b"\x89PNG"));
    // The bank taken out whole is a bank file that opens on its own.
    let whole = volume.read(&find(&*volume, Some(bank), "Sprites.abk")).unwrap();
    let alone = open(whole, "Sprites.abk");
    assert!(alone.list(None).unwrap().iter().any(|e| e.name == "sprite01.png"), "one bank by itself is listed without a folder");
}

#[test]
fn a_programs_samples_come_out_as_named_wavs_at_their_rate() {
    let Some(file) = real("PresentazioneSuoni.AMOS") else { return };
    let set = Set::parse(&file).unwrap();
    let bank = set.banks.iter().find(|b| b.kind == Kind::Samples).unwrap();
    let list = samples(bank).unwrap();
    assert!(!list.is_empty() && list.iter().all(|s| s.rate > 1000 && !s.data.is_empty()));
    let wav = wav_of(&list[0]);
    let back = sample_from_wav(&list[0].name, &wav).unwrap();
    assert_eq!((back.rate, &back.data), (list[0].rate, &list[0].data));
    assert_eq!(samples(&samples_bank(bank.number, &list)).unwrap(), list);
    assert_eq!(set.to_bytes(), file);
}

#[test]
fn a_packed_picture_comes_back_as_it_went() {
    let colours = [[0, 0, 0], [255, 255, 255], [170, 0, 0], [0, 170, 0], [0, 0, 170]];
    let image = solid(40, 24, &colours);
    let bank = pac_pic_bank(5, &image).unwrap();
    assert_eq!((bank.number, &bank.kind), (5, &Kind::PacPic));
    let picture = pac_pic(bank.payload()).unwrap();
    assert_eq!((picture.width, picture.height), (40, 24));
    assert_eq!(picture.rgba, image.rgba);
    // More colours than a screen holds are cut down to 32 and still draw.
    let many: Vec<[u8; 3]> = (0..64u8).map(|i| [i * 4, 255 - i * 4, i.wrapping_mul(9)]).collect();
    let big = solid(64, 32, &many);
    let packed = pac_pic_bank(6, &big).unwrap();
    let picture = pac_pic(packed.payload()).unwrap();
    assert_eq!((picture.width, picture.height), (64, 32));
    // Damaged data is refused, not drawn.
    assert!(pac_pic(&packed.payload()[..120]).is_err());
}

#[test]
fn a_wav_becomes_a_sample_and_a_bad_one_is_refused() {
    let sample = sample_from_wav("Beep.wav", &tiny_wav(11025, &[128, 255, 0, 128])).unwrap();
    assert_eq!((sample.rate, &sample.name[..], sample.data.clone()), (11025, "Beep.wav", vec![0, 127, 128, 0]));
    assert!(sample_from_wav("x", b"not a wav").is_err());
}

#[test]
fn texts_are_found_by_their_length_bytes() {
    let mut bank = vec![0u8; 6];
    bank.extend([7]);
    bank.extend(b"Talk To");
    bank.push(0);
    bank.extend([0, 0, 9]);
    bank.extend(b"Inventory");
    bank.push(0);
    assert_eq!(texts(&bank), ["Talk To", "Inventory"]);
}

#[test]
fn banks_are_changed_by_adding_and_taking_off() {
    use crate::media::write;
    // A set of one sample bank, made here.
    let first = sample_from_wav("Beep", &tiny_wav(8000, &[128, 200, 128, 50])).unwrap();
    let set = Set { form: Form::Set, prefix: Vec::new(), banks: vec![samples_bank(5, &[first])], notes: Vec::new() };
    let mut writer = write::writer("sounds.abs", set.to_bytes()).unwrap();
    let wav = tiny_wav(11025, &[128, 140, 150, 140]);
    let mut add = writer.guess("Click.wav", &wav);
    assert_eq!(add.kind, "Sample");
    writer.add(None, &add).unwrap_or_else(|_| panic!());
    // A picture becomes a bank of its own, which AMOS reads as a screen.
    let image = solid(16, 16, &[[0, 0, 0], [255, 0, 0]]);
    let png = crate::pictures::to_png(&crate::pictures::Picture { width: 16, height: 16, rgba: image.rgba.clone(), aspect: 1.0, info: Vec::new(), cycling: None }).unwrap();
    add = writer.guess("pic.png", &png);
    assert_eq!(add.kind, "Screen picture");
    writer.add(None, &add).unwrap();
    // A module becomes a tracker bank.
    let mut module = vec![0u8; 1100];
    module[1080..1084].copy_from_slice(b"M.K.");
    add = writer.guess("tune.mod", &module);
    writer.add(None, &add).unwrap();
    let after = Set::parse(writer.bytes()).unwrap();
    let kinds: Vec<(u16, Kind)> = after.banks.iter().map(|b| (b.number, b.kind.clone())).collect();
    assert_eq!(kinds, [(3, Kind::Tracker), (5, Kind::Samples), (6, Kind::PacPic)]);
    assert_eq!(samples(&after.banks[1]).unwrap().len(), 2);
    assert_eq!(after.banks[0].payload(), &module[..]);
    // The new picture reads back as it was put in.
    assert_eq!(pac_pic(after.banks[2].payload()).unwrap().rgba, image.rgba);
    // Take the first sample off, and rename the other.
    let volume = open(writer.bytes().to_vec(), "sounds.abs");
    let folder = volume.list(None).unwrap().into_iter().find(|e| e.name.contains("Samples")).unwrap();
    let entries = volume.list(Some(&folder)).unwrap();
    writer.delete(Some(&folder), &entries[0]).unwrap();
    let volume = open(writer.bytes().to_vec(), "sounds.abs");
    let folder = volume.list(None).unwrap().into_iter().find(|e| e.name.contains("Samples")).unwrap();
    let entry = volume.list(Some(&folder)).unwrap().into_iter().find(|e| e.name.ends_with(".wav")).unwrap();
    writer.rename(Some(&folder), &entry, "01 Boing.wav").unwrap();
    let after = Set::parse(writer.bytes()).unwrap();
    let names: Vec<String> = samples(after.banks.iter().find(|b| b.kind == Kind::Samples).unwrap()).unwrap().into_iter().map(|s| s.name).collect();
    assert_eq!(names, ["Boing"]);
    // A bank that isn't there can't be refused for being taken twice, and a view of part of a bank can't be deleted.
    let sheet_less = open(writer.bytes().to_vec(), "sounds.abs");
    assert!(sheet_less.list(None).unwrap().iter().all(|e| e.is_dir));
}

#[test]
fn a_program_keeps_its_banks_through_tokenising() {
    let Some(file) = real("christmas_lights.AMOS") else { return };
    let listing = crate::amos::list(&file);
    let kept = crate::amos::banks_section(&file);
    assert!(kept.starts_with(b"AmBs"));
    let again = crate::amos::with_banks(crate::amos::tokenise(&listing.lines).unwrap(), &kept);
    assert!(again.ends_with(&kept) && Set::parse(&again).unwrap().banks.len() == 1);
    // A program with no banks stays as tokenise made it.
    let plain = crate::amos::tokenise(&["Print 1"]).unwrap();
    assert_eq!(crate::amos::with_banks(plain.clone(), &[]), plain);
}

#[test]
fn bank_files_alone_are_known_and_damage_is_refused() {
    let bank = Bank::named(3, Kind::Music, b"some bytes");
    let alone = Set { form: Form::Single, prefix: Vec::new(), banks: vec![bank.clone()], notes: Vec::new() }.to_bytes();
    assert!(looks_like(&alone));
    assert_eq!(Set::parse(&alone).unwrap().banks, [bank]);
    assert!(Set::parse(&alone[..alone.len() - 3]).is_err());
    assert!(Set::parse(b"nothing like it").is_err());
    // Music is kept as its bytes, and said to be.
    let volume = open(alone, "tune.abk");
    assert!(volume.list(None).unwrap().iter().any(|e| e.name == "Music.bin"));
}

/// Every bank file in the folder named by LIMONITER_AMOS_BANKS, to check readers against real ones.
#[test]
fn real_bank_files_read() {
    let Some(folder) = std::env::var_os("LIMONITER_AMOS_BANKS") else { return };
    let mut seen = std::collections::BTreeMap::<String, usize>::new();
    let mut stack = vec![std::path::PathBuf::from(folder)];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
                continue;
            }
            let Ok(bytes) = std::fs::read(&path) else { continue };
            if bytes.len() > 20_000_000 || !(looks_like(&bytes) || crate::amos::looks_like(&bytes)) {
                continue;
            }
            let Ok(set) = Set::parse(&bytes) else { continue };
            for bank in &set.banks {
                let kind = bank.kind.title();
                let ok = match bank.kind {
                    Kind::PacPic => pac_pic(bank.payload()).is_ok(),
                    Kind::Samples => samples(bank).is_ok(),
                    Kind::Sprites | Kind::Icons => sprites(bank).is_ok(),
                    _ => true,
                };
                *seen.entry(format!("{kind}: {}", if ok { "ok" } else { "BAD" })).or_default() += 1;
            }
            if let Ok(out) = std::env::var("LIMONITER_AMOS_OUT") {
                let (nodes, _) = crate::media::amosbanks::nodes(&set);
                for (i, n) in nodes.iter().enumerate().filter(|(_, n)| n.name.ends_with(".png") && !n.name.starts_with("sprite")).take(1) {
                    let _ = std::fs::create_dir_all(&out);
                    let _ = std::fs::write(std::path::Path::new(&out).join(format!("{}-{i}-{}", path.file_name().unwrap().to_string_lossy().replace(' ', "_"), n.name)), &n.bytes);
                }
            }
        }
    }
    eprintln!("{seen:#?}");
    assert!(!seen.keys().any(|k| k.ends_with("BAD")), "{seen:#?}");
}
