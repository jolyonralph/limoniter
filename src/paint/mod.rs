//! Limonite Paint's core: the picture as layers of pixels, what is seen when they are flattened, the machines'
//! formats and their cell rules, the palette, and the drawing itself. There is no screen here; step P3 puts one on it,
//! so everything is plain data and functions that can be tested without a window.
// Nothing calls this yet: the Paint tab of step P3 will.
#![allow(dead_code)]

pub mod flatten;
pub mod format;
pub mod page;
pub mod palette;
pub mod raster;
