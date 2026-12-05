//! Tools, Developer, Unix time and dates: a number read as a Unix time (seconds, milliseconds, microseconds or
//! nanoseconds, guessed from its size), an ISO 8601 date read as one, and now in every form.

use chrono::{DateTime, Local, NaiveDate, NaiveDateTime, SecondsFormat, Utc};

/// The unit a number of Unix time is taken to be in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    Seconds,
    Millis,
    Micros,
    Nanos,
}

impl Unit {
    pub fn name(self) -> &'static str {
        match self {
            Unit::Seconds => "seconds",
            Unit::Millis => "milliseconds",
            Unit::Micros => "microseconds",
            Unit::Nanos => "nanoseconds",
        }
    }

    /// The guess: up to 11 digits is seconds (to the year 5138), 12 to 14 milliseconds, 15 to 17 microseconds.
    pub fn guess(value: i64) -> Unit {
        match value.unsigned_abs() {
            0..100_000_000_000 => Unit::Seconds,
            100_000_000_000..100_000_000_000_000 => Unit::Millis,
            100_000_000_000_000..100_000_000_000_000_000 => Unit::Micros,
            _ => Unit::Nanos,
        }
    }

    fn per_second(self) -> i64 {
        match self {
            Unit::Seconds => 1,
            Unit::Millis => 1_000,
            Unit::Micros => 1_000_000,
            Unit::Nanos => 1_000_000_000,
        }
    }
}

/// The time a number of a unit names.
pub fn from_number(value: i64, unit: Unit) -> Option<DateTime<Utc>> {
    let per = unit.per_second();
    let secs = value.div_euclid(per);
    let nanos = (value.rem_euclid(per) * (1_000_000_000 / per)) as u32;
    DateTime::from_timestamp(secs, nanos)
}

/// The number at the start of a text (an optional sign and digits, with a fraction allowed for seconds).
pub fn read_number(text: &str) -> Option<(i64, Option<Unit>)> {
    let t = text.trim().trim_matches(['"', '\'', ',', ';']).replace('_', "");
    if let Ok(n) = t.parse::<i64>() {
        return Some((n, None));
    }
    // 1700000000.123: seconds with a fraction.
    let f = t.parse::<f64>().ok().filter(|f| f.is_finite() && t.contains('.'))?;
    Some(((f * 1000.0).round() as i64, Some(Unit::Millis)))
}

/// A date and time in ISO 8601 or close to it (`2024-03-05T10:20:30+01:00`, `2024-03-05 10:20:30`, `2024-03-05`);
/// without a zone it is taken to be UTC.
pub fn read_iso(text: &str) -> Result<DateTime<Utc>, String> {
    let t = text.trim().trim_matches(['"', '\'']);
    if let Ok(d) = DateTime::parse_from_rfc3339(t) {
        return Ok(d.with_timezone(&Utc));
    }
    // A space for the T, and a zone written +0100 or +01.
    let spaced = t.replacen(' ', "T", 1);
    if let Ok(d) = DateTime::parse_from_rfc3339(&spaced) {
        return Ok(d.with_timezone(&Utc));
    }
    for format in ["%Y-%m-%dT%H:%M:%S%z", "%Y-%m-%dT%H:%M:%S%.f%z", "%Y-%m-%dT%H:%M%z"] {
        if let Ok(d) = DateTime::parse_from_str(&spaced, format) {
            return Ok(d.with_timezone(&Utc));
        }
    }
    for format in ["%Y-%m-%dT%H:%M:%S%.f", "%Y-%m-%dT%H:%M"] {
        if let Ok(d) = NaiveDateTime::parse_from_str(&spaced, format) {
            return Ok(d.and_utc());
        }
    }
    if let Ok(d) = NaiveDate::parse_from_str(t, "%Y-%m-%d") {
        return Ok(d.and_hms_opt(0, 0, 0).map(|d| d.and_utc()).unwrap_or_default());
    }
    Err(crate::i18n::tf!("\u{201C}{t}\u{201D} isn't a number or an ISO 8601 date such as 2024-03-05T10:20:30Z."))
}

/// Every form of one time, as lines.
pub fn forms(time: DateTime<Utc>, now: DateTime<Utc>) -> String {
    let local = time.with_timezone(&Local);
    let mut out = String::new();
    let mut line = |label: &str, value: String| {
        out += &format!("{label}: {value}\n");
    };
    line(crate::i18n::tr("UTC"), time.to_rfc3339_opts(SecondsFormat::AutoSi, true));
    line(crate::i18n::tr("Local"), local.to_rfc3339_opts(SecondsFormat::AutoSi, false));
    line(crate::i18n::tr("Readable"), time.format("%A %e %B %Y, %H:%M:%S UTC").to_string());
    line(crate::i18n::tr("RFC 2822"), time.to_rfc2822());
    line(crate::i18n::tr("HTTP date"), time.format("%a, %d %b %Y %H:%M:%S GMT").to_string());
    line(crate::i18n::tr("Seconds"), time.timestamp().to_string());
    line(crate::i18n::tr("Milliseconds"), time.timestamp_millis().to_string());
    line(crate::i18n::tr("Microseconds"), time.timestamp_micros().to_string());
    line(crate::i18n::tr("Day of the year"), format!("{} ({})", time.format("%j"), time.format("ISO week %G-W%V")));
    line(crate::i18n::tr("Windows FILETIME"), ((time.timestamp() as i128 + 11_644_473_600) * 10_000_000 + i128::from(time.timestamp_subsec_nanos() / 100)).to_string());
    line(crate::i18n::tr("Relative"), relative(time, now));
    out.trim_end().to_string()
}

/// "in 3 days" or "2 hours ago".
pub fn relative(time: DateTime<Utc>, now: DateTime<Utc>) -> String {
    let secs = time.signed_duration_since(now).num_seconds();
    let span = duration_words(secs.unsigned_abs());
    match secs {
        0 => crate::i18n::tr("now").into(),
        s if s > 0 => crate::i18n::tf!("in {span}"),
        _ => crate::i18n::tf!("{span} ago"),
    }
}

/// A span in the two largest units that are not zero: "2 days 3 hours".
pub fn duration_words(mut secs: u64) -> String {
    if secs < 1 {
        return crate::i18n::tr("less than a second").into();
    }
    let mut parts = Vec::new();
    for (size, one, many) in [(31_557_600u64, "year", "years"), (86_400, "day", "days"), (3_600, "hour", "hours"), (60, "minute", "minutes"), (1, "second", "seconds")] {
        let n = secs / size;
        secs %= size;
        if n > 0 {
            parts.push(format!("{n} {}", crate::i18n::tr(if n == 1 { one } else { many })));
        }
        if parts.len() == 2 {
            break;
        }
    }
    parts.join(" ")
}

/// What the text at the cursor says as a time: a number or a date, in every form.
pub fn explain(text: &str, now: DateTime<Utc>) -> Result<String, String> {
    if let Some((value, unit)) = read_number(text) {
        let unit = unit.unwrap_or_else(|| Unit::guess(value));
        let time = from_number(value, unit).ok_or_else(|| crate::i18n::tr("That number is outside the dates that can be shown.").to_string())?;
        let note = if text.trim().parse::<i64>().is_ok() { crate::i18n::tf!("Read as {}.\n\n", crate::i18n::tr(unit.name())) } else { String::new() };
        return Ok(note + forms(time, now).as_str());
    }
    read_iso(text).map(|time| forms(time, now))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(secs: i64) -> DateTime<Utc> {
        DateTime::from_timestamp(secs, 0).unwrap()
    }

    #[test]
    fn units_are_guessed_from_size() {
        assert_eq!(Unit::guess(1_700_000_000), Unit::Seconds);
        assert_eq!(Unit::guess(1_700_000_000_000), Unit::Millis);
        assert_eq!(Unit::guess(1_700_000_000_000_000), Unit::Micros);
        assert_eq!(Unit::guess(1_700_000_000_000_000_000), Unit::Nanos);
        assert_eq!(Unit::guess(-5), Unit::Seconds);
    }

    #[test]
    fn numbers_become_dates() {
        let t = from_number(1_700_000_000_123, Unit::Millis).unwrap();
        assert_eq!(t.to_rfc3339_opts(SecondsFormat::Millis, true), "2023-11-14T22:13:20.123Z");
        assert_eq!(from_number(-1, Unit::Seconds).unwrap().to_rfc3339(), "1969-12-31T23:59:59+00:00");
        assert_eq!(from_number(-1500, Unit::Millis).unwrap().timestamp_millis(), -1500);
    }

    #[test]
    fn dates_become_numbers() {
        assert_eq!(read_iso("2023-11-14T22:13:20Z").unwrap().timestamp(), 1_700_000_000);
        assert_eq!(read_iso("2023-11-14T23:13:20+01:00").unwrap().timestamp(), 1_700_000_000);
        assert_eq!(read_iso("2023-11-14 22:13:20").unwrap().timestamp(), 1_700_000_000);
        assert_eq!(read_iso("2023-11-14T23:13:20+0100").unwrap().timestamp(), 1_700_000_000);
        assert_eq!(read_iso("1970-01-02").unwrap().timestamp(), 86_400);
        assert!(read_iso("yesterday").is_err());
    }

    #[test]
    fn the_forms_hold_the_numbers_and_the_relation() {
        let text = explain("1700000000", at(1_700_000_000 + 7_200)).unwrap();
        assert!(text.contains("Read as seconds"), "{text}");
        assert!(text.contains("UTC: 2023-11-14T22:13:20Z") && text.contains("Milliseconds: 1700000000000"), "{text}");
        assert!(text.contains("2 hours ago"), "{text}");
        assert!(text.contains("Windows FILETIME: 133444736000000000"), "{text}");
        assert!(explain("2023-11-14", at(0)).unwrap().contains("Seconds: 1699920000"));
    }

    #[test]
    fn spans_are_in_two_units() {
        assert_eq!(duration_words(90_061), "1 day 1 hour");
        assert_eq!(duration_words(59), "59 seconds");
        assert_eq!(relative(at(100), at(40)), "in 1 minute");
    }
}
