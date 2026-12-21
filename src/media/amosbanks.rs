//! AMOS memory banks (.abk one bank, .abs a set), and the banks saved after an AMOS program's code, browsed as a
//! folder per bank holding what it is: sprites and icons as PNG (each, and a sheet of them all), a packed picture
//! as PNG, samples as WAV, a tracker bank as its .mod, AMAL programs and Resource messages as text. Every bank
//! also comes out whole as an .abk, and the kinds not understood (AMOS's own Music, data) as their bytes.
//! The format is in `amos::banks`; changing a bank is in `write::amosbanks`.

use super::{Entry, Source, Volume};
use crate::amos::banks::{self, Form, Kind, Set};

/// What a node of the tree is made from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    Bank(usize),
    Sprite(usize, usize),
    Sheet(usize),
    Picture(usize),
    Sample(usize, usize),
    Module(usize),
    Text(usize, usize),
    Payload(usize),
    Whole(usize),
    /// The program itself, which the banks came with.
    Program,
}

pub struct Node {
    pub parent: Option<usize>,
    pub what: What,
    pub name: String,
    pub kind: String,
    pub detail: String,
    pub bytes: Vec<u8>,
    pub is_dir: bool,
}

fn self_program(nodes: &[Node], e: &Entry) -> bool {
    nodes.get(e.location as usize).is_none_or(|n| n.what != What::Program)
}

/// A file name made of a bank's own text: letters, digits and a few marks.
fn clean(name: &str) -> String {
    let name: String = name.chars().map(|c| if c.is_alphanumeric() || " ._-()".contains(c) { c } else { '_' }).collect();
    let name = name.trim().to_string();
    if name.is_empty() { "unnamed".into() } else { name }
}

/// The tree of everything in the banks, and what couldn't be read.
pub fn nodes(set: &Set) -> (Vec<Node>, Vec<String>) {
    let mut out: Vec<Node> = Vec::new();
    let mut notes = set.notes.clone();
    let flat = set.form == Form::Single;
    for (bi, bank) in set.banks.iter().enumerate() {
        let mut parent = None;
        if !flat {
            let count = match bank.kind {
                Kind::Sprites | Kind::Icons => banks::sprites(bank).map(|(s, _)| format!(", {}", s.len())).unwrap_or_default(),
                Kind::Samples => banks::samples(bank).map(|s| format!(", {}", s.len())).unwrap_or_default(),
                _ => String::new(),
            };
            let mut dir = Node { parent: None, what: What::Bank(bi), name: crate::i18n::tf!("Bank {} \u{2013} {}", bank.number, clean(&bank.kind.title())), kind: bank.kind.title(), detail: format!("{} bytes{count}", bank.bytes.len()), bytes: Vec::new(), is_dir: true };
            dir.name = dir.name.replace('/', "-");
            out.push(dir);
            parent = Some(out.len() - 1);
        }
        let mut add = |what: What, name: String, kind: &str, detail: String, bytes: Vec<u8>| out.push(Node { parent, what, name, kind: kind.into(), detail, bytes, is_dir: false });
        let mut problem = |what: &str, e: String| notes.push(crate::i18n::tf!("Bank {} ({what}) couldn't be taken apart: {e}", bank.number));
        let mut whole_only = false;
        match &bank.kind {
            Kind::Sprites | Kind::Icons => {
                let icons = bank.kind == Kind::Icons;
                match banks::sprites(bank) {
                    Ok((sprites, palette)) => {
                        for (i, s) in sprites.iter().enumerate() {
                            match banks::sprite_png(s, &palette) {
                                Ok(png) => add(
                                    What::Sprite(bi, i),
                                    format!("{}{:02}.png", if icons { "icon" } else { "sprite" }, i + 1),
                                    if icons { "Icon" } else { "Sprite" },
                                    crate::i18n::tf!("{} \u{D7} {}, {} bitplanes, hot spot {},{}", s.width, s.height, s.depth, s.hot.0, s.hot.1),
                                    png,
                                ),
                                Err(e) => problem("sprite", e),
                            }
                        }
                        if !sprites.is_empty() {
                            match crate::pictures::to_png(&banks::sheet(&sprites, &palette)) {
                                Ok(png) => add(What::Sheet(bi), "sheet.png".into(), "Sheet", crate::i18n::tf!("All {} on one picture", sprites.len()), png),
                                Err(e) => problem("sheet", e),
                            }
                        }
                    }
                    Err(e) => problem("sprites", e),
                }
            }
            Kind::PacPic => match banks::pac_pic(bank.payload()).and_then(|p| crate::pictures::to_png(&p).map(|png| (p, png))) {
                Ok((picture, png)) => add(What::Picture(bi), "picture.png".into(), "Picture", picture.info.first().map(|i| i.1.clone()).unwrap_or_default(), png),
                Err(e) => problem("picture", e),
            },
            Kind::Samples => match banks::samples(bank) {
                Ok(samples) => {
                    for (i, s) in samples.iter().enumerate() {
                        add(What::Sample(bi, i), format!("{:02} {}.wav", i + 1, clean(&s.name)), "Sample", crate::i18n::tf!("{} Hz, {} bytes", s.rate, s.data.len()), banks::wav_of(s));
                    }
                }
                Err(e) => problem("samples", e),
            },
            Kind::Tracker => {
                let title = banks::module_title(bank.payload());
                if banks::is_module(bank.payload()) {
                    add(What::Module(bi), format!("{}.mod", if title.is_empty() { "tracker".to_string() } else { clean(&title) }), "Module", "ProTracker".into(), bank.payload().to_vec());
                } else {
                    problem("tracker", crate::i18n::tr("it isn't a ProTracker module.").into());
                    whole_only = true;
                }
            }
            Kind::Amal | Kind::Resource => {
                let texts = banks::texts(bank.payload());
                let (stem, kind) = if bank.kind == Kind::Amal { ("amal", "AMAL program") } else { ("message", "Message") };
                for (i, t) in texts.iter().enumerate() {
                    add(What::Text(bi, i), format!("{stem}{:02}.txt", i + 1), kind, crate::i18n::tf!("{} characters", t.chars().count()), t.clone().into_bytes());
                }
                whole_only = texts.is_empty();
            }
            Kind::Music | Kind::Other(_) => whole_only = true,
        }
        let title = clean(&bank.kind.title());
        if whole_only {
            let note = if bank.kind == Kind::Music { crate::i18n::tr("AMOS's own music format isn't converted: the bank is kept as its bytes.") } else { crate::i18n::tr("Kept as its bytes, in hex.") };
            add(What::Payload(bi), format!("{title}.bin"), "Bytes", note.into(), bank.payload().to_vec());
        }
        add(What::Whole(bi), format!("{title}.abk"), "Bank", crate::i18n::tf!("As a bank file, number {}", bank.number), Set { form: Form::Single, prefix: Vec::new(), banks: vec![bank.clone()], notes: Vec::new() }.to_bytes());
    }
    (out, notes)
}

pub struct AmosBanks {
    form: Form,
    nodes: Vec<Node>,
    notes: Vec<String>,
}

impl AmosBanks {
    pub fn open(source: std::sync::Arc<dyn Source>, name: &str) -> Result<Self, String> {
        if source.len() > 256 * 1024 * 1024 {
            return Err(crate::i18n::tr("This file is too large to be AMOS memory banks.").into());
        }
        let data = source.read_vec(0, source.len() as usize)?;
        let set = Set::parse(&data)?;
        let (mut nodes, notes) = nodes(&set);
        if set.form == Form::Program {
            let name = std::path::Path::new(name).file_name().map_or_else(|| "program.AMOS".to_string(), |n| n.to_string_lossy().into_owned());
            nodes.push(Node { parent: None, what: What::Program, name, kind: "AMOS program".into(), detail: crate::i18n::tr("Opens as its listing").into(), bytes: data, is_dir: false });
        }
        Ok(Self { form: set.form, nodes, notes })
    }
}

impl Volume for AmosBanks {
    fn describe(&self) -> String {
        match self.form {
            Form::Program => crate::i18n::tr("AMOS program and its memory banks").into(),
            Form::Set => crate::i18n::tr("AMOS memory banks").into(),
            Form::Single => crate::i18n::tr("AMOS memory bank").into(),
        }
    }

    fn list(&self, dir: Option<&Entry>) -> Result<Vec<Entry>, String> {
        let parent = dir.map(|d| d.location as usize);
        let mut out: Vec<Entry> = self
            .nodes
            .iter()
            .enumerate()
            .filter(|(_, n)| n.parent == parent)
            .map(|(i, n)| {
                let mut e = if n.is_dir { Entry::dir(n.name.clone(), i as u64, 0) } else { Entry::file(n.name.clone(), n.bytes.len() as u64, i as u64) };
                e.kind = n.kind.clone();
                e.detail = n.detail.clone();
                e
            })
            .collect();
        // A program that came with banks is first, as the program it is.
        out.sort_by_key(|e| self_program(&self.nodes, e));
        Ok(out)
    }

    fn read(&self, entry: &Entry) -> Result<Vec<u8>, String> {
        self.nodes.get(entry.location as usize).map(|n| n.bytes.clone()).ok_or_else(|| crate::i18n::tr("That isn't in these banks.").into())
    }

    fn notes(&self) -> Vec<String> {
        self.notes.clone()
    }
}
