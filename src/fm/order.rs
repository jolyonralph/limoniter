//! The order to work the operators out in. One that pushes another goes first, so the other has it at once; where
//! they push each other round in a ring, somebody has to wait for a sample, and it's whoever is pushed the least.

use super::patch::OPS;

/// A run of operators that can't be worked out one after another but only sample by sample.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Group {
    pub from: u8,
    pub to: u8,
    pub ring: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Order {
    /// Which joins there are, a bit for each, and which operators are heard: what the rest was worked out for.
    pub mask: u64,
    /// The operators, first to last, and where each is in that.
    pub ops: [u8; OPS],
    pub place: [u8; OPS],
    pub groups: [Group; OPS],
    pub count: u8,
    /// The operators that are heard, themselves or in others.
    pub needed: u8,
}

pub fn joined(mask: u64, from: usize, to: usize) -> bool {
    mask & 1 << (from * OPS + to) != 0
}

pub fn heard(mask: u64, op: usize) -> bool {
    mask & 1 << (OPS * OPS + op) != 0
}

impl Order {
    /// `weight` is how much each join matters now, by its place in the matrix.
    pub fn new(mask: u64, weight: &[f32]) -> Order {
        // The least that can be made to wait for every set of operators already placed, and who was placed last.
        let mut best = [(f32::INFINITY, 0u8); 1 << OPS];
        best[0].0 = 0.0;
        for set in 0..1usize << OPS {
            for next in (0..OPS).rev().filter(|n| set & 1 << n == 0) {
                let waits: f32 = (0..OPS).filter(|i| *i != next && set & 1 << i == 0 && joined(mask, *i, next)).map(|i| weight[i * OPS + next].abs() + 1e-3).sum();
                let (cost, to) = (best[set].0 + waits, set | 1 << next);
                if cost < best[to].0 {
                    best[to] = (cost, next as u8);
                }
            }
        }
        let mut order = Order { mask, ..Order::default() };
        let mut set = (1usize << OPS) - 1;
        for at in (0..OPS).rev() {
            let last = best[set].1;
            (order.ops[at], order.place[usize::from(last)]) = (last, at as u8);
            set &= !(1 << last);
        }
        let mut at = 0;
        while at < OPS {
            // As far as the last operator that pushes back to one in the group.
            let (from, mut to, mut ring) = (at, at, false);
            while at <= to {
                for (later, op) in order.ops.iter().enumerate().skip(at) {
                    if joined(mask, (*op).into(), order.ops[at].into()) {
                        (to, ring) = (to.max(later), true);
                    }
                }
                at += 1;
            }
            order.groups[usize::from(order.count)] = Group { from: from as u8, to: to as u8, ring };
            order.count += 1;
        }
        for op in (0..OPS).filter(|op| heard(mask, *op)) {
            order.needed |= 1 << op;
        }
        loop {
            let more = (0..OPS).filter(|from| (0..OPS).any(|to| order.needed & 1 << to != 0 && joined(mask, *from, to))).fold(order.needed, |n, from| n | 1 << from);
            if more == order.needed {
                return order;
            }
            order.needed = more;
        }
    }
}
