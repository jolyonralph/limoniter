// The mapping of quality to quantiser and the choice of loop filter strength are ported from libwebp
// (https://chromium.googlesource.com/webm/libwebp), so that a quality here means what it means to cwebp. libwebp's
// licence follows.
//
// Copyright (c) 2010, Google Inc. All rights reserved.
//
// Redistribution and use in source and binary forms, with or without modification, are permitted provided that the
// following conditions are met:
//
//   * Redistributions of source code must retain the above copyright notice, this list of conditions and the
//     following disclaimer.
//
//   * Redistributions in binary form must reproduce the above copyright notice, this list of conditions and the
//     following disclaimer in the documentation and/or other materials provided with the distribution.
//
//   * Neither the name of Google nor the names of its contributors may be used to endorse or promote products
//     derived from this software without specific prior written permission.
//
// THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES,
// INCLUDING, BUT NOT LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE
// DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL,
// SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR
// SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF LIABILITY,
// WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE
// USE OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.

//! Lossy WebP, written in Limoniter's own Rust: a VP8 key frame (RFC 6386) in a RIFF file, with the transparency, if
//! there is any, beside it in an ALPH chunk compressed losslessly. `image-webp` reads lossy WebP but only writes
//! lossless, so this is the other half. The steps are in the submodules: `yuv` turns the colours into what VP8 codes,
//! `frame` chooses each macroblock's modes and writes the bitstream, `dsp` does the small blocks, `bool_writer` the
//! entropy coding, and `tables` holds the RFC's fixed tables.

mod bool_writer;
mod dsp;
mod frame;
mod segment;
mod tables;
mod yuv;

#[cfg(test)]
mod tests;

/// How a WebP picture is written: lossless (every pixel comes back) or lossy at a quality from 0 to 100.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Choice {
    pub lossy: bool,
    pub quality: u8,
}

impl Default for Choice {
    fn default() -> Self {
        Choice { lossy: false, quality: DEFAULT_QUALITY }
    }
}

/// The quality offered first, as cwebp's own default is 75 and 80 looks clean on photographs.
pub const DEFAULT_QUALITY: u8 = 80;

/// The widest or tallest picture a VP8 frame can hold.
pub const MOST_SIDE: usize = 16383;

/// The picture (RGBA, row by row) as a WebP file, lossless or lossy as chosen.
pub fn encode_choice(rgba: &[u8], width: usize, height: usize, choice: Choice) -> Result<Vec<u8>, String> {
    if choice.lossy {
        return encode(rgba, width, height, choice.quality);
    }
    let mut out = Vec::new();
    image_webp::WebPEncoder::new(&mut out).encode(rgba, width as u32, height as u32, image_webp::ColorType::Rgba8).map_err(|e| crate::i18n::tf!("The WebP picture couldn't be made: {e}"))?;
    Ok(out)
}

/// How little a quality compresses, from 0 to 1, as cwebp works it out: the file's size goes roughly as the cube of
/// the quantiser, so the quality is taken through a cube root.
fn compression(quality: u8) -> f64 {
    let c = f64::from(quality.min(100)) / 100.0;
    let linear = if c < 0.75 { c * 2.0 / 3.0 } else { 2.0 * c - 1.0 };
    linear.cbrt()
}

/// The quantiser index (0, finest, to 127) for a quality, as cwebp maps it.
pub(super) fn quality_index(quality: u8) -> i32 {
    ((127.0 * (1.0 - compression(quality))) as i32).clamp(0, 127)
}

/// The loop filter's strength for a quantiser: enough to smooth over a step of a quarter of the AC quantiser, as
/// cwebp's default strength (60) does; below 2 it is left off.
fn filter_level(q_index: i32) -> i32 {
    let step = tables::AC_STEP[q_index.clamp(0, 127) as usize] >> 2;
    let level = step * 5 * 60 / 256;
    if level < 2 { 0 } else { level.min(63) }
}

/// How far the busiest and smoothest segments' quantisers move: their exponents in cwebp's formula go from 0.7 to
/// 1.3. cwebp's default moves them about half as far again; this gentler shaping gave the better balance of SSIM
/// (which it raises) against PSNR (which it lowers) on photographs.
const SEGMENT_STRENGTH: f64 = 0.3;

/// The segments for a quality: four when the picture has both smooth and busy parts, each with its quantiser moved
/// from the quality's by how busy it is (as cwebp does, more gently), otherwise one.
fn config(planes: &yuv::Planes, quality: u8) -> frame::Config {
    let q = quality_index(quality);
    match segment::analyse(planes) {
        Some((map, place)) => {
            let c = compression(quality);
            let segments = place
                .iter()
                .map(|&p| {
                    let q = ((127.0 * (1.0 - c.powf(1.0 + SEGMENT_STRENGTH * f64::from(p)))) as i32).clamp(0, 127);
                    frame::Segment::new(q, filter_level(q))
                })
                .collect();
            frame::Config { segments, segment_map: map, allow_i4: true }
        }
        None => frame::Config { segments: vec![frame::Segment::new(q, filter_level(q))], segment_map: Vec::new(), allow_i4: true },
    }
}

/// The picture (RGBA, row by row) as a lossy WebP file at a quality from 0 to 100.
pub fn encode(rgba: &[u8], width: usize, height: usize, quality: u8) -> Result<Vec<u8>, String> {
    if width == 0 || height == 0 || rgba.len() != width * height * 4 {
        return Err(crate::i18n::tr("There is no picture to write.").to_string());
    }
    if width > MOST_SIDE || height > MOST_SIDE {
        return Err(crate::i18n::tf!("A lossy WebP picture can be at most {MOST_SIDE} pixels wide and tall."));
    }
    let planes = yuv::from_rgba(rgba, width, height);
    let mut cfg = config(&planes, quality);
    let vp8 = match frame::encode(&planes, width, height, &cfg) {
        Some(f) => f,
        None => {
            // The modes of a very large picture can be too many for the first partition: whole-block modes take fewer.
            cfg.allow_i4 = false;
            frame::encode(&planes, width, height, &cfg).ok_or_else(|| crate::i18n::tr("This picture is too big to write as a lossy WebP.").to_string())?
        }
    };
    let mut chunks: Vec<(&[u8; 4], Vec<u8>)> = Vec::new();
    if rgba.as_chunks::<4>().0.iter().any(|p| p[3] != 255) {
        let mut vp8x = vec![0x10, 0, 0, 0]; // the picture has alpha
        vp8x.extend_from_slice(&((width - 1) as u32).to_le_bytes()[..3]);
        vp8x.extend_from_slice(&((height - 1) as u32).to_le_bytes()[..3]);
        chunks.push((b"VP8X", vp8x));
        chunks.push((b"ALPH", alpha_chunk(rgba, width, height)));
    }
    chunks.push((b"VP8 ", vp8));
    Ok(riff(&chunks))
}

/// The ALPH chunk: the alpha as a lossless WebP stream whose size is the picture's (the lossless writer's stream
/// without its five-byte header, which is what the format asks for), or stored as it is if that came out no smaller.
fn alpha_chunk(rgba: &[u8], width: usize, height: usize) -> Vec<u8> {
    let alpha: Vec<u8> = rgba.as_chunks::<4>().0.iter().map(|p| p[3]).collect();
    let mut file = Vec::new();
    if image_webp::WebPEncoder::new(&mut file).encode(&alpha, width as u32, height as u32, image_webp::ColorType::L8).is_ok()
        && let Some(stream) = vp8l_stream(&file)
        && stream.len() > 5
        && stream.len() - 5 < alpha.len()
    {
        // No filtering, no pre-processing, compressed losslessly.
        let mut out = vec![1u8];
        out.extend_from_slice(&stream[5..]);
        return out;
    }
    let mut out = vec![0u8];
    out.extend_from_slice(&alpha);
    out
}

/// The VP8L chunk's contents in a simple lossless WebP file.
fn vp8l_stream(file: &[u8]) -> Option<&[u8]> {
    if file.len() < 20 || &file[12..16] != b"VP8L" {
        return None;
    }
    let len = u32::from_le_bytes(file[16..20].try_into().ok()?) as usize;
    file.get(20..20 + len)
}

/// A RIFF WEBP file of the chunks, each padded to an even length.
fn riff(chunks: &[(&[u8; 4], Vec<u8>)]) -> Vec<u8> {
    let body: usize = chunks.iter().map(|(_, d)| 8 + d.len() + d.len() % 2).sum();
    let mut out = Vec::with_capacity(12 + body);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&((4 + body) as u32).to_le_bytes());
    out.extend_from_slice(b"WEBP");
    for (name, data) in chunks {
        out.extend_from_slice(*name);
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(data);
        if data.len() % 2 == 1 {
            out.push(0);
        }
    }
    out
}
