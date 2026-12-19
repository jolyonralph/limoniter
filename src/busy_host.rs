//! Where the "Please wait…" box (`crate::busy`) meets the window: work put off behind it and done a frame later, and
//! the opens that can keep the window waiting, which go through it: a large file, a picture, a tile map, a project
//! and the files it had open.

use super::*;
use crate::busy::{self, Busy};

/// How much of a picture file is read to find its size.
const HEAD_BYTES: u64 = 64 * 1024;

/// A step of work put off behind the box.
pub(super) type Work = Box<dyn FnOnce(&mut Limoniter)>;

fn busy_of(app: &mut Limoniter) -> &mut Busy<Limoniter> {
    &mut app.busy
}

/// The width and height a PNG's, GIF's or JPEG's header gives, from its first bytes.
fn picture_size(head: &[u8]) -> Option<(u64, u64)> {
    if head.starts_with(b"\x89PNG\r\n\x1A\n") && head.len() >= 24 && &head[12..16] == b"IHDR" {
        let number = |at: usize| u64::from(u32::from_be_bytes([head[at], head[at + 1], head[at + 2], head[at + 3]]));
        return Some((number(16), number(20)));
    }
    if crate::gif::looks_like(head) && head.len() >= 10 {
        let number = |at: usize| u64::from(u16::from_le_bytes([head[at], head[at + 1]]));
        return Some((number(6), number(8)));
    }
    if head.starts_with(&[0xFF, 0xD8]) {
        // A JPEG's frame header, past whatever comes before it.
        let mut at = 2;
        while at + 9 < head.len() && head[at] == 0xFF {
            let marker = head[at + 1];
            let length = usize::from(u16::from_be_bytes([head[at + 2], head[at + 3]]));
            if matches!(marker, 0xC0..=0xCF) && !matches!(marker, 0xC4 | 0xC8 | 0xCC) {
                let number = |at: usize| u64::from(u16::from_be_bytes([head[at], head[at + 1]]));
                return Some((number(at + 7), number(at + 5)));
            }
            at += 2 + length;
        }
    }
    None
}

/// How many pixels a picture file holds, from its header where it says, or else guessed from its size.
fn picture_pixels(path: &Path, size: u64) -> u64 {
    let mut head = Vec::new();
    if let Ok(file) = std::fs::File::open(path) {
        let _ = std::io::Read::read_to_end(&mut std::io::Read::take(file, HEAD_BYTES), &mut head);
    }
    picture_size(&head).map_or(size.saturating_mul(4), |(w, h)| w * h)
}

/// What the box says while a file opens, and roughly how long opening it takes: a tile map by the size of its map,
/// a picture by its pixels (it's made ready to show as it's first drawn), and anything else by how much there is to
/// read, unless it's large enough to be read in the background.
pub(super) fn opening_estimate(path: &Path) -> (&'static str, Duration) {
    let size = std::fs::metadata(path).ok().filter(std::fs::Metadata::is_file).map_or(0, |m| m.len());
    if size == 0 {
        return (crate::i18n::tr("Opening the file\u{2026}"), Duration::ZERO);
    }
    let name = path.to_string_lossy();
    if paint_tiles_host::is_tile_map_name(path) {
        let pixels = std::fs::read(path).ok().and_then(|bytes| paint_tiles_host::read_tile_map(path, &bytes).ok()).map_or(0, |(map, _)| {
            let (w, h) = (map.map_size.0 * map.tile_size.0 * 8, map.map_size.1 * map.tile_size.1 * 8);
            (w * h * map.layers.len().max(1)) as u64
        });
        return (crate::i18n::tr("Opening the tile map\u{2026}"), busy::picture(pixels));
    }
    let mut head = vec![0u8; 64];
    let read = std::fs::File::open(path).and_then(|mut f| std::io::Read::read(&mut f, &mut head)).unwrap_or(0);
    head.truncate(read);
    if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("ora")) || crate::pictures::detect(&name, &head).is_some() {
        // A picture only shown beside its bytes takes about half as long as one opened in Paint.
        return (crate::i18n::tr("Opening the picture\u{2026}"), busy::picture(picture_pixels(path, size)) / 2);
    }
    let estimate = if size < DISK_THRESHOLD { busy::reading(size) } else { Duration::ZERO };
    (crate::i18n::tr("Opening the file\u{2026}"), estimate)
}

impl Limoniter {
    /// Does `work` behind the "Please wait…" box saying `label` (already translated) when it's expected to take a
    /// while, by `estimate` or by how long it took the last time: the box is drawn this frame and the work done at
    /// the start of the next, once the box is on the screen. Anything quicker is done straight away.
    pub(super) fn busy(&mut self, label: &str, estimate: Duration, work: impl FnOnce(&mut Self) + 'static) {
        if self.busy.worth_showing(label, estimate) {
            self.busy.put_off(label, work);
        } else {
            Busy::do_now(self, busy_of, label, work);
        }
    }

    /// Puts off a job of known steps behind the box, one a frame, with a bar showing how far it's got.
    pub(super) fn busy_steps(&mut self, label: &str, steps: Vec<Work>) {
        self.busy.put_off_steps(label, steps);
    }

    /// At the start of each frame: the work whose box is on the screen now is done.
    pub(super) fn busy_tick(&mut self, ctx: &Context) {
        if Busy::do_due(self, busy_of, ctx.cumulative_frame_nr()) {
            ctx.request_repaint();
        }
    }

    /// At the end of each frame: the box, while anything waits behind it.
    pub(super) fn draw_busy(&mut self, ctx: &Context) {
        let shown = self.busy.showing().map(|(label, progress)| (label.to_string(), progress)).or_else(|| self.busy.for_picture.clone());
        if let Some((label, progress)) = shown {
            busy::draw(ctx, &label, progress);
            self.busy.drawn(ctx.cumulative_frame_nr());
            ctx.request_repaint();
        }
    }

    /// Opens a file as `open_path` does, behind the box when it's large enough to keep the window waiting (and
    /// isn't open already, when it's only brought to the front).
    pub(super) fn open_path_busy(&mut self, path: &Path) {
        let full = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
        if self.docs.iter().any(|d| d.path.as_deref().is_some_and(|p| same_path(p, &full))) {
            self.open_path(path);
            return;
        }
        let (label, estimate) = opening_estimate(path);
        let path = path.to_path_buf();
        self.busy(label, estimate, move |app| {
            app.open_path(&path);
        });
    }

    /// Opens a picture in Paint, behind the box when it's large (and isn't in Paint already).
    pub(super) fn open_paint_file_busy(&mut self, path: &Path) {
        let size = std::fs::metadata(path).map_or(0, |m| m.len());
        let in_paint = self.docs.iter().any(|d| d.paint.is_some() && d.path.as_deref().is_some_and(|p| same_path(p, path)));
        let estimate = if in_paint { Duration::ZERO } else { busy::picture(picture_pixels(path, size)) };
        let path = path.to_path_buf();
        self.busy(crate::i18n::tr("Opening the picture\u{2026}"), estimate, move |app| {
            app.open_paint_file(&path);
        });
    }

    /// Opens a project, behind the box if opening it took a while the last time. The files it had open come back
    /// behind the box too, one at a time, when they're large (see `reopen_project_tabs`).
    pub(super) fn open_project_busy(&mut self, path: &Path) {
        let path = path.to_path_buf();
        self.busy(crate::i18n::tr("Opening the project\u{2026}"), Duration::ZERO, move |app| app.open_project(&path));
    }

    /// Opens a folder as a project, as `open_project_busy` does.
    pub(super) fn open_folder_busy(&mut self, root: &Path) {
        let root = root.to_path_buf();
        self.busy(crate::i18n::tr("Opening the project\u{2026}"), Duration::ZERO, move |app| app.open_folder(&root));
    }

    /// Opens the files a project had open when it was closed, and puts each back as it was left. When they'd take a
    /// while, they're opened one a frame behind the box, with a bar; each step makes sure the project is still
    /// open, should it have been closed meanwhile, and in front.
    pub(super) fn reopen_files_busy(&mut self, files: Vec<PathBuf>, then: impl FnOnce(&mut Self) + 'static) {
        let label = crate::i18n::tr("Opening the project's files\u{2026}");
        let estimate: Duration = files.iter().map(|file| opening_estimate(file).1).sum();
        if files.is_empty() || !self.busy.expect_slow(label, estimate) {
            for file in &files {
                self.open_path(file);
            }
            return then(self);
        }
        let project = self.project.as_ref().map(|p| p.path.clone());
        let last = files.len() - 1;
        let mut then: Option<Box<dyn FnOnce(&mut Self)>> = Some(Box::new(then));
        let steps = files
            .into_iter()
            .enumerate()
            .map(|(n, file)| {
                let project = project.clone();
                let then = if n == last { then.take() } else { None };
                Box::new(move |app: &mut Self| {
                    // Another project opened meanwhile (at start, when several open again) is put behind it.
                    if !app.project_still_open(project.as_deref()) {
                        return;
                    }
                    app.open_path(&file);
                    if let Some(then) = then {
                        then(app);
                    }
                }) as Work
            })
            .collect();
        self.busy_steps(label, steps);
    }

    /// For a picture: the box on its own, saying `label`, with "n/total" for a bar.
    pub(super) fn busy_screenshot_step(&mut self, value: &str) {
        let (label, progress) = value.split_once('|').map_or((value, None), |(label, steps)| (label, steps.split_once('/').and_then(|(n, total)| Some((n.parse().ok()?, total.parse().ok()?)))));
        self.busy.for_picture = Some((crate::i18n::tr(label).to_string(), progress));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pictures_size_is_read_from_its_header() {
        let mut png = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut png, 300, 200);
            encoder.set_color(png::ColorType::Rgb);
            encoder.write_header().unwrap().write_image_data(&vec![0; 300 * 200 * 3]).unwrap();
        }
        assert_eq!(picture_size(&png), Some((300, 200)));
        let mut jpeg = Vec::new();
        jpeg_encoder::Encoder::new(&mut jpeg, 80).encode(&vec![0; 64 * 48 * 3], 64, 48, jpeg_encoder::ColorType::Rgb).unwrap();
        assert_eq!(picture_size(&jpeg), Some((64, 48)));
        assert_eq!(picture_size(b"plain text"), None);
    }
}
