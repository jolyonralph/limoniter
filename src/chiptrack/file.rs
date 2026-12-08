//! The Limoniter chip song file (`.lcs`), the chip targets' own format. Little-endian, in order:
//!
//! ```text
//! "LCS1"                       magic (the 1 is the version)
//! u8 machine                   Machine::id (0 Spectrum 128, 1 CPC, 2 MSX, 3 Atari ST, 4 Next, 5 Master System,
//!                              6 Game Gear, 7 BBC Micro, 8 Atari 2600)
//! u8 hz, u8 speed              frames a second, frames to a row
//! u16 restart                  the order position the song goes back to
//! u8 length, title bytes       UTF-8, up to 32 bytes
//! u16 order length, then one byte a position (a pattern number)
//! u8 instrument count (0 to 31), then each:
//!     u8 length, name bytes (UTF-8, up to 22 bytes)
//!     u8 envelope on, u8 shape, u8 raw, i16 value
//!     six tables in the order Volume, Arpeggio, Pitch, Mix, Noise, Wave, each:
//!         u8 length (0 to 64), u8 loop start, u8 loop end, then one i16 a step
//! u16 pattern count, then each: u8 rows, then rows x tracks cells of five bytes
//!     (note, instrument, volume, effect, parameter)
//! ```
//!
//! Nothing follows. A file that is cut short, has a wrong machine or a number out of range is refused with a reason.

use super::{Cell, ChipSong, Envelope, Instrument, Machine, Pattern, Table, MAX_INSTRUMENTS, MAX_PATTERNS, MAX_ROWS, TABLE_LEN};
use crate::i18n::tr;

pub const MAGIC: &[u8; 4] = b"LCS1";

/// A Limoniter chip song file's start.
pub fn looks_like(bytes: &[u8]) -> bool {
    bytes.starts_with(MAGIC)
}

fn text_bytes(s: &str, max: usize) -> Vec<u8> {
    let mut end = s.len().min(max);
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    s.as_bytes()[..end].to_vec()
}

pub fn write(song: &ChipSong) -> Vec<u8> {
    let mut b = MAGIC.to_vec();
    b.extend_from_slice(&[song.machine.id(), song.hz, song.speed]);
    b.extend_from_slice(&(song.restart as u16).to_le_bytes());
    let title = text_bytes(&song.title, 32);
    b.push(title.len() as u8);
    b.extend_from_slice(&title);
    b.extend_from_slice(&(song.order.len() as u16).to_le_bytes());
    b.extend_from_slice(&song.order);
    b.push(song.instruments.len() as u8);
    for i in &song.instruments {
        let name = text_bytes(&i.name, 22);
        b.push(name.len() as u8);
        b.extend_from_slice(&name);
        b.extend_from_slice(&[u8::from(i.envelope.on), i.envelope.shape, u8::from(i.envelope.raw)]);
        b.extend_from_slice(&i.envelope.value.to_le_bytes());
        for t in &i.tables {
            b.extend_from_slice(&[t.values.len() as u8, t.loop_start as u8, t.loop_end as u8]);
            for v in &t.values {
                b.extend_from_slice(&v.to_le_bytes());
            }
        }
    }
    b.extend_from_slice(&(song.patterns.len() as u16).to_le_bytes());
    for p in &song.patterns {
        b.push(p.rows as u8);
        for c in &p.cells {
            b.extend_from_slice(&[c.note, c.instrument, c.volume, c.effect, c.param]);
        }
    }
    b
}

struct Reader<'a> {
    b: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn take(&mut self, n: usize) -> Result<&[u8], String> {
        let end = self.at.checked_add(n).filter(|&e| e <= self.b.len()).ok_or_else(|| tr("The song file ends too soon.").to_string())?;
        let s = &self.b[self.at..end];
        self.at = end;
        Ok(s)
    }
    fn u8(&mut self) -> Result<u8, String> {
        Ok(self.take(1)?[0])
    }
    fn u16(&mut self) -> Result<u16, String> {
        let s = self.take(2)?;
        Ok(u16::from_le_bytes([s[0], s[1]]))
    }
    fn i16(&mut self) -> Result<i16, String> {
        Ok(self.u16()? as i16)
    }
    fn text(&mut self) -> Result<String, String> {
        let n = usize::from(self.u8()?);
        Ok(String::from_utf8_lossy(self.take(n)?).into_owned())
    }
}

pub fn read(bytes: &[u8]) -> Result<ChipSong, String> {
    if !looks_like(bytes) {
        return Err(tr("This isn't a Limoniter chip song.").to_string());
    }
    let mut r = Reader { b: bytes, at: 4 };
    let machine = Machine::from_id(r.u8()?).ok_or_else(|| tr("The song is for a machine Limoniter doesn't know.").to_string())?;
    let (hz, speed) = (r.u8()?, r.u8()?);
    if hz == 0 || speed == 0 {
        return Err(tr("The song's speed is zero.").to_string());
    }
    let restart = usize::from(r.u16()?);
    let title = r.text()?;
    let order_len = usize::from(r.u16()?);
    let order = r.take(order_len)?.to_vec();
    let count = usize::from(r.u8()?);
    if count > MAX_INSTRUMENTS {
        return Err(tr("There are too many instruments or patterns.").to_string());
    }
    let mut instruments = Vec::new();
    for _ in 0..count {
        let name = r.text()?;
        let mut i = Instrument::new(&name);
        let (on, shape, raw) = (r.u8()?, r.u8()?, r.u8()?);
        i.envelope = Envelope { on: on != 0, shape: shape & 15, raw: raw != 0, value: r.i16()? };
        for t in &mut i.tables {
            let (len, ls, le) = (usize::from(r.u8()?), usize::from(r.u8()?), usize::from(r.u8()?));
            if len > TABLE_LEN {
                return Err(tr("An instrument's table is too long.").to_string());
            }
            let mut values = Vec::with_capacity(len);
            for _ in 0..len {
                values.push(r.i16()?);
            }
            *t = Table { values, loop_start: ls, loop_end: le };
        }
        instruments.push(i);
    }
    let pcount = usize::from(r.u16()?);
    if pcount > MAX_PATTERNS {
        return Err(tr("There are too many instruments or patterns.").to_string());
    }
    let tracks = machine.tracks();
    let mut patterns = Vec::new();
    for _ in 0..pcount {
        let rows = usize::from(r.u8()?);
        if rows == 0 || rows > MAX_ROWS {
            return Err(tr("A pattern has a wrong size.").to_string());
        }
        let mut cells = Vec::with_capacity(rows * tracks);
        for _ in 0..rows * tracks {
            let c = r.take(5)?;
            cells.push(Cell { note: c[0], instrument: c[1], volume: c[2], effect: c[3], param: c[4] });
        }
        patterns.push(Pattern { rows, cells });
    }
    let song = ChipSong { machine, title, hz, speed, instruments, patterns, order, restart };
    song.check()?;
    if song.restart >= song.order.len() {
        return Err(tr("The restart position isn't in the order list.").to_string());
    }
    Ok(song)
}
