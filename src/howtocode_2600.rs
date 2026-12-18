//! How To Code for the Atari 2600 (VCS): the 2600 coder's guide, with its examples, in Limoniter. Made as the ZX
//! Spectrum's is (see howtocode_spectrum.rs): its files are in the program (put there by build.rs from
//! data/howtocode-2600), unpacked into Limoniter's data folder to be read, and its examples copied into a folder of
//! the person's own.

use std::path::{Path, PathBuf};

mod bundled {
    include!(concat!(env!("OUT_DIR"), "/howtocode_2600_files.rs"));
}

/// Every file of the guide: its path in the guide, and its bytes.
pub fn files() -> &'static [(&'static str, &'static [u8])] {
    bundled::FILES
}

/// The guide's folder, unpacked in Limoniter's data folder.
pub fn unpacked() -> Result<PathBuf, String> {
    let folder = crate::settings::data_folder().ok_or_else(|| crate::i18n::tr("There's no folder to keep Limoniter's files in.").to_string())?.join("howtocode-2600");
    crate::howtocode::unpack_files_to(files(), &folder)?;
    Ok(folder)
}

/// The examples, and the files they include, copied into a folder to start from. Files already there are kept as
/// they are. Returns how many were copied.
pub fn copy_examples(to: &Path) -> Result<usize, String> {
    crate::howtocode::copy_files_examples(files(), to)
}

fn example(name: &str) -> String {
    let path = format!("examples/{name}");
    let bytes = files().iter().find(|(file, _)| *file == path).map(|(_, bytes)| *bytes).unwrap_or_default();
    String::from_utf8_lossy(bytes).replace("\r\n", "\n")
}

/// A source with each file it includes put in where it's included, marked, and what those include too.
fn with_includes(text: &str, out: &mut String) {
    for line in text.lines() {
        let included = line.trim().strip_prefix("include").map(|rest| rest.trim().trim_matches('"').to_string()).filter(|name| name.ends_with(".asm"));
        match included {
            Some(name) => {
                out.push_str(&format!("\n; ---- {name}, as How To Code has it ----\n\n"));
                with_includes(example(&name).trim_end(), out);
                out.push_str(&format!("\n; ---- the end of {name} ----\n\n"));
            }
            None => {
                out.push_str(line);
                out.push('\n');
            }
        }
    }
}

/// The guide's small whole game, ch15_game.asm, as one file: the startup and the registers' names put in where
/// they're included, so it builds with F9 with nothing beside it. What File, New as starts a 2600 game with. Its
/// comments are the guide's, in English, as the guide is.
pub fn single_file_game() -> String {
    let mut out = String::new();
    out.push_str("; One file: How To Code's ch15_game.asm for the Atari 2600, with startup.asm and vcs.asm put in where they're\n");
    out.push_str("; included. Help, How To Code, The Atari 2600 explains every part; Retro, Atari 2600 copies its examples.\n");
    with_includes(&example("ch15_game.asm"), &mut out);
    out
}

#[cfg(test)]
mod tests;
