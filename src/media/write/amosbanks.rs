//! Changing AMOS memory banks (see `media::amosbanks` for how they're shown): a PNG put in as a packed screen
//! picture, a sprite or an icon, a WAV as a sample, a ProTracker module as a tracker bank, a bank file as the bank
//! it is. The banks of an AMOS program are changed too, the program's own code left as it was.

use super::{Addition, Entry, ImageWriter, Kind};
use crate::amos::banks::{self, Bank, Form, Kind as BankKind, Set};
use crate::media::amosbanks::{Node, What, nodes};

const SCREEN: &str = "Screen picture";
const SPRITE: &str = "Sprite";
const ICON: &str = "Icon";
const SAMPLE: &str = "Sample";
const TRACKER: &str = "Tracker module";
const BANK: &str = "Bank file";

pub struct Banks {
    set: Set,
    bytes: Vec<u8>,
    nodes: Vec<Node>,
}

impl Banks {
    pub fn open(bytes: Vec<u8>) -> Result<Self, String> {
        let set = Set::parse(&bytes)?;
        let (nodes, _) = nodes(&set);
        Ok(Self { set, bytes, nodes })
    }

    /// The tree and bytes again, after a change.
    fn changed(&mut self) {
        self.bytes = self.set.to_bytes();
        self.nodes = nodes(&self.set).0;
    }

    /// The bank a folder is, or the only bank when there are no folders.
    fn bank_of(&self, folder: Option<&Entry>) -> Option<usize> {
        match folder {
            Some(entry) => match self.nodes.get(entry.location as usize)?.what {
                What::Bank(bi) => Some(bi),
                _ => None,
            },
            None if self.set.form == Form::Single => Some(0),
            None => None,
        }
    }

    fn find(&self, kind: &BankKind, preferred: Option<usize>) -> Option<usize> {
        preferred.filter(|&bi| &self.set.banks[bi].kind == kind).or_else(|| self.set.banks.iter().position(|b| &b.kind == kind))
    }

    fn free(&self, wanted: u16) -> Result<u16, String> {
        self.set.free_number(wanted).ok_or_else(|| crate::i18n::tr("All of AMOS's banks, 1 to 15, are in use.").to_string())
    }

    fn add_sprite(&mut self, target: Option<usize>, file: &Addition, icon: bool) -> Result<(), String> {
        let kind = if icon { BankKind::Icons } else { BankKind::Sprites };
        let image = crate::quantise::read_picture(&file.name, &file.bytes)?;
        let hot = banks::png_hot_spot(&file.bytes).unwrap_or((0, 0));
        let existing = self.find(&kind, target);
        let (mut sprites, palette) = match existing {
            Some(bi) => banks::sprites(&self.set.banks[bi])?,
            None => (Vec::new(), banks::palette_of(&image)?),
        };
        sprites.push(banks::sprite_from_picture(&image, &palette, hot)?);
        self.set.put(banks::sprite_bank(kind, &sprites, &palette));
        Ok(())
    }

    fn add_sample(&mut self, target: Option<usize>, file: &Addition) -> Result<(), String> {
        let stem = std::path::Path::new(&file.name).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let sample = banks::sample_from_wav(&stem, &file.bytes)?;
        match self.find(&BankKind::Samples, target) {
            Some(bi) => {
                let number = self.set.banks[bi].number;
                let mut samples = banks::samples(&self.set.banks[bi])?;
                samples.push(sample);
                self.set.put(banks::samples_bank(number, &samples));
            }
            None => {
                let number = self.free(5)?;
                self.set.put(banks::samples_bank(number, &[sample]));
            }
        }
        Ok(())
    }
}

impl ImageWriter for Banks {
    fn kinds(&self) -> Vec<Kind> {
        vec![
            Kind::plain(SCREEN, "A PNG made into a packed picture bank, as AMOS's screens are kept: at most 32 colours, the nearest 32 found if it has more."),
            Kind::plain(SPRITE, "A PNG added to the sprites bank (bank 1), with the bank's palette; see-through pixels are colour 0."),
            Kind::plain(ICON, "A PNG added to the icons bank (bank 2), with the bank's palette."),
            Kind::plain(SAMPLE, "A WAV file added to the samples bank, as an 8-bit sample at its rate."),
            Kind::plain(TRACKER, "A ProTracker module, as a tracker bank."),
            Kind::plain(BANK, "A bank file (.abk) or set of them (.abs), its banks put in by number."),
        ]
    }

    fn guess(&self, name: &str, bytes: &[u8]) -> Addition {
        let kind = if bytes.starts_with(b"\x89PNG") {
            match self.set.banks.first().map(|b| &b.kind) {
                Some(BankKind::Sprites) if self.set.form == Form::Single => SPRITE,
                Some(BankKind::Icons) if self.set.form == Form::Single => ICON,
                _ => SCREEN,
            }
        } else if bytes.starts_with(b"RIFF") {
            SAMPLE
        } else if banks::is_module(bytes) {
            TRACKER
        } else {
            BANK
        };
        Addition { name: name.to_string(), bytes: bytes.to_vec(), kind: kind.into(), ..Default::default() }
    }

    fn add(&mut self, folder: Option<&Entry>, file: &Addition) -> Result<(), String> {
        let target = self.bank_of(folder);
        match file.kind.as_str() {
            SCREEN => {
                let image = crate::quantise::read_picture(&file.name, &file.bytes)?;
                let number = self.free(5)?;
                self.set.put(banks::pac_pic_bank(number, &image)?);
            }
            SPRITE => self.add_sprite(target, file, false)?,
            ICON => self.add_sprite(target, file, true)?,
            SAMPLE => self.add_sample(target, file)?,
            TRACKER => {
                if !banks::is_module(&file.bytes) {
                    return Err(crate::i18n::tr("This isn't a ProTracker module: it has no M.K. or similar mark at byte 1080.").into());
                }
                let number = self.free(3)?;
                self.set.put(Bank::named(number, BankKind::Tracker, &file.bytes));
            }
            _ => {
                let given = Set::parse(&file.bytes)?;
                for bank in &given.banks {
                    if !file.replace && self.set.banks.iter().any(|b| b.number == bank.number) {
                        return Err(super::already(&crate::i18n::tf!("bank {}", bank.number)));
                    }
                }
                for bank in given.banks {
                    self.set.put(bank);
                }
            }
        }
        self.changed();
        Ok(())
    }

    fn delete(&mut self, _folder: Option<&Entry>, entry: &Entry) -> Result<(), String> {
        let what = self.nodes.get(entry.location as usize).map(|n| n.what).ok_or_else(|| crate::i18n::tr("That isn't in these banks.").to_string())?;
        match what {
            What::Bank(bi) | What::Picture(bi) | What::Module(bi) | What::Whole(bi) | What::Payload(bi) => {
                self.set.banks.remove(bi);
            }
            What::Sprite(bi, i) => {
                let bank = &self.set.banks[bi];
                let (mut sprites, palette) = banks::sprites(bank)?;
                sprites.remove(i);
                self.set.banks[bi] = banks::sprite_bank(bank.kind.clone(), &sprites, &palette);
            }
            What::Sample(bi, i) => {
                let number = self.set.banks[bi].number;
                let mut samples = banks::samples(&self.set.banks[bi])?;
                samples.remove(i);
                self.set.banks[bi] = banks::samples_bank(number, &samples);
            }
            What::Sheet(_) | What::Text(..) | What::Program => {
                return Err(crate::i18n::tr("This is only a view of part of a bank. Take the bank itself off, or one sprite or sample.").into());
            }
        }
        self.changed();
        Ok(())
    }

    fn rename(&mut self, _folder: Option<&Entry>, entry: &Entry, name: &str) -> Result<(), String> {
        let what = self.nodes.get(entry.location as usize).map(|n| n.what);
        let Some(What::Sample(bi, i)) = what else {
            return Err(crate::i18n::tr("Only a sample has a name of its own to change.").into());
        };
        // The file name is "03 Name.wav": the number and ending aren't the name.
        let stem = std::path::Path::new(name).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let stem = match stem.split_once(' ') {
            Some((number, rest)) if number.chars().all(|c| c.is_ascii_digit()) && !rest.is_empty() => rest.to_string(),
            _ => stem,
        };
        let number = self.set.banks[bi].number;
        let mut samples = banks::samples(&self.set.banks[bi])?;
        samples[i].name = stem.chars().filter(|c| c.is_ascii_graphic() || *c == ' ').take(8).collect();
        self.set.banks[bi] = banks::samples_bank(number, &samples);
        self.changed();
        Ok(())
    }

    fn bytes(&self) -> &[u8] {
        &self.bytes
    }
}
