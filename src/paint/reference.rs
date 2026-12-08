//! A reference picture: another picture shown over a page (or under it, where the page is see-through) at an opacity,
//! moved and scaled with handles, to trace a photo or a sketch, or to line a page up with a screenshot. It is never
//! painted into and never saved in the picture; a small side file beside the picture's file remembers which picture it
//! is, where it lies and how it is shown.

use crate::quantise::Image;
use std::path::{Path, PathBuf};

/// What a press on the reference picture takes hold of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grip {
    /// The inside: moves it.
    Move,
    /// A corner: scales it, keeping its shape (Shift lets it go): 0 top left, 1 top right, 2 bottom left, 3 bottom right.
    Corner(u8),
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Drag {
    grip: Grip,
    from: (f32, f32),
    start: [f32; 4],
}

#[derive(Clone, Debug)]
pub struct Reference {
    /// Where the picture came from, and the name shown for it.
    pub path: PathBuf,
    pub name: String,
    pub image: Image,
    /// Where it lies on the page, in page pixels: left, top, width and height.
    pub rect: [f32; 4],
    /// How much of it shows over the page, 0 to 100.
    pub opacity: u8,
    /// Shown under the page (where the page is see-through) rather than over it.
    pub under: bool,
    /// Turned on; off, it is kept but not drawn.
    pub shown: bool,
    /// Its handles are up: a press on the page moves or scales it rather than painting.
    pub adjusting: bool,
    /// The side file doesn't say what it is now, and the picture file it was written for.
    pub dirty: bool,
    pub saved_for: Option<PathBuf>,
    /// Bumped when the pixels change, so that the screen's copy is made again.
    pub revision: u32,
    drag: Option<Drag>,
}

/// A least size, in page pixels, that scaling can leave it.
const LEAST: f32 = 2.0;

impl Reference {
    /// A picture just loaded, fitted inside a page of `width` by `height` pixels (a pixel is `aspect` wide for its
    /// height), half see-through, over the page.
    pub fn new(path: PathBuf, image: Image, page: (usize, usize), aspect: f32) -> Reference {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let mut r = Reference { path, name, image, rect: [0.0; 4], opacity: 50, under: false, shown: true, adjusting: true, dirty: true, saved_for: None, revision: 0, drag: None };
        r.fit(page, aspect);
        r
    }

    /// Its shape in page pixels when it is shown at `scale` times its own size.
    fn size_at(&self, scale: f32, aspect: f32) -> (f32, f32) {
        (self.image.width as f32 * scale / aspect.max(0.01), self.image.height as f32 * scale)
    }

    /// All of it, in the middle of the page, as big as fits.
    pub fn fit(&mut self, (pw, ph): (usize, usize), aspect: f32) {
        let (w, h) = self.size_at(1.0, aspect);
        let k = (pw as f32 / w.max(1.0)).min(ph as f32 / h.max(1.0));
        self.set_scale(k, (pw, ph), aspect);
    }

    /// Its own pixels one for one (as the page's pixels are shaped), in the middle of the page.
    pub fn actual(&mut self, page: (usize, usize), aspect: f32) {
        self.set_scale(1.0, page, aspect);
    }

    fn set_scale(&mut self, k: f32, (pw, ph): (usize, usize), aspect: f32) {
        let (w, h) = self.size_at(k, aspect);
        self.rect = [(pw as f32 - w) / 2.0, (ph as f32 - h) / 2.0, w.max(LEAST), h.max(LEAST)];
        self.touch();
    }

    /// The side file needs writing again.
    pub fn touch(&mut self) {
        self.dirty = true;
    }

    /// How many page pixels one of its pixels takes across, for showing how it is scaled.
    pub fn scale(&self) -> f32 {
        self.rect[2] / self.image.width.max(1) as f32
    }

    pub fn corners(&self) -> [(f32, f32); 4] {
        let [x, y, w, h] = self.rect;
        [(x, y), (x + w, y), (x, y + h), (x + w, y + h)]
    }

    /// What a press at page position `p` takes hold of: a corner within `radius`, or the inside.
    pub fn hit(&self, p: (f32, f32), radius: f32) -> Option<Grip> {
        for (i, c) in self.corners().into_iter().enumerate() {
            if (c.0 - p.0).hypot(c.1 - p.1) <= radius {
                return Some(Grip::Corner(i as u8));
            }
        }
        let [x, y, w, h] = self.rect;
        (p.0 >= x && p.1 >= y && p.0 <= x + w && p.1 <= y + h).then_some(Grip::Move)
    }

    pub fn begin_drag(&mut self, grip: Grip, at: (f32, f32)) {
        self.drag = Some(Drag { grip, from: at, start: self.rect });
    }

    pub fn dragging(&self) -> bool {
        self.drag.is_some()
    }

    pub fn end_drag(&mut self) {
        if self.drag.take().is_some() {
            self.touch();
        }
    }

    /// The pointer is at `at` with a grip held. A corner scales about the opposite one, keeping the picture's shape
    /// unless `free`.
    pub fn drag_to(&mut self, at: (f32, f32), free: bool) {
        let Some(d) = self.drag else { return };
        let [x, y, w, h] = d.start;
        match d.grip {
            Grip::Move => self.rect = [x + at.0 - d.from.0, y + at.1 - d.from.1, w, h],
            Grip::Corner(i) => {
                // The corner that stays put, and which way the dragged one lies from it.
                let (left, top) = (i % 2 == 0, i < 2);
                let fixed = (if left { x + w } else { x }, if top { y + h } else { y });
                let (dx, dy) = ((at.0 - fixed.0).abs().max(LEAST), (at.1 - fixed.1).abs().max(LEAST));
                let (nw, nh) = if free {
                    (dx, dy)
                } else {
                    let k = (dx / w.max(0.01)).max(dy / h.max(0.01));
                    ((w * k).max(LEAST), (h * k).max(LEAST))
                };
                self.rect = [if left { fixed.0 - nw } else { fixed.0 }, if top { fixed.1 - nh } else { fixed.1 }, nw, nh];
            }
        }
    }

    // ----- The side file -----

    /// The side file for a picture's file: its name with `.limref` after it.
    pub fn side_file(picture: &Path) -> PathBuf {
        let mut name = picture.as_os_str().to_os_string();
        name.push(".limref");
        PathBuf::from(name)
    }

    /// What the side file says, for a picture file in `folder` (its own folder, which the picture is named relative to
    /// where it lies inside it).
    pub fn to_text(&self, folder: Option<&Path>) -> String {
        let shown = folder.and_then(|f| self.path.strip_prefix(f).ok()).unwrap_or(&self.path);
        let [x, y, w, h] = self.rect;
        format!("limoniter-reference 1\npicture={}\nx={x}\ny={y}\nw={w}\nh={h}\nopacity={}\nunder={}\nshown={}\n", shown.display(), self.opacity, u8::from(self.under), u8::from(self.shown))
    }

    /// The reference a side file describes: the picture's path (made whole with `folder`), where it lies, and how it
    /// is shown. None for text that isn't a side file.
    pub fn parse(text: &str, folder: Option<&Path>) -> Option<(PathBuf, [f32; 4], u8, bool, bool)> {
        let mut lines = text.lines();
        if lines.next()?.trim() != "limoniter-reference 1" {
            return None;
        }
        let (mut picture, mut rect, mut opacity, mut under, mut shown) = (None, [0.0f32, 0.0, 0.0, 0.0], 50u8, false, true);
        for line in lines {
            let Some((key, value)) = line.split_once('=') else { continue };
            let number = || value.trim().parse::<f32>().ok().filter(|v| v.is_finite());
            match key.trim() {
                "picture" => picture = Some(PathBuf::from(value.trim())),
                "x" => rect[0] = number()?,
                "y" => rect[1] = number()?,
                "w" => rect[2] = number()?,
                "h" => rect[3] = number()?,
                "opacity" => opacity = number()?.clamp(0.0, 100.0) as u8,
                "under" => under = value.trim() == "1",
                "shown" => shown = value.trim() != "0",
                _ => {}
            }
        }
        let picture = picture?;
        let picture = if picture.is_relative() { folder.map_or(picture.clone(), |f| f.join(&picture)) } else { picture };
        (rect[2] >= LEAST && rect[3] >= LEAST).then_some((picture, rect, opacity, under, shown))
    }

    /// A reference made from a side file's description and the picture it names.
    pub fn restored(described: (PathBuf, [f32; 4], u8, bool, bool), image: Image, side_for: PathBuf) -> Reference {
        let (path, rect, opacity, under, shown) = described;
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        Reference { path, name, image, rect, opacity, under, shown, adjusting: false, dirty: false, saved_for: Some(side_for), revision: 0, drag: None }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(w: usize, h: usize) -> Image {
        Image { width: w, height: h, rgba: vec![255; w * h * 4] }
    }

    #[test]
    fn it_starts_fitted_in_the_middle_of_the_page() {
        let r = Reference::new(PathBuf::from("a/photo.png"), picture(100, 50), (40, 40), 1.0);
        assert_eq!(r.rect, [0.0, 10.0, 40.0, 20.0]);
        assert_eq!(r.name, "photo.png");
        let r = Reference::new(PathBuf::from("p.png"), picture(10, 10), (40, 20), 0.5);
        // Pixels twice as tall as wide: a square picture is twice as wide in them.
        assert_eq!(r.rect, [0.0, 0.0, 40.0, 20.0]);
    }

    #[test]
    fn a_corner_scales_about_the_opposite_one_and_keeps_the_shape() {
        let mut r = Reference::new(PathBuf::from("p.png"), picture(20, 10), (40, 40), 1.0);
        assert_eq!(r.rect, [0.0, 10.0, 40.0, 20.0]);
        r.begin_drag(r.hit((40.0, 30.0), 2.0).unwrap(), (40.0, 30.0));
        r.drag_to((60.0, 30.0), false);
        assert_eq!(r.rect, [0.0, 10.0, 60.0, 30.0]);
        r.drag_to((20.0, 15.0), false);
        assert_eq!(r.rect, [0.0, 10.0, 20.0, 10.0]);
        r.end_drag();
        let mut r = Reference::new(PathBuf::from("p.png"), picture(20, 10), (40, 40), 1.0);
        r.begin_drag(Grip::Corner(0), (0.0, 10.0));
        r.drag_to((10.0, 10.0), true);
        assert_eq!(r.rect, [10.0, 10.0, 30.0, 20.0]);
    }

    #[test]
    fn the_inside_moves_it() {
        let mut r = Reference::new(PathBuf::from("p.png"), picture(20, 10), (40, 40), 1.0);
        let g = r.hit((20.0, 20.0), 2.0).unwrap();
        assert_eq!(g, Grip::Move);
        r.begin_drag(g, (20.0, 20.0));
        r.drag_to((25.0, 18.0), false);
        assert_eq!(r.rect, [5.0, 8.0, 40.0, 20.0]);
        assert!(r.hit((100.0, 100.0), 2.0).is_none());
    }

    #[test]
    fn the_side_file_round_trips() {
        let mut r = Reference::new(PathBuf::from("/pics/sub/photo.png"), picture(20, 10), (40, 40), 1.0);
        r.opacity = 30;
        r.under = true;
        r.shown = false;
        let text = r.to_text(Some(Path::new("/pics")));
        assert!(text.contains("picture=sub/photo.png"), "{text}");
        let (path, rect, opacity, under, shown) = Reference::parse(&text, Some(Path::new("/pics"))).unwrap();
        assert_eq!(path, PathBuf::from("/pics/sub/photo.png"));
        assert_eq!((rect, opacity, under, shown), (r.rect, 30, true, false));
        assert!(Reference::parse("hello", None).is_none());
        assert_eq!(Reference::side_file(Path::new("/a/b.png")), PathBuf::from("/a/b.png.limref"));
    }
}
