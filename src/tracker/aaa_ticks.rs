//! Every tick of a song worked out by the player, for what's made of them (`aaa`): what each track sounds, how fast,
//! how loud and on which side.

use super::{Fx, Player, Song};
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Sound {
    /// It hasn't played anything yet, or what it played has come to its end.
    #[default]
    None,
    /// From part of the way in, or already going round a part of it.
    Struck { sample: usize, offset: usize, part: bool },
    /// The same note goes on.
    On,
    /// It's been cut.
    Off,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct State {
    pub sound: Sound,
    /// Samples a second.
    pub rate: f64,
    /// 0 to 1, with its envelope and the track's own volume in it.
    pub volume: f32,
    pub left: bool,
    pub right: bool,
    /// The part of the sample that its instrument's program has going round, or that's to when what's playing ends.
    pub round: Option<(usize, usize)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Tick {
    pub tempo: u32,
    /// E8x: a mark for the program that plays it.
    pub mark: Option<u8>,
    pub tracks: Vec<State>,
}

impl Tick {
    pub fn seconds(&self) -> f64 {
        super::TICK_SECONDS / f64::from(self.tempo)
    }
}

pub struct Ticks {
    pub ticks: Vec<Tick>,
    /// The first tick of each place in the order, for those that are played.
    pub positions: Vec<Option<usize>>,
    /// Which tick comes after the last one, if the song goes round.
    pub again: Option<usize>,
}

/// A song longer than this isn't one that ends.
const MOST_TICKS: usize = 400_000;

pub fn work_out(song: &Song) -> Ticks {
    // Slow, as nothing's to be heard: only for samples to come to their ends when they would.
    let mut player = Player::new(Arc::new(song.clone()), 8000);
    player.struck = Some(Vec::new());
    let mut out = Ticks { ticks: Vec::new(), positions: vec![None; song.orders.len()], again: None };
    let mut rows = HashMap::new();
    let mut nothing = Vec::new();
    while !player.ended && out.ticks.len() < MOST_TICKS {
        let place = (player.position, player.row);
        let mut mark = None;
        if player.tick == 0 {
            rows.entry(place).or_insert(out.ticks.len());
            if let Some(first) = out.positions.get_mut(place.0) {
                first.get_or_insert(out.ticks.len());
            }
            if let Some(pattern) = song.orders.get(place.0).and_then(|&pattern| song.pattern(pattern)) {
                mark = (0..song.channels).find_map(|track| match song.cell(pattern, place.1, track).fx {
                    Fx::Mark(mark) => Some(mark),
                    _ => None,
                });
            }
        }
        if let Some(struck) = &mut player.struck {
            struck.clear();
        }
        player.process_tick();
        let struck = player.struck.clone().unwrap_or_default();
        let tracks = (0..song.channels).map(|track| {
            let Some(voice) = player.channels[track].voice.map(|voice| &player.voices[voice]) else { return State::default() };
            let sound = if voice.vanishing && voice.on {
                Sound::Off
            } else if voice.begun || struck.iter().any(|note| note.channel == track) {
                if voice.on { Sound::Struck { sample: voice.sample, offset: voice.position as usize, part: voice.part.is_some() } } else { Sound::Off }
            } else if voice.on {
                Sound::On
            } else {
                Sound::None
            };
            let [left, right] = voice.sides();
            State { sound, rate: voice.rate, volume: voice.volume * voice.share, left, right, round: voice.next.or(voice.part) }
        }).collect();
        out.ticks.push(Tick { tempo: player.tempo.round() as u32, mark, tracks });
        nothing.resize(player.tick_samples() * 2, 0.0);
        player.mix(&mut nothing);
    }
    // Where it had come to: a row that was played before, or past the end of the order.
    let to = if player.position < song.orders.len() { (player.position, player.row) } else { (song.restart, 0) };
    out.again = rows.get(&to).copied();
    out
}
