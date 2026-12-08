use super::doc::*;
use std::path::Path;

fn media() -> Vec<std::path::PathBuf> {
    let dir = Path::new("/mnt/h/Limoniter/testmedia/trackers");
    let mut v: Vec<_> = std::fs::read_dir(dir).map(|d| d.flatten().map(|e| e.path()).collect()).unwrap_or_default();
    v.sort();
    v
}

#[test]
fn protrackers_own_modules_save_back_unchanged() {
    let mut checked = 0;
    for path in media() {
        let name = path.file_name().unwrap().to_string_lossy().to_lowercase();
        if !name.ends_with(".mod") {
            continue;
        }
        let bytes = std::fs::read(&path).unwrap();
        let Ok(m) = Module::read_mod(&bytes) else { continue };
        let back = m.to_bytes();
        assert_eq!(back.len(), bytes.len(), "{name}: length");
        let at = back.iter().zip(&bytes).position(|(a, b)| a != b);
        assert_eq!(at, None, "{name}: first difference");
        checked += 1;
    }
    eprintln!("{checked} modules round-tripped");
}

#[test]
fn fasttrackers_modules_save_back_and_read_the_same() {
    let (mut same, mut total) = (0, 0);
    for path in media() {
        let name = path.file_name().unwrap().to_string_lossy().to_lowercase();
        if !name.ends_with(".xm") {
            continue;
        }
        let bytes = std::fs::read(&path).unwrap();
        let m = Module::read_xm(&bytes).unwrap();
        let back = m.to_bytes();
        let again = Module::read_xm(&back).unwrap();
        assert_eq!(again, m, "{name}: read back");
        total += 1;
        if back == bytes {
            same += 1;
        } else {
            let at = back.iter().zip(&bytes).position(|(a, b)| a != b);
            eprintln!("{name}: differs at {at:?} (lengths {} and {})", back.len(), bytes.len());
        }
    }
    eprintln!("{same} of {total} identical");
}
