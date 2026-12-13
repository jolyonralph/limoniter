use super::*;
use crate::pdf_read::PdfFile;

/// A grey PNG, made with the `png` crate.
fn png_of(width: u32, height: u32, pixel: impl Fn(u32, u32) -> u8) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(png::ColorType::Grayscale);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().unwrap();
        let data: Vec<u8> = (0..height).flat_map(|y| (0..width).map(move |x| (x, y))).map(|(x, y)| pixel(x, y)).collect();
        writer.write_image_data(&data).unwrap();
    }
    out
}

#[test]
fn pictures_become_the_pages_of_a_pdf_that_renders_back_to_them() {
    let first = png_of(300, 200, |x, y| ((x * 3 + y) % 256) as u8);
    let second = png_of(120, 160, |x, _| if x % 8 < 4 { 30 } else { 240 });
    let pdf = pdf_from_pictures(&[("a.png".into(), first), ("b.png".into(), second)]).unwrap();
    let file = PdfFile::open(pdf).unwrap();
    assert_eq!(file.page_count(), 2);
    assert!((file.scan_dpi(0).unwrap() - 150.0).abs() < 1.0);
    let page = file.render(0, 150.0).unwrap();
    assert!(page.scanned);
    assert!((page.width as i32 - 300).abs() <= 1 && (page.height as i32 - 200).abs() <= 1, "{}x{}", page.width, page.height);
    // The grey is what the picture held, within a level.
    let grey = Grey::from_rgb(page.width, page.height, &page.rgb);
    let at = |x: u32, y: u32| i32::from(grey.pixels[(y * grey.width + x) as usize]);
    for (x, y) in [(10u32, 10u32), (100, 50), (250, 150)] {
        assert!((at(x, y) - ((x * 3 + y) % 256) as i32).abs() <= 8, "({x},{y}): {} vs {}", at(x, y), (x * 3 + y) % 256);
    }
    let second = file.render(1, 150.0).unwrap();
    assert!((second.width as i32 - 120).abs() <= 1);
}

#[test]
fn no_pictures_and_things_that_arent_pictures_are_said_so() {
    assert!(pdf_from_pictures(&[]).is_err());
    let why = pdf_from_pictures(&[("notes.txt".into(), b"just words".to_vec())]).unwrap_err();
    assert!(why.contains("notes.txt"), "{why}");
}

#[test]
fn a_set_is_made_in_the_data_folder_and_the_same_set_is_the_same_file() {
    let dir = std::env::temp_dir().join(format!("limoniter-test-data-{}", std::process::id())).join("paper-pictures");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let files: Vec<PathBuf> = (0..3)
        .map(|i| {
            let path = dir.join(format!("page {i}.png"));
            std::fs::write(&path, png_of(64, 64, |x, y| (x + y + i * 20) as u8)).unwrap();
            path
        })
        .collect();
    let made = make_set(&files, &dir.join("data")).unwrap();
    assert!(made.starts_with(dir.join("data").join("paper").join("sets")), "{}", made.display());
    assert!(made.file_name().unwrap().to_string_lossy().contains("page 0") && made.to_string_lossy().ends_with("(3 pictures).pdf"));
    assert_eq!(PdfFile::open(std::fs::read(&made).unwrap()).unwrap().page_count(), 3);
    assert_eq!(make_set(&files, &dir.join("data")).unwrap(), made);
    // It opens as a Paper tab like any PDF.
    let tab = crate::paper_tab::PaperTab::open(&made, Some(&dir.join("data"))).unwrap();
    assert_eq!(tab.pages, 3);
    assert!(make_set(&[dir.join("missing.png")], &dir.join("data")).is_err());
}

#[test]
fn picture_names_are_told_from_the_rest() {
    for name in ["page.JPG", "scan.jpeg", "p1.png", "x.webp"] {
        assert!(is_picture_name(name), "{name}");
    }
    for name in ["notes.txt", "mag.pdf", "png"] {
        assert!(!is_picture_name(name), "{name}");
    }
}
