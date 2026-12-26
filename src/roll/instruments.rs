//! What can be chosen for a track to play, and what each is called.

use crate::i18n::{tf, tr};
use crate::midi_doc::setup::Instrument;

/// A General MIDI sound, by its program from 0.
#[derive(Clone, Copy)]
struct Program(u8);

impl Program {
    fn name(self) -> &'static str {
        match self.0 {
            0 => "Acoustic grand piano",
            1 => "Bright acoustic piano",
            2 => "Electric grand piano",
            3 => "Honky-tonk piano",
            4 => "Electric piano 1",
            5 => "Electric piano 2",
            6 => "Harpsichord",
            7 => "Clavinet",
            8 => "Celesta",
            9 => "Glockenspiel",
            10 => "Music box",
            11 => "Vibraphone",
            12 => "Marimba",
            13 => "Xylophone",
            14 => "Tubular bells",
            15 => "Dulcimer",
            16 => "Drawbar organ",
            17 => "Percussive organ",
            18 => "Rock organ",
            19 => "Church organ",
            20 => "Reed organ",
            21 => "Accordion",
            22 => "Harmonica",
            23 => "Bandoneon",
            24 => "Nylon guitar",
            25 => "Steel guitar",
            26 => "Jazz guitar",
            27 => "Clean electric guitar",
            28 => "Muted electric guitar",
            29 => "Overdriven guitar",
            30 => "Distorted guitar",
            31 => "Guitar harmonics",
            32 => "Acoustic bass",
            33 => "Fingered bass",
            34 => "Picked bass",
            35 => "Fretless bass",
            36 => "Slap bass 1",
            37 => "Slap bass 2",
            38 => "Synth bass 1",
            39 => "Synth bass 2",
            40 => "Violin",
            41 => "Viola",
            42 => "Cello",
            43 => "Double bass",
            44 => "Tremolo strings",
            45 => "Plucked strings",
            46 => "Harp",
            47 => "Timpani",
            48 => "String ensemble 1",
            49 => "String ensemble 2",
            50 => "Synth strings 1",
            51 => "Synth strings 2",
            52 => "Choir aahs",
            53 => "Voice oohs",
            54 => "Synth voice",
            55 => "Orchestra hit",
            56 => "Trumpet",
            57 => "Trombone",
            58 => "Tuba",
            59 => "Muted trumpet",
            60 => "French horn",
            61 => "Brass section",
            62 => "Synth brass 1",
            63 => "Synth brass 2",
            64 => "Soprano saxophone",
            65 => "Alto saxophone",
            66 => "Tenor saxophone",
            67 => "Baritone saxophone",
            68 => "Oboe",
            69 => "Cor anglais",
            70 => "Bassoon",
            71 => "Clarinet",
            72 => "Piccolo",
            73 => "Flute",
            74 => "Recorder",
            75 => "Pan pipes",
            76 => "Blown bottle",
            77 => "Shakuhachi",
            78 => "Whistle",
            79 => "Ocarina",
            80 => "Lead 1 (square)",
            81 => "Lead 2 (saw)",
            82 => "Lead 3 (calliope)",
            83 => "Lead 4 (chiff)",
            84 => "Lead 5 (charang)",
            85 => "Lead 6 (voice)",
            86 => "Lead 7 (fifths)",
            87 => "Lead 8 (bass and lead)",
            88 => "Pad 1 (new age)",
            89 => "Pad 2 (warm)",
            90 => "Pad 3 (polysynth)",
            91 => "Pad 4 (choir)",
            92 => "Pad 5 (bowed)",
            93 => "Pad 6 (metallic)",
            94 => "Pad 7 (halo)",
            95 => "Pad 8 (sweep)",
            96 => "Effect 1 (rain)",
            97 => "Effect 2 (soundtrack)",
            98 => "Effect 3 (crystal)",
            99 => "Effect 4 (atmosphere)",
            100 => "Effect 5 (brightness)",
            101 => "Effect 6 (goblins)",
            102 => "Effect 7 (echoes)",
            103 => "Effect 8 (sci-fi)",
            104 => "Sitar",
            105 => "Banjo",
            106 => "Shamisen",
            107 => "Koto",
            108 => "Kalimba",
            109 => "Bagpipes",
            110 => "Fiddle",
            111 => "Shanai",
            112 => "Tinkle bell",
            113 => "Agogo",
            114 => "Steel drums",
            115 => "Wood block",
            116 => "Taiko drum",
            117 => "Melodic tom",
            118 => "Synth drum",
            119 => "Reverse cymbal",
            120 => "Guitar fret noise",
            121 => "Breath noise",
            122 => "Seashore",
            123 => "Bird tweet",
            124 => "Telephone ring",
            125 => "Helicopter",
            126 => "Applause",
            _ => "Gunshot",
        }
    }
}

/// The sixteen kinds that General MIDI puts its sounds in, eight to each.
#[derive(Clone, Copy)]
struct Family(u8);

impl Family {
    fn name(self) -> &'static str {
        match self.0 {
            0 => "Piano",
            1 => "Chromatic percussion",
            2 => "Organ",
            3 => "Guitar",
            4 => "Bass",
            5 => "Strings",
            6 => "Ensemble",
            7 => "Brass",
            8 => "Reed",
            9 => "Pipe",
            10 => "Synth lead",
            11 => "Synth pad",
            12 => "Synth effects",
            13 => "Ethnic",
            14 => "Percussive",
            _ => "Sound effects",
        }
    }
}

/// A General MIDI sound's name, in the language chosen.
pub fn program_name(program: u8) -> &'static str {
    tr(Program(program).name())
}

pub fn family_name(family: u8) -> &'static str {
    tr(Family(family).name())
}

/// What's shown of a track's instrument.
pub fn words(instrument: &Instrument, drums: bool, program: u8) -> String {
    match instrument {
        Instrument::Song if drums => tr("Drum kit").to_string(),
        Instrument::Song => program_name(program).to_string(),
        Instrument::Made(program) => tf!("Limoniter: {}", family_name(program >> 3)),
        Instrument::MadeDrums => tf!("Limoniter: {}", tr("Drum kit")),
        Instrument::Font(sound) => tf!("SoundFont: {}", sound.name),
        Instrument::Fm(sound) if sound.patch.synth() == crate::fm::patch::Synth::Analogue => tf!("Analogue: {}", sound.name),
        Instrument::Fm(sound) => tf!("FM: {}", sound.name),
        Instrument::Sampled(sound) => tf!("Samples: {}", sound.name),
    }
}
