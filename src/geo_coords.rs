//! "Go to coordinates": a place typed in any of the common forms, read offline. Decimal degrees (`52.52, 13.405`,
//! `52.52 13.405`, `13.405, 52.52` when the first is past 90), with N S E W (`52.52N 13.405E`, `N 52.52 E 13.405`),
//! degrees minutes seconds (`52°31'12"N 13°24'18"E`, `52 31 12 N 13 24 18 E`), degrees and decimal minutes, and a
//! box of four numbers (`west, south, east, north`). With no letters to say which is which, latitude comes first
//! unless the first number can only be a longitude.

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Found {
    /// Longitude and latitude.
    Point([f64; 2]),
    /// West, south, east, north.
    Box([f64; 4]),
}

#[derive(Clone, Debug)]
struct Part {
    numbers: Vec<f64>,
    letter: Option<char>,
}

fn value(p: &Part) -> Option<f64> {
    let first = *p.numbers.first()?;
    let negative = first < 0.0 || (first == 0.0 && p.numbers[0].is_sign_negative());
    let mut v = first.abs();
    if let Some(m) = p.numbers.get(1) {
        if !(0.0..60.0).contains(m) || p.numbers.len() > 3 {
            return None;
        }
        v += m / 60.0;
    }
    if let Some(s) = p.numbers.get(2) {
        if !(0.0..60.0).contains(s) {
            return None;
        }
        v += s / 3600.0;
    }
    let south_west = matches!(p.letter, Some('S' | 'W'));
    Some(if negative ^ south_west { -v } else { v })
}

fn tokens(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let flush = |cur: &mut String, out: &mut Vec<String>| {
        if !cur.is_empty() {
            out.push(std::mem::take(cur));
        }
    };
    for c in text.chars() {
        match c {
            '0'..='9' | '.' => cur.push(c),
            '-' | '\u{2212}' => {
                flush(&mut cur, &mut out);
                cur.push('-');
            }
            'N' | 'S' | 'E' | 'W' | 'n' | 's' | 'e' | 'w' => {
                flush(&mut cur, &mut out);
                out.push(c.to_ascii_uppercase().to_string());
            }
            _ => flush(&mut cur, &mut out),
        }
    }
    flush(&mut cur, &mut out);
    out.into_iter().filter(|t| t != "-").collect()
}

fn parts_of(text: &str) -> Option<Vec<Part>> {
    // A comma or semicolon between two coordinates splits them.
    let split: Vec<&str> = text.split([',', ';']).map(str::trim).filter(|s| !s.is_empty()).collect();
    let groups: Vec<String> = if split.len() == 2 { split.iter().map(|s| (*s).to_string()).collect() } else { vec![text.to_string()] };
    let mut parts: Vec<Part> = Vec::new();
    for g in groups {
        let mut cur = Part { numbers: Vec::new(), letter: None };
        let mut pending: Option<char> = None;
        for t in tokens(&g) {
            if let Some(c) = t.chars().next().filter(|c| c.is_ascii_alphabetic()) {
                if cur.numbers.is_empty() {
                    pending = Some(c);
                } else if cur.letter.is_some() {
                    // The coordinate began with its letter, so this one begins the next.
                    parts.push(std::mem::replace(&mut cur, Part { numbers: Vec::new(), letter: None }));
                    pending = Some(c);
                } else {
                    cur.letter = Some(c);
                    parts.push(std::mem::replace(&mut cur, Part { numbers: Vec::new(), letter: None }));
                }
            } else {
                let n: f64 = t.parse().ok()?;
                if cur.numbers.is_empty() && cur.letter.is_none() {
                    cur.letter = pending.take();
                }
                cur.numbers.push(n);
            }
        }
        if !cur.numbers.is_empty() {
            parts.push(cur);
        }
    }
    Some(parts)
}

/// Reads a typed place; None if it isn't one.
pub fn parse(text: &str) -> Option<Found> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    let mut parts = parts_of(text)?;
    // Four plain numbers are a box (west, south, east, north), not two coordinates in degrees and minutes.
    if parts.len() == 1 && parts[0].numbers.len() == 4 && parts[0].letter.is_none() || (parts.len() == 4 && parts.iter().all(|p| p.numbers.len() == 1 && p.letter.is_none())) {
        let n: Vec<f64> = parts.iter().flat_map(|p| p.numbers.clone()).collect();
        let (w, s, e, nn) = (n[0], n[1], n[2], n[3]);
        if w.abs() <= 180.0 && e.abs() <= 180.0 && s.abs() <= 90.0 && nn.abs() <= 90.0 && w <= e && s <= nn {
            return Some(Found::Box([w, s, e, nn]));
        }
        return None;
    }
    // Numbers with no letters and no separator: split them evenly (2: decimal, 4: d m, 6: d m s).
    if parts.len() == 1 {
        let n = parts[0].numbers.clone();
        if n.len() == 2 || n.len() == 4 || n.len() == 6 {
            let h = n.len() / 2;
            parts = vec![Part { numbers: n[..h].to_vec(), letter: None }, Part { numbers: n[h..].to_vec(), letter: None }];
        } else {
            return None;
        }
    }
    if parts.len() != 2 {
        return None;
    }
    let (a, b) = (&parts[0], &parts[1]);
    let is_lat = |c: Option<char>| matches!(c, Some('N' | 'S'));
    let is_lon = |c: Option<char>| matches!(c, Some('E' | 'W'));
    let (lat_part, lon_part) = match (a.letter, b.letter) {
        (x, y) if is_lat(x) && (is_lon(y) || y.is_none()) => (a, b),
        (x, y) if is_lon(x) && (is_lat(y) || y.is_none()) => (b, a),
        (x, y) if x.is_none() && is_lat(y) => (b, a),
        (x, y) if x.is_none() && is_lon(y) => (a, b),
        (None, None) => {
            let first = value(a)?;
            if first.abs() > 90.0 { (b, a) } else { (a, b) }
        }
        _ => return None,
    };
    let (lat, lon) = (value(lat_part)?, value(lon_part)?);
    (lat.abs() <= 90.0 && lon.abs() <= 540.0).then_some(Found::Point([lon, lat]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(text: &str) -> [f64; 2] {
        match parse(text) {
            Some(Found::Point(p)) => p,
            other => panic!("{text}: {other:?}"),
        }
    }

    fn near(a: [f64; 2], b: [f64; 2]) -> bool {
        (a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6
    }

    #[test]
    fn decimal_forms() {
        assert!(near(p("52.52, 13.405"), [13.405, 52.52]));
        assert!(near(p("52.52 13.405"), [13.405, 52.52]));
        assert!(near(p("-33.87, 151.21"), [151.21, -33.87]));
        assert!(near(p("151.21, -33.87"), [151.21, -33.87]), "lon, lat is told by the first being past 90");
        assert!(near(p("  40.7;-74  "), [-74.0, 40.7]));
    }

    #[test]
    fn letters_say_which_is_which() {
        assert!(near(p("52.52N 13.405E"), [13.405, 52.52]));
        assert!(near(p("13.405E 52.52N"), [13.405, 52.52]));
        assert!(near(p("N 52.52 E 13.405"), [13.405, 52.52]));
        assert!(near(p("33.87 S, 151.21 E"), [151.21, -33.87]));
        assert!(near(p("40.7N 74W"), [-74.0, 40.7]));
    }

    #[test]
    fn degrees_minutes_seconds() {
        assert!(near(p("52\u{B0}31'12\"N 13\u{B0}24'18\"E"), [13.405, 52.52]));
        assert!(near(p("52 31 12 N 13 24 18 E"), [13.405, 52.52]));
        assert!(near(p("52\u{B0}31.2'N, 13\u{B0}24.3'E"), [13.405, 52.52]));
        assert!(near(p("33\u{B0}52'12\"S 151\u{B0}12'36\"E"), [151.21, -33.87]));
        assert!(near(p("52 31 12 13 24 18"), [13.405, 52.52]));
    }

    #[test]
    fn boxes_and_nonsense() {
        assert_eq!(parse("-10, -5, 20, 40"), Some(Found::Box([-10.0, -5.0, 20.0, 40.0])));
        assert_eq!(parse("20, 40, -10, -5"), None, "west must not be past east");
        for bad in ["", "hello", "12", "1 2 3", "52 75 12 N 13 E", "N 52 N 13", "100, 100"] {
            assert_eq!(parse(bad), None, "{bad}");
        }
        assert_eq!(parse("95, 10"), Some(Found::Point([95.0, 10.0])), "past 90 first means longitude");
    }
}
