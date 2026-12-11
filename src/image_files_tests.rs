//! The picture readers tried on files real programs wrote (ImageMagick and PIL; see `image_testdata/LICENSE.md`).

use crate::image_meta::report;

fn load(name: &str) -> Vec<u8> {
    std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/image_testdata").join(name)).unwrap()
}

fn fact(r: &crate::image_meta::Report, key: &str) -> String {
    r.summary.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone()).unwrap_or_default()
}

fn row(r: &crate::image_meta::Report, section: &str, key: &str) -> Option<String> {
    r.sections.iter().find(|s| s.title.contains(section)).and_then(|s| s.rows.iter().find(|(k, _)| k == key)).map(|(_, v)| v.clone())
}

#[test]
fn tiff_files_from_imagemagick_and_pil() {
    for (name, compression) in [("im-lzw.tif", "LZW"), ("pil-lzw.tif", "LZW"), ("im-be.tif", "None"), ("im-alpha.tif", "Deflate (Adobe)")] {
        let r = report(name, &load(name));
        assert_eq!(fact(&r, "Format"), "TIFF", "{name}");
        assert_eq!(fact(&r, "Size"), "16 \u{D7} 12 pixels", "{name}");
        assert_eq!(fact(&r, "Compression"), compression, "{name}");
        assert_eq!(fact(&r, "Bits per channel"), "8", "{name}");
    }
    assert_eq!(fact(&report("im-alpha.tif", &load("im-alpha.tif")), "Alpha"), "Yes");
    assert_eq!(fact(&report("im-lzw.tif", &load("im-lzw.tif")), "Alpha"), "No");
    // One written big-endian ("MM").
    let r = report("im-be.tif", &load("im-be.tif"));
    assert_eq!(row(&r, "EXIF / TIFF", "Byte order").as_deref(), Some("Big-endian (MM, Motorola)"));
}

#[test]
fn a_bigtiff_from_imagemagick_is_read() {
    let r = report("im-big.tif", &load("im-big.tif"));
    assert_eq!(fact(&r, "Format"), "BigTIFF");
    assert_eq!(fact(&r, "Size"), "16 \u{D7} 12 pixels");
    assert_eq!(fact(&r, "Compression"), "Deflate (Adobe)");
    assert_eq!(row(&r, "EXIF / TIFF", "Kind of TIFF").map(|v| v.starts_with("BigTIFF")), Some(true));
    assert_eq!(row(&r, "EXIF / TIFF", "Header"), None, "43 is not a strange magic number here");
    assert!(row(&r, "EXIF / TIFF", "Problem").is_none());
}

#[test]
fn webp_files_lossless_lossy_and_with_alpha() {
    for (name, compression, alpha) in [("im-lossless.webp", "Lossless (VP8L)", "No"), ("pil-lossy.webp", "Lossy (VP8)", "No"), ("pil-alpha.webp", "Lossless (VP8L)", "Yes")] {
        let r = report(name, &load(name));
        assert_eq!(fact(&r, "Format"), "WebP", "{name}");
        assert_eq!(fact(&r, "Size"), "16 \u{D7} 12 pixels", "{name}");
        assert_eq!(fact(&r, "Compression"), compression, "{name}");
        assert_eq!(fact(&r, "Alpha"), alpha, "{name}");
    }
}

#[test]
fn photoshop_files_with_and_without_an_extra_channel() {
    let r = report("im.psd", &load("im.psd"));
    assert_eq!(fact(&r, "Format"), "PSD (Photoshop)");
    assert_eq!(fact(&r, "Size"), "16 \u{D7} 12 pixels");
    assert_eq!(fact(&r, "Channels"), "3");
    assert_eq!(fact(&r, "Compression"), "RLE (PackBits)");
    assert_eq!(fact(&r, "Resolution"), "", "a file that gives no resolution doesn't get a made-up one");
    let r = report("im-alpha.psd", &load("im-alpha.psd"));
    assert_eq!(fact(&r, "Channels"), "4");
    assert!(fact(&r, "Alpha").starts_with("Yes"));
}

#[test]
fn targa_files_plain_and_run_length_coded() {
    // The plain one starts with the same bytes as a cursor file, and used to be read as one.
    let r = report("im.tga", &load("im.tga"));
    assert_eq!(fact(&r, "Format"), "TGA (Truevision Targa)");
    assert_eq!(fact(&r, "Size"), "16 \u{D7} 12 pixels");
    assert_eq!(fact(&r, "Compression"), "None");
    let r = report("im-rle.tga", &load("im-rle.tga"));
    assert_eq!(fact(&r, "Format"), "TGA (Truevision Targa)");
    assert_eq!(fact(&r, "Compression"), "RLE");
    assert_eq!(fact(&r, "Bits per pixel"), "24");
}

#[test]
fn pcx_files_in_true_colour_and_with_a_palette() {
    let r = report("im.pcx", &load("im.pcx"));
    assert_eq!(fact(&r, "Format"), "PCX (ZSoft PC Paintbrush)");
    assert_eq!(fact(&r, "Size"), "16 \u{D7} 12 pixels");
    assert_eq!(fact(&r, "Bit planes"), "3 planes of 8 bits (24 total)");
    let r = report("im-pal.pcx", &load("im-pal.pcx"));
    assert_eq!(fact(&r, "Palette"), "256 colours");
    assert_eq!(fact(&r, "Bits per pixel"), "8");
}

#[test]
fn heif_files_heic_and_avif() {
    let r = report("im.heic", &load("im.heic"));
    assert_eq!(fact(&r, "Format"), "HEIC (heic)");
    assert_eq!(fact(&r, "Compression"), "HEVC");
    assert_eq!(row(&r, "HEIF file", "Major brand").as_deref(), Some("heic"));
    let r = report("im.avif", &load("im.avif"));
    assert_eq!(fact(&r, "Format"), "AVIF (avif)");
    assert_eq!(fact(&r, "Size"), "16 \u{D7} 12 pixels");
    assert_eq!(fact(&r, "Compression"), "AV1");
}

#[test]
fn a_picture_made_in_the_background_arrives() {
    let bytes = load("im-big.tif");
    let mut details = crate::image_view::ImageDetails::start("im-big.tif".into(), bytes, None);
    assert!(details.is_loading() || details.report.summary.len() > 3);
    for _ in 0..500 {
        if details.poll() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(!details.is_loading());
    assert_eq!(fact(&details.report, "Format"), "BigTIFF");
}
