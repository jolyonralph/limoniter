//! Dither painting: a small pattern of set and clear bits, fixed to the page, that says which of two colours each pixel
//! of a stroke takes. Where the pattern's bit is set a pixel gets the foreground colour; where it isn't, the background
//! colour (or nothing, when the gaps are to be left). Because the pattern belongs to the page and not to the stroke,
//! two strokes side by side join up without a seam. There is no screen here; the editor applies it to what it paints.

/// The biggest side of a pattern of the person's own.
pub const MOST_SIDE: usize = 16;

/// A pattern of bits repeated over the page, row by row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pattern {
    pub width: usize,
    pub height: usize,
    pub bits: Vec<bool>,
}

impl Pattern {
    pub fn blank(width: usize, height: usize) -> Pattern {
        let (width, height) = (width.clamp(1, MOST_SIDE), height.clamp(1, MOST_SIDE));
        Pattern { width, height, bits: vec![false; width * height] }
    }

    /// Whether the bit under page pixel (`x`, `y`) is set.
    pub fn at(&self, x: i32, y: i32) -> bool {
        let (px, py) = (x.rem_euclid(self.width as i32) as usize, y.rem_euclid(self.height as i32) as usize);
        self.bits[py * self.width + px]
    }

    pub fn toggle(&mut self, x: usize, y: usize) {
        if x < self.width && y < self.height {
            let i = y * self.width + x;
            self.bits[i] = !self.bits[i];
        }
    }

    /// Changes the size, keeping what fits.
    pub fn resized(&self, width: usize, height: usize) -> Pattern {
        let mut p = Pattern::blank(width, height);
        for y in 0..p.height.min(self.height) {
            for x in 0..p.width.min(self.width) {
                p.bits[y * p.width + x] = self.bits[y * self.width + x];
            }
        }
        p
    }

    /// How many of its bits are set, out of how many.
    pub fn coverage(&self) -> (usize, usize) {
        (self.bits.iter().filter(|&&b| b).count(), self.bits.len())
    }

    fn from_fn(width: usize, height: usize, f: impl Fn(usize, usize) -> bool) -> Pattern {
        let mut p = Pattern::blank(width, height);
        for y in 0..height {
            for x in 0..width {
                p.bits[y * width + x] = f(x, y);
            }
        }
        p
    }

    /// The pattern as text for the settings: its size, then its rows as 0s and 1s.
    pub fn to_text(&self) -> String {
        let rows: Vec<String> = self.bits.chunks(self.width).map(|r| r.iter().map(|&b| if b { '1' } else { '0' }).collect()).collect();
        format!("{}x{}:{}", self.width, self.height, rows.join("/"))
    }

    pub fn from_text(text: &str) -> Option<Pattern> {
        let (size, rows) = text.split_once(':')?;
        let (w, h) = size.split_once('x')?;
        let (w, h): (usize, usize) = (w.parse().ok()?, h.parse().ok()?);
        if !(1..=MOST_SIDE).contains(&w) || !(1..=MOST_SIDE).contains(&h) {
            return None;
        }
        let rows: Vec<&str> = rows.split('/').collect();
        if rows.len() != h || rows.iter().any(|r| r.len() != w || r.chars().any(|c| c != '0' && c != '1')) {
            return None;
        }
        Some(Pattern { width: w, height: h, bits: rows.iter().flat_map(|r| r.chars().map(|c| c == '1')).collect() })
    }
}

/// The Bayer matrix of side `n` (2, 4 or 8): each place holds its rank, 0 to n*n - 1, so that the places below a level
/// are spread as evenly as can be.
fn bayer_matrix(n: usize) -> Vec<usize> {
    let mut m = vec![0usize];
    let mut side = 1;
    while side < n {
        let next = side * 2;
        let mut big = vec![0usize; next * next];
        for y in 0..side {
            for x in 0..side {
                let v = m[y * side + x] * 4;
                big[y * next + x] = v;
                big[y * next + x + side] = v + 2;
                big[(y + side) * next + x] = v + 3;
                big[(y + side) * next + x + side] = v + 1;
            }
        }
        m = big;
        side = next;
    }
    m
}

/// A Bayer pattern of side `n` with this many of its n*n places set, 0 to n*n.
pub fn bayer(n: usize, level: usize) -> Pattern {
    let m = bayer_matrix(n);
    Pattern::from_fn(n, n, |x, y| m[y * n + x] < level)
}

/// The patterns to choose from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    /// Bayer 2x2, 4x4 or 8x8 (the side) with this many places set.
    Bayer(u8, u8),
    Lines,
    Columns,
    Diagonals,
    Checks,
    Crosses,
    /// The person's own.
    Custom,
}

impl Choice {
    /// The patterns that are one click each (the Bayer ones have a level to choose besides).
    pub const KINDS: [Choice; 8] = [Choice::Bayer(2, 2), Choice::Bayer(4, 8), Choice::Bayer(8, 32), Choice::Lines, Choice::Columns, Choice::Diagonals, Choice::Checks, Choice::Crosses];

    pub fn name(self) -> &'static str {
        match self {
            Choice::Bayer(2, _) => "Bayer 2x2",
            Choice::Bayer(4, _) => "Bayer 4x4",
            Choice::Bayer(_, _) => "Bayer 8x8",
            Choice::Lines => "Lines",
            Choice::Columns => "Columns",
            Choice::Diagonals => "Diagonals",
            Choice::Checks => "Checks",
            Choice::Crosses => "Crosses",
            Choice::Custom => "Your own",
        }
    }

    /// How many levels a Bayer pattern has besides none and all (3, 15 or 63); 0 for the others.
    pub fn levels(self) -> usize {
        match self {
            Choice::Bayer(n, _) => usize::from(n) * usize::from(n) - 1,
            _ => 0,
        }
    }

    fn code(self) -> String {
        match self {
            Choice::Bayer(n, l) => format!("bayer{n}-{l}"),
            Choice::Lines => "lines".into(),
            Choice::Columns => "columns".into(),
            Choice::Diagonals => "diagonals".into(),
            Choice::Checks => "checks".into(),
            Choice::Crosses => "crosses".into(),
            Choice::Custom => "custom".into(),
        }
    }

    fn from_code(code: &str) -> Option<Choice> {
        if let Some(rest) = code.strip_prefix("bayer") {
            let (n, l) = rest.split_once('-')?;
            let n: u8 = n.parse().ok().filter(|n| matches!(n, 2 | 4 | 8))?;
            let l: u8 = l.parse().ok().filter(|&l| usize::from(l) <= usize::from(n) * usize::from(n))?;
            return Some(Choice::Bayer(n, l));
        }
        Some(match code {
            "lines" => Choice::Lines,
            "columns" => Choice::Columns,
            "diagonals" => Choice::Diagonals,
            "checks" => Choice::Checks,
            "crosses" => Choice::Crosses,
            "custom" => Choice::Custom,
            _ => return None,
        })
    }
}

/// How the dither is set up: whether it's on, which pattern, and what the gaps do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dither {
    pub on: bool,
    /// Swaps which bits take the foreground.
    pub invert: bool,
    /// Where the pattern's bit isn't set, nothing is painted (rather than the background colour).
    pub leave_gaps: bool,
    pub choice: Choice,
    pub custom: Pattern,
    /// Fill Type, Dithered: a fill mixes the two colours at `mix` sixteenths of the foreground, whatever is on.
    pub fill_mixed: bool,
    pub mix: u8,
}

impl Default for Dither {
    fn default() -> Self {
        Dither { on: false, invert: false, leave_gaps: false, choice: Choice::Checks, custom: Pattern::from_fn(4, 4, |x, y| (x + y) % 2 == 0 && x < 2), fill_mixed: false, mix: 8 }
    }
}

impl Dither {
    /// The pattern as chosen.
    pub fn pattern(&self) -> Pattern {
        match self.choice {
            Choice::Bayer(n, l) => bayer(usize::from(n), usize::from(l)),
            Choice::Lines => Pattern::from_fn(2, 2, |_, y| y == 0),
            Choice::Columns => Pattern::from_fn(2, 2, |x, _| x == 0),
            Choice::Diagonals => Pattern::from_fn(4, 4, |x, y| (x + y) % 4 == 0),
            Choice::Checks => Pattern::from_fn(2, 2, |x, y| (x + y) % 2 == 0),
            Choice::Crosses => Pattern::from_fn(4, 4, |x, y| (x + y) % 4 == 0 || (x + 4 - y) % 4 == 0),
            Choice::Custom => self.custom.clone(),
        }
    }

    /// The pattern a fill takes: the mix of two colours at the chosen level when Fill Type says so, else the one painted
    /// with (when it's on).
    pub fn for_fill(&self) -> Option<Pattern> {
        if self.fill_mixed {
            return Some(bayer(4, usize::from(self.mix.min(16))));
        }
        self.on.then(|| self.pattern())
    }

    pub fn for_paint(&self) -> Option<Pattern> {
        self.on.then(|| self.pattern())
    }

    /// Whether a pixel takes the foreground, given the pattern.
    pub fn takes_foreground(&self, p: &Pattern, x: i32, y: i32) -> bool {
        p.at(x, y) != self.invert
    }

    pub fn to_settings(&self) -> String {
        format!("paint_dither={}|{}|{}|{}|{}|{}\npaint_dither_custom={}\n", u8::from(self.on), u8::from(self.invert), u8::from(self.leave_gaps), self.choice.code(), self.mix, u8::from(self.fill_mixed), self.custom.to_text())
    }

    pub fn from_settings(settings: &str, list: impl Fn(&str, &str) -> Option<String>) -> Dither {
        let mut d = Dither::default();
        if let Some(line) = list(settings, "paint_dither") {
            let f: Vec<&str> = line.split('|').collect();
            if f.len() == 6 {
                d.on = f[0] == "1";
                d.invert = f[1] == "1";
                d.leave_gaps = f[2] == "1";
                d.choice = Choice::from_code(f[3]).unwrap_or(d.choice);
                d.mix = f[4].parse().ok().filter(|m| *m <= 16).unwrap_or(d.mix);
                d.fill_mixed = f[5] == "1";
            }
        }
        if let Some(p) = list(settings, "paint_dither_custom").and_then(|t| Pattern::from_text(&t)) {
            d.custom = p;
        }
        d
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bayer_levels_have_the_coverage_they_say() {
        for (n, side) in [(2usize, 2usize), (4, 4), (8, 8)] {
            for level in 0..=n * n {
                assert_eq!(bayer(side, level).coverage(), (level, n * n), "{n}x{n} at {level}");
            }
        }
    }

    #[test]
    fn a_bayer_matrix_holds_every_rank_once() {
        let mut m = bayer_matrix(8);
        m.sort();
        assert_eq!(m, (0..64).collect::<Vec<_>>());
    }

    #[test]
    fn the_checks_alternate_and_the_pattern_repeats_over_the_page_even_left_of_it() {
        let d = Dither { choice: Choice::Checks, ..Dither::default() };
        let p = d.pattern();
        assert!(p.at(0, 0) && !p.at(1, 0) && !p.at(0, 1) && p.at(1, 1));
        assert!(p.at(-2, 0) && !p.at(-1, 0));
    }

    #[test]
    fn settings_round_trip_with_a_pattern_of_the_persons_own() {
        let mut d = Dither { on: true, invert: true, leave_gaps: true, choice: Choice::Custom, fill_mixed: true, mix: 5, ..Dither::default() };
        d.custom = Pattern::blank(3, 2);
        d.custom.toggle(1, 1);
        let text = d.to_settings();
        let get = |settings: &str, name: &str| settings.lines().find_map(|l| l.split_once('=').filter(|(k, _)| *k == name).map(|(_, v)| v.to_string()));
        assert_eq!(Dither::from_settings(&text, get), d);
    }

    #[test]
    fn bad_settings_fall_back() {
        let get = |_: &str, name: &str| Some(if name == "paint_dither" { "1|0|0|nonsense|99|0".to_string() } else { "40x1:1".to_string() });
        let d = Dither::from_settings("", get);
        assert_eq!(d.choice, Dither::default().choice);
        assert_eq!(d.custom, Dither::default().custom);
    }

    #[test]
    fn every_built_in_pattern_is_neither_empty_nor_full() {
        for c in Choice::KINDS {
            let (set, all) = Dither { choice: c, ..Dither::default() }.pattern().coverage();
            assert!(set > 0 && set < all, "{}", c.name());
        }
    }
}
