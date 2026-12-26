//! A sound's own file, `.limfm`: text to be read and changed by hand, one setting a line by its name, with those at
//! their usual value left out. What isn't understood, as a newer Limoniter may have written, is left alone and kept.

use super::settings::choices;
use crate::fm::patch::{self, Belongs, COUNT, Patch, SETTINGS, TO, belongs};
use crate::i18n::{tf, tr};
use std::path::Path;
use std::sync::OnceLock;

pub const ENDING: &str = "limfm";
const FIRST: &str = "Limoniter FM sound";
/// Far more than one can need: anything bigger is something else.
const MOST: u64 = 1 << 20;

/// What's read from a file.
#[derive(Debug)]
pub struct Read {
    pub patch: Patch,
    pub name: String,
    /// The lines that weren't understood.
    pub rest: Vec<String>,
}

/// On one line, with nothing in it that isn't seen.
pub fn one_line(text: &str) -> String {
    let words: String = text.chars().map(|c| if c.is_control() { ' ' } else { c }).take(200).collect();
    words.trim().to_string()
}

pub fn write(patch: &Patch, name: &str, rest: &[String]) -> String {
    let mut out = format!("{FIRST} 1\nname = {}\n", one_line(name));
    let mut written = Vec::new();
    let mut group = None;
    for (place, value) in patch.values().iter().enumerate().filter(|(i, v)| **v != SETTINGS[*i].usual) {
        let now = match belongs(place) {
            Belongs::Operator(i, _) | Belongs::Envelope(i, _) => (0, i),
            Belongs::Join(from, _) => (1, from),
            Belongs::Whole(_) => (2, 0),
            Belongs::FilterEnvelope(_) => (3, 0),
            Belongs::PitchEnvelope(_) => (4, 0),
            Belongs::Oscillator(i, _) => (7, i),
            Belongs::AmpEnvelope(_) => (8, 0),
            Belongs::Lfo(i, _) => (5, i),
            Belongs::Route(i, _) => (6, i),
        };
        if group.replace(now) != Some(now) {
            out.push('\n');
        }
        let name = patch::name(place);
        let said = if matches!(belongs(place), Belongs::Route(_, TO)) {
            patch::name(*value as usize)
        } else {
            match choices(place).and_then(|c| c.get(*value as usize).copied()) {
                Some((_, word)) => word.to_string(),
                None => value.to_string(),
            }
        };
        out += &format!("{name} = {said}\n");
        written.push(name);
    }
    let kept: Vec<&String> = rest.iter().filter(|line| line.split_once('=').is_none_or(|(name, _)| !written.iter().any(|w| *w == tidy(name)))).collect();
    if !kept.is_empty() {
        out.push('\n');
        kept.iter().for_each(|line| out += &format!("{line}\n"));
    }
    out
}

fn tidy(name: &str) -> String {
    name.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

/// A setting's place by its name.
fn place(name: &str) -> Option<usize> {
    static NAMES: OnceLock<std::collections::HashMap<String, usize>> = OnceLock::new();
    NAMES.get_or_init(|| (0..COUNT).map(|place| (patch::name(place), place)).collect()).get(name).copied()
}

fn value(place: usize, said: &str) -> Option<f32> {
    if matches!(belongs(place), Belongs::Route(_, TO)) {
        return self::place(&tidy(said)).map(|to| to as f32);
    }
    if let Some(choices) = choices(place)
        && let Some(at) = choices.iter().position(|(_, word)| *word == tidy(said))
    {
        return Some(at as f32);
    }
    let value: f32 = said.parse().ok()?;
    // A step past the last is a newer Limoniter's, and not the last one.
    let s = &SETTINGS[place];
    (value.is_finite() && (s.kind != patch::Kind::Step || (s.low..=s.high).contains(&value))).then_some(value)
}

pub fn read(text: &str) -> Result<Read, String> {
    let mut lines = text.trim_start_matches('\u{feff}').lines().map(str::trim).filter(|l| !l.is_empty());
    if !lines.next().is_some_and(|first| first.starts_with(FIRST)) {
        return Err(tr("This isn't one of Limoniter's synthesizer sounds: its first line doesn't say so.").to_string());
    }
    let mut read = Read { patch: Patch::usual(), name: String::new(), rest: Vec::new() };
    for line in lines {
        let understood = line.split_once('=').and_then(|(name, said)| {
            let (name, said) = (tidy(name), said.trim());
            if name == "name" {
                read.name = one_line(said);
                return Some(());
            }
            let place = place(&name)?;
            read.patch.set(place, value(place, said)?);
            Some(())
        });
        if understood.is_none() {
            read.rest.push(one_line_kept(line));
        }
    }
    Ok(read)
}

/// A line that's only kept, as it is but for what can't be in a line of text.
fn one_line_kept(line: &str) -> String {
    line.chars().filter(|c| !c.is_control() || *c == '\t').collect()
}

pub fn load(path: &Path) -> Result<Read, String> {
    let wrong = |e: std::io::Error| tf!("{} couldn't be read ({}).", path.display(), e);
    if std::fs::metadata(path).map_err(wrong)?.len() > MOST {
        return Err(tf!("{} is too big to be a sound.", path.display()));
    }
    let bytes = std::fs::read(path).map_err(wrong)?;
    let mut read = read(&String::from_utf8_lossy(&bytes)).map_err(|why| format!("{}: {why}", path.display()))?;
    if read.name.is_empty() {
        read.name = path.file_stem().map(|s| one_line(&s.to_string_lossy())).unwrap_or_default();
    }
    Ok(read)
}

/// What to say of a file with things in it that aren't understood. Remarks, which begin with #, are nothing to say.
pub fn missing(read: &Read) -> Option<String> {
    let lines = read.rest.iter().filter(|l| !l.starts_with('#')).count();
    (lines > 0).then(|| tf!("Lines in this sound's file that Limoniter doesn't understand: {}. They're left out of the sound, and kept in the file.", lines))
}

/// Writes a file whole or not at all: one that stops half way leaves the old one as it was.
pub fn save(path: &Path, text: &str) -> Result<(), String> {
    let write = || {
        let new = path.with_extension("limfm.new");
        std::fs::write(&new, text)?;
        std::fs::rename(&new, path).inspect_err(|_| drop(std::fs::remove_file(&new)))
    };
    write().map_err(|e: std::io::Error| tf!("Couldn't save {}: {}", path.display(), e))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fm::patch::*;

    #[test]
    fn every_sound_comes_back_as_it_was() {
        for (patch, sound) in crate::fm::sounds::patches().iter().zip(&crate::fm::sounds::ALL) {
            let text = write(patch, sound.name(), &[]);
            let back = read(&text).unwrap();
            assert_eq!((&back.patch, back.name.as_str(), back.rest.len()), (patch, sound.name(), 0), "{text}");
        }
        // And any at all, with every setting somewhere.
        let mut seed = 7u32;
        for _ in 0..200 {
            let mut patch = Patch::usual();
            for (place, s) in SETTINGS.iter().enumerate() {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let part = (seed >> 8) as f32 / (1 << 24) as f32;
                let top = if s.name == "to" && s.high > 1000.0 { COUNT as f32 - 1.0 } else { s.high };
                patch.set(place, s.low + (top - s.low) * part);
            }
            assert_eq!(read(&write(&patch, "Any", &[])).unwrap().patch, patch);
        }
    }

    #[test]
    fn the_names_in_a_file_are_the_ones_people_have_files_with() {
        let text = "\u{feff}Limoniter FM sound 1\r\nname = Test\r\n\r\noperator 2 ratio = 3.5\r\nOperator  2  Wave = saw\r\noperator 2 to 1 = 2.5\r\noperator 1 fixed = yes\r\noperator 1 four rates = dx7\r\nfilter = low\r\ncutoff = 900\r\nlfo 1 wave = steps\r\nroute 1 from = lfo-1\r\nroute 1 by = wheel\r\nroute 1 to = operator 2 to 1\r\nroute 1 amount = -0.25\r\n";
        let patch = read(text).unwrap().patch;
        let wanted = [(op(1, RATIO), 3.5), (op(1, WAVE), 9.0), (joins(1, 0), 2.5), (op(0, FIXED), 1.0), (op_envelope(0, FOUR_RATES), 1.0), (FILTER, 1.0), (CUTOFF, 900.0), (lfo(0, LFO_WAVE), 5.0), (route(0, FROM), 1.0), (route(0, BY), 7.0), (route(0, TO), joins(1, 0) as f32), (route(0, AMOUNT), -0.25)];
        let mut whole = Patch::usual();
        wanted.iter().for_each(|(place, value)| whole.set(*place, *value));
        assert_eq!(patch, whole);
    }

    #[test]
    fn what_isnt_known_is_kept_and_does_no_harm() {
        let text = "Limoniter FM sound 2\n# made on a Sunday\nname = New\noperator 1 heard = 1\noperator 7 ratio = 2\noperator 1 wave = wobble\noperator 1 level = loud\nfilter = 9\nsparkle = 4 of them = more\n???\n";
        let read_ = read(text).unwrap();
        let mut expected = Patch::usual();
        expected.set(op(0, HEARD), 1.0);
        assert_eq!(read_.patch, expected);
        assert_eq!(read_.rest.len(), 7);
        assert!(missing(&read_).unwrap().contains('6'));
        let again = write(&read_.patch, &read_.name, &read_.rest);
        let back = read(&again).unwrap();
        assert_eq!((back.patch, back.rest), (read_.patch.clone(), read_.rest.clone()));
        // Once the person has chosen a wave, the one that wasn't understood is gone.
        let mut patch = read_.patch;
        patch.set(op(0, WAVE), 3.0);
        let chosen = write(&patch, "New", &read_.rest);
        assert!(chosen.contains("wave = quarters") && !chosen.contains("wobble") && chosen.contains("operator 1 level = loud"));
    }

    #[test]
    fn a_damaged_file_never_panics() {
        let whole = write(&crate::fm::sounds::patches()[0], "Electric piano", &[]).into_bytes();
        let mut seed = 99u32;
        let mut next = |under: usize| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) as usize % under
        };
        for _ in 0..3000 {
            let mut bytes = whole.clone();
            for _ in 0..=next(12) {
                let at = next(bytes.len());
                match next(3) {
                    0 => bytes[at] = next(256) as u8,
                    1 => bytes.truncate(at.max(1)),
                    _ => bytes.insert(at, next(256) as u8),
                }
            }
            if let Ok(read_) = read(&String::from_utf8_lossy(&bytes)) {
                for (place, value) in read_.patch.values().iter().enumerate() {
                    assert!((SETTINGS[place].low..=SETTINGS[place].high).contains(value));
                }
                read(&write(&read_.patch, &read_.name, &read_.rest)).unwrap();
            }
        }
        for wrong in ["", "\n\n", "Limoniter chip song", "\0\0\0"] {
            assert!(read(wrong).is_err());
        }
        for number in ["nan", "inf", "-inf", "1e99", "-5", ""] {
            assert!(read(&format!("{FIRST} 1\noperator 1 level = {number}")).unwrap().patch.get(op(0, LEVEL)).is_finite());
        }
    }
}
