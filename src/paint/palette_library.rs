//! The library of palettes: the machines' own and freely published ones by pixel artists, as GIMP palette (`.gpl`)
//! text files in `data/palettes/`. They are built into the program (so an installed copy has them) and read once, when
//! first wanted, by the same sort of parser that reads a palette file the person loads.

use super::palette::Rgb;
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Machines,
    PixelArtists,
}

impl Group {
    pub const ALL: [Group; 2] = [Group::Machines, Group::PixelArtists];

    pub fn name(self) -> &'static str {
        match self {
            Group::Machines => "Machines",
            Group::PixelArtists => "Pixel artists",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub group: Group,
    /// Who made it, for the pixel artists' palettes.
    pub author: Option<String>,
    pub note: Option<String>,
    pub colours: Vec<Rgb>,
}

macro_rules! files {
    ($($name:literal),* $(,)?) => { &[$(include_str!(concat!("../../data/palettes/", $name, ".gpl"))),*] };
}

const FILES: &[&str] = files![
    "amiga-workbench-1-3", "amiga-workbench-2", "amstrad-cpc", "arne-16", "atari-2600-ntsc", "atari-2600-pal", "atari-8-bit", "bbc-micro", "c64-colodore", "c64-pepto", "cga-0-high", "cga-0-low", "cga-1-high", "cga-1-low", "cga-16",
    "dawnbringer-16", "dawnbringer-32", "ega-16", "ega-64", "endesga-32", "game-boy", "lost-century", "master-system", "msx", "nes", "pico-8", "resurrect-64", "sweetie-16", "vga-256", "zx-spectrum",
];

/// One `.gpl` file: its name, group, author and note (from its `#Group:`, `#Author:` and `#Note:` comments) and colours.
pub fn parse(text: &str) -> Option<Entry> {
    let mut lines = text.lines();
    if !lines.next()?.starts_with("GIMP Palette") {
        return None;
    }
    let (mut name, mut group, mut author, mut note) = (None, Group::Machines, None, None);
    let mut colours = Vec::new();
    for line in lines {
        let line = line.trim();
        if let Some(n) = line.strip_prefix("Name:") {
            name = Some(n.trim().to_string());
        } else if let Some(g) = line.strip_prefix("#Group:") {
            group = if g.trim() == Group::PixelArtists.name() { Group::PixelArtists } else { Group::Machines };
        } else if let Some(a) = line.strip_prefix("#Author:") {
            author = Some(a.trim().to_string());
        } else if let Some(n) = line.strip_prefix("#Note:") {
            note = Some(n.trim().to_string());
        } else if !line.starts_with('#') && !line.starts_with("Columns:") {
            let numbers: Vec<u8> = line.split_whitespace().take(3).map_while(|n| n.parse().ok()).collect();
            if numbers.len() == 3 {
                colours.push([numbers[0], numbers[1], numbers[2]]);
            }
        }
    }
    if colours.is_empty() {
        return None;
    }
    Some(Entry { name: name?, group, author, note, colours })
}

/// Every palette of the library, machines first and each group in the order of its name.
pub fn library() -> &'static [Entry] {
    static ALL: OnceLock<Vec<Entry>> = OnceLock::new();
    ALL.get_or_init(|| {
        let mut all: Vec<Entry> = FILES.iter().filter_map(|t| parse(t)).collect();
        all.sort_by_key(|a| (a.group as u8, a.name.to_lowercase()));
        all
    })
}

/// The palettes whose name has the words, or whose number of colours is the number typed, in a group (or any).
pub fn search(query: &str, group: Option<Group>) -> Vec<&'static Entry> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    library()
        .iter()
        .filter(|e| group.is_none_or(|g| g == e.group))
        .filter(|e| words.iter().all(|w| e.name.to_lowercase().contains(w.as_str()) || w.parse::<usize>().is_ok_and(|n| n == e.colours.len())))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_file_parses_with_the_count_in_its_name_or_a_known_size() {
        assert_eq!(library().len(), FILES.len(), "a file that doesn't parse would be missing");
        let sizes = [("DawnBringer 16", 16), ("DawnBringer 32", 32), ("PICO-8", 16), ("Endesga 32", 32), ("Sweetie 16", 16), ("Resurrect 64", 64), ("Lost Century", 16), ("Arne 16", 16), ("Commodore 64 (Pepto)", 16), ("Commodore 64 (Colodore)", 16), ("ZX Spectrum", 16), ("Amstrad CPC", 27), ("BBC Micro", 8), ("MSX (TMS9918)", 16), ("Nintendo NES", 64), ("Game Boy", 4), ("Sega Master System", 64), ("Atari 2600 (NTSC)", 128), ("Atari 2600 (PAL)", 128), ("Atari 8-bit", 256), ("Amiga Workbench 1.3", 4), ("Amiga Workbench 2.0", 8), ("CGA (16 colours)", 16), ("EGA (16 colours)", 16), ("EGA (64 colours)", 64), ("VGA (256 colours)", 256)];
        for (name, n) in sizes {
            let e = library().iter().find(|e| e.name == name).unwrap_or_else(|| panic!("{name} is missing"));
            assert_eq!(e.colours.len(), n, "{name}");
        }
    }

    #[test]
    fn no_palette_repeats_a_colour_unless_it_is_meant_to() {
        // The machine palettes below repeat colours by their nature (black twice in the NES and the Spectrum, the TMS9918's see-through
        // black, the SMS-style tables' greys, the VGA's black rings, and the signals' black and grey runs).
        let may_repeat = ["Nintendo NES", "MSX (TMS9918)", "VGA (256 colours)", "Atari 2600 (NTSC)", "Atari 2600 (PAL)", "Atari 8-bit", "Amiga Workbench 2.0", "ZX Spectrum"];
        for e in library() {
            let mut seen = std::collections::HashSet::new();
            let dups = e.colours.iter().filter(|c| !seen.insert(**c)).count();
            assert!(dups == 0 || may_repeat.contains(&e.name.as_str()), "{} repeats {dups} colours", e.name);
        }
    }

    #[test]
    fn pixel_artists_are_named_and_machines_are_not_given_an_author() {
        for e in library() {
            assert_eq!(e.author.is_some(), e.group == Group::PixelArtists, "{}", e.name);
        }
        assert!(library().iter().any(|e| e.group == Group::PixelArtists));
    }

    #[test]
    fn the_known_palettes_have_their_known_colours() {
        let by = |n: &str| library().iter().find(|e| e.name == n).unwrap();
        assert_eq!(by("Game Boy").colours[3], [0x9B, 0xBC, 0x0F]);
        assert_eq!(by("PICO-8").colours[8], [0xFF, 0x00, 0x4D]);
        assert_eq!(by("Commodore 64 (Pepto)").colours[1], [255, 255, 255]);
        assert_eq!(by("DawnBringer 16").colours[0], [0x14, 0x0C, 0x1C]);
        assert_eq!(by("VGA (256 colours)").colours[255], [0, 0, 0]);
        assert_eq!(by("VGA (256 colours)").colours[31], [255, 255, 255]);
    }

    #[test]
    fn searching_by_name_and_by_number_of_colours() {
        assert!(search("dawn", None).iter().all(|e| e.name.to_lowercase().contains("dawn")));
        assert_eq!(search("dawn 16", None).len(), 1);
        assert!(search("64", None).iter().any(|e| e.name == "Resurrect 64"));
        assert!(search("pico", Some(Group::Machines)).is_empty());
        assert_eq!(search("", None).len(), library().len());
    }

    #[test]
    fn a_file_that_is_not_gimp_or_has_no_colours_is_refused() {
        assert!(parse("JASC-PAL\n0100\n1\n1 2 3\n").is_none());
        assert!(parse("GIMP Palette\nName: x\n#\n").is_none());
        let e = parse("GIMP Palette\nName: x\n#Group: Pixel artists\n#Author: Me\n1 2 3\tone\n").unwrap();
        assert_eq!((e.group, e.author.as_deref(), e.colours.len()), (Group::PixelArtists, Some("Me"), 1));
    }

    /// The machines' palettes in the library are the very colours the rest of Limoniter uses for those machines.
    #[test]
    fn the_machines_palettes_agree_with_limoniters_own() {
        let by = |n: &str| library().iter().find(|e| e.name == n).unwrap_or_else(|| panic!("no palette named {n}")).colours.clone();
        assert_eq!(by("Commodore 64 (Pepto)"), crate::c64_gfx::PEPTO.to_vec());
        assert_eq!(by("Commodore 64 (Colodore)"), crate::c64_gfx::COLODORE.to_vec());
        assert_eq!(by("PICO-8"), crate::fantasy_carts::PICO8_PALETTE.to_vec());
        let set = |v: Vec<Rgb>| { let mut v = v; v.sort(); v.dedup(); v };
        assert_eq!(set(by("ZX Spectrum")), set(crate::retro_convert::SPECTRUM.to_vec()));
        assert_eq!(set(by("Amstrad CPC")), set(crate::retro_convert::CPC.to_vec()));
        assert_eq!(set(by("MSX (TMS9918)")), set(crate::retro_convert::TMS9918.to_vec()));
        assert_eq!(set(by("BBC Micro")), set(crate::retro_convert::BBC.to_vec()));
        let rgb = |v: &u32| [(v >> 16) as u8, (v >> 8) as u8, *v as u8];
        assert_eq!(by("Atari 2600 (NTSC)"), crate::atari2600_gfx::NTSC.iter().map(rgb).collect::<Vec<_>>());
        assert_eq!(by("Atari 2600 (PAL)"), crate::atari2600_gfx::PAL.iter().map(rgb).collect::<Vec<_>>());
        assert_eq!(by("Atari 8-bit"), (0..=255).map(crate::pictures::atari8::colour).collect::<Vec<_>>());
        assert_eq!(by("EGA (64 colours)"), (0..64).map(|i: u8| [0xAA * (i >> 2 & 1) + 0x55 * (i >> 5 & 1), 0xAA * (i >> 1 & 1) + 0x55 * (i >> 4 & 1), 0xAA * (i & 1) + 0x55 * (i >> 3 & 1)]).collect::<Vec<_>>());
        for (name, id) in [("CGA palette 0, low intensity", "pc-cga-0-low"), ("CGA palette 0, high intensity", "pc-cga-0-high"), ("CGA palette 1, low intensity", "pc-cga-1-low"), ("CGA palette 1, high intensity", "pc-cga-1-high")] {
            let preset = crate::paint::format::preset(id).unwrap();
            assert_eq!(set(by(name)), set(preset.palette.clone()), "{name}");
        }
    }
}
