//! The cover a sound file's tab shows as its icon: the tags' front cover (or else the first picture), shrunk once to
//! icon size off the window's thread and kept as a texture until the file's bytes change.

use crate::hex_buffer::HexBuffer;
use eframe::egui;
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, channel};

/// Pixels across the thumbnail: enough for a screen of twice the density at the tab's icon size.
const PIXELS: usize = 40;
/// A file bigger than this isn't copied to be searched for a cover; its tab keeps the standard sound icon.
const MOST_BYTES: usize = 96 << 20;
/// A picture in the tags bigger than this isn't decoded for a tab icon.
const MOST_PICTURE: usize = 16 << 20;

static NEXT: AtomicU64 = AtomicU64::new(1);

thread_local! {
    /// The thumbnails that are ready, by the id of the tab's `TabCover`, for the painter to find by name.
    static READY: RefCell<HashMap<u64, egui::TextureHandle>> = RefCell::new(HashMap::new());
}

/// What a sound file's tab keeps about its cover.
pub struct TabCover {
    id: u64,
    /// The version of the file's bytes the cover was last looked for in.
    looked_in: Option<u64>,
    waiting: Option<Receiver<Option<crate::cover_art::Small>>>,
    /// How many times a search has been started, which a test reads to see it isn't redone every frame.
    pub started: usize,
}

impl Default for TabCover {
    fn default() -> Self {
        TabCover { id: NEXT.fetch_add(1, Ordering::Relaxed), looked_in: None, waiting: None, started: 0 }
    }
}

impl Drop for TabCover {
    fn drop(&mut self) {
        READY.with(|ready| ready.borrow_mut().remove(&self.id));
    }
}

/// Whether a file's ending is a sound's (not a tracker's module).
pub fn is_sound_file(path: &std::path::Path) -> bool {
    let ending = path.extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase();
    crate::sound::ENDINGS.contains(&ending.as_str())
}

/// Whether a file's ending is a module's or a chip song's.
pub fn is_module_file(path: &std::path::Path) -> bool {
    let ending = path.extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase();
    MODULES.contains(&ending.as_str()) || path.file_name().is_some_and(|name| crate::chiptune::tfmx::named_as_music(&name.to_string_lossy()))
}

const MODULES: [&str; 19] = ["mod", "xm", "a8m", "s3m", "it", "med", "mmd0", "mmd1", "mmd2", "mmd3", "sid", "ym", "sndh", "vgm", "vgz", "ay", "mdat", "tfx", "tfmx"];

/// The tags' cover shrunk to icon size: the front cover, or else the first picture.
pub fn thumbnail(bytes: &[u8]) -> Option<crate::cover_art::Small> {
    let tags = crate::sound_tags::read(bytes).ok()?;
    let front = tags.pictures.iter().find(|p| p.kind == 3 && !p.bytes.is_empty()).or_else(|| tags.pictures.iter().find(|p| !p.bytes.is_empty()))?;
    if front.bytes.len() > MOST_PICTURE {
        return None;
    }
    crate::cover_art::small(&crate::sound::Picture { media_type: front.media_type.clone(), bytes: front.bytes.clone() }, PIXELS)
}

impl TabCover {
    /// Keeps the cover up to date: when `wanted` (a sound open as a file) and the bytes have a new version, a search
    /// starts on another thread; when it finishes, the thumbnail becomes a texture. Cheap when nothing has changed.
    pub fn update(&mut self, ctx: &egui::Context, wanted: bool, hex: &HexBuffer) {
        if !wanted {
            if self.looked_in.take().is_some() || self.waiting.take().is_some() {
                READY.with(|ready| ready.borrow_mut().remove(&self.id));
            }
            return;
        }
        let version = hex.version();
        if self.looked_in != Some(version) && hex.len() > 0 {
            self.looked_in = Some(version);
            self.started += 1;
            if hex.len() > MOST_BYTES {
                self.waiting = None;
                READY.with(|ready| ready.borrow_mut().remove(&self.id));
            } else {
                let bytes = hex.bytes();
                let (send, receive) = channel();
                let ctx = ctx.clone();
                self.waiting = Some(receive);
                // A failure to start the thread leaves the standard icon, which is all that's lost.
                let _ = std::thread::Builder::new().name("tab cover".into()).spawn(move || {
                    let _ = send.send(thumbnail(&bytes));
                    ctx.request_repaint();
                });
            }
        }
        if let Some(receive) = &self.waiting
            && let Ok(found) = receive.try_recv()
        {
            self.waiting = None;
            READY.with(|ready| match found {
                Some(small) => {
                    let image = egui::ColorImage::from_rgba_unmultiplied([small.width, small.height], &small.rgba);
                    ready.borrow_mut().insert(self.id, ctx.load_texture(format!("tab-cover {}", self.id), image, egui::TextureOptions::LINEAR));
                }
                None => {
                    ready.borrow_mut().remove(&self.id);
                }
            });
        }
    }

    /// The icon name for the tab when a cover is ready, for `file_icons::paint`.
    pub fn icon_name(&self) -> Option<String> {
        READY.with(|ready| ready.borrow().contains_key(&self.id)).then(|| format!("{}{}", crate::file_icons::COVER, self.id))
    }
}

/// The ready thumbnail an icon name asks for.
pub fn texture_for(name: &str) -> Option<egui::TextureHandle> {
    let id: u64 = name.strip_prefix(crate::file_icons::COVER)?.parse().ok()?;
    READY.with(|ready| ready.borrow().get(&id).cloned())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::sound_tags::{Container, Picture, Tags};

    /// A small WAV with a tag holding the given pictures.
    pub(crate) fn wav_with(pictures: Vec<Picture>) -> Vec<u8> {
        let mut wav = b"RIFF\0\0\0\0WAVEfmt ".to_vec();
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&[1, 0, 1, 0, 0x40, 0x1f, 0, 0, 0x80, 0x3e, 0, 0, 2, 0, 16, 0]);
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&4u32.to_le_bytes());
        wav.extend_from_slice(&[0, 0, 0, 0]);
        let size = (wav.len() - 8) as u32;
        wav[4..8].copy_from_slice(&size.to_le_bytes());
        let mut tags = Tags::empty(Container::Wav);
        tags.pictures = pictures;
        crate::sound_tags::write(&wav, &tags).expect("tags written")
    }

    fn picture(kind: u8, colour: [u8; 4], side: usize) -> Picture {
        let rgba: Vec<u8> = colour.iter().copied().cycle().take(side * side * 4).collect();
        Picture::from_bytes(kind, crate::picture_resize::png_bytes(side, side, &rgba).unwrap()).unwrap()
    }

    #[test]
    fn the_front_cover_is_chosen_and_shrunk() {
        let file = wav_with(vec![picture(4, [0, 0, 255, 255], 8), picture(3, [255, 0, 0, 255], 200)]);
        let small = thumbnail(&file).expect("a cover");
        assert_eq!((small.width, small.height), (PIXELS, PIXELS));
        assert_eq!(&small.rgba[..4], &[255, 0, 0, 255], "the front cover, not the back");
    }

    #[test]
    fn with_no_front_cover_the_first_picture_serves() {
        let small = thumbnail(&wav_with(vec![picture(4, [0, 255, 0, 255], 8)])).expect("a picture");
        assert_eq!(&small.rgba[..4], &[0, 255, 0, 255]);
        assert!(thumbnail(&wav_with(Vec::new())).is_none());
    }

    fn wait_for(cover: &mut TabCover, ctx: &egui::Context, hex: &HexBuffer) {
        for _ in 0..200 {
            cover.update(ctx, true, hex);
            if cover.waiting.is_none() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("the cover search did not finish");
    }

    #[test]
    fn the_thumbnail_is_made_once_and_again_when_the_bytes_change() {
        let ctx = egui::Context::default();
        let mut hex = HexBuffer::default();
        hex.load(wav_with(vec![picture(3, [255, 0, 0, 255], 64)]));
        let mut cover = TabCover::default();
        assert!(cover.icon_name().is_none());
        wait_for(&mut cover, &ctx, &hex);
        let name = cover.icon_name().expect("a cover icon");
        assert!(texture_for(&name).is_some());
        for _ in 0..30 {
            cover.update(&ctx, true, &hex);
        }
        assert_eq!(cover.started, 1, "not redone every frame");
        hex.load(wav_with(Vec::new()));
        wait_for(&mut cover, &ctx, &hex);
        assert_eq!(cover.started, 2);
        assert!(cover.icon_name().is_none(), "the picture was taken out");
        cover.update(&ctx, false, &hex);
        assert!(texture_for(&name).is_none());
    }
}
