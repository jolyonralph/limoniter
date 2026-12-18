//! RISC OS's floppies, as the Archimedes and Risc PC's ADFS keeps them: D (800K, the old map's free space list with
//! the new directories), E (800K) and F (1.6MB), whose new map gives every object its space in fragments.
//!
//! The new map is a string of bits, each standing for a small piece of the disc (128 bytes on an E disc, 64 on an
//! F). It's cut into zones, a sector of map to each. A fragment is a run of bits: the number of the object it belongs
//! to, then zeros, then a one to end it. A free fragment has the distance to the next free one in the number's
//! place. Every zone has a check byte over its sector, and another byte that makes the zones' exclusive-or &FF, so
//! that a map half written is known; the whole map is kept twice. An object's number also says the zone its space
//! starts in, and its fragments follow from there, zone after zone and round again.
//!
//! RISC OS lets small files in one directory share a fragment. Files already sharing are left so, and the fragment
//! is given back when the last of them goes; a file written here has fragments of its own.
//!
//! A directory is 2K: "Nick" (or "Hugo", as RISC OS 2 writes on D discs) and a sequence number at both ends, up to 77 entries in order of their names, and a
//! check byte over all of it that's used. The layouts and sums are the RISC OS Programmer's Reference Manual's
//! (the FileCore chapter); real discs in the tests prove the sums.

use super::adfs::{MOST_FREE_RUNS, checksum};
use super::{Addition, Entry, ImageWriter, Kind, already, stem_and_ending};
use crate::basic_more;
use crate::media::acorn::acorn_text;
use crate::media::riscos::{Filed, Suffix, file_type, split_name, type_named};
use crate::media::tidy_name;
use std::time::SystemTime;

const DIRECTORY: usize = 0x800;
const MOST_ENTRIES: usize = 77;
/// Where a directory's tail starts: the entries stop before it.
const TAIL: usize = 0x7D7;
/// Attribute bits: the owner may read and write, and this is a directory.
const READ_WRITE: u8 = 3;
const FOLDER: u8 = 8;
/// The bits of zone 0 that hold the disc record, after its header.
const RECORD_BITS: usize = 60 * 8;
/// The object made of the disc's bad sectors, and of the map's bits past the disc's end.
const BAD: u32 = 1;
/// The object made of the boot block, the map and the root directory.
const SYSTEM: u32 = 2;

const ADDRESSES: &str = "Plain addresses";

fn le(bytes: &[u8]) -> u32 {
    bytes.iter().rev().fold(0, |n, b| n << 8 | u32::from(*b))
}

/// A map zone's check byte: four sums, one for each byte of a word, each carry going to the next, from the sector's
/// end to its start, and the four put together. The check byte itself isn't counted.
fn zone_check(zone: &[u8]) -> u8 {
    let mut sums = [0u32; 4];
    for (index, word) in zone.as_chunks::<4>().0.iter().enumerate().rev() {
        for lane in 0..4 {
            let carry = sums[(lane + 3) % 4] >> 8;
            sums[(lane + 3) % 4] &= 0xFF;
            sums[lane] += carry + if index == 0 && lane == 0 { 0 } else { u32::from(word[lane]) };
        }
    }
    sums.iter().fold(0, |all, sum| all ^ *sum as u8)
}

/// A directory's check byte: every word in use, then the odd bytes after the last entry, then the tail's words,
/// each put in a rolling exclusive-or, and its four bytes put together.
fn directory_check(dir: &[u8]) -> u8 {
    let used = 5 + 26 * dir[5..TAIL].as_chunks::<26>().0.iter().take_while(|e| e[0] != 0).count();
    let whole = used & !3;
    let mut sum = 0u32;
    for word in dir[..whole].as_chunks::<4>().0 {
        sum = le(word) ^ sum.rotate_right(13);
    }
    for byte in &dir[whole..used] {
        sum = u32::from(*byte) ^ sum.rotate_right(13);
    }
    for word in dir[0x7D8..0x7FC].as_chunks::<4>().0 {
        sum = le(word) ^ sum.rotate_right(13);
    }
    sum.to_le_bytes().iter().fold(0, |all, b| all ^ b)
}

/// The boot block's sum: its bytes from the end down, each carry put back in.
fn boot_check(block: &[u8]) -> u8 {
    block[..511].iter().rev().fold(0u32, |sum, b| (sum & 0xFF) + (sum >> 8) + u32::from(*b)) as u8
}

/// A name in a directory's field: cut to fit, ended by a carriage return if there's room, then zeros.
fn field(name: &[u8], into: &mut [u8]) {
    into.fill(0);
    let length = name.len().min(into.len());
    into[..length].copy_from_slice(&name[..length]);
    if length < into.len() {
        into[length] = 0x0D;
    }
}

fn empty_directory(name: &[u8], parent: u32, title: &[u8]) -> Vec<u8> {
    let mut dir = vec![0u8; DIRECTORY];
    dir[1..5].copy_from_slice(b"Nick");
    dir[0x7DA..0x7DD].copy_from_slice(&parent.to_le_bytes()[..3]);
    field(title, &mut dir[0x7DD..0x7F0]);
    field(name, &mut dir[0x7F0..0x7FA]);
    dir[0x7FB..0x7FF].copy_from_slice(b"Nick");
    dir[0x7FF] = directory_check(&dir);
    dir
}

#[derive(Clone, Debug)]
struct DirEntry {
    name: [u8; 10],
    filed: Filed,
    length: u32,
    address: u32,
    attributes: u8,
}

impl DirEntry {
    fn read(raw: &[u8]) -> Self {
        let mut name = [0; 10];
        name.copy_from_slice(&raw[..10]);
        Self { name, filed: Filed { load: le(&raw[10..14]), exec: le(&raw[14..18]) }, length: le(&raw[18..22]), address: le(&raw[22..25]), attributes: raw[25] }
    }

    fn write(&self, raw: &mut [u8]) {
        raw[..10].copy_from_slice(&self.name);
        raw[10..14].copy_from_slice(&self.filed.load.to_le_bytes());
        raw[14..18].copy_from_slice(&self.filed.exec.to_le_bytes());
        raw[18..22].copy_from_slice(&self.length.to_le_bytes());
        raw[22..25].copy_from_slice(&self.address.to_le_bytes()[..3]);
        raw[25] = self.attributes;
    }

    fn bare(&self) -> &[u8] {
        let end = self.name.iter().position(|b| *b < 0x20 || *b == 0x7F).unwrap_or(10);
        &self.name[..end]
    }

    /// Its name as the reader shows it.
    fn shown(&self) -> String {
        tidy_name(&acorn_text(&self.name, false).replace('/', "."))
    }

    fn is_folder(&self) -> bool {
        self.attributes & FOLDER != 0
    }
}

/// A name as RISC OS keeps it: ten characters at most, in Latin-1. A dot goes between directories there, so an
/// ending's dot is written as a slash, and a space as the hard space RISC OS uses for one in a name.
fn riscos_name(name: &str) -> Result<[u8; 10], String> {
    let kept: Vec<u8> = name
        .trim()
        .chars()
        .map(|c| match c {
            '.' => '/',
            ' ' => '\u{A0}',
            c => c,
        })
        .filter(|c| (('!'..='~').contains(c) && !"$&%@\\^:#*\"|".contains(*c)) || ('\u{A0}'..='\u{FF}').contains(c))
        .take(10)
        .map(|c| c as u8)
        .collect();
    if kept.is_empty() {
        return Err(crate::i18n::tf!("\"{name}\" has no characters an ADFS name can hold."));
    }
    let mut out = [0; 10];
    field(&kept, &mut out);
    Ok(out)
}

/// A run of the map's bits in one zone. The object is None where the space is free.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Piece {
    at: usize,
    bits: usize,
    object: Option<u32>,
}

/// One zone of the new map: where its bits start and stop in its sector, the disc's block its first bit stands
/// for, and its pieces.
#[derive(Clone, Debug)]
struct Zone {
    block: usize,
    pieces: Vec<Piece>,
}

#[derive(Clone, Debug)]
struct NewMap {
    /// Bytes in a sector, which is also a zone's map.
    sector: usize,
    /// The width of an object's number.
    id_bits: usize,
    /// How far to shift a count of map bits to make bytes.
    shift: usize,
    /// Where the first copy of the map is in the image.
    at: usize,
    zone_bits: usize,
    /// How much of a sector the low byte of a disc address counts in.
    share: usize,
    zones: Vec<Zone>,
}

impl NewMap {
    fn read(disc: &[u8]) -> Result<(Self, u32), String> {
        let damaged = || crate::i18n::tr("The disc's map is damaged: its record of the disc's shape doesn't make sense.").to_string();
        // A disc with more than one zone has a copy of the record in its boot block, to find the map by.
        let boot = disc.get(0xC00..0xE00).filter(|b| boot_check(b) == b[511] && b[0x1C0 + 9] > 1 && b[0x1C0] >= 8);
        let record = boot.map_or(&disc[4..64], |b| &b[0x1C0..0x1FC]);
        let shape = |r: &[u8]| (usize::from(r[0]), usize::from(r[4]), usize::from(r[5]), usize::from(r[9]) | usize::from(r[42]) << 8, le(&r[10..12]) as usize, le(&r[12..16]), u64::from(le(&r[16..20])) | u64::from(le(&r[36..40])) << 32);
        let (log_sector, id_bits, shift, zones, spare, root, size) = shape(record);
        if !(8..=12).contains(&log_sector) || !(log_sector + 3..=21).contains(&id_bits) || shift > 12 || zones == 0 || spare < 32 || spare >= 8 << log_sector || root >> 8 != SYSTEM || size > disc.len() as u64 {
            return Err(damaged());
        }
        let sector = 1 << log_sector;
        let zone_bits = 8 * sector - spare;
        if zones == 1 && zone_bits <= RECORD_BITS {
            return Err(damaged());
        }
        let at = if zones > 1 { ((zones / 2) * zone_bits - RECORD_BITS) << shift } else { 0 };
        let mut map = Self { sector, id_bits, shift, at, zone_bits, share: usize::from(record[40] & 15), zones: Vec::new() };
        let whole = zones * sector;
        let copy = disc.get(at..at + whole).ok_or_else(damaged)?;
        if shape(&copy[4..64]) != shape(record) {
            return Err(damaged());
        }
        let mut cross = 0;
        for (number, bytes) in copy.chunks_exact(sector).enumerate() {
            if zone_check(bytes) != bytes[0] {
                return Err(crate::i18n::tf!("The check byte of the map's zone {number} is wrong, so the disc is damaged."));
            }
            cross ^= bytes[3];
            let zone = map.read_zone(number, bytes).ok_or_else(|| crate::i18n::tf!("The map's zone {number} doesn't add up, so the disc is damaged."))?;
            map.zones.push(zone);
        }
        if cross != 0xFF {
            return Err(crate::i18n::tr("The map's zones weren't all written together, so the disc is damaged.").into());
        }
        Ok((map, root))
    }

    /// The bits of a zone's sector that stand for the disc.
    fn span(&self, number: usize) -> std::ops::Range<usize> {
        32 + if number == 0 { RECORD_BITS } else { 0 }..32 + self.zone_bits
    }

    fn read_zone(&self, number: usize, bytes: &[u8]) -> Option<Zone> {
        let bit = |n: usize| bytes[n / 8] >> (n % 8) & 1 != 0;
        let number_at = |at: usize, width: usize| (0..width).fold(0u32, |v, i| v | u32::from(bit(at + i)) << i);
        let span = self.span(number);
        let mut free = match number_at(8, 15) {
            0 => None,
            link => Some(8 + link as usize),
        };
        let mut pieces = Vec::new();
        let mut at = span.start;
        while at < span.end {
            if at + self.id_bits >= span.end {
                return None;
            }
            let object = number_at(at, self.id_bits);
            let stop = (at + self.id_bits..span.end).find(|n| bit(*n))?;
            let is_free = free == Some(at);
            if is_free {
                let link = object & 0x7FFF;
                free = (link != 0).then_some(at + link as usize);
            }
            pieces.push(Piece { at, bits: stop + 1 - at, object: (!is_free).then_some(object) });
            at = stop + 1;
        }
        // Every link has to have led to a piece.
        free.is_none().then_some(Zone { block: if number == 0 { 0 } else { number * self.zone_bits - RECORD_BITS }, pieces })
    }

    /// Writes a zone's bits from its pieces, then its check byte, in both copies of the map.
    fn write_zone(&self, number: usize, disc: &mut [u8]) {
        let span = self.span(number);
        let zone = &self.zones[number];
        let start = self.at + number * self.sector;
        let bytes = &mut disc[start..start + self.sector];
        let mut set = |at: usize, on: bool| {
            bytes[at / 8] = bytes[at / 8] & !(1 << (at % 8)) | u8::from(on) << (at % 8);
        };
        span.clone().for_each(|at| set(at, false));
        let free: Vec<usize> = zone.pieces.iter().filter(|p| p.object.is_none()).map(|p| p.at).collect();
        let mut next = free.iter().copied();
        let first = next.next().map_or(0, |at| at - 8);
        (0..15).for_each(|i| set(8 + i, first >> i & 1 != 0));
        for piece in &zone.pieces {
            let value = match piece.object {
                Some(object) => object as usize,
                None => next.next().map_or(0, |at| at - piece.at),
            };
            (0..self.id_bits).for_each(|i| set(piece.at + i, value >> i & 1 != 0));
            set(piece.at + piece.bits - 1, true);
        }
        bytes[0] = zone_check(bytes);
        let second = start + self.zones.len() * self.sector;
        disc.copy_within(start..start + self.sector, second);
    }

    /// The fewest bits a fragment can have: room for its number and the one that ends it, in whole sectors.
    fn fewest(&self) -> usize {
        (self.id_bits + 1).next_multiple_of(self.unit())
    }

    /// The map bits a sector takes.
    fn unit(&self) -> usize {
        (self.sector >> self.shift).max(1)
    }

    fn ids_in_zone(&self) -> usize {
        self.zone_bits / (self.id_bits + 1)
    }

    /// The zones in the order an object's fragments follow one another.
    fn order(&self, object: u32) -> impl Iterator<Item = usize> + use<> {
        let count = self.zones.len();
        let first = if object == SYSTEM { count / 2 } else { object as usize / self.ids_in_zone() % count };
        (0..count).map(move |n| (first + n) % count)
    }

    /// Where an object's bytes are in the image, as (start, length), in order.
    fn extents(&self, object: u32) -> Vec<(usize, usize)> {
        let mut out = Vec::new();
        for number in self.order(object) {
            let (zone, start) = (&self.zones[number], self.span(number).start);
            out.extend(zone.pieces.iter().filter(|p| p.object == Some(object)).map(|p| ((zone.block + p.at - start) << self.shift, p.bits << self.shift)));
        }
        out
    }

    fn free(&self) -> u64 {
        self.zones.iter().flat_map(|z| &z.pieces).filter(|p| p.object.is_none()).map(|p| (p.bits as u64) << self.shift).sum()
    }

    /// Finds room for an object: in one piece if any zone has one, and in as few as it can otherwise.
    fn allocate(&mut self, bytes: usize) -> Result<(u32, Vec<usize>), String> {
        let (unit, fewest) = (self.unit(), self.fewest());
        let wanted = bytes.div_ceil(1 << self.shift).next_multiple_of(unit).max(fewest);
        let free_in = |zone: &Zone| -> Vec<Piece> { zone.pieces.iter().filter(|p| p.object.is_none()).copied().collect() };
        // The smallest free piece it fits in, if there's one.
        let whole = self.zones.iter().enumerate().flat_map(|(n, z)| free_in(z).into_iter().map(move |p| (n, p))).filter(|(_, p)| p.bits >= wanted).min_by_key(|(_, p)| p.bits);
        let (home, taken) = match whole {
            Some((number, piece)) => (number, vec![(number, piece, wanted)]),
            None => {
                // Pieces from the zone with the most room, its largest first, then from the zones after it.
                let home = (0..self.zones.len()).max_by_key(|n| free_in(&self.zones[*n]).iter().map(|p| p.bits).sum::<usize>()).unwrap_or(0);
                let mut left = wanted;
                let mut taken = Vec::new();
                for step in 0..self.zones.len() {
                    let number = (home + step) % self.zones.len();
                    let mut pieces = free_in(&self.zones[number]);
                    pieces.sort_by_key(|p| std::cmp::Reverse(p.bits));
                    for piece in pieces {
                        if left == 0 {
                            break;
                        }
                        let take = left.max(fewest).min(piece.bits);
                        taken.push((number, piece, take));
                        left = left.saturating_sub(take);
                    }
                }
                if left > 0 {
                    return Err(crate::i18n::tf!("That needs {}K; the disc has {}K free.", (wanted << self.shift).div_ceil(1024), self.free() / 1024));
                }
                (home, taken)
            }
        };
        let used: std::collections::HashSet<u32> = self.zones.iter().flat_map(|z| &z.pieces).filter_map(|p| p.object).collect();
        let first = (home * self.ids_in_zone()) as u32;
        let object = (first.max(SYSTEM + 1)..first + self.ids_in_zone() as u32).find(|id| *id < 1 << self.id_bits && *id < 1 << 16 && !used.contains(id)).ok_or(crate::i18n::tr("The disc's map has no number left for another file."))?;
        let mut changed = Vec::new();
        for (number, piece, take) in taken {
            // What's left over has to be large enough to be a fragment itself.
            let take = if piece.bits - take < fewest { piece.bits } else { take };
            let pieces = &mut self.zones[number].pieces;
            if let Some(index) = pieces.iter().position(|p| *p == piece) {
                pieces[index] = Piece { bits: take, object: Some(object), ..piece };
                if take < piece.bits {
                    pieces.insert(index + 1, Piece { at: piece.at + take, bits: piece.bits - take, object: None });
                }
            }
            changed.push(number);
        }
        Ok((object, changed))
    }

    /// Frees an object's fragments, joined to the free space either side of them.
    fn release(&mut self, object: u32) -> Vec<usize> {
        let mut changed = Vec::new();
        for (number, zone) in self.zones.iter_mut().enumerate() {
            if !zone.pieces.iter().any(|p| p.object == Some(object)) {
                continue;
            }
            changed.push(number);
            let mut joined: Vec<Piece> = Vec::new();
            for mut piece in std::mem::take(&mut zone.pieces) {
                if piece.object == Some(object) {
                    piece.object = None;
                }
                match joined.last_mut() {
                    Some(last) if last.object.is_none() && piece.object.is_none() => last.bits += piece.bits,
                    _ => joined.push(piece),
                }
            }
            zone.pieces = joined;
        }
        changed
    }
}

enum Space {
    /// The D format's free runs, as (first 256-byte sector, sectors).
    Old { sectors: u32, free: Vec<(u32, u32)> },
    New(NewMap),
}

/// The old map counts in 256-byte sectors, and a D disc's real ones are four of them.
const OLD_UNIT: u32 = 4;

pub struct Disc {
    disc: Vec<u8>,
    space: Space,
    root: u32,
}

/// The formats a blank disc can be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    #[cfg_attr(not(test), allow(dead_code))]
    D,
    E,
    F,
}

/// Whether an image is one of RISC OS's, which this changes, rather than the 8-bit machines'.
pub fn looks_like(bytes: &[u8]) -> bool {
    bytes.get(0x201..0x205) != Some(b"Hugo".as_slice()) && bytes.len() > 0x1000
}

/// A blank disc as RISC OS formats one.
pub fn blank(shape: Shape, label: &str) -> Vec<u8> {
    let mut name: Vec<u8> = label.chars().filter(|c| (' '..='~').contains(c)).take(10).map(|c| c as u8).collect();
    name.resize(10, b' ');
    if shape == Shape::D {
        let mut disc = vec![0u8; 819_200];
        // The name's letters go to the two sectors of the map in turn.
        for (i, letter) in name.iter().enumerate() {
            disc[if i % 2 == 0 { 0xF7 } else { 0x1F6 } + i / 2] = *letter;
        }
        disc[0x400..0x400 + DIRECTORY].copy_from_slice(&empty_directory(b"$", 4, b"$"));
        let sectors = 3200;
        let mut made = Disc { disc, space: Space::Old { sectors, free: vec![(12, sectors - 12)] }, root: 4 };
        made.write_old_map();
        return made.disc;
    }
    let (size, per_track, density, shift, zones, spare) = if shape == Shape::E { (819_200usize, 5, 2, 7, 1usize, 0x520u16) } else { (1_638_400, 10, 4, 6, 4, 0x640) };
    let (sector, id_bits) = (1024, 15);
    // The root directory follows the map's two copies; an address's low byte is one more than the sector it's at.
    let root = SYSTEM << 8 | (zones as u32 * 2 + 1);
    let mut record = [0u8; 60];
    record[..10].copy_from_slice(&[10, per_track, 2, density, id_bits as u8, shift as u8, 1, 0, 0, zones as u8]);
    record[10..12].copy_from_slice(&spare.to_le_bytes());
    record[12..16].copy_from_slice(&root.to_le_bytes());
    record[16..20].copy_from_slice(&(size as u32).to_le_bytes());
    record[22..32].copy_from_slice(&name);
    let mut disc = vec![0u8; size];
    let zone_bits = 8 * sector - usize::from(spare);
    let at = if zones > 1 { (zones / 2 * zone_bits - RECORD_BITS) << shift } else { 0 };
    let mut map = NewMap { sector, id_bits, shift, at, zone_bits, share: 0, zones: Vec::new() };
    for number in 0..zones {
        let span = map.span(number);
        let block = if number == 0 { 0 } else { number * zone_bits - RECORD_BITS };
        // What the map and root take, at the start of the middle zone; the boot block's sectors, at the disc's start.
        let system = if number == zones / 2 { zones * 2 * sector + DIRECTORY } else if number == 0 { 0x1000 } else { 0 } >> shift;
        let end = ((size >> shift) - block + span.start).min(span.end);
        let mut pieces = Vec::new();
        if system > 0 {
            pieces.push(Piece { at: span.start, bits: system, object: Some(SYSTEM) });
        }
        pieces.push(Piece { at: span.start + system, bits: end - span.start - system, object: None });
        if end < span.end {
            pieces.push(Piece { at: end, bits: span.end - end, object: Some(BAD) });
        }
        map.zones.push(Zone { block, pieces });
        let header = &mut disc[at + number * sector..at + (number + 1) * sector];
        header[2] = 0x80;
        // The zones' cross-check bytes make &FF between them.
        header[3] = if number == 0 { 0xFF } else { 0 };
        if number == 0 {
            header[4..64].copy_from_slice(&record);
        }
    }
    (0..zones).for_each(|number| map.write_zone(number, &mut disc));
    let root_at = at + zones * 2 * sector;
    disc[root_at..root_at + DIRECTORY].copy_from_slice(&empty_directory(b"$", root, b"$"));
    if zones > 1 {
        let boot = &mut disc[0xC00..0xE00];
        // An empty list of bad sectors, then the record that says where the map is.
        boot[3] = 0x20;
        boot[0x1C0..0x1FC].copy_from_slice(&record);
        boot[511] = boot_check(boot);
    }
    disc
}

impl Disc {
    pub fn open(bytes: Vec<u8>) -> Result<Self, String> {
        if bytes.get(0x401..0x405).is_some_and(|mark| matches!(mark, b"Nick" | b"Hugo")) && bytes.get(0xBFB..0xBFF) == bytes.get(0x401..0x405) {
            if checksum(&bytes[..256]) != bytes[255] || checksum(&bytes[256..512]) != bytes[511] {
                return Err(crate::i18n::tr("The free space map's checksums are wrong, so the disc is damaged.").into());
            }
            let sectors = le(&bytes[0xFC..0xFF]);
            if sectors < 12 || sectors as usize * 256 > bytes.len() {
                return Err(crate::i18n::tf!("The map says the disc has {sectors} sectors, and the image holds {}.", bytes.len() / 256));
            }
            let end = usize::from(bytes[0x1FE]);
            let free: Vec<(u32, u32)> = (0..(end / 3).min(MOST_FREE_RUNS)).map(|i| (le(&bytes[i * 3..i * 3 + 3]), le(&bytes[256 + i * 3..256 + i * 3 + 3]))).collect();
            let mut next = 12;
            for (start, length) in &free {
                if !end.is_multiple_of(3) || *start < next || *length == 0 || start + length > sectors {
                    return Err(crate::i18n::tr("The free space map is out of order or past the disc's end, so the disc is damaged.").into());
                }
                next = start + length;
            }
            let disc = Self { disc: bytes, space: Space::Old { sectors, free }, root: 4 };
            disc.directory(4)?;
            return Ok(disc);
        }
        if bytes.len() < 0x1000 {
            return Err(crate::i18n::tr("The image is too short, or not whole sectors, for an ADFS disc.").into());
        }
        let big = |at: usize| bytes[at + 41] & 1 != 0 && bytes[at] == 10;
        if big(4) || (boot_check(&bytes[0xC00..0xE00]) == bytes[0xDFF] && big(0xDC0)) {
            return Err(crate::i18n::tr("This disc uses RISC OS 4's big directories (E+ or F+), which Limoniter can't read yet.").into());
        }
        let (map, root) = NewMap::read(&bytes)?;
        let disc = Self { disc: bytes, space: Space::New(map), root };
        disc.directory(root)?;
        Ok(disc)
    }

    /// Sets what RISC OS does with the disc's !Boot file when it starts from the disc, as `*Opt 4` does: 0 nothing,
    /// 1 loads it, 2 runs it and 3 takes its lines as if typed.
    pub fn set_boot_option(&mut self, option: u8) {
        if let Space::New(map) = &self.space {
            let zones = map.zones.len();
            self.disc[map.at + 4 + 7] = option;
            map.write_zone(0, &mut self.disc);
            if zones > 1 {
                self.disc[0xC00 + 0x1C0 + 7] = option;
                self.disc[0xDFF] = boot_check(&self.disc[0xC00..0xE00]);
            }
        } else {
            self.disc[0x1FD] = option;
            self.write_old_map();
        }
    }

    fn write_old_map(&mut self) {
        let Space::Old { sectors, free } = &self.space else {
            return;
        };
        let (zero, one) = self.disc.split_at_mut(256);
        zero[..0xF6].fill(0);
        one[..0xF6].fill(0);
        for (i, (start, length)) in free.iter().enumerate() {
            zero[i * 3..i * 3 + 3].copy_from_slice(&start.to_le_bytes()[..3]);
            one[i * 3..i * 3 + 3].copy_from_slice(&length.to_le_bytes()[..3]);
        }
        zero[0xFC..0xFF].copy_from_slice(&sectors.to_le_bytes()[..3]);
        one[0xFE] = (free.len() * 3) as u8;
        zero[255] = checksum(zero);
        one[255] = checksum(&one[..256]);
    }

    /// Where an object's first `length` bytes are in the image, as (start, length), in order.
    fn places(&self, address: u32, length: usize) -> Result<Vec<(usize, usize)>, String> {
        let damaged = || crate::i18n::tr("A file or directory lies outside the space the map gives it, so the disc is damaged.").to_string();
        let (extents, mut skip) = match &self.space {
            Space::Old { sectors, .. } => {
                let at = address as usize * 256;
                (vec![(at, (*sectors as usize * 256).saturating_sub(at))], 0)
            }
            Space::New(map) => (map.extents(address >> 8), ((address & 0xFF).saturating_sub(1) as usize) << (map.sector.trailing_zeros() as usize + map.share)),
        };
        let mut left = length;
        let mut out = Vec::new();
        for (start, size) in extents {
            if skip >= size {
                skip -= size;
                continue;
            }
            let take = (size - skip).min(left);
            if start + skip + take > self.disc.len() {
                return Err(damaged());
            }
            if take > 0 {
                out.push((start + skip, take));
            }
            left -= take;
            skip = 0;
        }
        if left > 0 { Err(damaged()) } else { Ok(out) }
    }

    fn object(&self, address: u32, length: usize) -> Result<Vec<u8>, String> {
        Ok(self.places(address, length)?.into_iter().flat_map(|(at, n)| &self.disc[at..at + n]).copied().collect())
    }

    /// Writes an object's bytes over the space it has.
    fn store(&mut self, address: u32, bytes: &[u8]) -> Result<(), String> {
        let mut done = 0;
        for (at, n) in self.places(address, bytes.len())? {
            self.disc[at..at + n].copy_from_slice(&bytes[done..done + n]);
            done += n;
        }
        Ok(())
    }

    /// A directory's entries, checked as ADFS checks one: both marks and sequence numbers agree, and the check byte
    /// is right.
    fn directory(&self, address: u32) -> Result<Vec<DirEntry>, String> {
        let dir = self.object(address, DIRECTORY)?;
        if !matches!(&dir[1..5], b"Nick" | b"Hugo") || dir[0x7FB..0x7FF] != dir[1..5] || dir[0] != dir[0x7FA] || directory_check(&dir) != dir[0x7FF] {
            return Err(crate::i18n::tr("A directory is broken: its start and end don't match, as ADFS would say.").into());
        }
        Ok(dir[5..TAIL].as_chunks::<26>().0.iter().take_while(|raw| raw[0] != 0).map(|raw| DirEntry::read(raw)).collect())
    }

    /// Writes a directory's entries back in order of their names, its sequence number one on and its check byte
    /// made again.
    fn write_directory(&mut self, address: u32, mut entries: Vec<DirEntry>) -> Result<(), String> {
        if entries.len() > MOST_ENTRIES {
            return Err(full());
        }
        entries.sort_by_key(|e| e.bare().to_ascii_uppercase());
        let mut dir = self.object(address, DIRECTORY)?;
        dir[5..TAIL].fill(0);
        for (entry, raw) in entries.iter().zip(dir[5..TAIL].as_chunks_mut::<26>().0) {
            entry.write(raw);
        }
        dir[0] = super::acorn::bcd_next(dir[0]);
        dir[0x7FA] = dir[0];
        dir[0x7FF] = directory_check(&dir);
        self.store(address, &dir)
    }

    /// Finds space for an object, marks it taken in the map, and gives the object's disc address.
    fn allocate(&mut self, bytes: usize) -> Result<u32, String> {
        match &mut self.space {
            // An empty file has no object of its own: RISC OS gives it the address 1, and *CheckMap complains of a map
            // that has anything for it.
            Space::New(_) if bytes == 0 => Ok(1),
            Space::New(map) => {
                let (object, changed) = map.allocate(bytes)?;
                changed.into_iter().for_each(|number| map.write_zone(number, &mut self.disc));
                Ok(object << 8)
            }
            Space::Old { free, .. } => {
                // An empty file takes no space: it's given the root's address, and is never read.
                if bytes == 0 {
                    return Ok(self.root);
                }
                let wanted = (bytes.div_ceil(256) as u32).next_multiple_of(OLD_UNIT);
                let Some(index) = free.iter().position(|(_, length)| *length >= wanted) else {
                    let total: u32 = free.iter().map(|(_, length)| length).sum();
                    return Err(if total >= wanted {
                        crate::i18n::tf!("There are {total} sectors free, but not {wanted} in one piece: the disc needs compacting, as *COMPACT would.")
                    } else {
                        crate::i18n::tf!("That needs {wanted} sectors; the disc has {total} free.")
                    });
                };
                let (start, length) = free[index];
                if length == wanted {
                    free.remove(index);
                } else {
                    free[index] = (start + wanted, length - wanted);
                }
                self.write_old_map();
                Ok(start)
            }
        }
    }

    /// Gives back the space of an entry that has been taken out of its directory. A fragment another entry shares
    /// stays until that goes too.
    fn release(&mut self, old: &DirEntry) -> Result<(), String> {
        let object = old.address >> 8;
        if matches!(self.space, Space::New(_)) && (object <= SYSTEM || self.in_use(object)?) {
            return Ok(());
        }
        match &mut self.space {
            Space::New(map) => {
                let changed = map.release(object);
                changed.into_iter().for_each(|number| map.write_zone(number, &mut self.disc));
            }
            Space::Old { free, .. } => {
                let length = old.length.div_ceil(256).next_multiple_of(OLD_UNIT);
                if length == 0 {
                    return Ok(());
                }
                free.push((old.address, length));
                free.sort_unstable();
                let mut joined: Vec<(u32, u32)> = Vec::new();
                for (start, length) in std::mem::take(free) {
                    match joined.last_mut() {
                        Some(last) if last.0 + last.1 > start => return Err(crate::i18n::tr("The free space map is out of order or past the disc's end, so the disc is damaged.").into()),
                        Some(last) if last.0 + last.1 == start => last.1 += length,
                        _ => joined.push((start, length)),
                    }
                }
                if joined.len() > MOST_FREE_RUNS {
                    return Err(crate::i18n::tr("The free space map is full: there are too many gaps, and the disc needs compacting.").into());
                }
                *free = joined;
                self.write_old_map();
            }
        }
        Ok(())
    }

    /// Whether any entry on the disc is in this object, looking through every directory.
    fn in_use(&self, object: u32) -> Result<bool, String> {
        let mut seen = std::collections::HashSet::from([self.root]);
        let mut left = vec![self.root];
        while let Some(address) = left.pop() {
            for entry in self.directory(address)? {
                if entry.address >> 8 == object {
                    return Ok(true);
                }
                if entry.is_folder() && seen.insert(entry.address) {
                    left.push(entry.address);
                }
            }
        }
        Ok(false)
    }

    fn folder_address(&self, folder: Option<&Entry>) -> Result<u32, String> {
        match folder {
            None => Ok(self.root),
            Some(f) if f.is_dir => Ok(f.location as u32),
            Some(f) => Err(crate::i18n::tf!("{} isn't a directory.", f.name)),
        }
    }

    fn find(entries: &[DirEntry], entry: &Entry) -> Result<usize, String> {
        entries.iter().position(|e| e.shown() == entry.name && e.is_folder() == entry.is_dir).ok_or_else(|| crate::i18n::tf!("{} isn't in this directory.", entry.name))
    }

    /// Does all of a change or none of it: a change that fails partway leaves the disc as it was.
    fn whole(&mut self, change: impl FnOnce(&mut Self) -> Result<(), String>) -> Result<(), String> {
        let before = self.disc.clone();
        change(self).inspect_err(|_| {
            if let Ok(again) = Self::open(before) {
                *self = again;
            }
        })
    }
}

fn full() -> String {
    crate::i18n::tr("The directory is full: a RISC OS directory holds 77 entries.").into()
}

/// The types offered when a file is added. A file that comes with another type keeps it.
fn kinds() -> Vec<Kind> {
    vec![
        Kind::plain("Text", "Text (type &FFF), its lines ending in a line feed and its letters in Latin-1, as RISC OS has them."),
        Kind::plain("BASIC", "A BBC BASIC V program (type &FFB). A listing typed as text is tokenised first."),
        Kind::plain("Absolute", "A machine-code program (type &FF8), which loads and runs at &8000."),
        Kind::plain("Obey", "Commands run one after another (type &FEB), such as an application's !Run."),
        Kind::plain("Sprite", "A file of sprites (type &FF9), such as an application's !Sprites."),
        Kind::plain("Module", "A relocatable module (type &FFA), which adds commands and SWIs to RISC OS."),
        Kind::plain("Template", "A desktop program's windows (type &FEC)."),
        Kind::plain("DrawFile", "A drawing made by !Draw (type &AFF)."),
        Kind::plain("Command", "Commands typed in from a file (type &FFE), as *Exec does."),
        Kind::plain("Data", "Anything else (type &FFD), kept as it is."),
        Kind::plain(ADDRESSES, "The load and execution addresses the file came with, and no type. With none, it's kept as data."),
    ]
}

/// How a file from elsewhere would most likely go on: by the type on the end of its name, or by what it holds.
fn guess(name: &str, bytes: &[u8]) -> Addition {
    let plain = Addition { name: name.to_string(), bytes: bytes.to_vec(), ..Default::default() };
    match split_name(name) {
        Some((stem, Suffix::Type(kind))) => return Addition { name: stem.into(), kind: file_type(kind).0, ..plain },
        Some((stem, Suffix::Addresses(filed))) => return Addition { name: stem.into(), kind: filed.kind().map_or(ADDRESSES.into(), |k| file_type(k).0), acorn: Some(filed), ..plain },
        None => {}
    }
    let (stem, ending) = stem_and_ending(name);
    let ending = ending.to_lowercase();
    let text = std::str::from_utf8(bytes).is_ok_and(|t| !t.chars().any(|c| c.is_control() && !matches!(c, '\r' | '\n' | '\t')));
    let basic = matches!(ending.as_str(), "bas" | "bbc");
    if basic_more::looks_like_bbc(bytes) || (basic && text) {
        return Addition { name: if basic { stem } else { name }.into(), kind: "BASIC".into(), ..plain };
    }
    let kind = match (ending.as_str(), name) {
        (_, "!Run" | "!Boot") | ("obey", _) if text => "Obey",
        (_, "!Sprites" | "!Sprites22") | ("ff9" | "spr", _) if !text => "Sprite",
        ("html" | "htm", _) => "HTML",
        ("csv", _) => "CSV",
        ("jpg" | "jpeg", _) if !text => "JPEG",
        ("png", _) if !text => "PNG",
        ("gif", _) if !text => "GIF",
        ("bmp", _) if !text => "BMP",
        ("tif" | "tiff", _) if !text => "TIFF",
        ("zip", _) if !text => "Zip",
        _ if text && !bytes.is_empty() => "Text",
        _ => "Data",
    };
    Addition { kind: kind.into(), ..plain }
}

/// A file's bytes as they're to be written, and the addresses that hold its type and date. A file that brought its
/// type or date from RISC OS is never changed; text from a PC has its lines and letters made RISC OS's.
fn prepared(file: &Addition) -> Result<(Vec<u8>, Filed), String> {
    let dated = |kind: u32| match file.acorn {
        Some(filed) if filed.kind().is_some() => filed.with_kind(kind),
        _ => Filed::typed(kind, file.modified.unwrap_or_else(SystemTime::now)),
    };
    if file.kind == ADDRESSES {
        return Ok((file.bytes.clone(), file.acorn.unwrap_or_else(|| dated(0xFFD))));
    }
    let kind = type_named(&file.kind).unwrap_or(0xFFD);
    let bytes = match kind {
        0xFFB if !basic_more::looks_like_bbc(&file.bytes) => {
            let text = String::from_utf8_lossy(&file.bytes);
            basic_more::tokenise_basic_v(&text.lines().collect::<Vec<_>>())?
        }
        0xFFF | 0xFFE | 0xFEB | 0xFD7 if file.acorn.is_none() => {
            let text = file.bytes.iter().enumerate().filter(|(i, b)| **b != b'\r' || file.bytes.get(i + 1) != Some(&b'\n')).map(|(_, b)| *b).collect::<Vec<u8>>();
            match std::str::from_utf8(&text) {
                Ok(read) if !read.is_ascii() && read.chars().all(|c| (c as u32) < 256) => read.chars().map(|c| c as u8).collect(),
                _ => text,
            }
        }
        _ => file.bytes.clone(),
    };
    Ok((bytes, dated(kind)))
}

impl ImageWriter for Disc {
    fn kinds(&self) -> Vec<Kind> {
        kinds()
    }

    fn guess(&self, name: &str, bytes: &[u8]) -> Addition {
        guess(name, bytes)
    }

    fn add(&mut self, folder: Option<&Entry>, file: &Addition) -> Result<(), String> {
        let address = self.folder_address(folder)?;
        let name = riscos_name(&file.name)?;
        let (bytes, filed) = prepared(file)?;
        self.whole(|disc| {
            let mut entries = disc.directory(address)?;
            let mut new = DirEntry { name, filed, length: bytes.len() as u32, address: 0, attributes: READ_WRITE };
            if let Some(index) = entries.iter().position(|e| e.bare().eq_ignore_ascii_case(new.bare())) {
                let shown = entries[index].shown();
                if entries[index].is_folder() {
                    return Err(crate::i18n::tf!("{} is a directory here, so a file can't replace it.", shown));
                }
                if !file.replace {
                    return Err(already(&shown));
                }
                let old = entries.remove(index);
                new.attributes = old.attributes;
                disc.write_directory(address, entries.clone())?;
                disc.release(&old)?;
            }
            if entries.len() >= MOST_ENTRIES {
                return Err(full());
            }
            new.address = disc.allocate(bytes.len())?;
            disc.store(new.address, &bytes)?;
            entries.push(new);
            disc.write_directory(address, entries)
        })
    }

    fn delete(&mut self, folder: Option<&Entry>, entry: &Entry) -> Result<(), String> {
        let address = self.folder_address(folder)?;
        self.whole(|disc| {
            let mut entries = disc.directory(address)?;
            let old = entries.remove(Self::find(&entries, entry)?);
            if old.is_folder() && !disc.directory(old.address)?.is_empty() {
                return Err(crate::i18n::tf!("{} has things in it; take them out first.", old.shown()));
            }
            disc.write_directory(address, entries)?;
            disc.release(&old)
        })
    }

    fn rename(&mut self, folder: Option<&Entry>, entry: &Entry, name: &str) -> Result<(), String> {
        let address = self.folder_address(folder)?;
        let name = riscos_name(name)?;
        self.whole(|disc| {
            let mut entries = disc.directory(address)?;
            let mut renamed = entries.remove(Self::find(&entries, entry)?);
            renamed.name = name;
            if let Some(other) = entries.iter().find(|e| e.bare().eq_ignore_ascii_case(renamed.bare())) {
                return Err(already(&other.shown()));
            }
            // A directory keeps its own name too.
            if renamed.is_folder() {
                let mut dir = disc.object(renamed.address, DIRECTORY)?;
                field(renamed.bare(), &mut dir[0x7F0..0x7FA]);
                dir[0x7FF] = directory_check(&dir);
                disc.store(renamed.address, &dir)?;
            }
            entries.push(renamed);
            disc.write_directory(address, entries)
        })
    }

    fn make_folder(&mut self, folder: Option<&Entry>, name: &str) -> Result<(), String> {
        let address = self.folder_address(folder)?;
        let name = riscos_name(name)?;
        self.whole(|disc| {
            let mut entries = disc.directory(address)?;
            // RISC OS gives a directory the type Data, with its date.
            let mut new = DirEntry { name, filed: Filed::typed(0xFFD, SystemTime::now()), length: DIRECTORY as u32, address: 0, attributes: FOLDER };
            if let Some(other) = entries.iter().find(|e| e.bare().eq_ignore_ascii_case(new.bare())) {
                return Err(already(&other.shown()));
            }
            if entries.len() >= MOST_ENTRIES {
                return Err(full());
            }
            new.address = disc.allocate(DIRECTORY)?;
            disc.store(new.address, &empty_directory(new.bare(), address, new.bare()))?;
            entries.push(new);
            disc.write_directory(address, entries)
        })
    }

    fn has_folders(&self) -> bool {
        true
    }

    fn free(&self) -> Option<u64> {
        Some(match &self.space {
            Space::New(map) => map.free(),
            Space::Old { free, .. } => free.iter().map(|(_, length)| u64::from(*length) * 256).sum(),
        })
    }

    fn bytes(&self) -> &[u8] {
        &self.disc
    }
}

#[cfg(test)]
#[path = "riscos_tests.rs"]
pub(crate) mod tests;
