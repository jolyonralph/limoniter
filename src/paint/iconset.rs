//! Icon sets from a picture: the favicon files a web site wants (with its manifest and the HTML lines that name them),
//! a Windows `.ico` and a macOS `.icns`. The picture is best drawn at 512 pixels or more; the smaller sizes are made
//! from it, unless a layer is named for a size ("16", "32" or "16x16"), whose top left corner of that size is used
//! as it is, so that small icons can be drawn pixel by pixel.

use super::flatten;
use super::icofile::{self, IconImage};
use super::page::Page;
use crate::i18n::tr;

/// The sizes inside a Windows icon.
pub const WINDOWS_SIZES: [usize; 6] = [16, 24, 32, 48, 64, 256];
/// The sizes inside the favicon's `.ico`.
pub const FAVICON_ICO_SIZES: [usize; 3] = [16, 32, 48];
/// The sizes inside a macOS icon.
pub const MAC_SIZES: [usize; 7] = [16, 32, 64, 128, 256, 512, 1024];

/// The size a layer's name asks for: "16", "32 px", "16x16" or "16\u{D7}16" (the two numbers alike).
pub fn size_of_name(name: &str) -> Option<usize> {
    let t = name.trim().to_lowercase();
    let t = t.strip_suffix("px").unwrap_or(&t).trim();
    let t = t.replace('\u{D7}', "x");
    let (a, b) = match t.split_once('x') {
        Some((a, b)) => (a.trim(), Some(b.trim())),
        None => (t.as_str(), None),
    };
    let n: usize = a.parse().ok()?;
    if let Some(b) = b
        && b.parse::<usize>().ok() != Some(n)
    {
        return None;
    }
    (1..=2048).contains(&n).then_some(n)
}

/// What an icon is made from: the picture, and the sizes drawn by hand.
pub struct Source {
    master: IconImage,
    exact: Vec<(usize, IconImage)>,
}

impl Source {
    /// The picture's layers without the ones named for a size are the picture; those are the hand-drawn sizes. When
    /// every layer is named for a size (as in an opened `.ico`), the largest is the picture.
    pub fn new(page: &Page) -> Result<Source, String> {
        let named = |l: &super::page::Layer| size_of_name(&l.props.name);
        let mut exact: Vec<(usize, IconImage)> = Vec::new();
        for l in &page.layers {
            if let Some(n) = named(l)
                && n <= l.width.min(l.height)
                && !exact.iter().any(|(m, _)| *m == n)
            {
                exact.push((n, IconImage::new(l.width, l.height, super::files::layer_rgba(page, l)).corner(n, n)));
            }
        }
        let slots: Vec<_> = flatten::slots(page).into_iter().filter(|s| named(s.layer).is_none()).collect();
        let master = if slots.is_empty() {
            let (_, big) = exact.iter().max_by_key(|(n, _)| *n).ok_or_else(|| tr("There is nothing to make an icon from.").to_string())?;
            big.clone()
        } else {
            let mut rgba = Vec::with_capacity(page.width * page.height * 4);
            for y in 0..page.height as i32 {
                for x in 0..page.width as i32 {
                    match flatten::composite(&slots, &page.palette, x, y) {
                        Some(px) if px.index.is_none() || px.index != page.palette.transparent => {
                            rgba.extend_from_slice(&[px.rgb[0], px.rgb[1], px.rgb[2], (px.alpha * 255.0).round() as u8]);
                        }
                        _ => rgba.extend_from_slice(&[0, 0, 0, 0]),
                    }
                }
            }
            IconImage::new(page.width, page.height, rgba).squared()
        };
        Ok(Source { master, exact })
    }

    /// The sizes drawn by hand, smallest first.
    pub fn own_sizes(&self) -> Vec<usize> {
        let mut v: Vec<usize> = self.exact.iter().map(|(n, _)| *n).collect();
        v.sort_unstable();
        v
    }

    /// The icon at a size: the layer named for it, if there is one, else the picture scaled.
    pub fn at(&self, size: usize) -> IconImage {
        match self.exact.iter().find(|(n, _)| *n == size) {
            Some((_, im)) => im.clone(),
            None => icofile::resize(&self.master, size, size),
        }
    }

    pub fn master_size(&self) -> usize {
        self.master.width
    }
}

/// What to make, and the words and colours that go into the manifest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub favicon: bool,
    pub windows: bool,
    pub mac: bool,
    /// The name of the Windows and macOS files, without an ending.
    pub stem: String,
    pub name: String,
    pub short_name: String,
    pub theme: [u8; 3],
    pub background: [u8; 3],
}

impl Choice {
    pub fn new(stem: &str) -> Choice {
        let stem = if stem.trim().is_empty() { "icon" } else { stem.trim() };
        Choice { favicon: true, windows: false, mac: false, stem: stem.to_string(), name: stem.to_string(), short_name: stem.chars().take(12).collect(), theme: [255, 255, 255], background: [255, 255, 255] }
    }

    pub fn any(&self) -> bool {
        self.favicon || self.windows || self.mac
    }
}

fn hex(c: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

/// A name that is safe as a file's: no folders, and nothing a file system refuses.
fn file_stem(stem: &str) -> String {
    let s: String = stem.chars().map(|c| if c.is_alphanumeric() || matches!(c, '-' | '_' | ' ' | '.') { c } else { '_' }).collect();
    let s = s.trim().trim_matches('.').to_string();
    if s.is_empty() { "icon".to_string() } else { s }
}

/// The favicon's PNG files, by name and size.
const FAVICON_PNGS: [(&str, usize); 5] = [("favicon-16x16.png", 16), ("favicon-32x32.png", 32), ("apple-touch-icon.png", 180), ("android-chrome-192x192.png", 192), ("android-chrome-512x512.png", 512)];

/// `site.webmanifest`, as the web's manifest format says it.
fn manifest(choice: &Choice) -> String {
    let icon = |src: &str, size: usize| serde_json::json!({ "src": format!("/{src}"), "sizes": format!("{size}x{size}"), "type": "image/png" });
    let value = serde_json::json!({
        "name": choice.name,
        "short_name": choice.short_name,
        "icons": [icon("android-chrome-192x192.png", 192), icon("android-chrome-512x512.png", 512)],
        "theme_color": hex(choice.theme),
        "background_color": hex(choice.background),
        "display": "standalone",
    });
    let mut text = serde_json::to_string_pretty(&value).unwrap_or_default();
    text.push('\n');
    text
}

/// The lines for a page's `<head>` that name the favicon set.
pub fn link_lines(choice: &Choice) -> String {
    format!(
        "<link rel=\"apple-touch-icon\" sizes=\"180x180\" href=\"/apple-touch-icon.png\">\n\
         <link rel=\"icon\" type=\"image/png\" sizes=\"32x32\" href=\"/favicon-32x32.png\">\n\
         <link rel=\"icon\" type=\"image/png\" sizes=\"16x16\" href=\"/favicon-16x16.png\">\n\
         <link rel=\"icon\" href=\"/favicon.ico\" sizes=\"any\">\n\
         <link rel=\"manifest\" href=\"/site.webmanifest\">\n\
         <meta name=\"theme-color\" content=\"{}\">\n",
        hex(choice.theme)
    )
}

/// The name of the Windows and macOS files: the picture's name, and never `favicon` when the favicon set is made too,
/// since the set owns `favicon.ico`.
fn stem_of(choice: &Choice) -> String {
    match file_stem(&choice.stem) {
        s if choice.favicon && s.eq_ignore_ascii_case("favicon") => "icon".to_string(),
        s => s,
    }
}

/// The names of the files the choice makes, in the order `build` makes them.
pub fn file_names(choice: &Choice) -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    if choice.favicon {
        v.push("favicon.ico".into());
        v.extend(FAVICON_PNGS.iter().map(|(n, _)| n.to_string()));
        v.push("site.webmanifest".into());
    }
    let stem = stem_of(choice);
    if choice.windows {
        v.push(format!("{stem}.ico"));
    }
    if choice.mac {
        v.push(format!("{stem}.icns"));
    }
    v
}

/// Every file the choice asks for, as (name, bytes).
pub fn build(source: &Source, choice: &Choice) -> Result<Vec<(String, Vec<u8>)>, String> {
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    if choice.favicon {
        let ico: Vec<IconImage> = FAVICON_ICO_SIZES.iter().map(|&s| source.at(s)).collect();
        files.push(("favicon.ico".into(), icofile::ico_bytes(&ico)?));
        for (name, size) in FAVICON_PNGS {
            files.push((name.into(), source.at(size).png()?));
        }
        files.push(("site.webmanifest".into(), manifest(choice).into_bytes()));
    }
    let stem = stem_of(choice);
    if choice.windows {
        let images: Vec<IconImage> = WINDOWS_SIZES.iter().map(|&s| source.at(s)).collect();
        files.push((format!("{stem}.ico"), icofile::ico_bytes(&images)?));
    }
    if choice.mac {
        let images: Vec<IconImage> = MAC_SIZES.iter().map(|&s| source.at(s)).collect();
        files.push((format!("{stem}.icns"), icofile::icns_bytes(&images)?));
    }
    Ok(files)
}

/// A picture as a Windows icon, for saving a picture as `.ico`.
pub fn windows_icon(page: &Page) -> Result<Vec<u8>, String> {
    let source = Source::new(page)?;
    let images: Vec<IconImage> = WINDOWS_SIZES.iter().map(|&s| source.at(s)).collect();
    icofile::ico_bytes(&images)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paint::format::{self, Format};
    use crate::paint::page::{Ink, Layer, Surface};

    /// A true-colour picture of `size` filled with one colour on one layer.
    fn page_of(size: usize, c: [u8; 3]) -> Page {
        let mut f = format::preset("modern-icon-512").unwrap();
        f.width = size;
        f.height = size;
        let mut page = Page::new(f);
        page.stroke("fill", |p| {
            for y in 0..size as i32 {
                for x in 0..size as i32 {
                    p.plot(x, y, Ink::Rgb(c));
                }
            }
        });
        page
    }

    #[test]
    fn layer_names_that_ask_for_a_size() {
        for (name, size) in [("16", Some(16)), (" 32 ", Some(32)), ("16x16", Some(16)), ("48 \u{D7} 48", Some(48)), ("64px", Some(64)), ("16x32", None), ("Background", None), ("", None), ("0", None)] {
            assert_eq!(size_of_name(name), size, "{name:?}");
        }
    }

    #[test]
    fn the_favicon_set_has_its_files_and_a_manifest_that_reads_back() {
        let page = page_of(64, [200, 30, 40]);
        let source = Source::new(&page).unwrap();
        let mut choice = Choice::new("shop");
        choice.name = "The Shop".into();
        choice.short_name = "Shop".into();
        choice.theme = [0x12, 0x34, 0x56];
        choice.background = [0xff, 0xee, 0xdd];
        let files = build(&source, &choice).unwrap();
        let names: Vec<&str> = files.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, ["favicon.ico", "favicon-16x16.png", "favicon-32x32.png", "apple-touch-icon.png", "android-chrome-192x192.png", "android-chrome-512x512.png", "site.webmanifest"]);
        let get = |n: &str| &files.iter().find(|(f, _)| f == n).unwrap().1;
        // The .ico holds 16, 32 and 48.
        let ico = icofile::read_ico(get("favicon.ico")).unwrap();
        assert_eq!(ico.iter().map(|i| i.width).collect::<Vec<_>>(), [16, 32, 48]);
        // Each PNG is its size, and the picture's colour.
        for (name, size) in FAVICON_PNGS {
            let (w, h, rgba) = super::super::files::decode_rgba(get(name)).unwrap();
            assert_eq!((w, h), (size, size), "{name}");
            assert_eq!(&rgba[..4], &[200, 30, 40, 255], "{name}");
        }
        let m: serde_json::Value = serde_json::from_slice(get("site.webmanifest")).unwrap();
        assert_eq!((m["name"].as_str(), m["short_name"].as_str()), (Some("The Shop"), Some("Shop")));
        assert_eq!(m["theme_color"], "#123456");
        assert_eq!(m["background_color"], "#ffeedd");
        let icons = m["icons"].as_array().unwrap();
        assert_eq!(icons.len(), 2);
        assert_eq!((icons[0]["src"].as_str(), icons[0]["sizes"].as_str(), icons[0]["type"].as_str()), (Some("/android-chrome-192x192.png"), Some("192x192"), Some("image/png")));
        assert_eq!(icons[1]["sizes"], "512x512");
    }

    #[test]
    fn the_windows_and_mac_icons_have_every_size_and_names_do_not_clash() {
        let page = page_of(300, [10, 90, 20]);
        let source = Source::new(&page).unwrap();
        let mut choice = Choice::new("favicon");
        (choice.favicon, choice.windows, choice.mac) = (true, true, true);
        let files = build(&source, &choice).unwrap();
        let get = |n: &str| files.iter().find(|(f, _)| f == n).map(|(_, b)| b.clone());
        let ico = icofile::read_ico(&get("icon.ico").expect("the Windows icon is not called favicon.ico")).unwrap();
        assert_eq!(ico.iter().map(|i| i.width).collect::<Vec<_>>(), WINDOWS_SIZES);
        assert_eq!(get("favicon.ico").map(|b| icofile::read_ico(&b).unwrap().len()), Some(3));
        let icns = get("icon.icns").unwrap();
        assert_eq!(&icns[..4], b"icns");
        assert_eq!(u32::from_be_bytes(icns[4..8].try_into().unwrap()) as usize, icns.len());
        assert_eq!(&icns[8..12], b"icp4");
        // Only what is ticked is made.
        choice.favicon = false;
        choice.mac = false;
        let only = build(&source, &choice).unwrap();
        assert_eq!(only.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(), ["favicon.ico"]);
        choice.windows = false;
        assert!(!choice.any());
        let all = Choice { favicon: true, windows: true, mac: true, ..Choice::new("favicon") };
        assert_eq!(file_names(&all), build(&source, &all).unwrap().iter().map(|(n, _)| n.clone()).collect::<Vec<_>>());
    }

    #[test]
    fn the_html_lines_name_the_files_made() {
        let mut choice = Choice::new("x");
        choice.theme = [1, 2, 3];
        let lines = link_lines(&choice);
        assert!(lines.contains("<link rel=\"icon\" type=\"image/png\" sizes=\"32x32\" href=\"/favicon-32x32.png\">"));
        assert!(lines.contains("<link rel=\"icon\" type=\"image/png\" sizes=\"16x16\" href=\"/favicon-16x16.png\">"));
        assert!(lines.contains("<link rel=\"apple-touch-icon\" sizes=\"180x180\" href=\"/apple-touch-icon.png\">"));
        assert!(lines.contains("<link rel=\"manifest\" href=\"/site.webmanifest\">"));
        assert!(lines.contains("<meta name=\"theme-color\" content=\"#010203\">"));
        // Every file the lines name is one the set makes.
        let files = build(&Source::new(&page_of(32, [0, 0, 0])).unwrap(), &choice).unwrap();
        for part in lines.split("href=\"/").skip(1) {
            let name = part.split('"').next().unwrap();
            assert!(files.iter().any(|(n, _)| n == name), "{name}");
        }
    }

    #[test]
    fn a_layer_named_16_is_used_for_the_16_pixel_icon_and_nothing_else() {
        let mut page = page_of(64, [0, 0, 255]);
        let mut small = Layer::transparent(64, 64, false, "16");
        if let Surface::Rgb(v) = &mut small.surface {
            for y in 0..16 {
                for x in 0..16 {
                    v[y * 64 + x] = [255, 0, 0];
                    small.mask[y * 64 + x] = 255;
                }
            }
        }
        page.layers.push(small);
        let source = Source::new(&page).unwrap();
        assert_eq!(source.own_sizes(), [16]);
        let sixteen = source.at(16);
        assert_eq!((sixteen.width, sixteen.height), (16, 16));
        assert!(sixteen.rgba.chunks(4).all(|p| p == [255, 0, 0, 255]), "drawn by hand");
        let thirty_two = source.at(32);
        assert!(thirty_two.rgba.chunks(4).all(|p| p == [0, 0, 255, 255]), "the red corner isn't in the picture");
        let files = build(&source, &Choice::new("a")).unwrap();
        let (_, png) = files.iter().find(|(n, _)| n == "favicon-16x16.png").unwrap();
        assert_eq!(&super::super::files::decode_rgba(png).unwrap().2[..4], &[255, 0, 0, 255]);
        let ico = icofile::read_ico(&files[0].1).unwrap();
        assert_eq!(&ico[0].rgba[..4], &[255, 0, 0, 255]);
        assert_eq!(&ico[1].rgba[..4], &[0, 0, 255, 255]);
    }

    #[test]
    fn an_opened_icon_makes_its_own_sizes_again() {
        let bytes = icofile::ico_bytes(&[icofile::resize(&Source::new(&page_of(64, [5, 6, 7])).unwrap().master, 16, 16), Source::new(&page_of(64, [9, 9, 9])).unwrap().at(48)]).unwrap();
        let page = crate::paint::files::load("a.ico", bytes).unwrap();
        assert_eq!((page.width, page.height), (48, 48));
        let names: Vec<&str> = page.layers.iter().map(|l| l.props.name.as_str()).collect();
        assert_eq!(names, ["48", "16"]);
        assert!(page.layers[0].props.visible && !page.layers[1].props.visible);
        let source = Source::new(&page).unwrap();
        assert_eq!(source.own_sizes(), [16, 48]);
        assert_eq!(&source.at(16).rgba[..4], &[5, 6, 7, 255]);
        assert_eq!(source.master_size(), 48);
    }

    #[test]
    fn a_picture_that_is_not_square_is_centred_and_a_clear_one_stays_clear() {
        let mut f = Format::custom(40, 20, 4);
        f.kind = format::Kind::TrueColour;
        f.starts_clear = true;
        let mut page = Page::new(f);
        page.stroke("dot", |p| p.plot(0, 0, Ink::Rgb([1, 2, 3])));
        let source = Source::new(&page).unwrap();
        let big = source.at(40);
        assert_eq!((big.width, big.height), (40, 40));
        assert_eq!(big.rgba[3], 0);
        assert_eq!(&big.rgba[(10 * 40) * 4..(10 * 40) * 4 + 4], &[1, 2, 3, 255], "the top left pixel is now ten rows down");
    }
}
