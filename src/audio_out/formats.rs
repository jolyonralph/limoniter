//! The plain formats: WAV, AIFF, IFF 8SVX, Sun .au, Creative VOC, Atari ST AVR and raw samples. Each is a header
//! in the format's own byte order, then the samples.

use super::{Channels, Coding, Format, Prepared, Settings, listening_wav, quantise};

/// The rate a VOC sound block can hold: a divisor byte of the 1 MHz clock.
pub fn voc_rate(rate: f64) -> f64 {
    let divisor = (256.0 - 1_000_000.0 / rate).round().clamp(0.0, 254.0);
    1_000_000.0 / (256.0 - divisor)
}

/// μ-law byte of a 16-bit sample.
pub fn ulaw(sample: i16) -> u8 {
    let mut s = i32::from(sample);
    let sign = if s < 0 {
        s = -s;
        0x80
    } else {
        0
    };
    s = s.min(32_635) + 0x84;
    let mut exponent = 7;
    let mut mask = 0x4000;
    while exponent > 0 && s & mask == 0 {
        exponent -= 1;
        mask >>= 1;
    }
    let mantissa = (s >> (exponent + 3)) & 0xF;
    !(sign | (exponent << 4) | mantissa) as u8
}

/// A-law byte of a 16-bit sample.
pub fn alaw(sample: i16) -> u8 {
    const ENDS: [i32; 8] = [0x1F, 0x3F, 0x7F, 0xFF, 0x1FF, 0x3FF, 0x7FF, 0xFFF];
    let mut v = i32::from(sample) >> 3;
    let mask: i32 = if v >= 0 {
        0xD5
    } else {
        v = -v - 1;
        0x55
    };
    let Some(seg) = ENDS.iter().position(|&e| v <= e) else { return (0x7F ^ mask) as u8 };
    let mut code = (seg as i32) << 4;
    code |= if seg < 2 { (v >> 1) & 0xF } else { (v >> seg) & 0xF };
    (code ^ mask) as u8
}

/// A float 80-bit "extended" number, as AIFF keeps its rate.
fn extended(rate: f64) -> [u8; 10] {
    if rate <= 0.0 {
        return [0; 10];
    }
    let exponent = rate.log2().floor() as i32;
    let mantissa = (rate / 2f64.powi(exponent) * 2f64.powi(63)) as u64;
    let e = (exponent + 16_383) as u16;
    let mut out = [0u8; 10];
    out[..2].copy_from_slice(&e.to_be_bytes());
    out[2..].copy_from_slice(&mantissa.to_be_bytes());
    out
}

/// The channels' samples one frame after another, each as the closure writes it.
fn interleave<T: Copy>(chans: &[Vec<T>], mut put: impl FnMut(T)) {
    for i in 0..chans[0].len() {
        for c in chans {
            put(c[i]);
        }
    }
}

/// The depth the samples are quantised at, and the shift that fills the byte a 4-bit sample is kept in.
fn depth(s: &Settings) -> (u8, u32) {
    if s.coding != Coding::Pcm { (16, 0) } else if s.bits == 4 { (4, 4) } else { (s.bits, 0) }
}

pub fn encode(p: &Prepared, s: &Settings) -> Result<(Vec<u8>, Vec<u8>), String> {
    let listen = listening_wav(p, s);
    let rate = p.rate.round() as u32;
    let n = p.channels.len();
    let frames = p.frames();
    let float = s.bits == 32 && s.coding == Coding::Pcm && (s.format != Format::Raw || s.raw_float);
    let (bits, shift) = depth(s);
    let q: Vec<Vec<i32>> = if float { Vec::new() } else { quantise(&p.channels, bits, s.dither).into_iter().map(|c| c.into_iter().map(|v| v << shift).collect()).collect() };
    let container = if bits == 4 { 8 } else { bits };
    let mut data = Vec::new();
    let bytes = match s.format {
        Format::Wav => {
            let (tag, width) = if float {
                interleave(&p.channels, |v| data.extend_from_slice(&v.to_le_bytes()));
                (3u16, 32u16)
            } else {
                match s.coding {
                    Coding::MuLaw => {
                        interleave(&q, |v| data.push(ulaw(v as i16)));
                        (7, 8)
                    }
                    Coding::ALaw => {
                        interleave(&q, |v| data.push(alaw(v as i16)));
                        (6, 8)
                    }
                    Coding::Pcm => {
                        match container {
                            8 => interleave(&q, |v| data.push((v + 128) as u8)),
                            16 => interleave(&q, |v| data.extend_from_slice(&(v as i16).to_le_bytes())),
                            _ => interleave(&q, |v| data.extend_from_slice(&v.to_le_bytes()[..3])),
                        }
                        (1, u16::from(container))
                    }
                }
            };
            let pad = data.len() & 1;
            let mut b = Vec::with_capacity(data.len() + 64);
            b.extend_from_slice(b"RIFF");
            let fact = if tag == 1 { 0 } else { 12 };
            let fmt_len: u32 = if tag == 1 { 16 } else { 18 };
            b.extend_from_slice(&(4 + 8 + fmt_len + fact + 8 + data.len() as u32 + pad as u32).to_le_bytes());
            b.extend_from_slice(b"WAVEfmt ");
            b.extend_from_slice(&fmt_len.to_le_bytes());
            b.extend_from_slice(&tag.to_le_bytes());
            b.extend_from_slice(&(n as u16).to_le_bytes());
            b.extend_from_slice(&rate.to_le_bytes());
            let align = n as u16 * (width / 8);
            b.extend_from_slice(&(rate * u32::from(align)).to_le_bytes());
            b.extend_from_slice(&align.to_le_bytes());
            b.extend_from_slice(&width.to_le_bytes());
            if tag != 1 {
                b.extend_from_slice(&0u16.to_le_bytes());
                b.extend_from_slice(b"fact");
                b.extend_from_slice(&4u32.to_le_bytes());
                b.extend_from_slice(&(frames as u32).to_le_bytes());
            }
            b.extend_from_slice(b"data");
            b.extend_from_slice(&(data.len() as u32).to_le_bytes());
            b.extend(data);
            if pad == 1 {
                b.push(0);
            }
            b
        }
        Format::Aiff => {
            match container {
                8 => interleave(&q, |v| data.push(v as i8 as u8)),
                16 => interleave(&q, |v| data.extend_from_slice(&(v as i16).to_be_bytes())),
                _ => interleave(&q, |v| data.extend_from_slice(&v.to_be_bytes()[1..])),
            }
            let pad = data.len() & 1;
            let mut b = Vec::with_capacity(data.len() + 64);
            b.extend_from_slice(b"FORM");
            b.extend_from_slice(&(4 + 8 + 18 + 8 + 8 + data.len() as u32 + pad as u32).to_be_bytes());
            b.extend_from_slice(b"AIFFCOMM");
            b.extend_from_slice(&18u32.to_be_bytes());
            b.extend_from_slice(&(n as u16).to_be_bytes());
            b.extend_from_slice(&(frames as u32).to_be_bytes());
            b.extend_from_slice(&u16::from(container).to_be_bytes());
            b.extend_from_slice(&extended(p.rate));
            b.extend_from_slice(b"SSND");
            b.extend_from_slice(&(8 + data.len() as u32).to_be_bytes());
            b.extend_from_slice(&[0; 8]);
            b.extend(data);
            if pad == 1 {
                b.push(0);
            }
            b
        }
        Format::Svx => svx(&q[0], rate, s.svx_packed, s.svx_loop),
        Format::Au => {
            let (encoding, width): (u32, u32) = if float {
                interleave(&p.channels, |v| data.extend_from_slice(&v.to_be_bytes()));
                (6, 4)
            } else {
                match s.coding {
                    Coding::MuLaw => {
                        interleave(&q, |v| data.push(ulaw(v as i16)));
                        (1, 1)
                    }
                    Coding::ALaw => {
                        interleave(&q, |v| data.push(alaw(v as i16)));
                        (27, 1)
                    }
                    Coding::Pcm => match container {
                        8 => {
                            interleave(&q, |v| data.push(v as i8 as u8));
                            (2, 1)
                        }
                        16 => {
                            interleave(&q, |v| data.extend_from_slice(&(v as i16).to_be_bytes()));
                            (3, 2)
                        }
                        _ => {
                            interleave(&q, |v| data.extend_from_slice(&v.to_be_bytes()[1..]));
                            (4, 3)
                        }
                    },
                }
            };
            let _ = width;
            let mut b = Vec::with_capacity(data.len() + 32);
            b.extend_from_slice(b".snd");
            b.extend_from_slice(&24u32.to_be_bytes());
            b.extend_from_slice(&(data.len() as u32).to_be_bytes());
            b.extend_from_slice(&encoding.to_be_bytes());
            b.extend_from_slice(&rate.to_be_bytes());
            b.extend_from_slice(&(n as u32).to_be_bytes());
            b.extend(data);
            b
        }
        Format::Voc => {
            let mut b = b"Creative Voice File\x1A".to_vec();
            b.extend_from_slice(&0x1Au16.to_le_bytes());
            b.extend_from_slice(&0x010Au16.to_le_bytes());
            b.extend_from_slice(&0x1129u16.to_le_bytes());
            let block = |b: &mut Vec<u8>, kind: u8, body: &[u8]| {
                b.push(kind);
                b.extend_from_slice(&(body.len() as u32).to_le_bytes()[..3]);
                b.extend_from_slice(body);
            };
            if n == 1 && container == 8 {
                let divisor = (256.0 - 1_000_000.0 / p.rate).round().clamp(0.0, 254.0) as u8;
                let bytes: Vec<u8> = q[0].iter().map(|&v| (v + 128) as u8).collect();
                for part in bytes.chunks(0xFF_FFF0) {
                    let mut body = vec![divisor, 0];
                    body.extend_from_slice(part);
                    block(&mut b, 1, &body);
                }
            } else {
                let mut body = Vec::new();
                body.extend_from_slice(&rate.to_le_bytes());
                body.push(container);
                body.push(n as u8);
                body.extend_from_slice(&(if container == 8 { 0u16 } else { 4u16 }).to_le_bytes());
                body.extend_from_slice(&[0; 4]);
                if container == 8 {
                    interleave(&q, |v| body.push((v + 128) as u8));
                } else {
                    interleave(&q, |v| body.extend_from_slice(&(v as i16).to_le_bytes()));
                }
                block(&mut b, 9, &body);
            }
            b.push(0);
            b
        }
        Format::Avr => {
            let mut b = Vec::with_capacity(128 + frames * n * 2);
            b.extend_from_slice(b"2BIT");
            b.extend_from_slice(b"LIMONITE");
            b.extend_from_slice(&(if n == 2 { 0xFFFFu16 } else { 0 }).to_be_bytes());
            b.extend_from_slice(&u16::from(container).to_be_bytes());
            b.extend_from_slice(&0xFFFFu16.to_be_bytes());
            b.extend_from_slice(&0u16.to_be_bytes());
            b.extend_from_slice(&0xFFFFu16.to_be_bytes());
            b.extend_from_slice(&rate.min(0xFF_FFFF).to_be_bytes());
            b.extend_from_slice(&(frames as u32).to_be_bytes());
            b.extend_from_slice(&0u32.to_be_bytes());
            b.extend_from_slice(&(frames as u32).to_be_bytes());
            b.extend_from_slice(&[0; 6 + 20 + 64]);
            if container == 8 {
                interleave(&q, |v| b.push(v as i8 as u8));
            } else {
                interleave(&q, |v| b.extend_from_slice(&(v as i16).to_be_bytes()));
            }
            b
        }
        Format::Raw => {
            // Raw samples as the code wants them: 4-bit ones a byte each, from 0 to 15 (or -8 to 7).
            let q: Vec<Vec<i32>> = q.into_iter().map(|c| c.into_iter().map(|v| v >> shift).collect()).collect();
            let width = if bits == 4 { 8 } else { bits };
            let offset = if s.raw_signed { 0 } else { 1i64 << (bits - 1) };
            let big = s.raw_big_endian;
            if float {
                interleave(&p.channels, |v| data.extend_from_slice(&if big { v.to_be_bytes() } else { v.to_le_bytes() }));
            } else {
                interleave(&q, |v| {
                    let v = i64::from(v) + offset;
                    match width {
                        8 => data.push(v as u8),
                        16 => data.extend_from_slice(&if big { (v as u16).to_be_bytes() } else { (v as u16).to_le_bytes() }),
                        24 => {
                            let le = (v as u32).to_le_bytes();
                            if big {
                                data.extend_from_slice(&[le[2], le[1], le[0]]);
                            } else {
                                data.extend_from_slice(&le[..3]);
                            }
                        }
                        _ => data.extend_from_slice(&if big { (v as u32).to_be_bytes() } else { (v as u32).to_le_bytes() }),
                    }
                });
            }
            data
        }
        Format::Flac | Format::Mp3 | Format::Vorbis => return Err(String::new()),
    };
    let _ = Channels::Mono;
    Ok((bytes, listen))
}

/// An IFF 8SVX sound of 8-bit samples: one-shot or repeated, plain or Fibonacci-delta packed.
pub fn svx(samples: &[i32], rate: u32, packed: bool, looped: bool) -> Vec<u8> {
    let mut raw: Vec<i8> = samples.iter().map(|&v| v.clamp(-128, 127) as i8).collect();
    let body: Vec<u8> = if packed {
        if raw.len() % 2 == 1 {
            raw.push(*raw.last().unwrap_or(&0));
        }
        fib_pack(&raw)
    } else {
        raw.iter().map(|&v| v as u8).collect()
    };
    let n = raw.len() as u32;
    let (one_shot, repeat) = if looped { (0, n) } else { (n, 0) };
    let mut vhdr = Vec::new();
    vhdr.extend_from_slice(&one_shot.to_be_bytes());
    vhdr.extend_from_slice(&repeat.to_be_bytes());
    vhdr.extend_from_slice(&0u32.to_be_bytes());
    vhdr.extend_from_slice(&(rate.clamp(1, 65_535) as u16).to_be_bytes());
    vhdr.push(1);
    vhdr.push(u8::from(packed));
    vhdr.extend_from_slice(&0x10000u32.to_be_bytes());
    let mut chunks = Vec::new();
    let mut chunk = |id: &[u8], bytes: &[u8]| {
        chunks.extend_from_slice(id);
        chunks.extend_from_slice(&(bytes.len() as u32).to_be_bytes());
        chunks.extend_from_slice(bytes);
        if bytes.len() % 2 == 1 {
            chunks.push(0);
        }
    };
    chunk(b"VHDR", &vhdr);
    chunk(b"ANNO", b"Limoniter");
    chunk(b"BODY", &body);
    let mut out = b"FORM".to_vec();
    out.extend_from_slice(&(chunks.len() as u32 + 4).to_be_bytes());
    out.extend_from_slice(b"8SVX");
    out.extend(chunks);
    out
}

/// Fibonacci-delta packing: a pad byte and the first value, then two 4-bit steps a byte, each the nearest of
/// the table's to where the sample goes.
pub fn fib_pack(raw: &[i8]) -> Vec<u8> {
    const STEPS: [i32; 16] = [-34, -21, -13, -8, -5, -3, -2, -1, 0, 1, 2, 3, 5, 8, 13, 21];
    let mut value = i32::from(raw.first().copied().unwrap_or(0));
    let mut out = vec![0u8, value as i8 as u8];
    let mut nibbles = Vec::with_capacity(raw.len());
    for &t in raw {
        let t = i32::from(t);
        let (mut best, mut best_err) = (8usize, i32::MAX);
        for (i, d) in STEPS.iter().enumerate() {
            let next = value + d;
            if !(-128..=127).contains(&next) {
                continue;
            }
            let err = (next - t).abs();
            if err < best_err {
                best = i;
                best_err = err;
            }
        }
        value += STEPS[best];
        nibbles.push(best as u8);
    }
    for pair in nibbles.chunks(2) {
        out.push(pair[0] << 4 | pair.get(1).copied().unwrap_or(8));
    }
    out
}
