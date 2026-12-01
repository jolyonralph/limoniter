//! Limonite Paint's core: the picture as layers of pixels, what is seen when they are flattened, the machines'
//! formats and their cell rules, the palette, and the drawing itself. There is no screen here; step P3 puts one on it,
//! so everything is plain data and functions that can be tested without a window.
#![allow(dead_code)]

pub mod aids;
pub mod brush;
pub mod editor;
pub mod files;
pub mod flatten;
pub mod format;
pub mod icons;
pub mod icofile;
pub mod iconset;
pub mod ilbm;
pub mod page;
pub mod pixels;
pub mod palette;
pub mod raster;
pub mod raw;
pub mod text;
#[cfg(test)]
mod plane_tests;
#[cfg(test)]
mod tools_tests;
pub mod select;
pub mod transform;
