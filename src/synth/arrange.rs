//! The DX7's 32 arrangements of six operators (Yamaha calls them algorithms), to begin a sound from.

use crate::fm::patch::*;

pub struct Arrangement {
    /// Who pushes whom, counting from 1 as Yamaha does. The one that comes round again is last, and may be an
    /// operator into itself.
    pub joins: &'static [(u8, u8)],
    /// The operators that are heard.
    pub heard: &'static [u8],
}

macro_rules! arrangements {
    ($([$($heard:literal)*] $($from:literal > $to:literal)*;)*) => {
        &[$(Arrangement { joins: &[$(($from, $to)),*], heard: &[$($heard),*] }),*]
    };
}

pub static ALL: &[Arrangement; 32] = arrangements! {
    [1 3] 2>1 4>3 5>4 6>5 6>6;
    [1 3] 2>1 4>3 5>4 6>5 2>2;
    [1 4] 2>1 3>2 5>4 6>5 6>6;
    [1 4] 2>1 3>2 5>4 6>5 4>6;
    [1 3 5] 2>1 4>3 6>5 6>6;
    [1 3 5] 2>1 4>3 6>5 5>6;
    [1 3] 2>1 4>3 5>3 6>5 6>6;
    [1 3] 2>1 4>3 5>3 6>5 4>4;
    [1 3] 2>1 4>3 5>3 6>5 2>2;
    [1 4] 2>1 3>2 5>4 6>4 3>3;
    [1 4] 2>1 3>2 5>4 6>4 6>6;
    [1 3] 2>1 4>3 5>3 6>3 2>2;
    [1 3] 2>1 4>3 5>3 6>3 6>6;
    [1 3] 2>1 4>3 5>4 6>4 6>6;
    [1 3] 2>1 4>3 5>4 6>4 2>2;
    [1] 2>1 3>1 5>1 4>3 6>5 6>6;
    [1] 2>1 3>1 5>1 4>3 6>5 2>2;
    [1] 2>1 3>1 4>1 5>4 6>5 3>3;
    [1 4 5] 2>1 3>2 6>4 6>5 6>6;
    [1 2 4] 3>1 3>2 5>4 6>4 3>3;
    [1 2 4 5] 3>1 3>2 6>4 6>5 3>3;
    [1 3 4 5] 2>1 6>3 6>4 6>5 6>6;
    [1 2 4 5] 3>2 6>4 6>5 6>6;
    [1 2 3 4 5] 6>3 6>4 6>5 6>6;
    [1 2 3 4 5] 6>4 6>5 6>6;
    [1 2 4] 3>2 5>4 6>4 6>6;
    [1 2 4] 3>2 5>4 6>4 3>3;
    [1 3 6] 2>1 4>3 5>4 5>5;
    [1 2 3 5] 4>3 6>5 6>6;
    [1 2 3 6] 4>3 5>4 5>5;
    [1 2 3 4 5] 6>5 6>6;
    [1 2 3 4 5 6] 6>6;
};

/// What an operator new to pushing another begins with: enough to hear.
const PUSH: f32 = 1.5;
const ITSELF: f32 = 0.5;

/// Joins a sound's operators this way. Those that were joined so already keep their amounts, and nothing else about
/// them is changed.
pub fn apply(patch: &mut Patch, which: usize) {
    let Some(to) = ALL.get(which) else { return };
    for from in 0..OPS {
        for into in 0..OPS {
            let (place, joined) = (joins(from, into), to.joins.contains(&(from as u8 + 1, into as u8 + 1)));
            let was = patch.get(place);
            patch.set(place, if !joined { 0.0 } else if was != 0.0 { was } else if from == into { ITSELF } else { PUSH });
        }
        let place = op(from, HEARD);
        let was = patch.get(place);
        let heard = to.heard.contains(&(from as u8 + 1));
        patch.set(place, if !heard { 0.0 } else if was > 0.0 { was } else { (2.0 / to.heard.len() as f32).min(1.0) });
        // One that made nothing would be joined to no effect.
        if patch.get(op(from, LEVEL)) == 0.0 {
            patch.set(op(from, LEVEL), 0.8);
        }
    }
}

/// Which arrangement a sound has, if it's one of these.
pub fn of(patch: &Patch) -> Option<usize> {
    ALL.iter().position(|a| {
        (0..OPS).all(|from| {
            (patch.get(op(from, HEARD)) > 0.0) == a.heard.contains(&(from as u8 + 1)) && (0..OPS).all(|to| (patch.get(joins(from, to)) != 0.0) == a.joins.contains(&(from as u8 + 1, to as u8 + 1)))
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_arrangements_are_the_dx7s() {
        // How many of each are heard, from the chart on the DX7's lid.
        let heard = [2, 2, 2, 2, 3, 3, 2, 2, 2, 2, 2, 2, 2, 2, 2, 1, 1, 1, 3, 3, 4, 4, 4, 5, 5, 3, 3, 3, 4, 4, 5, 6];
        for (i, (a, heard)) in ALL.iter().zip(heard).enumerate() {
            assert_eq!(a.heard.len(), heard, "{}", i + 1);
            let (round, others) = a.joins.split_last().unwrap();
            // All but the one that comes round push a lower number, and every operator is heard or pushes another.
            assert!(others.iter().all(|(from, to)| from > to) && round.0 <= round.1, "{}", i + 1);
            for op in 1..=6 {
                assert!(a.heard.contains(&op) != others.iter().any(|(from, _)| *from == op), "{}: {op}", i + 1);
            }
            let mut patch = crate::fm::sounds::patches()[0].clone();
            apply(&mut patch, i);
            assert_eq!(of(&patch), Some(i));
            let before = patch.clone();
            apply(&mut patch, i);
            assert_eq!(patch, before, "{}: done twice it's the same", i + 1);
        }
        // Some pairs differ only in what comes round.
        for (a, b) in [(1, 2), (3, 4), (5, 6), (10, 11), (12, 13), (14, 15), (16, 17), (26, 27)] {
            let all_but_last = |n: usize| ALL[n - 1].joins.split_last().unwrap().1;
            assert_eq!(all_but_last(a), all_but_last(b));
        }
    }
}
