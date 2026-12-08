//! Samples read from files for the tracker: WAV, IFF 8SVX and raw signed 8-bit bytes. Mixed to one channel; the
//! tracker plays a sample at the note's pitch, so the file's own rate isn't kept.

use super::doc::Slot;
use crate::i18n::tr;

fn le16(b: &[u8], at: usize) -> usize {
    b.get(at..at + 2).map_or(0, |b| usize::from(u16::from_le_bytes([b[0], b[1]])))
}

fn le32(b: &[u8], at: usize) -> usize {
    b.get(at..at + 4).map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
}

/// A WAV file's samples, one channel (the channels averaged), as 16-bit.
pub fn read_wav(bytes: &[u8]) -> Result<Vec<i16>, String> {
    if bytes.len() < 12 || &bytes[..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err(tr("This isn't a WAV file.").into());
    }
    let (mut at, mut format) = (12, None);
    while at + 8 <= bytes.len() {
        let size = le32(bytes, at + 4);
        let body = bytes.get(at + 8..(at + 8 + size).min(bytes.len())).unwrap_or(&[]);
        match &bytes[at..at + 4] {
            b"fmt " if body.len() >= 16 => format = Some((le16(body, 0), le16(body, 2).max(1), le16(body, 14))),
            b"data" => {
                let Some((tag, channels, bits)) = format else { break };
                if !matches!((tag, bits), (1 | 0xFFFE, 8 | 16 | 24 | 32) | (3, 32)) {
                    return Err(tr("This WAV isn't plain PCM of 8, 16, 24 or 32 bits, which the tracker can take.").into());
                }
                let width = bits / 8;
                let value = |f: &[u8]| -> i32 {
                    match (tag, bits) {
                        (_, 8) => (i32::from(f[0]) - 128) << 8,
                        (_, 16) => i32::from(i16::from_le_bytes([f[0], f[1]])),
                        (_, 24) => i32::from(i16::from_le_bytes([f[1], f[2]])),
                        (3, _) => (f32::from_le_bytes([f[0], f[1], f[2], f[3]]).clamp(-1.0, 1.0) * 32767.0) as i32,
                        _ => i32::from(i16::from_le_bytes([f[2], f[3]])),
                    }
                };
                return Ok(body.chunks_exact(width * channels).map(|frame| (frame.chunks_exact(width).map(value).sum::<i32>() / channels as i32) as i16).collect());
            }
            _ => {}
        }
        at += 8 + size + (size & 1);
    }
    Err(tr("This WAV has no sound in it.").into())
}

/// A sample from a file by its name's ending: WAV, 8SVX, or anything else as raw signed 8-bit bytes. Amiga
/// samples are 8-bit and an even number of bytes, at most what a module holds.
pub fn slot_from_file(bytes: &[u8], name: &str, amiga: bool) -> Result<Slot, String> {
    let lower = name.to_ascii_lowercase();
    let data: Vec<i16> = if bytes.starts_with(b"RIFF") {
        read_wav(bytes)?
    } else if bytes.starts_with(b"FORM") {
        let pcm = crate::sound::read_8svx(bytes)?;
        let n = pcm.channels.max(1);
        pcm.samples.chunks(n).map(|f| (f.iter().sum::<f32>() / n as f32 * 32767.0).clamp(-32768.0, 32767.0) as i16).collect()
    } else if crate::raw_sound::is_raw_name(&lower) {
        bytes.iter().map(|&b| i16::from(b as i8) << 8).collect()
    } else {
        return Err(tr("The tracker takes WAV, IFF 8SVX and raw 8-bit sample files.").into());
    };
    let stem = std::path::Path::new(name).file_stem().map_or_else(String::new, |s| s.to_string_lossy().into_owned());
    Ok(slot_from_samples(data, &stem, amiga))
}

/// A sample slot of 16-bit samples, named `stem`, as the song's format holds it: 8-bit and an even number of bytes
/// on the Amiga, at most what a module holds.
pub fn slot_from_samples(mut data: Vec<i16>, stem: &str, amiga: bool) -> Slot {
    let mut slot = Slot { volume: 64, pan: 128, ..Slot::empty() };
    slot.set_name(stem);
    if amiga {
        data.truncate(131_070);
        for v in &mut data {
            *v = (*v >> 8) << 8;
        }
        if data.len() % 2 == 1 {
            data.pop();
        }
        slot.loop_len = 2;
    } else {
        slot.wide = true;
        slot.kind = 16;
    }
    slot.data = data;
    slot
}

/// A sample as a WAV file (mono, 16-bit, at the rate asked).
pub fn wav_of(slot: &Slot, rate: u32) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend(b"RIFF");
    out.extend((36 + slot.data.len() as u32 * 2).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes());
    out.extend([1, 0, 1, 0]);
    out.extend(rate.to_le_bytes());
    out.extend((rate * 2).to_le_bytes());
    out.extend([2, 0, 16, 0]);
    out.extend(b"data");
    out.extend((slot.data.len() as u32 * 2).to_le_bytes());
    for v in &slot.data {
        out.extend(v.to_le_bytes());
    }
    out
}
