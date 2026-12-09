use super::*;

fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("limoniter-pictures-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn names_are_found_in_running_text() {
    let text = "Saved `/tmp/shot.png`, then \"C:\\Users\\a\\b.JPG\". See [it](shots/c.webp) and ./d.gif, (e.bmp) and https://x.example/f.png. Also /x/g.svg: done. And \\\\wsl.localhost\\U\\tmp\\h.jpeg! Again /tmp/shot.png.";
    assert_eq!(names_in(text), ["/tmp/shot.png", "C:\\Users\\a\\b.JPG", "shots/c.webp", "./d.gif", "e.bmp", "/x/g.svg", "\\\\wsl.localhost\\U\\tmp\\h.jpeg"]);
    assert!(names_in("no pictures, a.txt, png, .png and a/png").is_empty());
    assert_eq!(names_in("file:///tmp/a.png"), ["/tmp/a.png"]);
}

#[test]
fn only_pictures_that_exist_are_kept_and_relative_ones_are_the_sessions() {
    let dir = folder("exist");
    std::fs::create_dir_all(dir.join("shots")).unwrap();
    std::fs::write(dir.join("shots/a.png"), b"x").unwrap();
    std::fs::write(dir.join("b.png"), b"x").unwrap();
    let text = format!("shots/a.png and {} and missing.png and /nowhere/c.png and shots/a.png", dir.join("b.png").display());
    assert_eq!(existing(&text, &dir), [dir.join("shots/a.png"), dir.join("b.png")]);
    // A folder named like a picture isn't one.
    std::fs::create_dir_all(dir.join("d.png")).unwrap();
    assert!(existing("d.png", &dir).is_empty());
}

#[test]
fn a_picture_is_unopened_once() {
    let dir = folder("once");
    std::fs::write(dir.join("a.png"), b"x").unwrap();
    let mut seen = HashSet::new();
    let texts = vec![format!("{}", dir.join("a.png").display()), "again a.png".to_string()];
    assert_eq!(unopened(&texts, &dir, &mut seen), [dir.join("a.png")]);
    assert!(unopened(&texts, &dir, &mut seen).is_empty());
}

#[test]
fn the_name_check_ignores_case() {
    assert!(is_picture_name("A.PNG") && is_picture_name("x/y.Svg") && !is_picture_name("x.pngx"));
}
