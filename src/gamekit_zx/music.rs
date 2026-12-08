//! The game kit's music: a release's chip songs as the tables and the player the Z80 releases carry. The songs are
//! chip tracker files (`.lcs`) beside the game, named in the release (its `music` file starts with the game, its
//! `songs` are the ones `play the music "name"` starts); each is made ready for the machine's AY by
//! `chiptrack::z80`, and the player (`chiptrack/asm/ayplay.asm`) and the glue (`asm/music.asm`) come with them.

use crate::chiptrack::z80::{Target, layout, player_source, retarget};
use crate::gamekit::bytecode::Program;
use crate::gamekit::game::{Game, Release};
use crate::gamekit::rules::Action;
use crate::i18n::{tf, tr};
use std::fmt::Write;
use std::path::Path;

/// What a release's music adds to the source.
pub(crate) struct Music {
    /// The lines that begin the source: `MUSIC` and `MU_NEXT`.
    pub defines: String,
    /// The data and the player, to go with the game's tables.
    pub tables: String,
}

/// The name a song file goes by when the rules don't give one: its file name without the ending.
fn stem(file: &str) -> String {
    Path::new(file).file_stem().map_or_else(|| file.to_string(), |s| s.to_string_lossy().into_owned())
}

/// The names the rules play as music.
fn played(game: &Game) -> Vec<String> {
    let mut names = Vec::new();
    for r in super::export::all_rules(game) {
        for a in &r.actions {
            if let Action::PlayMusic(n) = a
                && !names.contains(n)
            {
                names.push(n.clone());
            }
        }
    }
    names
}

/// The music for a release, or None if it has none (what the rules ask for is said in `warnings`).
pub(crate) fn music_for(game: &Game, release: Option<&Release>, folder: Option<&Path>, program: &Program, target: Target, warnings: &mut Vec<String>) -> Result<Option<Music>, String> {
    // The songs: the music file first, then the named ones; a file used twice is kept once.
    let mut files: Vec<String> = Vec::new();
    let mut names: Vec<(String, usize)> = Vec::new();
    let mut add = |name: String, file: &str, files: &mut Vec<String>| {
        let at = files.iter().position(|f| f == file).unwrap_or_else(|| {
            files.push(file.to_string());
            files.len() - 1
        });
        names.push((name, at));
    };
    let start = release.and_then(|r| r.music.as_deref()).filter(|f| !f.is_empty());
    if let Some(f) = start {
        add(stem(f), f, &mut files);
    }
    for (name, file) in release.map(|r| r.songs.as_slice()).unwrap_or_default() {
        if !file.is_empty() {
            add(name.clone(), file, &mut files);
        }
    }
    let asked = played(game);
    if files.is_empty() {
        if !asked.is_empty() {
            warnings.push(tr("The rules play music, but this release has no music file and no songs: they do nothing.").to_string());
        }
        return Ok(None);
    }
    let Some(folder) = folder else {
        warnings.push(tr("The game isn't saved yet, so its songs can't be found: the release has no music.").to_string());
        return Ok(None);
    };
    // Each song's file, read and made ready.
    let mut blocks = String::new();
    let mut found: Vec<Option<usize>> = Vec::new();
    let mut count = 0;
    for file in &files {
        let made = std::fs::read(folder.join(file)).map_err(|e| e.to_string()).and_then(|b| crate::chiptrack::file::read(&b)).and_then(|s| retarget(&s, target).map(|r| (s.title, r)));
        match made {
            Ok((_, (song, units, notes))) => {
                for n in notes {
                    warnings.push(tf!("The song {file}: {n}"));
                }
                let _ = writeln!(blocks, "; song {count}: {file}");
                blocks.push_str(&layout(&song, units, &format!("mu_song{count}")).asm());
                found.push(Some(count));
                count += 1;
            }
            Err(e) => {
                warnings.push(tf!("The song {file} can't be used ({e}): it is left out."));
                found.push(None);
            }
        }
    }
    if count == 0 {
        return Ok(None);
    }
    let song_of = |name: &str| names.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).and_then(|(_, at)| found[*at]);
    for name in &asked {
        if song_of(name).is_none() {
            warnings.push(tf!("The rules play the music \"{name}\", which the release has no song of: it does nothing."));
        }
    }
    let mut tables = String::from("\n; ---- the music (the chip songs, then the AY player: src/chiptrack/asm/ayplay.asm) ----\n\n");
    let first = start.and_then(|_| found[0]);
    let _ = writeln!(tables, "mu_start:       db      {}                      ; the song that starts with the game (255: none)", first.map_or(255, |n| n as i64));
    let map: Vec<String> = program.strings.iter().map(|t| song_of(t).map_or(255, |n| n as i64).to_string()).collect();
    let _ = writeln!(tables, "mu_map:         db      {}                      ; each of the game's names: which song it is (255: none)", if map.is_empty() { "255".to_string() } else { map.join(",") });
    tables.push_str("mu_songs:\n");
    for n in 0..count {
        let _ = writeln!(tables, "        dw      mu_song{n}");
    }
    tables.push_str(&blocks);
    tables.push_str(&player_source(target)?);
    let machine = if target == Target::Next { 1 } else { 0 };
    if target == Target::Spectrum128 {
        warnings.push(tr("The music plays when the release runs on a 128K Spectrum (it finds the AY) and is silent on a 48K; the M key turns it off and on.").to_string());
    }
    Ok(Some(Music { defines: format!("MUSIC           equ     1\nMU_NEXT         equ     {machine}\n"), tables }))
}
