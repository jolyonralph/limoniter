//! The six simple controls: each one number over any sound, for someone who doesn't know FM. Half way leaves the sound
//! as it was made. They're worked into a note's own copy of the settings, so the sound itself isn't changed.

use super::patch::*;

/// How long the bite at a note's start lasts: a third of it's left after this, in seconds.
const BITE_TIME: f32 = 0.07;
/// After this there's none.
pub const BITE_OVER: f32 = 0.6;

/// From -1 to 1, with nothing for as near the middle as a knob of 128 places gets.
fn way(value: f32) -> f32 {
    let x = value * 2.0 - 1.0;
    let past = (x.abs() - 0.02).max(0.0) / 0.98;
    past * x.signum()
}

pub fn used(v: &[f32]) -> bool {
    [BRIGHTNESS, BITE, SIMPLE_ATTACK, SIMPLE_RELEASE, WIDTH, SPACE].iter().any(|c| way(v[*c]) != 0.0)
}

/// Whether the settings change by themselves as a note gets older.
pub fn bites(v: &[f32], age: f32) -> bool {
    way(v[BITE]) != 0.0 && age < BITE_OVER
}

/// How much of the echo there is with this much space.
pub fn echo(echo: f32, space: f32) -> f32 {
    (echo * (1.0 + way(space))).min(1.0)
}

/// Works the six into the settings of a note this old.
pub fn apply(v: &mut [f32], age: f32) {
    let bite = if age < BITE_OVER { way(v[BITE]) * ((-age / BITE_TIME).exp() - (-BITE_OVER / BITE_TIME).exp()) } else { 0.0 };
    brighten(v, way(v[BRIGHTNESS]) + bite * 0.9);

    let attack = way(v[SIMPLE_ATTACK]);
    let release = way(v[SIMPLE_RELEASE]);
    if attack != 0.0 || release != 0.0 {
        let (slower, longer) = ((attack * 6.0).exp2(), (release * 4.0).exp2());
        for which in 0..OPS + 2 {
            let at = |setting| if which < OPS { op_envelope(which, setting) } else if which == OPS { filter_envelope(setting) } else { amp_envelope(setting) };
            // A little is added too, as many times nothing is still nothing.
            v[at(ATTACK)] = v[at(ATTACK)] * slower + (slower - 1.0).max(0.0) * 0.008;
            v[at(RELEASE)] = v[at(RELEASE)] * longer + (longer - 1.0).max(0.0) * 0.1;
            v[at(RATE_1)] = (v[at(RATE_1)] - attack * 45.0).clamp(0.0, 99.0);
            v[at(RATE_4)] = (v[at(RATE_4)] - release * 30.0).clamp(0.0, 99.0);
        }
    }

    let width = way(v[WIDTH]);
    if width > 0.0 {
        v[SPREAD] += (1.0 - v[SPREAD]) * width;
        v[DETUNE] *= 1.0 + width;
        v[CHORUS] += (1.0 - v[CHORUS]) * width * 0.8;
    } else if width < 0.0 {
        // All the way down is all in the middle.
        let left = 1.0 + width;
        v[SPREAD] *= left;
        v[CHORUS] *= left;
        (0..OPS).for_each(|i| v[op(i, PAN)] *= left);
    }

    let space = way(v[SPACE]);
    if space > 0.0 {
        v[REVERB] += (1.0 - v[REVERB]) * space * 0.8;
    } else {
        v[REVERB] *= 1.0 + space;
    }
}

/// More or fewer high harmonics, by whatever the sound makes them with.
fn brighten(v: &mut [f32], by: f32) {
    if by == 0.0 {
        return;
    }
    let (push, back) = ((by * 2.0).exp2(), by.exp2());
    for to in 0..OPS {
        let mut pushed = false;
        for from in 0..OPS {
            let join = &mut v[joins(from, to)];
            pushed |= *join != 0.0;
            // An operator pushing itself soon comes to noise, so that goes by less.
            *join = (*join * if from == to { back } else { push }).clamp(-DEEPEST, DEEPEST);
        }
        if v[op(to, HEARD)] > 0.0 {
            // Where harmonics are operators of their own, as an organ's are, the higher are made louder or quieter.
            if v[op(to, FIXED)] < 0.5 {
                let octaves = v[op(to, RATIO)].log2().clamp(0.0, 4.0);
                v[op(to, LEVEL)] *= (octaves * by).exp2().min(4.0);
            }
            // And one that has none gets some.
            if !pushed && by > 0.0 {
                v[joins(to, to)] = by;
            }
        }
    }
    v[CUTOFF] = (v[CUTOFF] * (by * 3.0).exp2()).clamp(20.0, 20_000.0);
}
