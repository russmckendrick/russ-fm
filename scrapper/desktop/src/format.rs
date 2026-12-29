//! Dates, counts and search text, as every screen writes them.

use chrono::{DateTime, FixedOffset, Local, NaiveDate, NaiveDateTime};
use unicode_normalization::{char::is_combining_mark, UnicodeNormalization as _};

/// `12345` → `12,345`.
pub fn count(n: impl TryInto<i64>) -> String {
    let n = n.try_into().unwrap_or_default();
    let digits = n.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    if n < 0 { format!("-{out}") } else { out }
}

/// `1 record`, `2 records`.
pub fn plural(n: usize, one: &str) -> String {
    format!("{} {one}{}", count(n as i64), if n == 1 { "" } else { "s" })
}

/// `2026-10-22T10:37:24-07:00` → `22 Oct 2026`; anything else is shown as it is.
pub fn date(iso: &str) -> String {
    let day = DateTime::parse_from_rfc3339(iso).map(|t| t.date_naive()).or_else(|_| NaiveDate::parse_from_str(iso.get(..10).unwrap_or(iso), "%Y-%m-%d"));
    day.map(|d| d.format("%-d %b %Y").to_string()).unwrap_or_else(|_| iso.to_string())
}

pub fn date_or_dash(iso: Option<&str>) -> String {
    iso.map(date).unwrap_or_else(|| "—".into())
}

/// A moment. The scrapper writes its own without a time zone, meaning this Mac's.
fn moment(iso: &str) -> Option<DateTime<FixedOffset>> {
    let local = || Some(iso.parse::<NaiveDateTime>().ok()?.and_local_timezone(Local).earliest()?.fixed_offset());
    DateTime::parse_from_rfc3339(iso).ok().or_else(local)
}

/// `just now`, `4 min ago`, `3 hr ago`, then the date.
pub fn ago(iso: &str) -> String {
    let Some(then) = moment(iso) else { return iso.to_string() };
    match (Local::now().fixed_offset() - then).num_seconds() {
        s if s < 45 => "just now".into(),
        s if s < 3600 => format!("{} min ago", (s + 30) / 60),
        s if s < 86400 => format!("{} hr ago", (s + 1800) / 3600),
        _ => date(iso),
    }
}

/// How long between two times, or until now: `12s`, `3m 04s`, `1h 02m`.
pub fn elapsed(from: &str, to: Option<&str>) -> String {
    let Some(from) = moment(from) else { return String::new() };
    let to = to.and_then(moment).unwrap_or_else(|| Local::now().fixed_offset());
    let s = (to - from).num_seconds().max(0);
    match (s / 3600, s / 60 % 60, s % 60) {
        (0, 0, s) => format!("{s}s"),
        (0, m, s) => format!("{m}m {s:02}s"),
        (h, m, _) => format!("{h}h {m:02}m"),
    }
}

/// `4,321,000` → `4.1 MB`.
pub fn bytes(n: u64) -> String {
    let mut size = n as f64;
    for unit in ["bytes", "KB", "MB"] {
        if size < 1024. {
            return if unit == "bytes" { format!("{n} bytes") } else { format!("{size:.1} {unit}") };
        }
        size /= 1024.;
    }
    format!("{size:.1} GB")
}

/// For matching: no accents, no case.
pub fn fold(s: &str) -> String {
    s.nfd().filter(|c| !is_combining_mark(*c)).flat_map(char::to_lowercase).collect()
}

/// For sorting names: folded, without a leading "The", as record shops do.
pub fn sort_name(s: &str) -> String {
    let folded = fold(s);
    folded.strip_prefix("the ").map(|s| s.trim_start().to_string()).unwrap_or(folded)
}

/// Whether every word typed is in `hay` as often as it was typed, so "talk talk" needs both.
/// Both sides are folded already.
pub fn matches(hay: &str, needle: &str) -> bool {
    let words: Vec<&str> = needle.split_whitespace().collect();
    words.iter().all(|w| hay.matches(w).count() >= words.iter().filter(|x| x == &w).count())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_read_well() {
        assert_eq!((count(0), count(999), count(1000), count(1234567), count(-1200)), ("0".into(), "999".into(), "1,000".into(), "1,234,567".into(), "-1,200".into()));
        assert_eq!((plural(1, "record"), plural(2000, "record")), ("1 record".into(), "2,000 records".into()));
        assert_eq!((bytes(12), bytes(2048), bytes(5 * 1024 * 1024)), ("12 bytes".into(), "2.0 KB".into(), "5.0 MB".into()));
    }

    #[test]
    fn dates_read_well_or_are_left_alone() {
        assert_eq!(date("2026-10-22T10:37:24-07:00"), "22 Oct 2026");
        assert_eq!(date("1986-02-17"), "17 Feb 1986");
        assert_eq!(date("1986"), "1986");
        assert_eq!(date("né"), "né");
        assert_eq!(elapsed("2026-01-01T00:00:00Z", Some("2026-01-01T00:03:04Z")), "3m 04s");
        assert_eq!(elapsed("2026-01-01T00:00:00Z", Some("2026-01-01T01:02:59Z")), "1h 02m");
    }

    #[test]
    fn times_without_a_zone_are_this_macs() {
        let now = Local::now().naive_local();
        let written = |t: NaiveDateTime| t.format("%Y-%m-%dT%H:%M:%S%.6f").to_string();
        assert_eq!(ago(&written(now)), "just now");
        assert_eq!(ago(&written(now - chrono::Duration::minutes(5))), "5 min ago");
        assert_eq!(elapsed("2026-12-29T09:45:46.641840", Some("2026-12-29T09:45:58.700000")), "12s");
        assert_eq!(ago("whenever"), "whenever");
    }

    #[test]
    fn searching_ignores_accents_and_counts_repeats() {
        assert_eq!(fold("Björk — Début"), "bjork — debut");
        assert_eq!(sort_name("The The"), "the");
        let hay = fold("Talk Talk Spirit of Eden");
        assert!(matches(&hay, "talk talk eden"));
        assert!(!matches(&fold("Talk Talking Heads? No: Talk"), "talk talk talk talk"));
        assert!(!matches(&fold("Small Talk"), "talk talk"));
        assert!(matches(&hay, ""));
    }
}
