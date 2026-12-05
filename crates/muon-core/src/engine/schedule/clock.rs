//! Times for `at` conditions: what the agent writes (RFC 3339, or a local
//! date and time) and what it reads back (the user's local time).

use crate::protocol::Millis;

/// Milliseconds since the epoch for `2026-12-05T18:00`, `2026-12-05 18:00:30`,
/// `2026-12-05T18:00:00+01:00` or `...Z`. Without an offset it's the user's local time.
pub(crate) fn parse(text: &str) -> Option<Millis> {
    let text = text.trim();
    let (date, rest) = text.split_at_checked(10)?;
    let rest = rest.strip_prefix(['T', 't', ' '])?;
    let (year, month, day) = parse_date(date)?;
    let (time, offset) = split_offset(rest)?;
    let (hour, minute, second) = parse_time(time)?;
    let civil = Civil {
        year,
        month,
        day,
        hour,
        minute,
        second,
    };
    let seconds = match offset {
        Some(offset) => civil.utc_seconds()? - offset,
        None => civil.local_seconds()?,
    };
    u64::try_from(seconds).ok().map(|s| s * 1000)
}

/// `at` as the user reads it: `2026-12-05 18:00 (UTC+01:00)`.
pub(crate) fn format_local(at: Millis) -> String {
    let Some((civil, offset)) = local(at) else {
        return format!("{at} ms since the epoch");
    };
    let sign = if offset < 0 { '-' } else { '+' };
    let offset = offset.abs();
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02} (UTC{sign}{:02}:{:02})",
        civil.year,
        civil.month,
        civil.day,
        civil.hour,
        civil.minute,
        offset / 3600,
        offset % 3600 / 60
    )
}

/// Just the clock time, `18:00`, for short lines.
pub(crate) fn format_time(at: Millis) -> String {
    match local(at) {
        Some((civil, _)) => format!("{:02}:{:02}", civil.hour, civil.minute),
        None => format_local(at),
    }
}

struct Civil {
    year: i64,
    month: u32,
    day: u32,
    hour: u32,
    minute: u32,
    second: u32,
}

impl Civil {
    fn utc_seconds(&self) -> Option<i64> {
        let days = days_from_civil(self.year, self.month, self.day);
        Some(days * 86_400 + i64::from(self.hour * 3600 + self.minute * 60 + self.second))
    }

    /// Through `mktime`, which knows the user's time zone and its DST rules.
    fn local_seconds(&self) -> Option<i64> {
        // SAFETY: `tm` is plain data; zeroed is a valid value that's then filled in.
        let mut tm: libc::tm = unsafe { std::mem::zeroed() };
        tm.tm_year = i32::try_from(self.year - 1900).ok()?;
        tm.tm_mon = self.month as i32 - 1;
        tm.tm_mday = self.day as i32;
        tm.tm_hour = self.hour as i32;
        tm.tm_min = self.minute as i32;
        tm.tm_sec = self.second as i32;
        tm.tm_isdst = -1;
        // SAFETY: `tm` is a valid, initialized struct that `mktime` may normalize.
        let seconds = unsafe { libc::mktime(&mut tm) };
        (seconds != -1).then_some(seconds as i64)
    }
}

/// The local date and time at `at`, and the UTC offset then, in seconds.
fn local(at: Millis) -> Option<(Civil, i64)> {
    let seconds = libc::time_t::try_from(at / 1000).ok()?;
    // SAFETY: `tm` is plain data that `localtime_r` fills in.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    // SAFETY: both pointers are valid for the call; `localtime_r` is thread-safe.
    if unsafe { libc::localtime_r(&seconds, &mut tm) }.is_null() {
        return None;
    }
    let civil = Civil {
        year: i64::from(tm.tm_year) + 1900,
        month: (tm.tm_mon + 1) as u32,
        day: tm.tm_mday as u32,
        hour: tm.tm_hour as u32,
        minute: tm.tm_min as u32,
        second: tm.tm_sec as u32,
    };
    Some((civil, tm.tm_gmtoff as i64))
}

fn parse_date(date: &str) -> Option<(i64, u32, u32)> {
    let mut parts = date.split('-');
    let year = parts.next()?.parse().ok()?;
    let month = parts
        .next()?
        .parse()
        .ok()
        .filter(|m| (1..=12).contains(m))?;
    let day = parts
        .next()?
        .parse()
        .ok()
        .filter(|d| (1..=31).contains(d))?;
    parts.next().is_none().then_some((year, month, day))
}

/// The time and its offset in seconds east of UTC, if it has one.
fn split_offset(rest: &str) -> Option<(&str, Option<i64>)> {
    if let Some(time) = rest.strip_suffix(['Z', 'z']) {
        return Some((time, Some(0)));
    }
    let Some(at) = rest.rfind(['+', '-']) else {
        return Some((rest, None));
    };
    let (time, offset) = rest.split_at(at);
    let sign = if offset.starts_with('-') { -1 } else { 1 };
    let (hours, minutes) = offset[1..].split_once(':')?;
    let hours: i64 = hours.parse().ok()?;
    let minutes: i64 = minutes.parse().ok()?;
    Some((time, Some(sign * (hours * 3600 + minutes * 60))))
}

fn parse_time(time: &str) -> Option<(u32, u32, u32)> {
    let mut parts = time.split(':');
    let hour = parts.next()?.parse().ok().filter(|h| *h < 24)?;
    let minute = parts.next()?.parse().ok().filter(|m| *m < 60)?;
    let second = match parts.next() {
        // Fractions of a second don't matter for a schedule.
        Some(s) => s.split('.').next()?.parse().ok().filter(|s| *s < 61)?,
        None => 0,
    };
    parts.next().is_none().then_some((hour, minute, second))
}

/// Days since 1970-01-01 (Howard Hinnant's `days_from_civil`).
fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let month = i64::from(month);
    let day_of_year =
        (153 * (if month > 2 { month - 3 } else { month + 9 }) + 2) / 5 + i64::from(day) - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_times_with_offsets() {
        assert_eq!(parse("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(parse("2026-12-05T18:00:00Z"), Some(1_796_493_600_000));
        assert_eq!(parse("2026-12-05T19:00+01:00"), Some(1_796_493_600_000));
        assert_eq!(
            parse("2026-12-05 13:00:00.250-05:00"),
            Some(1_796_493_600_000)
        );
    }

    #[test]
    fn a_time_without_an_offset_is_local() {
        let at = parse("2026-12-05T18:00").unwrap();
        assert!(format_local(at).starts_with("2026-12-05 18:00 (UTC"));
        assert_eq!(format_time(at), "18:00");
    }

    #[test]
    fn rejects_what_is_not_a_time() {
        for text in [
            "18:00",
            "tomorrow",
            "2026-13-01T10:00Z",
            "2026-12-05T25:00Z",
            "",
        ] {
            assert_eq!(parse(text), None, "{text}");
        }
    }
}
