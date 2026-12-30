//! `test FILE | mp3jobs OUTPUT`: has the DSP decode what dsp-mp3/test.c makes of a file, and says how long it takes of the
//! time the sound lasts. `mp3jobs OUTPUT CLOCKS` for memory that takes other than five clocks.
use limoniter_dsp3210::{Bus, BusError, Dsp, Size};
use std::io::{BufRead, Read};

struct Memory {
    base: u32,
    bytes: Vec<u8>,
    start: [u8; 4],
    clocks: u32,
}
impl Memory {
    fn at(&mut self, address: u32, size: Size) -> Result<&mut [u8], BusError> {
        if address < 4 {
            return Ok(&mut self.start[address as usize..][..size as usize]);
        }
        let at = address.checked_sub(self.base).ok_or(BusError)? as usize;
        self.bytes.get_mut(at..at + size as usize).ok_or(BusError)
    }
}
impl Bus for Memory {
    fn read(&mut self, address: u32, size: Size) -> Result<u32, BusError> {
        Ok(self.at(address, size)?.iter().fold(0, |v, b| v << 8 | u32::from(*b)))
    }
    fn write(&mut self, address: u32, size: Size, data: u32) -> Result<(), BusError> {
        self.at(address, size)?.copy_from_slice(&data.to_be_bytes()[4 - size as usize..]);
        Ok(())
    }
    fn clocks(&self, address: u32) -> u32 {
        // The sound is for video RAM.
        if address >= self.base + 0x8_0000 { 14 } else { self.clocks }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut input = std::io::stdin().lock();
    let mut line = String::new();
    input.read_line(&mut line).unwrap();
    let n: Vec<usize> = line.split_whitespace().map(|n| n.parse().unwrap()).collect();
    let [base, job, size, out, samples, channels, rate] = n[..] else { panic!("{line}") };
    let mut bytes = vec![0; 0x10_0000];
    input.read_exact(&mut bytes[..0x2_8000]).unwrap();
    let mut memory = Memory { base: base as u32, bytes, start: (base as u32).to_be_bytes(), clocks: args.get(1).map_or(5, |c| c.parse().unwrap()) };
    let mut dsp = Dsp::new();
    dsp.reset(false);
    dsp.request[1] = true;
    let (mut sound, mut times) = (Vec::new(), Vec::new());
    // Instructions at each place in its own memory, and their clocks.
    let mut profile = vec![(0u64, 0u64); 0x800];
    'frames: loop {
        if input.read_exact(&mut memory.bytes[job - base..job - base + size]).is_err() {
            break;
        }
        let begun = dsp.clocks;
        for _ in 0..10_000_000 {
            let pc = dsp.pc;
            let took = dsp.step(&mut memory);
            if pc >> 16 == 0x5003 {
                let at = &mut profile[(pc as usize & 0x1FFF) >> 2];
                *at = (at.0 + 1, at.1 + u64::from(took));
            }
            if dsp.acknowledged[1] {
                dsp.request[1] = false;
            }
            if memory.bytes[job - base + 3] == 2 {
                times.push(dsp.clocks - begun);
                let sounds = &memory.bytes[out - base..out - base + samples * channels * 2];
                sound.extend(sounds.chunks(2).flat_map(|s| [s[1], s[0]]));
                continue 'frames;
            }
            if dsp.stopped() {
                break;
            }
        }
        eprintln!("frame {}: it's at {:08x} ({:?}), {:x?}", times.len(), dsp.pc, dsp.level, dsp.r);
        break;
    }
    std::fs::write(&args[0], sound).unwrap();
    let lasts = 50e6 * samples as f64 / rate as f64;
    let mean = times.iter().sum::<u64>() as f64 / times.len().max(1) as f64;
    println!("{} frames; of the time each lasts, {:.1}% and at most {:.1}%", times.len(), mean / lasts * 100.0, times.iter().copied().max().unwrap_or(0) as f64 / lasts * 100.0);
    if std::env::var("PROFILE").is_ok() {
        for (i, (count, clocks)) in profile.iter().enumerate().filter(|(_, p)| p.0 > 0) {
            println!("{:08x} {:.1} {:.0}", 0x5003_E000 + i * 4, *count as f64 / times.len() as f64, *clocks as f64 / times.len() as f64);
        }
    }
}
