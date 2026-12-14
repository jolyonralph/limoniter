//! Which Spectrum a tape loads on in the built-in Spectrum: the 48K, the 128K, or the 128K in USR 0 mode (its 48
//! BASIC, with the 128K's extra memory still there to be paged in, as typing USR 0 in 128 BASIC leaves it).
//!
//! What the person chose for the tape wins, for as long as it's open. Otherwise the tape itself (a TZX's hardware
//! type block, ID 0x33, saying it needs a 128K), then a catalogue (ZXDB's machine type for the title or the file, or
//! a checksum list's "(128K)"), and otherwise the 48K.

use crate::running::Machine;

/// A Spectrum a tape can load on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Model {
    K48,
    K128,
    /// The 128K in USR 0 mode: the 48K's BASIC, with paging left unlocked.
    Usr0,
}

impl Model {
    pub const ALL: [Model; 3] = [Model::K48, Model::K128, Model::Usr0];

    /// The machine a tape for it is run as.
    pub fn machine(self) -> Machine {
        match self {
            Model::K48 => Machine::Spectrum48,
            Model::K128 | Model::Usr0 => Machine::Spectrum128,
        }
    }

    /// Its name on a button.
    pub fn label(self) -> &'static str {
        match self {
            Model::K48 => crate::i18n::tr("48K"),
            Model::K128 => crate::i18n::tr("128K"),
            Model::Usr0 => crate::i18n::tr("128K, USR 0"),
        }
    }

    /// What it means, for the button's tip.
    pub fn tip(self) -> &'static str {
        match self {
            Model::K48 => crate::i18n::tr("Loads the tape on a 48K Spectrum"),
            Model::K128 => crate::i18n::tr("Loads the tape on a 128K Spectrum, with its Tape Loader"),
            Model::Usr0 => crate::i18n::tr("Loads the tape on a 128K Spectrum in USR 0 mode: the 48K's BASIC, with the 128K's extra memory and sound chip still there"),
        }
    }
}

/// Why a tape loads on the Spectrum it does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Why {
    /// The person chose it.
    Chosen,
    /// The tape's hardware type block says it needs a 128K.
    Tape,
    /// A catalogue, named, lists it for the 128K.
    Catalogue(String),
    /// Nothing said otherwise, so the 48K.
    Usual,
}

/// What's kept with an open tape: the Spectrum the person chose for it, and what a catalogue said it's for (with the
/// catalogue's name).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Kept {
    pub chosen: Option<Model>,
    pub catalogue: Option<(Model, String)>,
}

/// The TZX 1.20 specification's computer IDs (hardware type 0) of the 48K's family (16K, 48K and Plus, 48K issue 1)
/// and of the 128Ks (Sinclair's 128K, the grey +2, the +2A and +3, and the Spanish 128K).
const SPECTRUM_48S: [u8; 3] = [0x00, 0x01, 0x02];
const SPECTRUM_128S: [u8; 4] = [0x03, 0x04, 0x05, 0x0E];

/// Whether a TZX tape's hardware type block (ID 0x33) says it needs a 128K: a 128K is listed as one whose special
/// hardware (its memory or sound chip) the tape uses (information 01), and the 48K is either listed as one it doesn't
/// run on (03) or not listed at all. A 48K listed as running it (00, 01 or 02) keeps it on the 48K. A TAP file has no
/// such block, and says nothing.
pub fn tzx_needs_128(tape: &[u8]) -> bool {
    if !tape.starts_with(b"ZXTape!\x1A") {
        return false;
    }
    // A tape cut short is read as far as it goes.
    let blocks = crate::media::tape_sound::tzx_blocks(tape).unwrap_or_default();
    let mut machines: Vec<(u8, u8)> = Vec::new();
    for block in blocks.iter().filter(|b| b.id == 0x33) {
        let count = usize::from(tape.get(block.body).copied().unwrap_or(0));
        for [kind, id, info] in tape.get(block.body + 1..block.next).unwrap_or_default().as_chunks::<3>().0.iter().take(count) {
            // Hardware type 0 is a computer; the others are add-ons (sound devices, joysticks, disks...).
            if *kind == 0 {
                machines.push((*id, *info));
            }
        }
    }
    let uses_128 = machines.iter().any(|(id, info)| SPECTRUM_128S.contains(id) && *info == 0x01);
    let runs_on_48 = machines.iter().any(|(id, info)| SPECTRUM_48S.contains(id) && *info <= 0x02);
    uses_128 && !runs_on_48
}

/// The Spectrum a catalogue lists a tape for, when that's a 128K: from the machine in the catalogue's own words (the
/// file's own, else its title's), the machines it runs on as Limoniter's ids, and the file's name. ZXDB's "ZX-Spectrum
/// 128K", "128 +2" and "128 +2B" (and the Pentagon 128) are the 128K; "128K (load in USR0 mode)", or a file named
/// "(USR0)", the 128K in USR 0 mode; "48K/128K" and the 48K and 16K stay on the 48K (None); and the +2A and +3 are disk
/// machines, not the built-in Spectrum's, so they say nothing here either.
pub fn from_catalogue(words: Option<&str>, ids: &[&str], file_name: &str) -> Option<Model> {
    let says_usr0 = |text: &str| {
        let lower = text.to_lowercase();
        lower.contains("usr0") || lower.contains("usr 0")
    };
    let usr0 = says_usr0(file_name) || words.is_some_and(says_usr0);
    let spectrum = |id: &&str| matches!(*id, "spectrum48" | "spectrum128" | "pentagon");
    // A catalogue of another machine's software (a Commodore 128's list) isn't the Spectrum's.
    if !ids.is_empty() && !ids.iter().any(spectrum) {
        return None;
    }
    if says_usr0(file_name) {
        return Some(Model::Usr0);
    }
    let model = if usr0 { Model::Usr0 } else { Model::K128 };
    if let Some(words) = words.map(str::to_lowercase) {
        if words.contains("48k/128k") || words.contains("+2a") || words.contains("+3") {
            return None;
        }
        if words.contains("128") {
            return Some(model);
        }
        if words.contains("48k") || words.contains("16k") {
            return None;
        }
    }
    // Words that don't say (a checksum list's name): the machines it runs on do.
    (ids.contains(&"spectrum128") && !ids.contains(&"spectrum48")).then_some(model)
}

/// The Spectrum a tape loads on, and why: the person's choice, else the catalogue's USR 0 mode, else the tape's own
/// hardware block, else the catalogue's 128K, else the 48K.
pub fn decide(kept: &Kept, tape: &[u8]) -> (Model, Why) {
    if let Some(model) = kept.chosen {
        return (model, Why::Chosen);
    }
    match &kept.catalogue {
        Some((Model::Usr0, name)) => (Model::Usr0, Why::Catalogue(name.clone())),
        _ if tzx_needs_128(tape) => (Model::K128, Why::Tape),
        Some((model, name)) if *model != Model::K48 => (*model, Why::Catalogue(name.clone())),
        _ => (Model::K48, Why::Usual),
    }
}

/// Why the tape is on the Spectrum it's on, in words for the Run on machine box and the built-in Spectrum's panel;
/// nothing when the person chose it or nothing said.
pub fn why_words(model: Model, why: &Why) -> Option<String> {
    match (why, model) {
        (Why::Tape, _) => Some(crate::i18n::tr("The tape says it's for the 128K.").to_string()),
        (Why::Catalogue(name), Model::Usr0) => Some(crate::i18n::tf!("{name} lists it for the 128K, loaded in USR 0 mode (the 48K's BASIC, with the 128K's memory).")),
        (Why::Catalogue(name), _) => Some(crate::i18n::tf!("{name} lists it for the 128K.")),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A TZX tape with a hardware type block listing these (computer ID, information) pairs, and one standard block.
    fn tzx_with(machines: &[(u8, u8)]) -> Vec<u8> {
        let mut tzx = b"ZXTape!\x1A\x01\x14".to_vec();
        tzx.extend([0x30, 4]);
        tzx.extend(b"Game");
        if !machines.is_empty() {
            tzx.push(0x33);
            tzx.push(machines.len() as u8 + 1);
            // An AY chip (hardware type 3) is an add-on, not a computer, and says nothing about which.
            tzx.extend([3, 0, 1]);
            for (id, info) in machines {
                tzx.extend([0, *id, *info]);
            }
        }
        tzx.push(0x10);
        tzx.extend(1000u16.to_le_bytes());
        tzx.extend(2u16.to_le_bytes());
        tzx.extend([255, 255]);
        tzx
    }

    #[test]
    fn a_tzx_hardware_block_says_when_a_tape_needs_the_128k() {
        assert!(tzx_needs_128(&tzx_with(&[(0x03, 0x01)])), "the 128K's memory used, and the 48K not listed");
        assert!(tzx_needs_128(&tzx_with(&[(0x01, 0x03), (0x03, 0x01)])), "the 48K listed as not running it");
        assert!(tzx_needs_128(&tzx_with(&[(0x04, 0x01), (0x00, 0x03)])), "the grey +2, with the 16K that can't run it");
        assert!(tzx_needs_128(&tzx_with(&[(0x0E, 0x01)])), "the Spanish 128K");
        assert!(!tzx_needs_128(&tzx_with(&[(0x01, 0x00), (0x03, 0x01)])), "the 48K runs it too: the AY is a bonus");
        assert!(!tzx_needs_128(&tzx_with(&[(0x01, 0x02), (0x03, 0x01)])), "the 48K runs it without the extras");
        assert!(!tzx_needs_128(&tzx_with(&[(0x03, 0x00)])), "a 128K that merely runs it isn't a need");
        assert!(!tzx_needs_128(&tzx_with(&[(0x03, 0x02)])), "nor one whose hardware it doesn't use");
        assert!(!tzx_needs_128(&tzx_with(&[(0x06, 0x01)])), "a Timex TC2048 isn't a 128K");
        assert!(!tzx_needs_128(&tzx_with(&[])), "no hardware block says nothing");
        assert!(!tzx_needs_128(&[2, 0, 0, 0]), "nor does a TAP file");
    }

    #[test]
    fn a_hardware_block_cut_short_is_read_as_far_as_it_goes() {
        let mut tzx = tzx_with(&[(0x03, 0x01)]);
        let at = tzx.iter().position(|b| *b == 0x33).unwrap();
        tzx.truncate(at + 3);
        assert!(!tzx_needs_128(&tzx), "half a block lists nothing, and doesn't panic");
    }

    #[test]
    fn the_catalogue_says_which_spectrum_by_zxdbs_machine_types() {
        let spectrum48 = ["spectrum48"];
        let both = ["spectrum48", "spectrum128"];
        let spectrum128 = ["spectrum128"];
        assert_eq!(from_catalogue(Some("ZX-Spectrum 128K"), &spectrum128, "game.tzx"), Some(Model::K128));
        assert_eq!(from_catalogue(Some("ZX-Spectrum 128 +2"), &spectrum128, "game.tzx"), Some(Model::K128));
        assert_eq!(from_catalogue(Some("ZX-Spectrum 128 +2B"), &spectrum128, "game.tzx"), Some(Model::K128));
        assert_eq!(from_catalogue(Some("ZX-Spectrum 128K (load in USR0 mode)"), &spectrum128, "game.tzx"), Some(Model::Usr0));
        assert_eq!(from_catalogue(Some("ZX-Spectrum 48K/128K"), &both, "game.tzx"), None, "runs on either: the 48K");
        assert_eq!(from_catalogue(Some("ZX-Spectrum 48K"), &spectrum48, "game.tap"), None);
        assert_eq!(from_catalogue(Some("ZX-Spectrum 16K"), &spectrum48, "game.tap"), None);
        assert_eq!(from_catalogue(Some("ZX-Spectrum 128 +2A/+3"), &["spectrum+3"], "game.dsk"), None, "a disk machine's");
        assert_eq!(from_catalogue(Some("ZX-Spectrum 128 +3"), &["spectrum+3"], "game.tzx"), None);
        assert_eq!(from_catalogue(Some("Pentagon 128"), &["pentagon"], "demo.tap"), Some(Model::K128), "a 128K clone");
        // The file's own machine (ZXDB's download) speaks for it over the title's.
        assert_eq!(from_catalogue(Some("ZX-Spectrum 128K"), &both, "game128.tzx"), Some(Model::K128));
        assert_eq!(from_catalogue(Some("ZX-Spectrum 48K"), &both, "game48.tzx"), None);
        assert_eq!(from_catalogue(None, &both, "InNihilumReverteris(EN)(USR0).tap"), Some(Model::Usr0), "the file's name says USR 0");
    }

    #[test]
    fn a_checksum_lists_128k_is_the_128k() {
        // A TOSEC list's words are its name; "(128K)" in a game's name made its machines the 128K's.
        let list = "Sinclair ZX Spectrum - Games - [TZX]";
        assert_eq!(from_catalogue(Some(list), &["spectrum128"], "Game (1987)(Firm)(128K).tzx"), Some(Model::K128));
        assert_eq!(from_catalogue(Some(list), &["spectrum48"], "Game (1984)(Firm).tzx"), None);
        assert_eq!(from_catalogue(Some(list), &["spectrum48", "spectrum128", "spectrum+3"], "Game.tzx"), None);
        assert_eq!(from_catalogue(Some("Commodore C128 - Games - [TAP]"), &["c128"], "Game.tap"), None, "another machine's list");
    }

    #[test]
    fn the_person_then_the_tape_then_the_catalogue_decide() {
        let needs = tzx_with(&[(0x03, 0x01)]);
        let plain = tzx_with(&[]);
        let zxdb = |model| Some((model, "ZXDB".to_string()));
        assert_eq!(decide(&Kept::default(), &plain), (Model::K48, Why::Usual));
        assert_eq!(decide(&Kept::default(), &needs), (Model::K128, Why::Tape));
        assert_eq!(decide(&Kept { chosen: Some(Model::K48), catalogue: zxdb(Model::K128) }, &needs), (Model::K48, Why::Chosen), "the person's choice wins");
        assert_eq!(decide(&Kept { chosen: None, catalogue: zxdb(Model::K128) }, &plain), (Model::K128, Why::Catalogue("ZXDB".into())));
        assert_eq!(decide(&Kept { chosen: None, catalogue: zxdb(Model::K128) }, &needs), (Model::K128, Why::Tape), "the tape's own word first");
        assert_eq!(decide(&Kept { chosen: None, catalogue: zxdb(Model::Usr0) }, &needs), (Model::Usr0, Why::Catalogue("ZXDB".into())), "USR 0 mode is the 128K, said more exactly");
        assert_eq!(why_words(Model::K128, &Why::Tape).as_deref(), Some("The tape says it's for the 128K."));
        assert!(why_words(Model::K128, &Why::Catalogue("ZXDB".into())).is_some_and(|w| w.starts_with("ZXDB")));
        assert_eq!(why_words(Model::K48, &Why::Chosen), None);
        assert_eq!(Model::Usr0.machine(), Machine::Spectrum128);
    }
}
