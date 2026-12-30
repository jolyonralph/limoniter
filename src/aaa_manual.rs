//! The AAA Programming Manual: how to program an Amiga with the AAA chips, with Kickstart 3.3 and without it, and how
//! to convert what was written for AA. Made as the How To Code guides are (see howtocode_2600.rs): its files are in the
//! program (put there by build.rs from data/aaa-manual), unpacked into Limoniter's data folder to be read, and its
//! examples copied into a folder of the person's own.

use std::path::{Path, PathBuf};

mod bundled {
    include!(concat!(env!("OUT_DIR"), "/aaa_manual_files.rs"));
}

/// Every file of the manual: its path in the manual, and its bytes.
pub fn files() -> &'static [(&'static str, &'static [u8])] {
    bundled::FILES
}

/// The manual's folder, unpacked in Limoniter's data folder.
pub fn unpacked() -> Result<PathBuf, String> {
    let folder = crate::settings::data_folder().ok_or_else(|| crate::i18n::tr("There's no folder to keep Limoniter's files in.").to_string())?.join("aaa-manual");
    crate::howtocode::unpack_files_to(files(), &folder)?;
    Ok(folder)
}

/// The examples, and the files they include, copied into a folder to start from. Files already there are kept as
/// they are. Returns how many were copied.
pub fn copy_examples(to: &Path) -> Result<usize, String> {
    crate::howtocode::copy_files_examples(files(), to)
}

#[cfg(test)]
pub(crate) mod tests;
