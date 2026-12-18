//! RISC OS's discs written: blank ones, changes read back by Limoniter's reader and by ADFSlib, and changes to
//! copies of the real discs in ..\testmedia, whose other files have to stay as they were.

use super::super::tests::{entry, names, reopened};
use super::*;
use crate::media::{Volume, open};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const SHAPES: [Shape; 3] = [Shape::D, Shape::E, Shape::F];

fn put(disc: &mut Disc, folder: Option<&Entry>, name: &str, bytes: &[u8]) {
    let addition = disc.guess(name, bytes);
    disc.add(folder, &addition).unwrap_or_else(|e| panic!("{name}: {e}"));
}

/// Every file on a disc by its whole name, with its addresses and bytes.
fn everything(disc: &Disc) -> BTreeMap<String, (Filed, Vec<u8>)> {
    fn walk(volume: &dyn Volume, dir: Option<&Entry>, place: &str, out: &mut BTreeMap<String, (Filed, Vec<u8>)>) {
        for e in volume.list(dir).unwrap() {
            let name = format!("{place}/{}", e.name);
            if e.is_dir {
                walk(volume, Some(&e), &name, out);
            } else {
                out.insert(name, (e.acorn.unwrap(), volume.read(&e).unwrap()));
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(&*reopened(disc, "t.adf"), None, "", &mut out);
    out
}

/// Checks the whole disc as RISC OS's checkers would: opened afresh (which proves every check byte), every fragment
/// but the system's and the bad sectors' belongs to something in a directory, the two copies of the map agree, and
/// no two objects overlap.
fn sound(disc: &Disc) {
    let again = Disc::open(disc.bytes().to_vec()).unwrap();
    assert_eq!(again.free(), disc.free());
    let mut owners: BTreeMap<u32, usize> = BTreeMap::new();
    let mut runs = Vec::new();
    let mut left = vec![again.root];
    while let Some(address) = left.pop() {
        for e in again.directory(address).unwrap() {
            *owners.entry(e.address >> 8).or_default() += 1;
            if e.length > 0 {
                runs.extend(again.places(e.address, e.length as usize).unwrap());
            }
            if e.is_folder() {
                left.push(e.address);
            }
        }
    }
    runs.sort_unstable();
    assert!(runs.windows(2).all(|w| w[0].0 + w[0].1 <= w[1].0), "two files overlap");
    if let Space::New(map) = &again.space {
        let whole = map.zones.len() * map.sector;
        assert_eq!(disc.disc[map.at..map.at + whole], disc.disc[map.at + whole..map.at + 2 * whole]);
        for piece in map.zones.iter().flat_map(|z| &z.pieces) {
            if let Some(object) = piece.object.filter(|o| *o > SYSTEM) {
                assert!(owners.contains_key(&object), "object {object} belongs to nothing");
                assert_eq!(map.zones[object as usize / map.ids_in_zone()].pieces.iter().filter(|p| p.object == Some(object)).count().min(1), 1, "object {object} starts in its own zone");
            }
        }
    }
}

#[test]
fn files_and_directories_go_on_every_format_and_come_off_again() {
    for shape in SHAPES {
        let mut disc = Disc::open(blank(shape, "Mine")).unwrap();
        sound(&disc);
        let empty = disc.free();
        assert!(reopened(&disc, "t.adf").describe().contains(&format!("ADFS {shape:?}")), "{}", reopened(&disc, "t.adf").describe());
        let big: Vec<u8> = (0..300_000u32).map(|i| (i * 7 / 3) as u8).collect();
        put(&mut disc, None, "Read Me.txt", "caf\u{E9}\r\nline\r\n".as_bytes());
        put(&mut disc, None, "Big", &big);
        put(&mut disc, None, "Empty", b"");
        put(&mut disc, None, "Code,ff8", &[1, 2, 3]);
        put(&mut disc, None, "Old,00008000-00008004", &[4; 5000]);
        disc.make_folder(None, "!App").unwrap();
        let volume = reopened(&disc, "t.adf");
        let app = entry(&*volume, None, "!App");
        put(&mut disc, Some(&app), "!Run", b"Run <Obey$Dir>.!RunImage\n");
        disc.make_folder(Some(&app), "Inner").unwrap();
        sound(&disc);
        let volume = reopened(&disc, "t.adf");
        assert_eq!(names(&*volume, None), ["!App", "Big", "Code", "Empty", "Old", "Read\u{A0}Me.tx"]);
        assert_eq!(volume.read(&entry(&*volume, None, "Big")).unwrap(), big);
        let text = entry(&*volume, None, "Read\u{A0}Me.tx");
        assert_eq!((text.kind.as_str(), volume.read(&text).unwrap()), ("Text", b"caf\xE9\nline\n".to_vec()));
        assert_eq!(entry(&*volume, None, "Code").kind, "Absolute");
        assert_eq!(entry(&*volume, None, "Old").acorn, Some(Filed { load: 0x8000, exec: 0x8004 }));
        assert_eq!(entry(&*volume, Some(&app), "!Run").kind, "Obey");
        // Replacing needs to be asked for, then keeps the name and gives the old space back.
        let mut again = disc.guess("big", b"small");
        assert!(disc.add(None, &again).unwrap_err().starts_with(super::super::ALREADY));
        again.replace = true;
        disc.add(None, &again).unwrap();
        sound(&disc);
        assert!(disc.delete(None, &app).unwrap_err().contains("things in it"));
        assert!(disc.rename(None, &app, "code").is_err());
        disc.rename(None, &app, "!Better").unwrap();
        let volume = reopened(&disc, "t.adf");
        let better = entry(&*volume, None, "!Better");
        assert_eq!(names(&*volume, Some(&better)), ["Inner", "!Run"]);
        for name in ["Inner", "!Run"] {
            disc.delete(Some(&better), &entry(&*volume, Some(&better), name)).unwrap();
        }
        for e in volume.list(None).unwrap() {
            disc.delete(None, &e).unwrap();
        }
        sound(&disc);
        assert_eq!(disc.free(), empty, "{shape:?} has all its space back");
    }
}

#[test]
fn a_file_larger_than_any_gap_goes_in_fragments() {
    for shape in [Shape::E, Shape::F] {
        let mut disc = Disc::open(blank(shape, "")).unwrap();
        let count = if shape == Shape::E { 19 } else { 39 };
        for n in 0..count {
            put(&mut disc, None, &format!("F{n}"), &vec![n as u8; 40_000]);
        }
        let volume = reopened(&disc, "t.adf");
        for n in (0..count).step_by(2) {
            disc.delete(None, &entry(&*volume, None, &format!("F{n}"))).unwrap();
        }
        let big: Vec<u8> = (0..350_000u32).map(|i| (i ^ i >> 8) as u8).collect();
        put(&mut disc, None, "Big", &big);
        sound(&disc);
        let volume = reopened(&disc, "t.adf");
        assert_eq!(volume.read(&entry(&*volume, None, "Big")).unwrap(), big);
        assert_eq!(volume.read(&entry(&*volume, None, "F3")).unwrap(), vec![3; 40_000]);
        // One that doesn't fit changes nothing.
        let before = disc.bytes().to_vec();
        let wanted = disc.guess("More", &vec![1; 900_000]);
        assert!(disc.add(None, &wanted).unwrap_err().contains("free"));
        assert_eq!(disc.bytes(), before);
    }
}

#[test]
fn full_directories_and_damaged_discs_are_refused() {
    for shape in SHAPES {
        let mut disc = Disc::open(blank(shape, "")).unwrap();
        for n in 0..77 {
            put(&mut disc, None, &format!("F{n}"), &[n as u8; 30]);
        }
        sound(&disc);
        assert!(disc.add(None, &disc.guess("More", b"x")).unwrap_err().contains("77 entries"));
        let good = disc.bytes().to_vec();
        let root = disc.places(disc.root, 1).unwrap()[0].0;
        // A letter of the first file's name, and a bit of the map.
        let map = if let Space::New(map) = &disc.space { map.at } else { 0 };
        for at in [root + 5, map + 70] {
            let mut broken = good.clone();
            broken[at] ^= 1;
            assert!(Disc::open(broken).is_err(), "{shape:?} byte {at}");
        }
    }
}

#[test]
fn types_and_dates_come_from_the_name_the_file_or_what_it_holds() {
    let when = std::time::UNIX_EPOCH + std::time::Duration::from_secs(700_000_000);
    let mut file = guess("letter.txt", b"Dear Sir\r\n");
    file.modified = Some(when);
    let (bytes, filed) = prepared(&file).unwrap();
    assert_eq!((bytes.as_slice(), filed.kind(), filed.when()), (b"Dear Sir\n".as_slice(), Some(0xFFF), Some(when)));
    // What came from RISC OS is never changed, and choosing another type keeps its date.
    let mut back = guess("Letter,fff", b"a\r\nb");
    back.acorn = Some(Filed::typed(0xFFF, when));
    assert_eq!(prepared(&back).unwrap(), (b"a\r\nb".to_vec(), Filed::typed(0xFFF, when)));
    back.kind = "Data".into();
    assert_eq!(prepared(&back).unwrap().1, Filed::typed(0xFFD, when));
    assert_eq!(guess("x,abc", b"").kind, "Type &ABC");
    let basic = guess("hello.bas", b"10 PRINT 1\n");
    assert_eq!((basic.name.as_str(), basic.kind.as_str()), ("hello", "BASIC"));
    assert!(basic_more::looks_like_bbc(&prepared(&basic).unwrap().0));
    assert!(kinds().iter().all(|k| k.name == ADDRESSES || type_named(k.name).is_some()));
}

/// The real RISC OS discs, if they're here: beside the tree, or where this PC keeps them.
pub fn real_discs() -> Vec<(PathBuf, Vec<u8>)> {
    let Some(root) = ["../testmedia", "/mnt/h/Limoniter/testmedia"].iter().map(Path::new).find(|p| p.is_dir()) else {
        return Vec::new();
    };
    let files = std::fs::read_dir(root).unwrap().flatten().filter_map(|f| std::fs::read_dir(f.path()).ok()).flat_map(|d| d.flatten().map(|f| f.path()));
    let mut out: Vec<_> = files
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("adf")))
        .filter_map(|p| std::fs::read(&p).ok().map(|b| (p, b)))
        .filter(|(_, b)| looks_like(b) && open(Arc::new(b.clone()), "t.adf").is_ok_and(|v| v.describe().starts_with("Acorn")))
        .collect();
    out.sort();
    out
}

#[test]
fn changes_to_real_discs_leave_their_other_files_alone() {
    for (path, bytes) in real_discs() {
        // Opening one checks the map's and the root's check bytes as they came; `sound` checks every directory's.
        let mut disc = Disc::open(bytes).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        sound(&disc);
        let before = everything(&disc);
        let mut free = disc.free();
        // Every zone written again from what was read of it is the same, bit for bit.
        if let Space::New(map) = &disc.space {
            let mut copy = disc.disc.clone();
            (0..map.zones.len()).for_each(|n| map.write_zone(n, &mut copy));
            assert!(copy == disc.disc, "{}", path.display());
        }
        disc.make_folder(None, "NewDir").unwrap();
        let folder = entry(&*reopened(&disc, "t.adf"), None, "NewDir");
        let fill = vec![0x55; disc.free().unwrap() as usize - 8192];
        put(&mut disc, Some(&folder), "Fill", &fill);
        sound(&disc);
        let after = everything(&disc);
        assert!(before.iter().all(|(name, file)| after.get(name) == Some(file)), "{}", path.display());
        assert_eq!(after.len(), before.len() + 1);
        let volume = reopened(&disc, "t.adf");
        disc.delete(Some(&folder), &entry(&*volume, Some(&folder), "Fill")).unwrap();
        disc.delete(None, &folder).unwrap();
        assert_eq!((disc.free(), everything(&disc)), (free, before.clone()));
        // Every file goes, one at a time, sharing a fragment or not, and the rest stay whole.
        let mut left = before;
        while !left.is_empty() {
            let name = left.keys().next().unwrap().clone();
            let volume = reopened(&disc, "t.adf");
            let mut folder: Option<Entry> = None;
            let mut parts: Vec<&str> = name[1..].split('/').collect();
            let leaf = parts.pop().unwrap();
            for part in parts {
                folder = Some(entry(&*volume, folder.as_ref(), part));
            }
            disc.delete(folder.as_ref(), &entry(&*volume, folder.as_ref(), leaf)).unwrap();
            left.remove(&name);
            assert!(disc.free() >= free);
            free = disc.free();
            if left.len().is_multiple_of(7) {
                sound(&disc);
                assert!(everything(&disc) == left, "{} after {name} went", path.display());
            }
        }
    }
}

/// David Boddie's ADFSlib reads the files back, from an E disc and an F one.
#[test]
fn adfslib_reads_the_written_discs() {
    let lib = Path::new("/root/refmedia/acorn-tools/adfslib");
    if !lib.join("ADFSlib.py").is_file() {
        return;
    }
    for shape in SHAPES {
        let dir = std::env::temp_dir().join(format!("limoniter-riscos-{shape:?}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut disc = Disc::open(blank(shape, "Ref")).unwrap();
        let code: Vec<u8> = (0..70_000u32).map(|i| (i * 11) as u8).collect();
        disc.make_folder(None, "Games").unwrap();
        let games = entry(&*reopened(&disc, "t.adf"), None, "Games");
        put(&mut disc, Some(&games), "Code,ff8", &code);
        put(&mut disc, None, "Note", b"hello\n");
        let path = dir.join("t.adf");
        std::fs::write(&path, disc.bytes()).unwrap();
        let script = "import sys\nsys.path.insert(0, sys.argv[1])\nimport ADFSlib\ndisc = ADFSlib.ADFSdisc(open(sys.argv[2], 'rb'))\nfor f in disc.files:\n    if isinstance(f, ADFSlib.ADFSdirectory):\n        for g in f.files:\n            print(f.name + '.' + g.name, len(g.data), hex(g.load_address))\n            open(sys.argv[3], 'wb').write(g.data)\n    else:\n        print(f.name, len(f.data), hex(f.load_address))\n";
        let out = dir.join("code.bin");
        let run = crate::platform::command("python3").arg("-I").arg("-c").arg(script).arg(lib).arg(&path).arg(&out).output().unwrap();
        let text = String::from_utf8_lossy(&run.stdout).to_string();
        assert!(run.status.success(), "{shape:?} {}{text}", String::from_utf8_lossy(&run.stderr));
        assert!(text.contains("Games.Code 70000 0xfffff8") && text.contains("Note 6 0xffffff"), "{shape:?} {text}");
        assert_eq!(std::fs::read(&out).unwrap(), code, "{shape:?}");
        std::fs::remove_dir_all(dir).ok();
    }
}

/// Every BASIC program on the real discs, listed and tokenised again, is the program it was.
#[test]
fn real_basic_v_programs_come_back_byte_for_byte() {
    let (mut same, mut lines) = (0, 0);
    let mut differ = Vec::new();
    for (path, bytes) in real_discs() {
        for (name, (filed, program)) in everything(&Disc::open(bytes).unwrap()) {
            if filed.kind() != Some(0xFFB) {
                continue;
            }
            let listing = basic_more::list_bbc(&program);
            let place = format!("{} {name}", path.file_name().unwrap().to_string_lossy());
            let made = basic_more::tokenise_basic_v(&listing.lines).unwrap_or_else(|e| panic!("{place}: {e}"));
            let (mut a, mut b) = (program.as_slice(), made.as_slice());
            let mut whole = true;
            for line in &listing.lines {
                let (x, y) = (a.split_at(a[3].into()), b.split_at(b[3].into()));
                lines += 1;
                if x.0 != y.0 {
                    whole = false;
                    differ.push(format!("{place}: {line}\n  was  {:02X?}\n  made {:02X?}", &x.0[4..], &y.0[4..]));
                }
                (a, b) = (x.1, y.1);
            }
            same += usize::from(whole);
        }
    }
    eprintln!("{same} programs and {} of {lines} lines came back the same", lines - differ.len());
    assert!(differ.is_empty(), "{} lines differ:\n{}", differ.len(), differ.iter().take(60).cloned().collect::<Vec<_>>().join("\n"));
}

#[test]
fn the_boot_option_is_set_on_every_format() {
    for shape in [Shape::D, Shape::E, Shape::F] {
        let mut disc = Disc::open(blank(shape, "Boots")).unwrap();
        disc.set_boot_option(2);
        sound(&disc);
        let at = match shape {
            Shape::D => 0x1FD,
            Shape::E => 11,
            Shape::F => 0xC6800 + 11,
        };
        assert_eq!(Disc::open(disc.disc.clone()).unwrap().disc[at], 2);
    }
}

/// RISC OS 2 marks the directories it makes on a D disc "Hugo", as the BBC's are.
#[test]
fn either_mark_is_read_and_kept() {
    let mut disc = blank(Shape::D, "Marks");
    disc[0x401..0x405].copy_from_slice(b"Hugo");
    disc[0xBFB..0xBFF].copy_from_slice(b"Hugo");
    disc[0xBFF] = directory_check(&disc[0x400..0xC00]);
    assert!(looks_like(&disc) && crate::archimedes_run::is_disc(&disc));
    let mut disc = Disc::open(disc).unwrap();
    put(&mut disc, None, "File", b"text");
    sound(&disc);
    assert_eq!(&disc.disc[0x401..0x405], b"Hugo");
    assert_eq!(everything(&disc).len(), 1);
}

/// RISC OS gives an empty file no space, and says the map is wrong if it has some.
#[test]
fn empty_files_take_no_space() {
    for shape in [Shape::D, Shape::E, Shape::F] {
        let mut disc = Disc::open(blank(shape, "Empty")).unwrap();
        let free = disc.free();
        put(&mut disc, None, "Nothing", b"");
        assert_eq!(disc.free(), free);
        assert_eq!(everything(&disc).values().next().map(|(_, bytes)| bytes.len()), Some(0));
        let nothing = entry(&*reopened(&disc, "t.adf"), None, "Nothing");
        disc.delete(None, &nothing).unwrap();
        assert_eq!(disc.free(), free);
        sound(&disc);
    }
}
