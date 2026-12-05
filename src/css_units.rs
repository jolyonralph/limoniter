//! CSS lengths: a value in one unit worked out in all the others, given the root and parent font sizes and a viewport.
//! Absolute units are CSS's own (96 pixels to the inch); `ch` and `ex` are approximate (half an em, as most fonts have
//! them). No window here: `web_tools_ui` draws it.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    Px,
    Rem,
    Em,
    Pt,
    Pc,
    In,
    Cm,
    Mm,
    Percent,
    Vw,
    Vh,
    Vmin,
    Vmax,
    Ch,
    Ex,
}

impl Unit {
    pub const ALL: [Unit; 15] = [Unit::Px, Unit::Rem, Unit::Em, Unit::Pt, Unit::Pc, Unit::In, Unit::Cm, Unit::Mm, Unit::Percent, Unit::Vw, Unit::Vh, Unit::Vmin, Unit::Vmax, Unit::Ch, Unit::Ex];

    pub fn word(self) -> &'static str {
        match self {
            Unit::Px => "px",
            Unit::Rem => "rem",
            Unit::Em => "em",
            Unit::Pt => "pt",
            Unit::Pc => "pc",
            Unit::In => "in",
            Unit::Cm => "cm",
            Unit::Mm => "mm",
            Unit::Percent => "%",
            Unit::Vw => "vw",
            Unit::Vh => "vh",
            Unit::Vmin => "vmin",
            Unit::Vmax => "vmax",
            Unit::Ch => "ch",
            Unit::Ex => "ex",
        }
    }

    pub fn from_word(word: &str) -> Option<Unit> {
        let word = word.to_ascii_lowercase();
        Unit::ALL.into_iter().find(|u| u.word() == word)
    }

    /// Whether the result is only approximate.
    pub fn approximate(self) -> bool {
        matches!(self, Unit::Ch | Unit::Ex)
    }
}

/// What the relative units are relative to, in pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Context {
    pub root: f64,
    pub parent: f64,
    pub width: f64,
    pub height: f64,
}

impl Default for Context {
    fn default() -> Context {
        Context { root: 16.0, parent: 16.0, width: 1440.0, height: 900.0 }
    }
}

impl Context {
    /// How many pixels one of a unit is.
    fn pixels_per(self, unit: Unit) -> f64 {
        match unit {
            Unit::Px => 1.0,
            Unit::Rem => self.root,
            Unit::Em => self.parent,
            Unit::Pt => 96.0 / 72.0,
            Unit::Pc => 16.0,
            Unit::In => 96.0,
            Unit::Cm => 96.0 / 2.54,
            Unit::Mm => 96.0 / 25.4,
            Unit::Percent => self.parent / 100.0,
            Unit::Vw => self.width / 100.0,
            Unit::Vh => self.height / 100.0,
            Unit::Vmin => self.width.min(self.height) / 100.0,
            Unit::Vmax => self.width.max(self.height) / 100.0,
            Unit::Ch | Unit::Ex => self.parent / 2.0,
        }
    }

    pub fn px_of(self, value: f64, unit: Unit) -> f64 {
        value * self.pixels_per(unit)
    }

    pub fn px_in(self, px: f64, unit: Unit) -> f64 {
        let per = self.pixels_per(unit);
        if per == 0.0 { 0.0 } else { px / per }
    }

    /// The value in every unit.
    pub fn all(self, value: f64, unit: Unit) -> Vec<(Unit, f64)> {
        let px = self.px_of(value, unit);
        Unit::ALL.into_iter().map(|u| (u, self.px_in(px, u))).collect()
    }
}

/// A number written plainly: at most four decimals, no trailing zeros.
pub fn show(v: f64) -> String {
    let s = format!("{:.4}", (v * 10000.0).round() / 10000.0);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" || s.is_empty() { "0".into() } else { s.to_string() }
}

pub fn write(value: f64, unit: Unit) -> String {
    format!("{}{}", show(value), unit.word())
}

/// Reads `12px`, `1.5 rem`, `-.5em`, `50%`; a bare number is pixels.
pub fn parse(text: &str) -> Option<(f64, Unit)> {
    let text = text.trim();
    let end = text.find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | '-' | '+'))).unwrap_or(text.len());
    let mut end = end;
    while end > 0 && text[..end].parse::<f64>().is_err() {
        end -= 1;
    }
    if end == 0 {
        return None;
    }
    let value: f64 = text[..end].parse().ok()?;
    let rest = text[end..].trim();
    if rest.is_empty() { Some((value, Unit::Px)) } else { Unit::from_word(rest).map(|u| (value, u)) }
}

/// A length in a line of text around a caret (by character): where it is (character from, to), its value and unit.
pub fn value_at(line: &str, caret: usize) -> Option<(usize, usize, f64, Unit)> {
    let chars: Vec<char> = line.chars().collect();
    let number = |c: char| c.is_ascii_digit() || matches!(c, '.' | '-' | '+');
    let mut i = 0;
    while i < chars.len() {
        if number(chars[i]) {
            let from = i;
            while i < chars.len() && number(chars[i]) {
                i += 1;
            }
            let digits_end = i;
            while i < chars.len() && (chars[i].is_ascii_alphabetic() || chars[i] == '%') {
                i += 1;
            }
            let text: String = chars[from..i].iter().collect();
            if caret >= from && caret <= i
                && chars[from..digits_end].iter().any(char::is_ascii_digit)
                && let Some((v, u)) = parse(&text)
                && text.chars().any(|c| !c.is_ascii_digit() && !matches!(c, '.' | '-' | '+'))
            {
                return Some((from, i, v, u));
            }
        } else {
            i += 1;
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_absolute_units_agree_with_css() {
        let c = Context::default();
        let px = |v, u| c.px_of(v, u);
        assert!((px(1.0, Unit::In) - 96.0).abs() < 1e-9);
        assert!((px(72.0, Unit::Pt) - 96.0).abs() < 1e-9);
        assert!((px(6.0, Unit::Pc) - 96.0).abs() < 1e-9);
        assert!((px(2.54, Unit::Cm) - 96.0).abs() < 1e-9);
        assert!((px(25.4, Unit::Mm) - 96.0).abs() < 1e-9);
    }

    #[test]
    fn the_relative_units_follow_their_context() {
        let c = Context { root: 10.0, parent: 20.0, width: 1000.0, height: 500.0 };
        assert_eq!(c.px_of(2.0, Unit::Rem), 20.0);
        assert_eq!(c.px_of(2.0, Unit::Em), 40.0);
        assert_eq!(c.px_of(50.0, Unit::Percent), 10.0);
        assert_eq!(c.px_of(10.0, Unit::Vw), 100.0);
        assert_eq!(c.px_of(10.0, Unit::Vmin), 50.0);
        assert_eq!(c.px_of(10.0, Unit::Vmax), 100.0);
        assert_eq!(c.px_in(40.0, Unit::Em), 2.0);
        let all = c.all(1.0, Unit::Rem);
        assert_eq!(all.len(), 15);
        assert_eq!(all[0], (Unit::Px, 10.0));
    }

    #[test]
    fn values_are_read_with_or_without_a_unit() {
        assert_eq!(parse("1.5rem"), Some((1.5, Unit::Rem)));
        assert_eq!(parse("1em"), Some((1.0, Unit::Em)));
        assert_eq!(parse(" -.5 em"), Some((-0.5, Unit::Em)));
        assert_eq!(parse("50%"), Some((50.0, Unit::Percent)));
        assert_eq!(parse("12"), Some((12.0, Unit::Px)));
        assert_eq!(parse("12furlongs"), None);
        assert_eq!(parse("rem"), None);
    }

    #[test]
    fn the_value_at_the_caret_is_found() {
        let line = "  margin: 0 12px 1.5rem;";
        assert_eq!(value_at(line, 13), Some((12, 16, 12.0, Unit::Px)));
        assert_eq!(value_at(line, 19), Some((17, 23, 1.5, Unit::Rem)));
        assert_eq!(value_at(line, 2), None);
        assert_eq!(show(0.333_333), "0.3333");
        assert_eq!(write(16.0, Unit::Px), "16px");
    }
}
