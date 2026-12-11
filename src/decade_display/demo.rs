//! A made-up piece of music for pictures of the looks, so they can be taken with no sound device and no file: ten
//! seconds of stereo with a kick drum in the middle, hi-hats to the right, a chord pad to the left and a bleeping
//! lead that moves between them, carrying a title, an artist and a cover picture made here too.

/// The sound's rate.
pub const RATE: u32 = 44_100;

/// The music as a WAV file, with its cover in the tags.
pub fn sound() -> Vec<u8> {
    sound_lasting(10.0)
}

/// The same, `seconds` long (for a picture of the tape deck winding, which needs more tape).
pub fn sound_lasting(seconds: f32) -> Vec<u8> {
    let wav = crate::music_export::wav(&frames(seconds), RATE);
    let Some(picture) = crate::picture_resize::png_bytes(64, 64, &cover()).ok().and_then(|png| crate::sound_tags::Picture::from_bytes(3, png)) else { return wav };
    let mut tags = crate::sound_tags::Tags::empty(crate::sound_tags::Container::Wav);
    tags.set(crate::sound_tags::Std::Title, "Decades");
    tags.set(crate::sound_tags::Std::Artist, "The Made-Up Band");
    tags.pictures.push(picture);
    crate::sound_tags::write(&wav, &tags).unwrap_or(wav)
}

/// The same music with no cover, for the looks as they are without one.
pub fn sound_without_cover() -> Vec<u8> {
    crate::music_export::wav(&frames(10.0), RATE)
}

/// The music, left and right interleaved.
fn frames(seconds: f32) -> Vec<f32> {
    let tau = std::f32::consts::TAU;
    let count = (RATE as f32 * seconds) as usize;
    let mut noise = 0x2545_F491_u32;
    let mut out = Vec::with_capacity(count * 2);
    let chords = [[220.0, 261.63, 329.63], [174.61, 220.0, 261.63], [196.0, 246.94, 293.66], [164.81, 207.65, 246.94]];
    let lead = [659.26, 783.99, 880.0, 783.99, 659.26, 587.33, 523.25, 587.33];
    for i in 0..count {
        let t = i as f32 / RATE as f32;
        let beat = t % 0.5;
        // The kick: a falling sine, in the middle.
        let kick = (tau * (50.0 * beat + 140.0 * (1.0 - (-beat * 18.0).exp()) / 18.0)).sin() * (-beat * 9.0).exp() * 0.55;
        // The hi-hats: short bursts of noise every quarter beat, to the right.
        noise ^= noise << 13;
        noise ^= noise >> 17;
        noise ^= noise << 5;
        let hiss = (noise as f32 / u32::MAX as f32) * 2.0 - 1.0;
        let hat = hiss * (-(t % 0.125) * 60.0).exp() * 0.22;
        // The pad: a chord a bar, mostly on the left.
        let chord = chords[(t / 2.0) as usize % chords.len()];
        let pad: f32 = chord.iter().map(|f| (tau * f * t).sin()).sum::<f32>() * 0.07 * (0.8 + 0.2 * (tau * 0.5 * t).sin());
        // The lead: square-ish bleeps that wander from side to side.
        let note = lead[(t / 0.25) as usize % lead.len()];
        let bleep = (tau * note * t).sin().signum() * 0.08 * (-(t % 0.25) * 6.0).exp();
        let pan = 0.5 + 0.45 * (tau * 0.2 * t).sin();
        out.push(kick + pad * 1.4 + bleep * (1.0 - pan) + hat * 0.25);
        out.push(kick + pad * 0.5 + bleep * pan + hat);
    }
    out
}

/// The cover: a sunset of orange into magenta into deep blue, with a pale sun low in it.
fn cover() -> Vec<u8> {
    let mut rgba = Vec::with_capacity(64 * 64 * 4);
    for y in 0..64 {
        for x in 0..64 {
            let t = y as f32 / 63.0;
            let sky = |a: [f32; 3], b: [f32; 3], k: f32| [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k, a[2] + (b[2] - a[2]) * k];
            let mut c = if t < 0.5 { sky([30.0, 30.0, 110.0], [200.0, 60.0, 140.0], t / 0.5) } else { sky([200.0, 60.0, 140.0], [250.0, 160.0, 60.0], (t - 0.5) / 0.5) };
            let d = ((x as f32 - 40.0).powi(2) + (y as f32 - 44.0).powi(2)).sqrt();
            if d < 10.0 {
                c = [255.0, 230.0, 170.0];
            }
            rgba.extend([c[0] as u8, c[1] as u8, c[2] as u8, 255]);
        }
    }
    rgba
}
