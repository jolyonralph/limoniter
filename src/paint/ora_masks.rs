//! Layer masks in OpenRaster files. Each mask is a grey PNG of its own in the ZIP (`data/maskN.png`), linked from its
//! layer's entry in `stack.xml` by attributes in Limoniter's own namespace (`limoniter:mask`, and `limoniter:mask-on`
//! when it is turned off). Other programs skip attributes they don't know, so they still open the file and show the
//! layers without their masks; the merged picture in the file shows them with.

use super::page::{GreyMask, Layer, Page};

/// The namespace of Limoniter's own attributes in `stack.xml`.
pub const NAMESPACE: &str = "https://limoniter.com/ns/paint";

/// What goes on the `image` element to declare the namespace.
pub fn declaration() -> String {
    format!(" xmlns:limoniter=\"{NAMESPACE}\"")
}

fn mask_path(n: usize) -> String {
    format!("data/mask{n}.png")
}

/// The attributes that link layer `n` to its mask, if it has one (with a space before each).
pub fn layer_attributes(layer: &Layer, n: usize) -> String {
    match &layer.grey {
        Some(g) => format!(" limoniter:mask=\"{}\"{}", mask_path(n), if g.on { "" } else { " limoniter:mask-on=\"false\"" }),
        None => String::new(),
    }
}

pub(super) fn grey_png(width: usize, height: usize, grey: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, width as u32, height as u32);
        encoder.set_color(png::ColorType::Grayscale);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
        writer.write_image_data(grey).map_err(|e| e.to_string())?;
        writer.finish().map_err(|e| e.to_string())?;
    }
    Ok(out)
}

/// The PNG of every layer's mask, by its place in the ZIP.
pub fn files(page: &Page) -> Result<Vec<(String, Vec<u8>)>, String> {
    let mut out = Vec::new();
    for (n, layer) in page.layers.iter().enumerate() {
        if let Some(g) = &layer.grey {
            out.push((mask_path(n), grey_png(layer.width, layer.height, &g.grey)?));
        }
    }
    Ok(out)
}

/// The mask a layer's entry links to, read from the file with `get`. None when there is none, or it can't be read or
/// isn't the layer's size (the layer is then opened without it).
pub fn read(node: &roxmltree::Node, size: (usize, usize), get: &dyn Fn(&str) -> Option<Vec<u8>>) -> Option<GreyMask> {
    let src = node.attribute((NAMESPACE, "mask"))?;
    let png = get(src.trim_start_matches('/'))?;
    let (w, h, rgba) = super::files::decode_rgba(&png).ok()?;
    if (w, h) != size {
        return None;
    }
    let grey = rgba.as_chunks::<4>().0.iter().map(|p| p[0]).collect();
    Some(GreyMask { grey, on: node.attribute((NAMESPACE, "mask-on")) != Some("false") })
}
