//! A LimAmp skin with a slice of a photo behind the main window's body. The photo is brought to the body's own
//! lightness first (darkened or lightened, and its contrasts turned down as far as the writing needs), so the body's
//! text and controls stay as readable as they are without it, and the displays keep their own glass.

use crate::limamp_skin::{Palette, Rgb, Sheet, Skin};
use crate::picture_theme::contrast;
use crate::quantise::Image as Photo;

/// The main window's size in pixels, which the photo is cut to.
const MAIN: (usize, usize) = (275, 116);

/// How much of the photo's own light and dark is kept, from most to least: the first that leaves the writing readable
/// on every pixel is used. Nothing kept at all is the plain body.
const KEPT: [f32; 7] = [0.7, 0.55, 0.4, 0.3, 0.2, 0.1, 0.0];

/// The contrast the body's text needs against every pixel of the picture behind it.
const NEEDED: f32 = 4.5;

/// A photo cut to the middle of the given shape and scaled to that size, each pixel the average of the ones it covers.
fn cut_to(photo: &Photo, w: usize, h: usize) -> Vec<Rgb> {
    if photo.width == 0 || photo.height == 0 || photo.rgba.len() < photo.width * photo.height * 4 {
        return vec![[128, 128, 128]; w * h];
    }
    // The largest part of the picture with the target's shape, from its middle.
    let (pw, ph) = (photo.width as f32, photo.height as f32);
    let scale = (pw / w as f32).min(ph / h as f32);
    let (cw, ch) = (w as f32 * scale, h as f32 * scale);
    let (x0, y0) = ((pw - cw) / 2.0, (ph - ch) / 2.0);
    let mut out = Vec::with_capacity(w * h);
    for y in 0..h {
        for x in 0..w {
            let (sx0, sx1) = (x0 + x as f32 * scale, x0 + (x + 1) as f32 * scale);
            let (sy0, sy1) = (y0 + y as f32 * scale, y0 + (y + 1) as f32 * scale);
            let (ix0, ix1) = (sx0.floor() as usize, (sx1.ceil() as usize).clamp(sx0.floor() as usize + 1, photo.width));
            let (iy0, iy1) = (sy0.floor() as usize, (sy1.ceil() as usize).clamp(sy0.floor() as usize + 1, photo.height));
            let mut sum = [0u32; 3];
            let mut n = 0u32;
            for iy in iy0.min(photo.height - 1)..iy1 {
                for ix in ix0.min(photo.width - 1)..ix1 {
                    let i = (iy * photo.width + ix) * 4;
                    for k in 0..3 {
                        sum[k] += u32::from(photo.rgba[i + k]);
                    }
                    n += 1;
                }
            }
            let n = n.max(1);
            out.push([(sum[0] / n) as u8, (sum[1] / n) as u8, (sum[2] / n) as u8]);
        }
    }
    out
}

/// The photo's slice as the body behind it: its average is the body's colour, and the picture's light and dark and
/// colour around that average are kept as much as the writing allows.
pub fn body_picture(p: &Palette, photo: &Photo) -> Vec<Rgb> {
    let slice = cut_to(photo, MAIN.0, MAIN.1);
    let mean = [0, 1, 2].map(|k| slice.iter().map(|c| f32::from(c[k])).sum::<f32>() / slice.len() as f32);
    let made = |keep: f32| -> Vec<Rgb> { slice.iter().map(|c| [0, 1, 2].map(|k| (f32::from(p.body[k]) + keep * (f32::from(c[k]) - mean[k])).round().clamp(0.0, 255.0) as u8)).collect() };
    for keep in KEPT {
        let body = made(keep);
        if body.iter().all(|c| contrast(p.label, *c) >= NEEDED) {
            return body;
        }
    }
    vec![p.body; slice.len()]
}

/// An own skin of the palette with the photo behind the main window's body. Only the pixels that are plain body
/// change: the bevels, the displays' glass and every mark stay as drawn.
pub fn skin_with_picture(name: &str, p: &Palette, photo: &Photo) -> Skin {
    let mut skin = Skin::drawn(name, p);
    let behind = body_picture(p, photo);
    if let Some(main) = skin.sheets.get_mut(&Sheet::Main) {
        let body = [p.body[0], p.body[1], p.body[2], 255];
        for (i, px) in main.px.iter_mut().enumerate() {
            if *px == body {
                let c = behind[i];
                *px = [c[0], c[1], c[2], 255];
            }
        }
    }
    skin
}

/// A name fit for a file: what a file name can't hold is left out, and a name with nothing left is "skin".
pub fn file_stem(name: &str) -> String {
    let kept: String = name.chars().filter(|c| !c.is_control() && !"/\\:*?\"<>|".contains(*c)).collect();
    let kept = kept.trim().trim_matches('.').trim();
    if kept.is_empty() { "skin".into() } else { kept.chars().take(80).collect() }
}

/// A `.wsz` path in the folder named after `name` that no file has yet: "Name.wsz", then "Name 2.wsz" and so on.
pub fn free_path(folder: &std::path::Path, name: &str) -> std::path::PathBuf {
    let stem = file_stem(name);
    let mut path = folder.join(format!("{stem}.wsz"));
    let mut n = 2;
    while path.exists() {
        path = folder.join(format!("{stem} {n}.wsz"));
        n += 1;
    }
    path
}

/// Writes the skin as a classic `.wsz` into the folder, under a name nothing else has, and says where it went.
pub fn save_wsz(skin: &Skin, folder: &std::path::Path) -> Result<std::path::PathBuf, String> {
    save_project(&crate::paint::skin_edit::SkinProject::from_skin(skin), folder)
}

/// The same for a skin as Paint holds it.
pub fn save_project(project: &crate::paint::skin_edit::SkinProject, folder: &std::path::Path) -> Result<std::path::PathBuf, String> {
    std::fs::create_dir_all(folder).map_err(|e| crate::i18n::tf!("The skin couldn't be saved ({e})."))?;
    let path = free_path(folder, &project.name);
    write_project(project, &path)?;
    Ok(path)
}

/// Writes the skin as a classic `.wsz` at the path.
pub fn write_project(project: &crate::paint::skin_edit::SkinProject, path: &std::path::Path) -> Result<(), String> {
    std::fs::write(path, project.wsz_bytes()).map_err(|e| crate::i18n::tf!("The skin couldn't be saved ({e})."))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::limamp_look::colours_of;

    /// A busy picture: bright sky, dark ground and a stripe of strong colour.
    fn photo(w: usize, h: usize) -> Photo {
        let mut rgba = Vec::new();
        for y in 0..h {
            for x in 0..w {
                let c = if y < h / 3 { [240, 230, 200] } else if (x / 7) % 2 == 0 { [20, 60, 30] } else { [200, 40, 40] };
                rgba.extend_from_slice(&[c[0], c[1], c[2], 255]);
            }
        }
        Photo { width: w, height: h, rgba }
    }

    #[test]
    fn the_body_keeps_its_writing_readable_on_every_pixel() {
        for light in [false, true] {
            let t = if light { crate::theme::limoniter_light_window() } else { crate::theme::limoniter_dark_window() };
            let p = Palette::from_theme(&colours_of(&t));
            for photo in [photo(640, 480), photo(90, 300), photo(1, 1)] {
                let skin = skin_with_picture("Photo", &p, &photo);
                let main = &skin.sheets[&Sheet::Main];
                let mut changed = 0;
                for y in 0..main.h {
                    for x in 0..main.w {
                        let c = main.get(x, y).unwrap();
                        if [c[0], c[1], c[2]] == p.body {
                            continue;
                        }
                        // Everything that isn't the plain body is either picture (which the writing is read on) or a mark.
                        changed += 1;
                    }
                }
                assert!(changed > 0);
                // The plain body is gone from the open parts, and the writing reads on the picture there.
                let behind = body_picture(&p, &photo);
                assert!(behind.iter().all(|c| contrast(p.label, *c) >= NEEDED), "light {light}");
                let at = |x: usize, y: usize| {
                    let c = main.get(x, y).unwrap();
                    [c[0], c[1], c[2]]
                };
                for (x, y) in [(150, 8), (30, 100), (150, 105)] {
                    assert_eq!(at(x, y), behind[y * 275 + x], "the picture is on the body at {x},{y}");
                    assert!(contrast(p.label, at(x, y)) >= 4.5);
                }
                // The displays keep their glass, and the bevel is where it was.
                assert_eq!(at(150, 26), p.well);
                assert_eq!(at(0, 40), p.body_hi);
            }
        }
    }

    #[test]
    fn the_picture_shows_and_a_plain_photo_is_the_plain_body() {
        let p = Palette::from_theme(&colours_of(&crate::theme::limoniter_dark_window()));
        let busy = body_picture(&p, &photo(300, 200));
        assert!(busy.iter().any(|c| *c != p.body), "some of the photo shows");
        let flat = Photo { width: 20, height: 20, rgba: [90, 120, 200, 255].repeat(400) };
        assert!(body_picture(&p, &flat).iter().all(|c| *c == p.body), "a flat photo has nothing to add");
    }

    /// The real example photos: the writing reads on every pixel of the body behind them, for a dark and a light theme.
    #[test]
    fn the_example_photos_make_readable_skins() {
        for e in crate::picture_examples::EXAMPLES {
            let image = crate::quantise::read_jpeg(crate::picture_examples::picture_bytes(e.picture).unwrap()).unwrap();
            let (window, _) = e.themes();
            let p = Palette::from_theme(&crate::limamp_look::colours_of(&window));
            let behind = body_picture(&p, &image);
            assert!(behind.iter().all(|c| contrast(p.label, *c) >= NEEDED), "{}", e.name);
        }
    }

    /// A tool for looking at the skins: `LIMONITER_SKIN_SAMPLES=/folder cargo test --release --offline write_skin_samples`.
    #[test]
    fn write_skin_samples() {
        let Ok(folder) = std::env::var("LIMONITER_SKIN_SAMPLES") else { return };
        let image = crate::quantise::read_jpeg(crate::picture_examples::picture_bytes("aurora").unwrap()).unwrap();
        let (window, _) = crate::picture_examples::example("Aurora").unwrap().themes();
        let p = Palette::from_theme(&crate::limamp_look::colours_of(&window));
        save_wsz(&skin_with_picture("Aurora photo", &p, &image), std::path::Path::new(&folder)).unwrap();
    }
}
