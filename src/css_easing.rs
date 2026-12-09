//! Easing curves as CSS has them: `cubic-bezier()`, `steps()` and `linear()`, worked out at a time, written as
//! `transition-timing-function`, as `@keyframes`, and as a table of numbers. No window here: `web_tools_ui` draws it.

/// A cubic Bézier from (0,0) to (1,1) with two handles. The x of each handle stays in 0 to 1, as CSS wants.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bezier {
    pub x1: f64,
    pub y1: f64,
    pub x2: f64,
    pub y2: f64,
}

impl Bezier {
    pub const fn new(x1: f64, y1: f64, x2: f64, y2: f64) -> Bezier {
        Bezier { x1, y1, x2, y2 }
    }

    fn coordinate(a: f64, b: f64, s: f64) -> f64 {
        let u = 1.0 - s;
        3.0 * u * u * s * a + 3.0 * u * s * s * b + s * s * s
    }

    /// The progress at a time (0 to 1): finds the curve's parameter whose x is the time, then gives its y.
    pub fn at(&self, t: f64) -> f64 {
        let t = t.clamp(0.0, 1.0);
        if t == 0.0 || t == 1.0 {
            return t;
        }
        let (mut lo, mut hi) = (0.0_f64, 1.0_f64);
        let mut s = t;
        for _ in 0..60 {
            let x = Self::coordinate(self.x1, self.x2, s);
            if (x - t).abs() < 1e-9 {
                break;
            }
            if x < t {
                lo = s;
            } else {
                hi = s;
            }
            s = (lo + hi) / 2.0;
        }
        Self::coordinate(self.y1, self.y2, s)
    }

    pub fn clamped(self) -> Bezier {
        Bezier { x1: self.x1.clamp(0.0, 1.0), y1: self.y1.clamp(-0.8, 1.8), x2: self.x2.clamp(0.0, 1.0), y2: self.y2.clamp(-0.8, 1.8) }
    }
}

/// The named eases: CSS's own five, then the common ones from Robert Penner's set as the easings.net site has them.
pub const NAMED: [(&str, Bezier); 21] = [
    ("linear", Bezier::new(0.0, 0.0, 1.0, 1.0)),
    ("ease", Bezier::new(0.25, 0.1, 0.25, 1.0)),
    ("ease-in", Bezier::new(0.42, 0.0, 1.0, 1.0)),
    ("ease-out", Bezier::new(0.0, 0.0, 0.58, 1.0)),
    ("ease-in-out", Bezier::new(0.42, 0.0, 0.58, 1.0)),
    ("easeInSine", Bezier::new(0.12, 0.0, 0.39, 0.0)),
    ("easeOutSine", Bezier::new(0.61, 1.0, 0.88, 1.0)),
    ("easeInOutSine", Bezier::new(0.37, 0.0, 0.63, 1.0)),
    ("easeInQuad", Bezier::new(0.11, 0.0, 0.5, 0.0)),
    ("easeOutQuad", Bezier::new(0.5, 1.0, 0.89, 1.0)),
    ("easeInOutQuad", Bezier::new(0.45, 0.0, 0.55, 1.0)),
    ("easeInCubic", Bezier::new(0.32, 0.0, 0.67, 0.0)),
    ("easeOutCubic", Bezier::new(0.33, 1.0, 0.68, 1.0)),
    ("easeInOutCubic", Bezier::new(0.65, 0.0, 0.35, 1.0)),
    ("easeInQuart", Bezier::new(0.5, 0.0, 0.75, 0.0)),
    ("easeOutQuart", Bezier::new(0.25, 1.0, 0.5, 1.0)),
    ("easeInExpo", Bezier::new(0.7, 0.0, 0.84, 0.0)),
    ("easeOutExpo", Bezier::new(0.16, 1.0, 0.3, 1.0)),
    ("easeInBack", Bezier::new(0.36, 0.0, 0.66, -0.56)),
    ("easeOutBack", Bezier::new(0.34, 1.56, 0.64, 1.0)),
    ("easeInOutBack", Bezier::new(0.68, -0.6, 0.32, 1.6)),
];

/// Where a `steps()` curve jumps.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Jump {
    Start,
    #[default]
    End,
    None,
    Both,
}

impl Jump {
    pub const ALL: [Jump; 4] = [Jump::Start, Jump::End, Jump::None, Jump::Both];

    pub fn word(self) -> &'static str {
        match self {
            Jump::Start => "jump-start",
            Jump::End => "jump-end",
            Jump::None => "jump-none",
            Jump::Both => "jump-both",
        }
    }
}

/// An easing curve.
#[derive(Clone, Debug, PartialEq)]
pub enum Curve {
    Bezier(Bezier),
    Steps(u32, Jump),
    /// Points (time 0 to 1, progress) in time order, for `linear()`.
    Linear(Vec<(f64, f64)>),
}

impl Default for Curve {
    fn default() -> Curve {
        Curve::Bezier(NAMED[1].1)
    }
}

impl Curve {
    /// The progress at a time (0 to 1).
    pub fn at(&self, t: f64) -> f64 {
        let t = t.clamp(0.0, 1.0);
        match self {
            Curve::Bezier(b) => b.at(t),
            Curve::Steps(n, jump) => {
                let n = f64::from((*n).max(1));
                let (steps, offset) = match jump {
                    Jump::Start => (n, 1.0),
                    Jump::End => (n, 0.0),
                    Jump::None => (n - 1.0, 0.0),
                    Jump::Both => (n + 1.0, 1.0),
                };
                if t >= 1.0 {
                    return 1.0;
                }
                let step = (t * n).floor() + offset;
                if steps <= 0.0 { 1.0 } else { (step / steps).min(1.0) }
            }
            Curve::Linear(points) => {
                let Some(first) = points.first() else { return t };
                if t <= first.0 {
                    return first.1;
                }
                for w in points.windows(2) {
                    let ((x0, y0), (x1, y1)) = (w[0], w[1]);
                    if t <= x1 {
                        return if x1 > x0 { y0 + (y1 - y0) * (t - x0) / (x1 - x0) } else { y1 };
                    }
                }
                points.last().map_or(t, |p| p.1)
            }
        }
    }

    /// `n` points along the curve, the first at time 0 and the last at 1, as a `linear()` curve.
    pub fn sampled(&self, n: usize) -> Vec<(f64, f64)> {
        let n = n.clamp(2, 64);
        (0..n).map(|i| {
            let t = i as f64 / (n - 1) as f64;
            (t, self.at(t))
        }).collect()
    }
}

fn short(v: f64) -> String {
    let s = format!("{:.3}", (v * 1000.0).round() / 1000.0);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    match s {
        "" | "-0" => "0".into(),
        s => s.to_string(),
    }
}

/// The name of a bezier that's one of the five CSS names.
fn css_name(b: &Bezier) -> Option<&'static str> {
    NAMED[..5].iter().find(|(_, n)| n == b).map(|(name, _)| *name)
}

/// The curve as a CSS timing function.
pub fn timing(curve: &Curve) -> String {
    match curve {
        Curve::Bezier(b) => match css_name(b) {
            Some(name) => name.to_string(),
            None => format!("cubic-bezier({}, {}, {}, {})", short(b.x1), short(b.y1), short(b.x2), short(b.y2)),
        },
        Curve::Steps(n, jump) => {
            if *jump == Jump::End {
                format!("steps({n})")
            } else {
                format!("steps({n}, {})", jump.word())
            }
        }
        Curve::Linear(points) => format!("linear({})", points.iter().map(|(x, y)| format!("{} {}%", short(*y), short(x * 100.0))).collect::<Vec<_>>().join(", ")),
    }
}

/// The curve in a transition and in an animation.
pub fn rules(curve: &Curve) -> String {
    let t = timing(curve);
    format!("transition-timing-function: {t};\nanimation-timing-function: {t};")
}

/// A `@keyframes` stub with the curve, a duration (milliseconds) and a rule that uses it.
pub fn keyframes(curve: &Curve, name: &str, millis: u32) -> String {
    let name: String = name.trim().chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '-' }).collect();
    let name = if name.is_empty() { "move".to_string() } else { name };
    format!(
        "@keyframes {name} {{\n  from {{ transform: translateX(0); }}\n  to {{ transform: translateX(200px); }}\n}}\n\n.{name} {{\n  animation: {name} {millis}ms {} infinite alternate;\n}}",
        timing(curve)
    )
}

/// The curve as whole numbers: `entries` values from time 0 to 1, progress times `top` (so 0 to `top`, a little outside
/// for a curve that overshoots). Gives the values and whether any are below zero.
pub fn table(curve: &Curve, entries: usize, top: i64) -> (Vec<i64>, bool) {
    let entries = entries.clamp(2, 4096);
    let values: Vec<i64> = (0..entries).map(|i| (curve.at(i as f64 / (entries - 1) as f64) * top as f64).round() as i64).collect();
    let negative = values.iter().any(|v| *v < 0);
    (values, negative)
}

/// The most points a `linear()` curve is kept to.
pub const MOST_POINTS: usize = 64;

/// Adds a point where the graph was clicked: its time (0 to 1) is kept to the graph and its progress to what the graph
/// shows, both to two decimals, and it goes in among the others in order of time (after any at the same time).
/// Gives where it went, or `None` when there are as many points as a curve is kept to.
pub fn add_point(points: &mut Vec<(f64, f64)>, x: f64, y: f64, lowest: f64, highest: f64) -> Option<usize> {
    if points.len() >= MOST_POINTS {
        return None;
    }
    let round = |v: f64| (v * 100.0).round() / 100.0;
    let (x, y) = (round(x.clamp(0.0, 1.0)), round(y.clamp(lowest, highest)));
    let at = points.iter().position(|p| p.0 > x).unwrap_or(points.len());
    points.insert(at, (x, y));
    Some(at)
}

/// Takes a point away, unless that would leave fewer than the two a curve needs. Says if it did.
pub fn remove_point(points: &mut Vec<(f64, f64)>, n: usize) -> bool {
    if points.len() <= 2 || n >= points.len() {
        return false;
    }
    points.remove(n);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn beziers_start_and_end_where_they_should_and_linear_is_a_line() {
        for (_, b) in NAMED {
            assert!((b.at(0.0)).abs() < 1e-9 && (b.at(1.0) - 1.0).abs() < 1e-9);
        }
        assert!((NAMED[0].1.at(0.37) - 0.37).abs() < 1e-6);
        // ease-in-out is symmetric about the middle.
        assert!((NAMED[4].1.at(0.5) - 0.5).abs() < 1e-6);
        // easeOutBack goes past 1 before it settles.
        assert!(NAMED[19].1.at(0.6) > 1.0);
    }

    #[test]
    fn the_css_names_are_used_where_they_fit() {
        assert_eq!(timing(&Curve::Bezier(NAMED[1].1)), "ease");
        assert_eq!(timing(&Curve::Bezier(Bezier::new(0.1, 0.7, 1.0, 0.1))), "cubic-bezier(0.1, 0.7, 1, 0.1)");
    }

    #[test]
    fn steps_jump_where_css_says() {
        let end = Curve::Steps(4, Jump::End);
        assert_eq!([0.0, 0.24, 0.25, 0.99, 1.0].map(|t| end.at(t)), [0.0, 0.0, 0.25, 0.75, 1.0]);
        let start = Curve::Steps(4, Jump::Start);
        assert_eq!([0.0, 0.26].map(|t| start.at(t)), [0.25, 0.5]);
        let none = Curve::Steps(5, Jump::None);
        assert_eq!([0.0, 0.2, 0.99].map(|t| none.at(t)), [0.0, 0.25, 1.0]);
        let both = Curve::Steps(2, Jump::Both);
        assert!((both.at(0.0) - 1.0 / 3.0).abs() < 1e-9);
        assert_eq!(timing(&end), "steps(4)");
        assert_eq!(timing(&none), "steps(5, jump-none)");
    }

    #[test]
    fn linear_points_are_joined_by_lines_and_written_with_percentages() {
        let c = Curve::Linear(vec![(0.0, 0.0), (0.5, 1.0), (1.0, 0.5)]);
        assert!((c.at(0.25) - 0.5).abs() < 1e-9 && (c.at(0.75) - 0.75).abs() < 1e-9);
        assert_eq!(timing(&c), "linear(0 0%, 1 50%, 0.5 100%)");
        let s = Curve::Bezier(NAMED[4].1).sampled(5);
        assert_eq!(s.len(), 5);
        assert!((s[2].1 - 0.5).abs() < 1e-6);
    }

    #[test]
    fn the_table_scales_the_curve() {
        let (v, neg) = table(&Curve::Bezier(NAMED[0].1), 5, 100);
        assert_eq!((v, neg), (vec![0, 25, 50, 75, 100], false));
        assert!(table(&Curve::Bezier(NAMED[18].1), 32, 255).1);
    }

    #[test]
    fn the_keyframes_stub_uses_the_curve_and_the_time() {
        let k = keyframes(&Curve::default(), "slide in", 600);
        assert!(k.starts_with("@keyframes slide-in {") && k.contains("animation: slide-in 600ms ease infinite alternate;"));
    }

    #[test]
    fn a_clicked_point_goes_in_order_and_is_kept_on_the_graph() {
        let mut points = vec![(0.0, 0.0), (0.5, 1.0), (1.0, 1.0)];
        assert_eq!(add_point(&mut points, 0.25, 0.3333, -0.8, 1.8), Some(1));
        assert_eq!(points, vec![(0.0, 0.0), (0.25, 0.33), (0.5, 1.0), (1.0, 1.0)]);
        // Off the graph's sides and top it is kept on.
        assert_eq!(add_point(&mut points, 1.7, 5.0, -0.8, 1.8), Some(4));
        assert_eq!(points[4], (1.0, 1.8));
        assert_eq!(add_point(&mut points, -3.0, -4.0, -0.8, 1.8), Some(1));
        assert_eq!(points[1], (0.0, -0.8));
        // The curve still reads: the whole of it is in order.
        assert!(points.windows(2).all(|w| w[0].0 <= w[1].0));
        assert!(rules(&Curve::Linear(points.clone())).contains("linear("));
        // A full one takes no more.
        let mut full: Vec<(f64, f64)> = (0..MOST_POINTS).map(|i| (i as f64 / 100.0, 0.0)).collect();
        assert_eq!(add_point(&mut full, 0.9, 0.0, -0.8, 1.8), None);
    }

    #[test]
    fn a_point_comes_away_but_two_stay() {
        let mut points = vec![(0.0, 0.0), (0.5, 1.0), (1.0, 1.0)];
        assert!(remove_point(&mut points, 1));
        assert_eq!(points, vec![(0.0, 0.0), (1.0, 1.0)]);
        assert!(!remove_point(&mut points, 0));
        assert!(!remove_point(&mut points, 7));
        assert_eq!(points.len(), 2);
    }
}
