//! "Send and run" for a ZX Spectrum Next that fetches with NextSync's `.sync`: nothing on the Next runs what `.sync`
//! brings, so Limoniter also sends a launcher, `/limoniter/run.bas`, a tokenised NextBASIC program that starts the
//! program just sent, and a `syncrun` program that does `.sync` and then loads the launcher. Everything here is bytes
//! in and bytes out; the window's side is in `deploy_host`.
//!
//! Where the commands come from (checked December 2026):
//! - `.nexload FILENAME` loads a `.nex`: the help text of NEXLOAD (v14) in Kev O'Neill's dot command list,
//!   https://www.cs.hmc.edu/~oneill/specnext/dot-cmds.html ("File to load, which can include an optional drive or path").
//! - `.tapein [OPTION]... [FILE]` changes the tape input to a `.tap` ("Use LOAD "t:" before loading"), from the same
//!   list, which is NextZXOS's own help output. So the launcher does `.tapein`, `LOAD "t:"`, then `LOAD ""`.
//! - `.snapload` was added in NextZXOS 0.8.5 (esxDOS manual's list of new commands). Its work is IDE_SNAPLOAD in the
//!   NextZXOS and esxDOS API document (gitlab.com/thesmog358/tbblue, docs/nextzxos): "Loads and runs a supported
//!   snapshot file (files with type .Z80, .SNA, .SNX, .O and .P are supported)". The dot command takes the file name.
//! - A program saved with autostart runs when it's loaded: the +3DOS header's line number (NextBASIC File Commands).

use crate::basic::{self, ZxDialect};

/// Where the launcher goes on the Next. `syncrun` is `limoniter/syncrun.bas` on the card.
pub const LAUNCHER: &str = "/limoniter/run.bas";
/// `syncrun` as a path from the root of the card, for the installer.
pub const SYNCRUN_ON_CARD: &str = "limoniter/syncrun.bas";

/// What a file is, for starting it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Basic,
    Nex,
    Tap,
    Snapshot,
}

/// What kind of program a file name is, or None if Limoniter doesn't know how to start it on the Next.
pub fn kind_of(name: &str) -> Option<Kind> {
    match name.rsplit_once('.')?.1.to_ascii_lowercase().as_str() {
        "bas" => Some(Kind::Basic),
        "nex" => Some(Kind::Nex),
        "tap" => Some(Kind::Tap),
        "sna" | "snx" | "z80" => Some(Kind::Snapshot),
        _ => None,
    }
}

/// A path as a dot command is given it: quoted if it has a space.
fn dot_path(path: &str) -> String {
    if path.contains(' ') { format!("\"{path}\"") } else { path.to_string() }
}

/// The launcher's BASIC lines for a program at `path` on the Next.
pub fn launcher_lines(kind: Kind, path: &str) -> Vec<String> {
    match kind {
        Kind::Basic => vec![format!("10 LOAD \"{path}\"")],
        Kind::Nex => vec![format!("10 .nexload {}", dot_path(path))],
        Kind::Tap => vec![format!("10 .tapein {}", dot_path(path)), "20 LOAD \"t:\"".into(), "30 LOAD \"\"".into()],
        Kind::Snapshot => vec![format!("10 .snapload {}", dot_path(path))],
    }
}

/// Tokenised NextBASIC lines as a +3DOS program that starts at line 10 when loaded.
fn program_of(lines: &[String]) -> Result<Vec<u8>, String> {
    basic::tokenise_spectrum(lines, ZxDialect::Next).map(|program| basic::plus3dos_file(&program, Some(10)))
}

/// The launcher for a program at `path`.
pub fn launcher(kind: Kind, path: &str) -> Result<Vec<u8>, String> {
    program_of(&launcher_lines(kind, path))
}

/// `syncrun`: fetch what's waiting, then load the launcher.
pub fn syncrun() -> Vec<u8> {
    program_of(&["10 .sync".to_string(), format!("20 LOAD \"{LAUNCHER}\"")]).unwrap_or_default()
}

/// The number of a tokenised program's first line.
fn first_line(program: &[u8]) -> Option<u16> {
    let number = u16::from_be_bytes([*program.first()?, *program.get(1)?]);
    (number < 10000).then_some(number)
}

/// A tokenised BASIC program as a +3DOS file that starts at its first line: one that already has a line to start at
/// is kept, one without gets its first line, and a bare program is given a header.
pub fn with_autostart(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let bad = || crate::i18n::tr("This isn't a tokenised BASIC program Limoniter can start.").to_string();
    if bytes.len() >= 128 && bytes.starts_with(b"PLUS3DOS") {
        if bytes[15] != 0 {
            return Err(bad());
        }
        if u16::from_le_bytes([bytes[18], bytes[19]]) < 10000 {
            return Ok(bytes.to_vec());
        }
        let line = first_line(&bytes[128..]).ok_or_else(bad)?;
        let mut out = bytes.to_vec();
        out[18..20].copy_from_slice(&line.to_le_bytes());
        out[127] = out[..127].iter().fold(0u8, |sum, b| sum.wrapping_add(*b));
        return Ok(out);
    }
    let line = first_line(bytes).ok_or_else(bad)?;
    Ok(basic::plus3dos_file(bytes, Some(line)))
}

/// What a program is sent from.
pub enum Source<'a, S: AsRef<str>> {
    /// BASIC as text.
    Text(&'a [S]),
    /// The file's bytes.
    Bytes(Vec<u8>),
}

/// What to put in line for `.sync`: each file's path on the Next and its bytes, the program first and then the
/// launcher; or None when this kind of file can't be started.
pub fn plan(folder: &str, name: &str, source: Source<impl AsRef<str>>) -> Result<Option<Vec<(String, Vec<u8>)>>, String> {
    let Some(kind) = kind_of(name) else {
        return Ok(None);
    };
    let path = crate::deploy::next_path(folder, name);
    let data = match (kind, source) {
        (Kind::Basic, Source::Text(lines)) => {
            let program = basic::tokenise_spectrum(lines, ZxDialect::Next)?;
            let line = first_line(&program).ok_or_else(|| crate::i18n::tr("There's no BASIC program here.").to_string())?;
            basic::plus3dos_file(&program, Some(line))
        }
        (Kind::Basic, Source::Bytes(bytes)) => with_autostart(&bytes)?,
        (_, Source::Bytes(bytes)) => bytes,
        (_, Source::Text(_)) => return Ok(None),
    };
    let launch = launcher(kind, &path)?;
    Ok(Some(vec![(path, data), (LAUNCHER.to_string(), launch)]))
}

#[cfg(test)]
#[path = "next_run_tests.rs"]
mod tests;
