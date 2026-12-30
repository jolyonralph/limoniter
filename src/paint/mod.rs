//! Limonite Paint's core: the picture as layers of pixels, what is seen when they are flattened, the machines'
//! formats and their cell rules, the palette, and the drawing itself. There is no screen here; step P3 puts one on it,
//! so everything is plain data and functions that can be tested without a window.
#![allow(dead_code)]

pub mod aaa_pack;
pub mod aids;
pub mod brush;
pub mod banks;
pub mod adf_save;
pub mod aseprite;
pub mod bsave;
pub mod cell_attrs;
pub mod cell_files;
pub mod cellpaint;
pub mod composite;
pub mod consoles;
pub mod degas;
pub mod dither;
pub mod editor;
pub mod effects;
pub mod files;
pub mod flatten;
pub mod format;
pub mod ham_encode;
pub mod icon_file;
pub mod icons;
pub mod icofile;
pub mod ora_masks;
pub mod iconset;
pub mod ilbm;
pub mod page;
pub mod pcx_file;
pub mod pixels;
pub mod palette;
pub mod psd;
pub mod palette_formats;
pub mod palette_library;
pub mod palette_match;
pub mod palette_tools;
pub mod raster;
pub mod reference;
pub mod next_files;
pub mod raw;
pub mod resize;
pub mod svg_pdf;
pub mod text;
#[cfg(test)]
mod cell_tests;
#[cfg(test)]
mod cell_view_tests;
#[cfg(test)]
mod dither_tests;
#[cfg(test)]
mod ham_encode_tests;
#[cfg(test)]
mod ham_tests;
#[cfg(test)]
mod mask_tests;
#[cfg(test)]
mod plane_tests;
#[cfg(test)]
mod resize_tests;
#[cfg(test)]
mod seethrough_tests;
#[cfg(test)]
mod tools_tests;
pub mod seethrough;
pub mod select;
pub mod skin_edit;
pub mod sprite_out;
pub mod sham;
pub mod transform;
