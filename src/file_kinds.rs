//! What a file that isn't a picture says about itself, for File properties: sound files, music modules, animations,
//! disk images and archives. Each kind gives an `image_meta::Report` (summary rows, sections, tables), so File
//! properties shows it with the same Details as a picture: tables that sort and search, copy as text or JSON.
//!
//! (0.20: the shared start. filekinds-media20 fills in `file_kinds_media`, filekinds-disks20 `file_kinds_disks`; both
//! keep `report`'s signature.)

use std::path::Path;

/// Everything File properties can say about this file beyond its size and dates, or None if its kind isn't one of
/// these. `name` is the file's name (its ending helps); the reader reads what it needs from `path` (headers, or the
/// directory of an archive), so a large file isn't read whole. Called on the window's thread when File properties
/// is shown or the file changes: keep it quick.
pub fn report(path: &Path, name: &str) -> Option<crate::image_meta::Report> {
    crate::file_kinds_media::report(path, name).or_else(|| crate::file_kinds_disks::report(path, name)).or_else(|| crate::zx_udg::report(path, name)).or_else(|| crate::sideways_rom::report(path, name)).or_else(|| crate::file_kinds_exe::report(path, name))
}
