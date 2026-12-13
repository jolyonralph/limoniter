//! Pictures of magazine pages (JPEG, PNG, WebP, the other picture kinds Limoniter opens) made into one PDF, a grey
//! picture a page, so that a set of them opens in the Paper tab exactly as a scanned PDF does and its boxes,
//! readings and corrections are kept the same way. The PDF is kept in a `paper/sets` folder of the data folder.

use crate::i18n::{tf, tr};
use crate::paper_read::Grey;
use std::path::{Path, PathBuf};

/// What a picture of a page is taken to be scanned at, as a PDF page needs a size: the reader doesn't care.
const DPI: f32 = 150.0;

/// Whether a file name is one of a picture the set can be made of.
pub fn is_picture_name(name: &str) -> bool {
    let lower = name.to_lowercase();
    ["png", "jpg", "jpeg", "webp", "gif", "bmp"].iter().any(|ending| lower.ends_with(&format!(".{ending}")))
}

/// One picture as grey, drawn over white where it's see-through.
fn grey_of(name: &str, bytes: &[u8]) -> Result<Grey, String> {
    let format = crate::pictures::detect(name, bytes).ok_or_else(|| tf!("{name} isn't a picture Limoniter can read."))?;
    let picture = crate::pictures::decode(format, bytes)?;
    let rgb: Vec<u8> = picture
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|p| {
            let alpha = u32::from(p[3]);
            [0, 1, 2].map(|k| ((u32::from(p[k]) * alpha + 255 * (255 - alpha) + 127) / 255) as u8)
        })
        .collect();
    Ok(Grey::from_rgb(picture.width as u32, picture.height as u32, &rgb))
}

/// A PDF with each picture as a page.
pub fn pdf_from_pictures(pictures: &[(String, Vec<u8>)]) -> Result<Vec<u8>, String> {
    if pictures.is_empty() {
        return Err(tr("There are no pictures to make pages of.").to_string());
    }
    let pages: Vec<Grey> = pictures.iter().map(|(name, bytes)| grey_of(name, bytes)).collect::<Result<_, _>>()?;
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut offsets: Vec<(usize, usize)> = Vec::new();
    let mut add = |out: &mut Vec<u8>, id: usize, body: &[u8]| {
        offsets.push((id, out.len()));
        out.extend(format!("{id} 0 obj\n").bytes());
        out.extend(body);
        out.extend(b"\nendobj\n");
    };
    add(&mut out, 1, b"<< /Type /Catalog /Pages 2 0 R >>");
    let kids: Vec<String> = (0..pages.len()).map(|i| format!("{} 0 R", 3 + 3 * i)).collect();
    add(&mut out, 2, format!("<< /Type /Pages /Kids [{}] /Count {} >>", kids.join(" "), pages.len()).as_bytes());
    for (i, page) in pages.iter().enumerate() {
        let (w, h) = (page.width as f32 * 72.0 / DPI, page.height as f32 * 72.0 / DPI);
        add(&mut out, 3 + 3 * i, format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {w} {h}] /Resources << /XObject << /Im0 {} 0 R >> >> /Contents {} 0 R >>", 5 + 3 * i, 4 + 3 * i).as_bytes());
        let content = format!("q {w} 0 0 {h} 0 0 cm /Im0 Do Q");
        add(&mut out, 4 + 3 * i, format!("<< /Length {} >>\nstream\n{content}\nendstream", content.len()).as_bytes());
        let packed = miniz_oxide::deflate::compress_to_vec_zlib(&page.pixels, 6);
        let mut image = format!("<< /Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /DeviceGray /BitsPerComponent 8 /Filter /FlateDecode /Length {} >>\nstream\n", page.width, page.height, packed.len()).into_bytes();
        image.extend(packed);
        image.extend(b"\nendstream");
        add(&mut out, 5 + 3 * i, &image);
    }
    let start = out.len();
    let count = 3 + 3 * pages.len();
    out.extend(format!("xref\n0 {count}\n0000000000 65535 f \n").bytes());
    offsets.sort_unstable();
    for (_, at) in &offsets {
        out.extend(format!("{at:010} 00000 n \n").bytes());
    }
    out.extend(format!("trailer\n<< /Size {count} /Root 1 0 R >>\nstartxref\n{start}\n%%EOF\n").bytes());
    Ok(out)
}

/// Makes the PDF of a set of picture files, in the order given, in `folder`'s `paper/sets`, named for the first
/// picture. The same set gives the same PDF at the same place, so what was kept for it is found again.
pub fn make_set(files: &[PathBuf], folder: &Path) -> Result<PathBuf, String> {
    let mut pictures = Vec::new();
    for file in files {
        let name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let bytes = std::fs::read(file).map_err(|e| tf!("Couldn't read {}: {e}", file.display()))?;
        pictures.push((name, bytes));
    }
    let pdf = pdf_from_pictures(&pictures)?;
    let stem = files.first().and_then(|f| f.file_stem()).map_or_else(|| "pages".to_string(), |s| s.to_string_lossy().into_owned());
    let safe: String = stem.chars().map(|c| if c.is_alphanumeric() || c == '-' || c == ' ' { c } else { '_' }).collect();
    let sets = folder.join("paper").join("sets");
    std::fs::create_dir_all(&sets).map_err(|e| tf!("Couldn't make a folder for the pages: {e}"))?;
    let path = sets.join(format!("{safe} ({} pictures).pdf", files.len()));
    std::fs::write(&path, pdf).map_err(|e| tf!("Couldn't save the pages: {e}"))?;
    Ok(path)
}

#[cfg(test)]
#[path = "paper_pictures_tests.rs"]
mod tests;
