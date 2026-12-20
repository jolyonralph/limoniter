//! A smaller SoundFont cut from a bigger one: some of its sounds, with every instrument, zone, modulator and sample that
//! they use, and nothing else. It's a .sf2 like any other, and what's in it sounds as it did, sample for sample. That
//! isn't taken on trust: each zone of each sound is compared with the one it's from.

use super::bank::{Bank, Region, id};
use super::packed::{Sounds, Source, Whole};
use super::player::ready;
use super::{Header, INSTRUMENT, Places, SAMPLE_ID, chunks, le16, le32};
use crate::i18n::tr;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

/// The silence the specification asks for after each sample.
const AFTER: usize = 46;

/// Where a zone's sample is read from: its ends, and its loop if it has one. As `player` works it out, with nothing
/// moved by a modulator.
fn heard(bank: &Bank, region: &Region) -> Option<(Range<usize>, Option<Range<usize>>)> {
    let font = &bank.font;
    let header = font.headers.get(region.header as usize)?;
    let place = |from: u32, [fine, coarse]: [usize; 2]| (i64::from(from) + i64::from(region.gen_(fine)) + 32_768 * i64::from(region.gen_(coarse))).clamp(0, font.samples.len() as i64) as usize;
    let (from, to) = (place(header.start, id::START), place(header.end, id::END));
    let round = place(header.loop_start, id::LOOP_START)..place(header.loop_end, id::LOOP_END);
    let looping = region.gen_(id::SAMPLE_MODES) & 1 == 1 && round.start >= from && round.end > round.start + 1;
    (from < to).then_some((from..to, looping.then_some(round)))
}

/// How much of the samples a zone may read, whatever its modulators do.
fn reach(bank: &Bank, region: &Region) -> Option<Range<usize>> {
    let (mut at, round) = heard(bank, region)?;
    if let Some(round) = round {
        at.end = at.end.max(round.end);
    }
    let count = bank.font.samples.len();
    let moved = |ids: [[usize; 2]; 4], which: usize| bank.mods(region).iter().any(|m| ids.iter().any(|i| i[which] == usize::from(m.to)));
    let ids = [id::START, id::END, id::LOOP_START, id::LOOP_END];
    if moved(ids, 1) {
        return Some(0..count);
    }
    if moved(ids, 0) {
        at = at.start.saturating_sub(1 << 16)..(at.end + (1 << 16)).min(count);
    }
    Some(at)
}

/// One of the lists of presets or instruments, with the zones it has: `wide` is how long each entry is, and `last` the
/// generator that says which instrument or sample a zone plays.
struct Table<'a> {
    heads: &'a [u8],
    bags: &'a [u8],
    mods: &'a [u8],
    gens: &'a [u8],
    wide: usize,
    bag_at: usize,
    last: usize,
}

/// The same, as it's made again.
#[derive(Default)]
struct Made {
    heads: Vec<u8>,
    bags: Vec<u8>,
    mods: Vec<u8>,
    gens: Vec<u8>,
}

impl Table<'_> {
    /// The zones of an entry: where its generators and modulators are, and what it plays.
    fn zones(&self, i: usize) -> Vec<(Range<usize>, Range<usize>, Option<u16>)> {
        let (from, to) = (le16(self.heads, i * self.wide + self.bag_at), le16(self.heads, (i + 1) * self.wide + self.bag_at));
        let count = self.bags.len() / 4;
        (usize::from(from)..usize::from(to).min(count))
            .map(|b| {
                let next = |at: usize, all: usize| if b + 1 < count { usize::from(le16(self.bags, (b + 1) * 4 + at)).min(all) } else { all };
                let gens = usize::from(le16(self.bags, b * 4))..next(0, self.gens.len() / 4);
                let mods = usize::from(le16(self.bags, b * 4 + 2))..next(2, self.mods.len() / 10);
                let plays = gens.clone().filter(|g| usize::from(le16(self.gens, g * 4)) == self.last).map(|g| le16(self.gens, g * 4 + 2)).next_back();
                (gens, mods, plays)
            })
            .collect()
    }

    /// What an entry plays.
    fn plays(&self, i: usize) -> Vec<u16> {
        self.zones(i).into_iter().filter_map(|z| z.2).collect()
    }

    /// Puts in an entry, with what its zones play by their new numbers. A zone that plays nothing is for all of them if
    /// it's the first, and otherwise means nothing.
    fn copy(&self, i: usize, numbers: &BTreeMap<u16, u16>, made: &mut Made) {
        self.head(i, made);
        for (z, (gens, mods, plays)) in self.zones(i).into_iter().enumerate() {
            let new = plays.and_then(|p| numbers.get(&p));
            if new.is_none() && (z > 0 || plays.is_some()) {
                continue;
            }
            made.bag();
            for g in gens {
                let mut gen_ = self.gens[g * 4..g * 4 + 4].to_vec();
                if usize::from(le16(&gen_, 0)) == self.last {
                    gen_[2..].copy_from_slice(&new.copied().unwrap_or(0).to_le_bytes());
                }
                made.gens.extend(gen_);
            }
            mods.for_each(|m| made.mods.extend(&self.mods[m * 10..m * 10 + 10]));
        }
    }

    fn head(&self, i: usize, made: &mut Made) {
        let mut head = self.heads[i * self.wide..(i + 1) * self.wide].to_vec();
        head[self.bag_at..self.bag_at + 2].copy_from_slice(&((made.bags.len() / 4) as u16).to_le_bytes());
        made.heads.extend(head);
    }

    /// The entry after the last, which says where its zones end.
    fn finish(&self, mut made: Made) -> Option<Made> {
        self.head(self.heads.len() / self.wide - 1, &mut made);
        made.bag();
        made.gens.extend([0; 4]);
        made.mods.extend([0; 10]);
        ([made.bags.len() / 4, made.gens.len() / 4, made.mods.len() / 10].iter().all(|n| *n <= 0x1_0000)).then_some(made)
    }
}

impl Made {
    fn bag(&mut self) {
        self.bags.extend(((self.gens.len() / 4) as u16).to_le_bytes());
        self.bags.extend(((self.mods.len() / 10) as u16).to_le_bytes());
    }
}

/// A file being put together, with the samples left out.
#[derive(Default)]
struct Writing {
    rest: Vec<u8>,
    /// How much longer the file is than that.
    out: u64,
}

impl Writing {
    fn at(&self) -> u64 {
        self.rest.len() as u64 + self.out
    }

    fn chunk(&mut self, name: &[u8; 4], body: &[u8]) -> Range<u64> {
        self.rest.extend(name);
        self.rest.extend((body.len() as u32).to_le_bytes());
        let from = self.at();
        self.rest.extend(body);
        let at = from..self.at();
        self.rest.extend(&[0][..body.len() % 2]);
        at
    }

    /// A list with a body made by `add`, which comes out as long as that makes it.
    fn list(&mut self, name: &[u8; 4], kind: &[u8; 4], add: impl FnOnce(&mut Writing)) -> Range<u64> {
        self.rest.extend(name);
        let size_at = self.rest.len();
        self.rest.extend([0; 4]);
        let from = self.at();
        self.rest.extend(kind);
        add(self);
        let at = from..self.at();
        self.rest[size_at..size_at + 4].copy_from_slice(&((at.end - at.start) as u32).to_le_bytes());
        at.start + 4..at.end
    }

    /// Samples, which aren't put in.
    fn samples(&mut self, name: &[u8; 4], bytes: u64) -> Range<u64> {
        self.rest.extend(name);
        self.rest.extend((bytes as u32).to_le_bytes());
        let from = self.at();
        self.out += bytes;
        let at = from..self.at();
        self.rest.extend(&[0][..(bytes % 2) as usize]);
        at
    }
}

/// The sounds of a SoundFont that these banks and programs play, as a SoundFont of their own. An error says why it
/// can't be done, and then only the whole of it will do.
pub fn cut(source: &Source, bank: &Bank, wanted: &Sounds) -> Result<Whole, String> {
    let wrong = |e: std::io::Error| crate::i18n::tf!("The SoundFont couldn't be read ({e}).");
    let odd = || tr("This SoundFont is made in a way that Limoniter can't take a part of.").to_string();
    let font = &bank.font;
    let (info, tables) = (source.info().map_err(wrong)?, source.tables().map_err(wrong)?);
    let tables = chunks(&tables);
    let get = |id: &[u8; 4]| tables.iter().find(|(i, _)| i == id).map_or(&[][..], |(_, d)| d);
    let presets = Table { heads: get(b"phdr"), bags: get(b"pbag"), mods: get(b"pmod"), gens: get(b"pgen"), wide: 38, bag_at: 24, last: INSTRUMENT };
    let instruments = Table { heads: get(b"inst"), bags: get(b"ibag"), mods: get(b"imod"), gens: get(b"igen"), wide: 22, bag_at: 20, last: SAMPLE_ID };
    let headers = get(b"shdr");
    if font.presets.len() + 1 != presets.heads.len() / 38 || font.headers.len() + 1 != headers.len() / 46 || source.places().count() != font.samples.len() {
        return Err(odd());
    }

    // What they use, from the presets down to the samples, and every sample linked with those.
    let chosen: BTreeSet<usize> = wanted.iter().filter_map(|(b, p)| bank.find(*b, *p)).collect();
    if chosen.is_empty() {
        return Err(tr("The SoundFont has none of the sounds the song asks for.").to_string());
    }
    let of_instruments: BTreeSet<u16> = chosen.iter().flat_map(|p| presets.plays(*p)).filter(|i| usize::from(*i) + 1 < instruments.heads.len() / 22).collect();
    let mut of_samples: BTreeSet<u16> = BTreeSet::new();
    let mut next: Vec<u16> = of_instruments.iter().flat_map(|i| instruments.plays(usize::from(*i))).collect();
    while let Some(s) = next.pop() {
        if let Some(h) = font.headers.get(usize::from(s))
            && of_samples.insert(s)
            && h.kind & 0x800E != 0
            && h.kind & 0x8000 == 0
        {
            next.push(le16(headers, usize::from(s) * 46 + 42));
        }
    }

    // How much of the samples each needs: all that's its own, and as far as any zone reads past that.
    let count = font.samples.len();
    let mut reaches: BTreeMap<u16, Range<usize>> = BTreeMap::new();
    for s in &of_samples {
        let Header { start, end, loop_start, loop_end, kind, .. } = font.headers[usize::from(*s)];
        let (start, end) = (start as usize, (end as usize).min(count));
        if kind & 0x8000 == 0 && start < end {
            let loops = loop_start as usize >= start && loop_start < loop_end;
            reaches.insert(*s, start..if loops { end.max((loop_end as usize).min(count)) } else { end });
        }
    }
    for at in chosen.iter().flat_map(|p| bank.regions(*p)) {
        let region = bank.region(at);
        if let Some(more) = reach(bank, region) {
            let reach = reaches.entry(region.header as u16).or_insert_with(|| more.clone());
            *reach = reach.start.min(more.start)..reach.end.max(more.end);
        }
    }
    // Those that overlap stay together, as two samples may share some of what they read.
    let mut sorted: Vec<Range<usize>> = reaches.values().cloned().collect();
    sorted.sort_by_key(|r| (r.start, r.end));
    let mut stretches: Vec<Range<usize>> = Vec::new();
    for at in sorted {
        match stretches.last_mut() {
            Some(last) if at.start < last.end => last.end = last.end.max(at.end),
            _ => stretches.push(at),
        }
    }
    let (mut samples, mut low, mut moved) = (Vec::new(), Vec::new(), Vec::new());
    for at in &stretches {
        moved.push(samples.len());
        let (some, some_low) = source.samples(at.clone()).map_err(wrong)?;
        samples.extend(some);
        low.extend(some_low);
        // What ran into the end of the whole font's samples has to run into the end of these.
        if at.end < count {
            samples.extend([0; AFTER]);
            low.extend(&[0; AFTER][..if source.places().low.is_empty() { 0 } else { AFTER }]);
        }
    }

    // The tables again, with everything by its new number.
    let number = |of: &BTreeSet<u16>| of.iter().enumerate().map(|(new, old)| (*old, new as u16)).collect::<BTreeMap<u16, u16>>();
    let (new_instruments, new_samples) = (number(&of_instruments), number(&of_samples));
    let (mut made_presets, mut made_instruments) = (Made::default(), Made::default());
    chosen.iter().for_each(|p| presets.copy(*p, &new_instruments, &mut made_presets));
    of_instruments.iter().for_each(|i| instruments.copy(usize::from(*i), &new_samples, &mut made_instruments));
    let (made_presets, made_instruments) = (presets.finish(made_presets).ok_or_else(odd)?, instruments.finish(made_instruments).ok_or_else(odd)?);
    let mut made_headers = Vec::new();
    for s in &of_samples {
        let mut head = headers[usize::from(*s) * 46..][..46].to_vec();
        if let Some(reach) = reaches.get(s) {
            let i = stretches.iter().position(|at| at.start <= reach.start && reach.end <= at.end).ok_or_else(odd)?;
            for field in [20, 24, 28, 32] {
                let new = i64::from(le32(&head, field)) - stretches[i].start as i64 + moved[i] as i64;
                let new = u32::try_from(new.max(0)).map_err(|_| odd())?;
                head[field..field + 4].copy_from_slice(&new.to_le_bytes());
            }
        } else if font.headers[usize::from(*s)].kind & 0x8000 == 0 {
            head[20..36].fill(0);
        }
        let link = new_samples.get(&le16(&head, 42)).copied().unwrap_or(0);
        head[42..44].copy_from_slice(&link.to_le_bytes());
        made_headers.extend(head);
    }
    made_headers.extend(&headers[font.headers.len() * 46..][..46]);

    let mut places = Places::default();
    let mut out = Writing::default();
    out.list(b"RIFF", b"sfbk", |out| {
        places.info = out.list(b"LIST", b"INFO", |out| out.rest.extend(&info));
        // A list of an odd length would put all that's after it out of step.
        out.rest.extend(&[0][..info.len() % 2]);
        out.list(b"LIST", b"sdta", |out| {
            places.samples = out.samples(b"smpl", samples.len() as u64 * 2);
            if !low.is_empty() {
                places.low = out.samples(b"sm24", low.len() as u64);
            }
        });
        places.tables = out.list(b"LIST", b"pdta", |out| {
            let (p, i) = (&made_presets, &made_instruments);
            for (name, body) in [(b"phdr", &p.heads), (b"pbag", &p.bags), (b"pmod", &p.mods), (b"pgen", &p.gens), (b"inst", &i.heads), (b"ibag", &i.bags), (b"imod", &i.mods), (b"igen", &i.gens), (b"shdr", &made_headers)] {
                out.chunk(name, body);
            }
        });
    });
    places.len = out.at();
    let whole = Whole::new(places, out.rest, samples, low)?;
    same(bank, &ready(whole.font.clone()), wanted).then_some(whole).ok_or_else(odd)
}

/// Whether these sounds are the same in both: every zone, with its settings, its modulators and its sample.
fn same(whole: &Bank, part: &Bank, wanted: &Sounds) -> bool {
    wanted.iter().all(|(b, p)| {
        let (Some(old), Some(new)) = (whole.find(*b, *p), part.find(*b, *p)) else { return whole.find(*b, *p) == part.find(*b, *p) };
        let (old, new) = (whole.regions(old), part.regions(new));
        old.len() == new.len() && old.zip(new).all(|(old, new)| same_zone(whole, whole.region(old), part, part.region(new)))
    })
}

fn same_zone(whole: &Bank, old: &Region, part: &Bank, new: &Region) -> bool {
    let (a, b) = (&whole.font.headers[old.header as usize], &part.font.headers[new.header as usize]);
    let settings = old.keys == new.keys && old.velocities == new.velocities && (0..super::bank::GENS).all(|g| g == SAMPLE_ID || old.gen_(g) == new.gen_(g));
    let tuned = (a.rate, a.pitch, a.correction) == (b.rate, b.pitch, b.correction);
    let sample = match (heard(whole, old), heard(part, new)) {
        (None, None) => true,
        (Some((at, round)), Some((new_at, new_round))) => {
            let from = |r: Option<Range<usize>>, start: usize| r.map(|r| r.start - start..r.end - start);
            let end = round.as_ref().map_or(at.end, |r| r.end.max(at.end));
            let length = end - at.start;
            at.len() == new_at.len() && from(round, at.start) == from(new_round, new_at.start) && part.font.samples.get(new_at.start..new_at.start + length) == Some(&whole.font.samples[at.start..end])
        }
        _ => false,
    };
    settings && tuned && sample && whole.mods(old) == part.mods(new)
}

#[cfg(test)]
#[path = "part_tests.rs"]
mod tests;
