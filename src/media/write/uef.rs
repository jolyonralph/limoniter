//! UEF tapes written from what's on a tape, as `bbc_tape` holds it: carrier tone, bytes and silence, in order. It's
//! what the built-in BBC Micro, Master, Electron and Atom recorded as a program saved to tape, kept as a file that
//! any Acorn emulator (and Limoniter) plays again.
//!
//! The chunks are Thomas Harte's UEF specification's, the same ones `bbc_tape::read_uef` reads: &0000 says what
//! made the file, &0005 which machine it's for, &0117 the baud rate where it isn't 1200 (the Atom's 300, or the
//! BBC's *TAPE3), &0110 a stretch of carrier tone in cycles of 2400 Hz, &0100 bytes (each a start bit, eight bits
//! and a stop bit) and &0116 a silence in seconds.

use crate::bbc_tape::Piece;

/// The machine a tape is for, as the UEF's chunk &0005 numbers it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    BbcA = 0,
    Electron = 1,
    BbcB = 2,
    Master = 3,
    Atom = 4,
}

/// The longest stretch of tone one &0110 chunk holds, in cycles.
const MOST_CYCLES: u32 = 65535;

/// A UEF of the pieces, for a machine. Bytes keep the baud rate their length says (ten bits each), and a change of
/// it is written where it changes.
pub fn write(pieces: &[Piece], target: Target) -> Vec<u8> {
    let mut out = b"UEF File!\0\x0A\x00".to_vec();
    let chunk = |out: &mut Vec<u8>, id: u16, body: &[u8]| {
        out.extend_from_slice(&id.to_le_bytes());
        out.extend_from_slice(&(body.len() as u32).to_le_bytes());
        out.extend_from_slice(body);
    };
    chunk(&mut out, 0x0000, b"Limoniter\0");
    chunk(&mut out, 0x0005, &[target as u8]);
    let mut baud = 1200u16;
    let mut bytes: Vec<u8> = Vec::new();
    for piece in pieces {
        if let Piece::Byte(byte, seconds) = piece {
            // Ten bits in the time it takes: its baud rate, to the nearest of the usual ones.
            let rate = if *seconds > 0.0 { (10.0 / seconds).round() as u16 } else { baud };
            let rate = [75u16, 150, 300, 600, 1200, 2400].into_iter().min_by_key(|r| r.abs_diff(rate)).unwrap_or(1200);
            if rate != baud {
                if !bytes.is_empty() {
                    chunk(&mut out, 0x0100, &std::mem::take(&mut bytes));
                }
                chunk(&mut out, 0x0117, &rate.to_le_bytes());
                baud = rate;
            }
            bytes.push(*byte);
            continue;
        }
        if !bytes.is_empty() {
            chunk(&mut out, 0x0100, &std::mem::take(&mut bytes));
        }
        match piece {
            Piece::Tone(cycles) => {
                let mut left = *cycles;
                while left > 0 {
                    let part = left.min(MOST_CYCLES);
                    chunk(&mut out, 0x0110, &(part as u16).to_le_bytes());
                    left -= part;
                }
            }
            Piece::Gap(seconds) => chunk(&mut out, 0x0116, &(*seconds as f32).to_le_bytes()),
            Piece::Byte(..) => {}
        }
    }
    if !bytes.is_empty() {
        chunk(&mut out, 0x0100, &bytes);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bbc_tape::read_uef;

    #[test]
    fn a_tape_written_reads_back_the_same() {
        let byte = |b: u8| Piece::Byte(b, 10.0 / 1200.0);
        let pieces = vec![Piece::Tone(12_000), byte(b'*'), byte(b'A'), byte(0), Piece::Tone(2160), byte(0x0D), Piece::Gap(0.5), Piece::Tone(100)];
        let uef = write(&pieces, Target::BbcB);
        assert!(uef.starts_with(b"UEF File!\0"));
        assert_eq!(read_uef(&uef).unwrap(), pieces);
        // It says which machine it's for, as `running` reads it.
        let run = crate::running::Runnable::from_file("saved.uef", write(&pieces, Target::Electron)).unwrap();
        assert_eq!(run.machine, crate::running::Machine::Electron);
        let run = crate::running::Runnable::from_file("saved.uef", uef).unwrap();
        assert_eq!(run.machine, crate::running::Machine::Bbc);
    }

    #[test]
    fn long_tones_are_split_and_a_slower_baud_rate_is_said() {
        let slow = |b: u8| Piece::Byte(b, 10.0 / 300.0);
        let pieces = vec![Piece::Tone(70_000), slow(1), slow(2), Piece::Tone(5), Piece::Byte(3, 10.0 / 1200.0)];
        let uef = write(&pieces, Target::Atom);
        let back = read_uef(&uef).unwrap();
        assert_eq!(back[..2], [Piece::Tone(65535), Piece::Tone(70_000 - 65535)], "a chunk holds 65535 cycles at most");
        assert_eq!(back[2..], pieces[1..], "the bytes at 300 baud, then at 1200 again");
    }
}
