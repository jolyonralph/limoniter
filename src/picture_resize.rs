//! Resizing pictures and writing them again as PNG, JPEG, WebP (lossless, or lossy through `webp_lossy`) or AVIF.
//! Reading is what Limoniter already does (`quantise::read_picture`: PNG, JPEG, WebP, still GIFs and the older machines'
//! pictures); resizing is Lanczos (three lobes) on alpha-weighted colour, so edges stay clean. AVIF is written by
//! `ravif` (rav1e, without its assembly, so no NASM is needed to build). The window is `assets_host`.

use crate::quantise::Image;

/// What the picture is written as.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Format {
    #[default]
    Png,
    Jpeg,
    /// Lossless, or lossy at a quality, as `Options::webp` says.
    WebP,
    /// AV1 in HEIF, at the quality chosen (see-through parts kept).
    Avif,
}

impl Format {
    pub const ALL: [Format; 4] = [Format::Png, Format::Jpeg, Format::WebP, Format::Avif];

    pub fn extension(self) -> &'static str {
        match self {
            Format::Png => "png",
            Format::Jpeg => "jpg",
            Format::WebP => "webp",
            Format::Avif => "avif",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Format::Png => "PNG",
            Format::Jpeg => "JPEG",
            Format::WebP => "WebP",
            Format::Avif => "AVIF",
        }
    }
}

/// How the new size is given.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum By {
    /// This wide, as tall as keeps the shape.
    #[default]
    Width,
    /// This tall, as wide as keeps the shape.
    Height,
    /// This per cent of each side.
    Percent,
    /// Within or over a box of width by height; see [`Mode`].
    Box,
}

impl By {
    pub const ALL: [By; 4] = [By::Width, By::Height, By::Percent, By::Box];

    pub fn label(self) -> &'static str {
        match self {
            By::Width => "Width",
            By::Height => "Height",
            By::Percent => "Percent",
            By::Box => "Box",
        }
    }
}

/// For a box: what happens to a picture that isn't the box's shape.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Mode {
    /// All of it, as large as fits inside.
    #[default]
    Fit,
    /// The box filled, the picture cropped at the middle.
    Fill,
    /// Stretched to exactly the box.
    Exact,
}

impl Mode {
    pub const ALL: [Mode; 3] = [Mode::Fit, Mode::Fill, Mode::Exact];

    pub fn label(self) -> &'static str {
        match self {
            Mode::Fit => "Fit inside",
            Mode::Fill => "Fill and crop",
            Mode::Exact => "Exact (stretch)",
        }
    }
}

/// Everything asked for.
#[derive(Clone, Debug, PartialEq)]
pub struct Options {
    pub by: By,
    pub width: usize,
    pub height: usize,
    pub percent: f32,
    pub mode: Mode,
    pub format: Format,
    /// 1 to 100, for JPEG and AVIF.
    pub quality: u8,
    /// Lossless or lossy for WebP, and a lossy one's quality.
    pub webp: crate::webp_lossy::Choice,
    /// What see-through parts become in a JPEG.
    pub background: [u8; 3],
    /// Leave a picture alone that is already smaller than asked.
    pub never_enlarge: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options { by: By::Width, width: 800, height: 600, percent: 50.0, mode: Mode::Fit, format: Format::Png, quality: 85, webp: Default::default(), background: [255, 255, 255], never_enlarge: false }
    }
}

/// The size the picture comes out, and for Fill the size to resize to before cropping.
pub fn target_size(w: usize, h: usize, o: &Options) -> (usize, usize) {
    let scaled = |scale: f64| (((w as f64 * scale).round() as usize).max(1), ((h as f64 * scale).round() as usize).max(1));
    let (tw, th) = match o.by {
        By::Width => {
            let tw = o.width.max(1);
            (tw, ((h as f64 * tw as f64 / w.max(1) as f64).round() as usize).max(1))
        }
        By::Height => {
            let th = o.height.max(1);
            (((w as f64 * th as f64 / h.max(1) as f64).round() as usize).max(1), th)
        }
        By::Percent => scaled(f64::from(o.percent.max(0.1)) / 100.0),
        By::Box => {
            let (bw, bh) = (o.width.max(1), o.height.max(1));
            match o.mode {
                Mode::Exact | Mode::Fill => (bw, bh),
                Mode::Fit => {
                    let scale = (bw as f64 / w.max(1) as f64).min(bh as f64 / h.max(1) as f64);
                    scaled(scale)
                }
            }
        }
    };
    if o.never_enlarge && (tw > w || th > h) && !(o.by == By::Box && o.mode != Mode::Fit) { (w, h) } else { (tw.min(MOST_SIDE), th.min(MOST_SIDE)) }
}

/// The longest side made, so a typo doesn't ask for gigabytes.
pub const MOST_SIDE: usize = 20_000;

fn lanczos(x: f64) -> f64 {
    const A: f64 = 3.0;
    if x == 0.0 {
        1.0
    } else if x.abs() >= A {
        0.0
    } else {
        let px = std::f64::consts::PI * x;
        A * px.sin() * (px / A).sin() / (px * px)
    }
}

/// For each of `to` output positions, which input positions and how much of each.
fn weights(from: usize, to: usize) -> Vec<(usize, Vec<f32>)> {
    let scale = from as f64 / to as f64;
    // Shrinking widens the filter, so every input pixel counts.
    let stretch = scale.max(1.0);
    let support = 3.0 * stretch;
    (0..to)
        .map(|i| {
            let centre = (i as f64 + 0.5) * scale;
            let first = ((centre - support).floor() as i64 + 1).max(0) as usize;
            let last = (((centre + support).ceil() as i64) as usize).min(from);
            let mut w: Vec<f32> = (first..last).map(|j| lanczos((j as f64 + 0.5 - centre) / stretch) as f32).collect();
            let sum: f32 = w.iter().sum();
            if sum.abs() > 1e-9 {
                for v in &mut w {
                    *v /= sum;
                }
            }
            (first, w)
        })
        .collect()
}

/// The picture at a new size.
pub fn resize(img: &Image, tw: usize, th: usize) -> Image {
    let (w, h) = (img.width, img.height);
    if (tw, th) == (w, h) || w == 0 || h == 0 {
        return img.clone();
    }
    // Premultiplied, so a see-through pixel's colour doesn't bleed into its neighbours.
    let mut src = vec![0f32; w * h * 4];
    for (o, p) in src.as_chunks_mut::<4>().0.iter_mut().zip(img.rgba.as_chunks::<4>().0) {
        let a = f32::from(p[3]) / 255.0;
        o[0] = f32::from(p[0]) * a;
        o[1] = f32::from(p[1]) * a;
        o[2] = f32::from(p[2]) * a;
        o[3] = f32::from(p[3]);
    }
    let wx = weights(w, tw);
    let mut mid = vec![0f32; tw * h * 4];
    for y in 0..h {
        for (x, (first, ws)) in wx.iter().enumerate() {
            let mut acc = [0f32; 4];
            for (k, wt) in ws.iter().enumerate() {
                let i = (y * w + first + k) * 4;
                for c in 0..4 {
                    acc[c] += src[i + c] * wt;
                }
            }
            mid[(y * tw + x) * 4..][..4].copy_from_slice(&acc);
        }
    }
    let wy = weights(h, th);
    let mut rgba = vec![0u8; tw * th * 4];
    for (y, (first, ws)) in wy.iter().enumerate() {
        for x in 0..tw {
            let mut acc = [0f32; 4];
            for (k, wt) in ws.iter().enumerate() {
                let i = ((first + k) * tw + x) * 4;
                for c in 0..4 {
                    acc[c] += mid[i + c] * wt;
                }
            }
            let a = acc[3].clamp(0.0, 255.0);
            let out = &mut rgba[(y * tw + x) * 4..][..4];
            for c in 0..3 {
                out[c] = if a > 0.5 { (acc[c] * 255.0 / a).round().clamp(0.0, 255.0) as u8 } else { 0 };
            }
            out[3] = a.round() as u8;
        }
    }
    Image { width: tw, height: th, rgba }
}

/// The middle `tw` by `th` of a picture.
fn crop_middle(img: &Image, tw: usize, th: usize) -> Image {
    let (x0, y0) = ((img.width - tw) / 2, (img.height - th) / 2);
    let mut rgba = Vec::with_capacity(tw * th * 4);
    for y in 0..th {
        let start = ((y0 + y) * img.width + x0) * 4;
        rgba.extend_from_slice(&img.rgba[start..start + tw * 4]);
    }
    Image { width: tw, height: th, rgba }
}

/// The picture made as the options ask.
pub fn make(img: &Image, o: &Options) -> Image {
    let (tw, th) = target_size(img.width, img.height, o);
    if o.by == By::Box && o.mode == Mode::Fill {
        // Resize to cover the box, then take the middle.
        let scale = (tw as f64 / img.width as f64).max(th as f64 / img.height as f64);
        let cw = ((img.width as f64 * scale).round() as usize).max(tw);
        let ch = ((img.height as f64 * scale).round() as usize).max(th);
        return crop_middle(&resize(img, cw, ch), tw, th);
    }
    resize(img, tw, th)
}

pub fn png_bytes(width: usize, height: usize, rgba: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, width as u32, height as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(|e| crate::i18n::tf!("The PNG couldn't be made: {e}"))?;
    writer.write_image_data(rgba).map_err(|e| crate::i18n::tf!("The PNG couldn't be made: {e}"))?;
    writer.finish().map_err(|e| crate::i18n::tf!("The PNG couldn't be made: {e}"))?;
    Ok(out)
}

/// The picture's bytes in the format.
pub fn encode(img: &Image, o: &Options) -> Result<Vec<u8>, String> {
    match o.format {
        Format::Png => png_bytes(img.width, img.height, &img.rgba),
        Format::Jpeg => {
            if img.width > 65535 || img.height > 65535 {
                return Err(crate::i18n::tr("This picture is too big for a JPEG file.").to_string());
            }
            let mut rgb = Vec::with_capacity(img.width * img.height * 3);
            for p in img.rgba.as_chunks::<4>().0 {
                let a = u32::from(p[3]);
                for k in 0..3 {
                    rgb.push(((u32::from(p[k]) * a + u32::from(o.background[k]) * (255 - a) + 127) / 255) as u8);
                }
            }
            let mut out = Vec::new();
            jpeg_encoder::Encoder::new(&mut out, o.quality.clamp(1, 100)).encode(&rgb, img.width as u16, img.height as u16, jpeg_encoder::ColorType::Rgb).map_err(|e| crate::i18n::tf!("The JPEG couldn't be made: {e}"))?;
            Ok(out)
        }
        Format::WebP => crate::webp_lossy::encode_choice(&img.rgba, img.width, img.height, o.webp),
        Format::Avif => {
            let pixels: Vec<ravif::RGBA8> = img.rgba.as_chunks::<4>().0.iter().map(|p| ravif::RGBA8::new(p[0], p[1], p[2], p[3])).collect();
            let quality = f32::from(o.quality.clamp(1, 100));
            // Speed 6 of 1 (slowest, smallest) to 10: a few seconds for a large photo.
            let encoder = ravif::Encoder::new().with_quality(quality).with_alpha_quality(quality).with_speed(6);
            let made = encoder.encode_rgba(ravif::Img::new(pixels.as_slice(), img.width, img.height)).map_err(|e| crate::i18n::tf!("The AVIF picture couldn't be made: {e}"))?;
            Ok(made.avif_file)
        }
    }
}

/// What a conversion made.
#[derive(Debug)]
pub struct Made {
    pub bytes: Vec<u8>,
    pub from: (usize, usize),
    pub to: (usize, usize),
}

/// Reads a picture and writes it again as asked.
pub fn convert(name: &str, bytes: &[u8], o: &Options) -> Result<Made, String> {
    let img = crate::quantise::read_picture(name, bytes)?;
    let from = (img.width, img.height);
    let out = make(&img, o);
    let bytes = encode(&out, o)?;
    Ok(Made { bytes, from, to: (out.width, out.height) })
}

/// A size in bytes in words.
pub fn size_text(bytes: usize) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.2} MB", bytes as f64 / 1048576.0)
    }
}

/// The name a converted picture is saved under: the old name's stem, the new size, the new extension.
pub fn output_name(name: &str, size: (usize, usize), format: Format) -> String {
    let stem = std::path::Path::new(name).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "picture".into());
    format!("{stem}-{}x{}.{}", size.0, size.1, format.extension())
}

/// Whether a file's name says a picture this can read.
pub fn is_picture_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    [".png", ".jpg", ".jpeg", ".webp", ".gif"].iter().any(|e| lower.ends_with(e))
}

/// The line of what a batch did with one file.
pub fn result_line(name: &str, before: usize, made: &Made, after: usize) -> String {
    crate::i18n::tf!("{name}: {}\u{d7}{} ({}) to {}\u{d7}{} ({})", made.from.0, made.from.1, size_text(before), made.to.0, made.to.1, size_text(after))
}

/// A batch: every file converted and written to `folder` (or beside the original when none). Gives a line for each.
pub fn batch(files: &[std::path::PathBuf], folder: Option<&std::path::Path>, o: &Options) -> Vec<String> {
    let mut lines = Vec::new();
    for path in files {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let result = std::fs::read(path).map_err(|e| e.to_string()).and_then(|bytes| {
            if crate::gif::is_moving(&bytes) {
                return Err(crate::i18n::tr("it moves, so it was left alone. Tools, Pictures and colour, Crop, resize and trim a GIF keeps it moving.").to_string());
            }
            let made = convert(&name, &bytes, o)?;
            let mut target = folder.map(std::path::Path::to_path_buf).or_else(|| path.parent().map(std::path::Path::to_path_buf)).unwrap_or_default();
            target.push(output_name(&name, made.to, o.format));
            // Never over the original.
            if target == *path {
                target.set_file_name(format!("resized-{}", target.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()));
            }
            std::fs::write(&target, &made.bytes).map_err(|e| e.to_string())?;
            Ok(result_line(&name, bytes.len(), &made, made.bytes.len()))
        });
        lines.push(result.unwrap_or_else(|e| format!("{name}: {e}")));
    }
    lines
}

#[cfg(test)]
#[path = "picture_resize_tests.rs"]
mod tests;
