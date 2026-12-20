//! The song's time as it's shown: its bars and beats, what a place is snapped to, and how a length of it is drawn.

use crate::i18n::{tf, tr};
use crate::midi_doc::MidiSong;

/// Where a time signature begins.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mark {
    pub tick: u64,
    /// The number of its first bar, from 1.
    pub number: u64,
    /// In ticks.
    pub bar: u64,
    pub beat: u64,
    pub count: u8,
    pub note: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Bars {
    /// The ticks in a crotchet.
    pub crotchet: u64,
    marks: Vec<Mark>,
}

impl Bars {
    pub fn new(song: &MidiSong) -> Bars {
        let (crotchet, frames) = crate::midi_play::beat_of(song);
        let crotchet = u64::from(crotchet.max(1));
        if frames.is_some() {
            // Timed in film frames, it has no bars: each is a second.
            return Bars { crotchet, marks: vec![Mark { tick: 0, number: 1, bar: crotchet, beat: crotchet, count: 1, note: 4 }] };
        }
        let mark = |tick, number, count: u8, note: u32| {
            let beat = (crotchet * 4 / u64::from(note)).max(1);
            Mark { tick, number, bar: beat * u64::from(count), beat, count, note }
        };
        let mut marks = vec![mark(0, 1, 4, 4)];
        for (tick, count, note) in song.signatures() {
            let last = marks[marks.len() - 1];
            // One that comes in the middle of a bar cuts it short.
            let number = last.number + (tick - last.tick).div_ceil(last.bar);
            if last.tick == tick {
                marks.pop();
            }
            marks.push(mark(tick, number, count, note));
        }
        Bars { crotchet, marks }
    }

    pub fn mark(&self, tick: u64) -> &Mark {
        &self.marks[self.marks.partition_point(|m| m.tick <= tick).max(1) - 1]
    }

    /// The bar something's in: where it begins and ends, and its number.
    pub fn bar(&self, tick: u64) -> (u64, u64, u64) {
        let i = self.marks.partition_point(|m| m.tick <= tick).max(1) - 1;
        let mark = &self.marks[i];
        let n = tick.saturating_sub(mark.tick) / mark.bar;
        let from = mark.tick + n * mark.bar;
        let to = self.marks.get(i + 1).map_or(from + mark.bar, |next| next.tick.min(from + mark.bar));
        (from, to, mark.number + n)
    }

    /// Bar, beat and ticks, as musicians' programs write them: 3.2.120.
    pub fn words(&self, tick: u64) -> String {
        let (from, _, number) = self.bar(tick);
        let beat = self.mark(tick).beat;
        let into = tick - from;
        format!("{number}.{}.{:03}", into / beat + 1, into % beat)
    }

    /// The last place that can be snapped to at or before a tick, and the next.
    fn round(&self, tick: f64, unit: f64) -> (f64, f64) {
        let (from, to, _) = self.bar(tick.max(0.0) as u64);
        let (from, to) = (from as f64, to as f64);
        let before = from + ((tick.max(0.0) - from) / unit).floor() * unit;
        (before, (before + unit).min(to))
    }
}

/// What places and lengths are snapped to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Snap {
    Off,
    Bar,
    /// A part of a semibreve, as 16 for a semiquaver, or two thirds of that.
    Note(u32, bool),
}

impl Snap {
    pub const ALL: [Snap; 12] = [
        Snap::Bar, Snap::Note(1, false), Snap::Note(2, false), Snap::Note(4, false), Snap::Note(8, false), Snap::Note(16, false), Snap::Note(32, false), Snap::Note(64, false),
        Snap::Note(4, true), Snap::Note(8, true), Snap::Note(16, true), Snap::Off,
    ];

    pub fn words(self) -> String {
        match self {
            Snap::Off => tr("Off").to_string(),
            Snap::Bar => tr("Bar").to_string(),
            Snap::Note(n, false) => format!("1/{n}"),
            Snap::Note(n, true) => tf!("1/{} triplet", n),
        }
    }

    /// Its length in ticks at a place, or a whole bar's fraction small enough to be no snap at all.
    pub fn unit(self, bars: &Bars, at: u64) -> f64 {
        match self {
            Snap::Off => 1.0,
            Snap::Bar => bars.mark(at).bar as f64,
            Snap::Note(n, triplet) => (bars.crotchet as f64 * 4.0 / f64::from(n) * if triplet { 2.0 / 3.0 } else { 1.0 }).max(1.0),
        }
    }

    /// The nearest place to snap to.
    pub fn nearest(self, bars: &Bars, tick: f64) -> u64 {
        let (before, after) = bars.round(tick, self.unit(bars, tick.max(0.0) as u64));
        if tick - before < after - tick { before.round() as u64 } else { after.round() as u64 }
    }

    /// The last one at or before.
    pub fn before(self, bars: &Bars, tick: f64) -> u64 {
        bars.round(tick, self.unit(bars, tick.max(0.0) as u64)).0.round() as u64
    }

    /// How long a new note is: the snap's length, or a semiquaver where there's none.
    pub fn length(self, bars: &Bars, at: u64) -> u64 {
        let of = if self == Snap::Off { Snap::Note(16, false) } else { self };
        (of.unit(bars, at).round() as u64).max(1)
    }
}

/// What part of the song is on the screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    /// The tick at the left edge.
    pub left: f64,
    /// Points to a tick.
    pub scale: f64,
    /// How far down from the top of the highest key the top edge is, in points.
    pub top: f32,
    /// How high a key's row is.
    pub row: f32,
}

pub const ROWS: std::ops::RangeInclusive<f32> = 5.0..=40.0;

impl View {
    pub fn x(&self, tick: f64) -> f32 {
        ((tick - self.left) * self.scale) as f32
    }

    pub fn tick(&self, x: f32) -> f64 {
        self.left + f64::from(x) / self.scale
    }

    /// The top of a key's row.
    pub fn y(&self, key: u8) -> f32 {
        (127.0 - f32::from(key)) * self.row - self.top
    }

    pub fn key(&self, y: f32) -> u8 {
        (127.0 - ((y + self.top) / self.row).floor()).clamp(0.0, 127.0) as u8
    }

    /// Wider or narrower, with the tick at `x` staying under the pointer.
    pub fn zoom_time(&mut self, by: f64, x: f32, bars: &Bars) {
        let at = self.tick(x);
        let crotchet = bars.crotchet as f64;
        self.scale = (self.scale * by).clamp(0.05 / crotchet, 2000.0 / crotchet);
        self.left = (at - f64::from(x) / self.scale).max(0.0);
    }

    pub fn zoom_pitch(&mut self, by: f32, y: f32) {
        let at = (y + self.top) / self.row;
        self.row = (self.row * by).clamp(*ROWS.start(), *ROWS.end());
        self.top = at * self.row - y;
    }

    /// Keeps it on the keys there are, and not far past the end of the song.
    pub fn keep_in(&mut self, width: f32, height: f32, end: u64) {
        self.top = self.top.clamp(0.0, (128.0 * self.row - height).max(0.0));
        self.left = self.left.clamp(0.0, (end as f64 - f64::from(width) * 0.1 / self.scale).max(0.0));
    }
}
