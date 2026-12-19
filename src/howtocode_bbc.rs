//! How To Code for the BBC Micro and the Electron: the Acorn 8-bit coder's guide, with its examples, in Limoniter.
//! Made as the Atari 2600's is (see howtocode_2600.rs): its files are in the program (put there by build.rs from
//! data/howtocode-bbc), unpacked into Limoniter's data folder to be read, and its examples copied into a folder of
//! the person's own.

use std::path::{Path, PathBuf};

mod bundled {
    include!(concat!(env!("OUT_DIR"), "/howtocode_bbc_files.rs"));
}

/// Every file of the guide: its path in the guide, and its bytes.
pub fn files() -> &'static [(&'static str, &'static [u8])] {
    bundled::FILES
}

/// The guide's folder, unpacked in Limoniter's data folder.
pub fn unpacked() -> Result<PathBuf, String> {
    let folder = crate::settings::data_folder().ok_or_else(|| crate::i18n::tr("There's no folder to keep Limoniter's files in.").to_string())?.join("howtocode-bbc");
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

/// A source with each file it includes (BeebAsm's INCLUDE "name") put in where it's included, marked.
fn with_includes(text: &str, out: &mut String) {
    for line in text.lines() {
        match line.trim().strip_prefix("INCLUDE ").map(|rest| rest.trim().trim_matches('"').to_string()) {
            Some(name) => {
                out.push_str(&format!("\n\\ ---- {name}, as How To Code has it ----\n\n"));
                with_includes(example(&name).trim_end(), out);
                out.push_str(&format!("\n\\ ---- the end of {name} ----\n\n"));
            }
            None => {
                out.push_str(line);
                out.push('\n');
            }
        }
    }
}

/// The guide's small whole game, ch19_game.asm, as one file: the names of the MOS calls and the hardware put in
/// where they're included, so it builds with F9 with nothing beside it. What File, New as starts a BBC Micro game
/// with. Its comments are the guide's, in English, as the guide is.
pub fn single_file_game() -> String {
    let mut out = String::new();
    out.push_str("\\ BeebAsm, in one file: How To Code's ch19_game.asm for the BBC Micro and the Electron, with acorn.asm put in\n");
    out.push_str("\\ where it's included. Help, How To Code, The BBC Micro and the Electron explains every part; Retro, BBC Micro\n");
    out.push_str("\\ and Electron copies its examples.\n");
    with_includes(&example("ch19_game.asm"), &mut out);
    out
}

#[cfg(test)]
mod tests;
