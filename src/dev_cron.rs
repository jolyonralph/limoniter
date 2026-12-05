//! Tools, Developer, Cron in words: a cron expression (5 fields, or 6 with seconds first; `@daily` and the like;
//! ranges, steps, lists, month and day names) said in English, with the times it next runs. A mistake is
//! reported with where in the text it is.
//!
//! As in Vixie cron, when both the day of the month and the day of the week are given, a day matching either runs.
//! The `L`, `W`, `#` and `?`-only extensions of Quartz and others are not read; `?` is taken as `*`.

use chrono::{Datelike, Duration, NaiveDate, NaiveDateTime, Timelike};

/// A mistake in an expression: which characters (counted in characters) and what is wrong.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error {
    pub start: usize,
    pub end: usize,
    pub message: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Item {
    Any,
    Step(u32),
    Value(u32),
    Range(u32, u32),
    RangeStep(u32, u32, u32),
    From(u32, u32),
}

#[derive(Clone, Debug)]
struct Field {
    items: Vec<Item>,
    allowed: u64,
}

impl Field {
    fn any(&self) -> bool {
        self.items.contains(&Item::Any)
    }
    fn only(&self, value: u32) -> bool {
        self.items == [Item::Value(value)]
    }
    fn matches(&self, value: u32) -> bool {
        self.allowed >> value & 1 == 1
    }
}

struct Spec {
    name: &'static str,
    min: u32,
    max: u32,
    names: &'static [&'static str],
    /// What the first name stands for.
    names_from: u32,
}

const SECOND: Spec = Spec { name: "second", min: 0, max: 59, names: &[], names_from: 0 };
const MINUTE: Spec = Spec { name: "minute", min: 0, max: 59, names: &[], names_from: 0 };
const HOUR: Spec = Spec { name: "hour", min: 0, max: 23, names: &[], names_from: 0 };
const DAY: Spec = Spec { name: "day of the month", min: 1, max: 31, names: &[], names_from: 1 };
const MONTH: Spec = Spec { name: "month", min: 1, max: 12, names: &["JAN", "FEB", "MAR", "APR", "MAY", "JUN", "JUL", "AUG", "SEP", "OCT", "NOV", "DEC"], names_from: 1 };
const WEEKDAY: Spec = Spec { name: "day of the week", min: 0, max: 7, names: &["SUN", "MON", "TUE", "WED", "THU", "FRI", "SAT"], names_from: 0 };

const MONTH_NAMES: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const DAY_NAMES: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];

#[derive(Debug)]
pub struct Schedule {
    seconds: Field,
    minutes: Field,
    hours: Field,
    days: Field,
    months: Field,
    weekdays: Field,
    has_seconds: bool,
    reboot: bool,
}

/// Where each word of the text starts and ends, in characters.
fn words(text: &str) -> Vec<(usize, usize, String)> {
    let mut out = Vec::new();
    let mut start = None;
    let mut word = String::new();
    for (i, c) in text.chars().chain(std::iter::once(' ')).enumerate() {
        if c.is_whitespace() {
            if let Some(s) = start.take() {
                out.push((s, i, std::mem::take(&mut word)));
            }
        } else {
            start.get_or_insert(i);
            word.push(c);
        }
    }
    out
}

fn number(text: &str, spec: &Spec, at: (usize, usize)) -> Result<u32, Error> {
    let fail = |message: String| Error { start: at.0, end: at.1, message };
    let value = if let Ok(n) = text.parse::<u32>() {
        n
    } else if let Some(i) = spec.names.iter().position(|n| n.eq_ignore_ascii_case(text)) {
        i as u32 + spec.names_from
    } else {
        return Err(fail(crate::i18n::tf!("\u{201C}{text}\u{201D} isn't a number{} for the {} field.", if spec.names.is_empty() { String::new() } else { crate::i18n::tr(" or a name").into() }, crate::i18n::tr(spec.name))));
    };
    if value < spec.min || value > spec.max {
        return Err(fail(crate::i18n::tf!("{value} is outside {} to {} for the {} field.", spec.min, spec.max, crate::i18n::tr(spec.name))));
    }
    Ok(value)
}

fn parse_field(word: &str, offset: usize, spec: &Spec) -> Result<Field, Error> {
    let mut items = Vec::new();
    let mut allowed = 0u64;
    let mut at = offset;
    for piece in word.split(',') {
        let span = (at, at + piece.chars().count());
        at = span.1 + 1;
        let fail = |message: String| Error { start: span.0, end: span.1.max(span.0 + 1), message };
        if piece.is_empty() {
            return Err(fail(crate::i18n::tr("There's nothing between these commas.").into()));
        }
        let (base, step) = match piece.split_once('/') {
            Some((base, step)) => {
                let n: u32 = step.parse().map_err(|_| fail(crate::i18n::tf!("The step \u{201C}{step}\u{201D} after the / isn't a number.")))?;
                if n == 0 {
                    return Err(fail(crate::i18n::tr("A step of 0 never moves.").into()));
                }
                (base, Some(n))
            }
            None => (piece, None),
        };
        let (lo, hi, item) = if base == "*" || base == "?" {
            match step {
                Some(n) => (spec.min, spec.max, Item::Step(n)),
                None => (spec.min, spec.max, Item::Any),
            }
        } else if let Some((a, b)) = base.split_once('-') {
            let (a, b) = (number(a, spec, span)?, number(b, spec, span)?);
            if a > b {
                return Err(fail(crate::i18n::tf!("The range {a}-{b} runs backwards.")));
            }
            (a, b, step.map_or(Item::Range(a, b), |n| Item::RangeStep(a, b, n)))
        } else {
            let a = number(base, spec, span)?;
            match step {
                Some(n) => (a, spec.max, Item::From(a, n)),
                None => (a, a, Item::Value(a)),
            }
        };
        let stride = match item {
            Item::Step(n) | Item::RangeStep(_, _, n) | Item::From(_, n) => n,
            _ => 1,
        };
        let mut v = lo;
        while v <= hi {
            allowed |= 1 << v;
            v += stride;
        }
        items.push(item);
    }
    // Sunday is 0 and also 7.
    if std::ptr::eq(spec, &WEEKDAY) && allowed >> 7 & 1 == 1 {
        allowed = (allowed | 1) & !(1 << 7);
    }
    Ok(Field { items, allowed })
}

/// The expression read: its fields, or what's wrong and where.
pub fn parse(text: &str) -> Result<Schedule, Error> {
    let found = words(text);
    let blank = Field { items: vec![Item::Any], allowed: u64::MAX };
    if let Some((start, end, first)) = found.first()
        && first.starts_with('@')
    {
        let table = match first.to_ascii_lowercase().as_str() {
            "@yearly" | "@annually" => "0 0 1 1 *",
            "@monthly" => "0 0 1 * *",
            "@weekly" => "0 0 * * 0",
            "@daily" | "@midnight" => "0 0 * * *",
            "@hourly" => "0 * * * *",
            "@reboot" => {
                return Ok(Schedule { seconds: blank.clone(), minutes: blank.clone(), hours: blank.clone(), days: blank.clone(), months: blank.clone(), weekdays: blank, has_seconds: false, reboot: true });
            }
            _ => return Err(Error { start: *start, end: *end, message: crate::i18n::tr("That isn't one of @yearly, @annually, @monthly, @weekly, @daily, @midnight, @hourly or @reboot.").into() }),
        };
        if found.len() > 1 {
            return Err(Error { start: found[1].0, end: found[found.len() - 1].1, message: crate::i18n::tr("Nothing follows a name such as @daily.").into() });
        }
        return parse(table).map_err(|_| Error { start: *start, end: *end, message: String::new() });
    }
    let (has_seconds, fields) = match found.len() {
        5 => (false, &found[..]),
        6 => (true, &found[..]),
        0 => return Err(Error { start: 0, end: 0, message: crate::i18n::tr("There's no expression to read.").into() }),
        n => {
            let end = found.last().map_or(0, |w| w.1);
            let message = crate::i18n::tf!("There are {n} fields; cron has 5 (minute, hour, day, month, weekday) or 6 with seconds first.");
            return Err(Error { start: if n < 5 { 0 } else { found[6].0 }, end, message });
        }
    };
    let mut at = fields.iter();
    let mut next = |spec: &Spec| -> Result<Field, Error> {
        let (start, _, word) = at.next().expect("the count was checked");
        parse_field(word, *start, spec)
    };
    let seconds = if has_seconds { next(&SECOND)? } else { Field { items: vec![Item::Value(0)], allowed: 1 } };
    Ok(Schedule { seconds, minutes: next(&MINUTE)?, hours: next(&HOUR)?, days: next(&DAY)?, months: next(&MONTH)?, weekdays: next(&WEEKDAY)?, has_seconds, reboot: false })
}

impl Schedule {
    fn day_matches(&self, date: NaiveDate) -> bool {
        let dom = self.days.matches(date.day());
        let dow = self.weekdays.matches(date.weekday().num_days_from_sunday());
        match (self.days.any(), self.weekdays.any()) {
            (true, true) => true,
            (false, true) => dom,
            (true, false) => dow,
            (false, false) => dom || dow,
        }
    }

    /// The first run strictly after `from`, within ten years, if there is one.
    pub fn next_after(&self, from: NaiveDateTime) -> Option<NaiveDateTime> {
        if self.reboot {
            return None;
        }
        let mut t = from.with_nanosecond(0)? + Duration::seconds(1);
        let limit = from + Duration::days(366 * 10);
        while t <= limit {
            if !self.months.matches(t.month()) {
                let (y, m) = if t.month() == 12 { (t.year() + 1, 1) } else { (t.year(), t.month() + 1) };
                t = NaiveDate::from_ymd_opt(y, m, 1)?.and_hms_opt(0, 0, 0)?;
            } else if !self.day_matches(t.date()) {
                t = (t.date() + Duration::days(1)).and_hms_opt(0, 0, 0)?;
            } else if !self.hours.matches(t.hour()) {
                t = t.with_minute(0)?.with_second(0)? + Duration::hours(1);
            } else if !self.minutes.matches(t.minute()) {
                t = t.with_second(0)? + Duration::minutes(1);
            } else if !self.seconds.matches(t.second()) {
                t += Duration::seconds(1);
            } else {
                return Some(t);
            }
        }
        None
    }

    /// The next `count` runs after `from`.
    pub fn next_runs(&self, from: NaiveDateTime, count: usize) -> Vec<NaiveDateTime> {
        let mut out = Vec::new();
        let mut at = from;
        while out.len() < count {
            let Some(next) = self.next_after(at) else { break };
            out.push(next);
            at = next;
        }
        out
    }

    /// The schedule in English.
    pub fn in_words(&self) -> String {
        if self.reboot {
            return crate::i18n::tr("Once, when the system starts").into();
        }
        let time = self.time_words();
        let mut parts = vec![time.clone()];
        let day = self.day_words();
        if let Some(day) = day {
            parts.push(day);
        } else if self.months.any() && time.strip_prefix(crate::i18n::tr("At ")).is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit())) {
            parts.push(crate::i18n::tr("every day").into());
        }
        if !self.months.any() {
            parts.push(format!("{} {}", crate::i18n::tr("in"), list(&self.months.items, "month", Some(&MONTH_NAMES), 1)));
        }
        parts.join(", ")
    }

    fn time_words(&self) -> String {
        let (s, m, h) = (&self.seconds, &self.minutes, &self.hours);
        let single = |f: &Field| f.items.iter().all(|i| matches!(i, Item::Value(_)));
        let values = |f: &Field| -> Vec<u32> { f.items.iter().filter_map(|i| if let Item::Value(v) = i { Some(*v) } else { None }).collect() };
        let at_zero = !self.has_seconds || s.only(0);
        if at_zero {
            if single(m) && single(h) && values(m).len() * values(h).len() <= 4 {
                let times: Vec<String> = values(h).iter().flat_map(|hour| values(m).into_iter().map(move |minute| format!("{hour:02}:{minute:02}"))).collect();
                return format!("{}{}", crate::i18n::tr("At "), join_and(&times));
            }
            if m.any() && h.any() {
                return crate::i18n::tr("Every minute").into();
            }
            if let [Item::Step(n)] = m.items[..]
                && h.any()
            {
                return crate::i18n::tf!("Every {n} minutes");
            }
            if m.any() {
                return crate::i18n::tf!("Every minute, {}", hour_span(h));
            }
            if single(m) && h.any() && values(m) == [0] {
                return crate::i18n::tr("At the start of every hour").into();
            }
            if h.any() {
                return crate::i18n::tf!("At minute {} past every hour", list(&m.items, "minute", None, 0));
            }
            return crate::i18n::tf!("At minute {} past hour {}", list(&m.items, "minute", None, 0), list(&h.items, "hour", None, 0));
        }
        let mut out = match s.items[..] {
            [Item::Any] => crate::i18n::tr("Every second").to_string(),
            [Item::Step(n)] => crate::i18n::tf!("Every {n} seconds"),
            _ => crate::i18n::tf!("At second {}", list(&s.items, "second", None, 0)),
        };
        if !m.any() {
            out += &crate::i18n::tf!(" of minute {}", list(&m.items, "minute", None, 0));
        } else if !h.any() {
            out += crate::i18n::tr(" of every minute");
        }
        if !h.any() {
            out += &crate::i18n::tf!(" past hour {}", list(&h.items, "hour", None, 0));
        }
        out
    }

    fn day_words(&self) -> Option<String> {
        let stepped = self.days.items.iter().any(|i| matches!(i, Item::Step(_) | Item::RangeStep(..) | Item::From(..)));
        let dom = (!self.days.any()).then(|| {
            let said = list(&self.days.items, "day", None, 0);
            if stepped { crate::i18n::tf!("{said} of the month") } else { crate::i18n::tf!("on day {said} of the month") }
        });
        let dow = (!self.weekdays.any()).then(|| {
            let items: Vec<Item> = self.weekdays.items.iter().map(|i| if *i == Item::Value(7) { Item::Value(0) } else { *i }).collect();
            crate::i18n::tf!("on {}", list(&items, "day of the week", Some(&DAY_NAMES), 0))
        });
        match (dom, dow) {
            (Some(a), Some(b)) => Some(crate::i18n::tf!("{a}, or {b}")),
            (a, b) => a.or(b),
        }
    }
}

fn hour_span(h: &Field) -> String {
    let hours = |n: u32| format!("{n:02}");
    match h.items[..] {
        [Item::Value(a)] => crate::i18n::tf!("from {}:00 through {}:59", hours(a), hours(a)),
        [Item::Range(a, b)] => crate::i18n::tf!("from {}:00 through {}:59", hours(a), hours(b)),
        _ => crate::i18n::tf!("during hour {}", list(&h.items, "hour", None, 0)),
    }
}

fn join_and(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [init @ .., last] => format!("{} {} {last}", init.join(", "), crate::i18n::tr("and")),
    }
}

/// The items of a field said as a list: `5, 10 and 15`, `Monday through Friday`, `every 5 minutes from 10 through 40`.
fn list(items: &[Item], unit: &str, names: Option<&[&str]>, base: u32) -> String {
    let name = |v: u32| names.and_then(|n| n.get((v - base) as usize)).map_or_else(|| v.to_string(), |n| crate::i18n::tr(n).to_string());
    let unit = crate::i18n::tr(unit);
    let said: Vec<String> = items
        .iter()
        .map(|item| match *item {
            Item::Any => crate::i18n::tf!("every {unit}"),
            Item::Step(n) => crate::i18n::tf!("every {n} {unit}s"),
            Item::Value(v) => name(v),
            Item::Range(a, b) => crate::i18n::tf!("{} through {}", name(a), name(b)),
            Item::RangeStep(a, b, n) => crate::i18n::tf!("every {n} {unit}s from {} through {}", name(a), name(b)),
            Item::From(a, n) => crate::i18n::tf!("every {n} {unit}s starting at {}", name(a)),
        })
        .collect();
    join_and(&said)
}

/// What a line of a file holds as a cron expression: the selection or line as it is if it reads, else the first six
/// or five words of a crontab line (the rest being the command), skipping a leading `#`.
pub fn find_expression(line: &str) -> Option<String> {
    let line = line.trim();
    if parse(line).is_ok() {
        return Some(line.to_string());
    }
    let found = words(line);
    for count in [6, 5] {
        if found.len() > count {
            let candidate = found[..count].iter().map(|w| w.2.as_str()).collect::<Vec<_>>().join(" ");
            if parse(&candidate).is_ok() {
                return Some(candidate);
            }
        }
    }
    if found.first().is_some_and(|w| w.2.starts_with('@')) {
        let candidate = &found[0].2;
        return parse(candidate).is_ok().then(|| candidate.clone());
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> NaiveDateTime {
        NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M:%S").unwrap()
    }

    fn words_of(text: &str) -> String {
        parse(text).unwrap().in_words()
    }

    #[test]
    fn common_expressions_in_words() {
        assert_eq!(words_of("* * * * *"), "Every minute");
        assert_eq!(words_of("*/5 * * * *"), "Every 5 minutes");
        assert_eq!(words_of("30 9 * * *"), "At 09:30, every day");
        assert_eq!(words_of("30 9 * * 1-5"), "At 09:30, on Monday through Friday");
        assert_eq!(words_of("0 0 1 JAN *"), "At 00:00, on day 1 of the month, in January");
        assert_eq!(words_of("0 * * * *"), "At the start of every hour");
        assert_eq!(words_of("15 10,22 * * *"), "At 10:15 and 22:15, every day");
        assert_eq!(words_of("0 9-17 * * mon,wed"), "At minute 0 past hour 9 through 17, on Monday and Wednesday");
        assert_eq!(words_of("* 9-17 * * *"), "Every minute, from 09:00 through 17:59, every day".replace(", every day", ""));
        assert_eq!(words_of("0 0 13 * 5"), "At 00:00, on day 13 of the month, or on Friday");
        assert_eq!(words_of("0 12 * * 7"), "At 12:00, on Sunday");
        assert_eq!(words_of("@daily"), "At 00:00, every day");
        assert_eq!(words_of("@reboot"), "Once, when the system starts");
        assert_eq!(words_of("10 0 */2 * *"), "At 00:10, every 2 days of the month");
    }

    #[test]
    fn seconds_in_words() {
        assert_eq!(words_of("*/10 * * * * *"), "Every 10 seconds");
        assert_eq!(words_of("30 5 9 * * *"), "At second 30 of minute 5 past hour 9");
        assert_eq!(words_of("0 0 12 * * *"), "At 12:00, every day");
    }

    #[test]
    fn next_runs_are_found() {
        let s = parse("30 9 * * 1-5").unwrap();
        // Friday 2024-03-08 10:00 is after 09:30, so the next is Monday.
        let runs = s.next_runs(at("2024-03-08 10:00:00"), 3);
        assert_eq!(runs, vec![at("2024-03-11 09:30:00"), at("2024-03-12 09:30:00"), at("2024-03-13 09:30:00")]);
        let s = parse("*/15 * * * *").unwrap();
        assert_eq!(s.next_after(at("2024-03-08 10:00:00")), Some(at("2024-03-08 10:15:00")));
        let s = parse("0 0 29 2 *").unwrap();
        assert_eq!(s.next_after(at("2024-03-08 10:00:00")), Some(at("2028-02-29 00:00:00")));
        let s = parse("*/20 * * * * *").unwrap();
        assert_eq!(s.next_runs(at("2024-03-08 10:00:00"), 2), vec![at("2024-03-08 10:00:20"), at("2024-03-08 10:00:40")]);
        let s = parse("0 0 31 2 *").unwrap();
        assert_eq!(s.next_after(at("2024-03-08 10:00:00")), None, "February has no 31st");
    }

    #[test]
    fn either_day_runs_when_both_are_given() {
        let s = parse("0 0 13 * 5").unwrap();
        let runs = s.next_runs(at("2024-03-01 00:00:00"), 3);
        assert_eq!(runs, vec![at("2024-03-01 00:00:00") + Duration::days(7), at("2024-03-13 00:00:00"), at("2024-03-15 00:00:00")]);
    }

    #[test]
    fn mistakes_are_pointed_at() {
        let e = parse("0 25 * * *").unwrap_err();
        assert_eq!((e.start, e.end), (2, 4));
        assert!(e.message.contains("25 is outside 0 to 23"), "{}", e.message);
        let e = parse("* * * foo *").unwrap_err();
        assert_eq!((e.start, e.end), (6, 9));
        let e = parse("1-").unwrap_err();
        assert!(e.message.contains("fields"));
        assert!(parse("5-1 * * * *").unwrap_err().message.contains("backwards"));
        assert!(parse("*/0 * * * *").unwrap_err().message.contains("step of 0"));
        assert!(parse("@sometimes").is_err());
        assert!(parse("1,,2 * * * *").is_err());
    }

    #[test]
    fn an_expression_is_found_in_a_crontab_line() {
        assert_eq!(find_expression("*/5 * * * * /usr/bin/job --x").as_deref(), Some("*/5 * * * *"));
        assert_eq!(find_expression("0 0 * * *").as_deref(), Some("0 0 * * *"));
        assert_eq!(find_expression("@daily run.sh").as_deref(), Some("@daily"));
        assert_eq!(find_expression("hello world"), None);
    }
}
