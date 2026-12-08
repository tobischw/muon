//! 5-field cron expressions for recurring schedules: `minute hour
//! day-of-month month day-of-week`, read in the schedule's time zone. Each
//! field takes `*`, numbers, ranges `a-b`, steps `*/n` and `a-b/n`, and
//! lists of those; months and weekdays also take names (`JAN`, `MON`), and
//! 7 is Sunday as well as 0. As in Vixie cron, when both day fields are
//! restricted a day matches either. Small enough that a crate wouldn't pay
//! for itself, and DST is handled once, by the caller, for every recurrence.

use jiff::civil::Date;

const MONTHS: [&str; 12] = [
    "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
];
const WEEKDAYS: [&str; 7] = ["sun", "mon", "tue", "wed", "thu", "fri", "sat"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Cron {
    minutes: u64,
    hours: u32,
    days: u32,
    months: u16,
    weekdays: u8,
    /// The day-of-month field is `*` (or `*/n`), so only weekdays restrict days.
    any_day: bool,
    /// The day-of-week field is `*` (or `*/n`).
    any_weekday: bool,
}

impl Cron {
    /// The expression, or what's wrong with it, in words for the user.
    pub(crate) fn parse(text: &str) -> Result<Self, String> {
        let fields: Vec<&str> = text.split_whitespace().collect();
        let [minute, hour, day, month, weekday] = fields.as_slice() else {
            return Err(format!(
                "A cron expression has 5 fields (minute hour day month weekday), like \"0 9 * * 1\"; \"{}\" has {}.",
                text.trim(),
                fields.len()
            ));
        };
        let weekdays = field(weekday, "day of the week", 0, 7, &WEEKDAYS)?;
        // 7 is Sunday too.
        let weekdays = ((weekdays | (weekdays >> 7)) & 0x7f) as u8;
        let cron = Self {
            minutes: field(minute, "minute", 0, 59, &[])?,
            hours: field(hour, "hour", 0, 23, &[])? as u32,
            days: field(day, "day of the month", 1, 31, &[])? as u32,
            months: field(month, "month", 1, 12, &MONTHS)? as u16,
            weekdays,
            any_day: day.starts_with('*'),
            any_weekday: weekday.starts_with('*'),
        };
        if !cron.can_match() {
            return Err(format!("\"{}\" never comes round.", text.trim()));
        }
        Ok(cron)
    }

    /// Whether it runs on `date`.
    pub(crate) fn matches(&self, date: Date) -> bool {
        if self.months & (1 << date.month()) == 0 {
            return false;
        }
        let day = self.days & (1 << date.day()) != 0;
        let weekday = self.weekdays & (1 << date.weekday().to_sunday_zero_offset()) != 0;
        match (self.any_day, self.any_weekday) {
            (true, true) => true,
            (true, false) => weekday,
            (false, true) => day,
            (false, false) => day || weekday,
        }
    }

    /// Its times of day, in order, as `(hour, minute)`.
    pub(crate) fn times(&self) -> Vec<(u8, u8)> {
        let mut times = Vec::new();
        for hour in (0..24u8).filter(|h| self.hours & (1 << h) != 0) {
            for minute in (0..60u8).filter(|m| self.minutes & (1 << m) != 0) {
                times.push((hour, minute));
            }
        }
        times
    }

    /// The one hour and minute it runs at, if it has only one.
    pub(crate) fn single_time(&self) -> Option<(u8, u8)> {
        match self.times().as_slice() {
            [time] => Some(*time),
            _ => None,
        }
    }

    /// Every month, and any day of the month or week.
    pub(crate) fn every_day(&self) -> bool {
        self.months == ALL_MONTHS && self.any_day && self.any_weekday
    }

    /// The weekdays it's limited to (0 is Sunday), when only weekdays limit it.
    pub(crate) fn only_weekdays(&self) -> Option<Vec<u8>> {
        (self.months == ALL_MONTHS && self.any_day && !self.any_weekday)
            .then(|| (0..7).filter(|d| self.weekdays & (1 << d) != 0).collect())
    }

    /// The one day of the month it's limited to, when only that limits it.
    pub(crate) fn only_day_of_month(&self) -> Option<u8> {
        if self.months != ALL_MONTHS || self.any_day || !self.any_weekday {
            return None;
        }
        let days: Vec<u8> = (1..=31).filter(|d| self.days & (1 << d) != 0).collect();
        match days.as_slice() {
            [day] => Some(*day),
            _ => None,
        }
    }

    /// Some month has one of its days (the 30th of February never comes).
    fn can_match(&self) -> bool {
        if !self.any_weekday && !self.any_day {
            return true;
        }
        if !self.any_weekday {
            return self.weekdays != 0;
        }
        (1..=12u8).filter(|m| self.months & (1 << m) != 0).any(|m| {
            let days_of_month = (1u64 << (DAYS_IN_MONTH[m as usize - 1] + 1)) - 2;
            u64::from(self.days) & days_of_month != 0
        })
    }
}

const ALL_MONTHS: u16 = 0b1_1111_1111_1110;
/// The most days each month can have (February in a leap year).
const DAYS_IN_MONTH: [u8; 12] = [31, 29, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];

/// A field's values as bits (bit `n` for value `n`).
fn field(text: &str, name: &str, min: u8, max: u8, names: &[&str]) -> Result<u64, String> {
    let mut bits = 0u64;
    for part in text.split(',') {
        let (range, step) = match part.split_once('/') {
            Some((range, step)) => {
                let step: u8 = step.parse().ok().filter(|s| *s > 0).ok_or_else(|| {
                    format!(
                        "\"{part}\" isn't a valid {name}: the step after / is a number above 0."
                    )
                })?;
                (range, step)
            }
            None => (part, 1),
        };
        let (low, high) = if range == "*" {
            (min, max)
        } else if let Some((low, high)) = range.split_once('-') {
            (
                value(low, name, min, max, names)?,
                value(high, name, min, max, names)?,
            )
        } else {
            let at = value(range, name, min, max, names)?;
            // `5/15` means from 5 to the end, every 15.
            (at, if step > 1 { max } else { at })
        };
        if low > high {
            return Err(format!(
                "\"{part}\" isn't a valid {name}: the range runs backwards."
            ));
        }
        for v in (low..=high).step_by(step as usize) {
            bits |= 1 << v;
        }
    }
    Ok(bits)
}

fn value(text: &str, name: &str, min: u8, max: u8, names: &[&str]) -> Result<u8, String> {
    let lower = text.to_ascii_lowercase();
    if let Some(i) = names.iter().position(|n| *n == lower) {
        // Month names count from 1, weekday names from 0: from `min` either way.
        return Ok(i as u8 + min);
    }
    text.parse()
        .ok()
        .filter(|v| (min..=max).contains(v))
        .ok_or_else(|| format!("\"{text}\" isn't a valid {name}: it's from {min} to {max}."))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(y: i16, m: i8, d: i8) -> Date {
        Date::new(y, m, d).unwrap()
    }

    #[test]
    fn reads_numbers_ranges_steps_lists_and_names() {
        let cron = Cron::parse("*/15 9-17/4 * JAN,jul MON-FRI").unwrap();
        assert_eq!(
            cron.times(),
            [9, 13, 17]
                .iter()
                .flat_map(|h| [0, 15, 30, 45].map(|m| (*h, m)))
                .collect::<Vec<_>>()
        );
        // 2027-01-04 is a Monday, 2027-01-03 a Sunday, 2027-02-01 a Monday in February.
        assert!(cron.matches(date(2027, 1, 4)));
        assert!(!cron.matches(date(2027, 1, 3)));
        assert!(!cron.matches(date(2027, 2, 1)));
        assert_eq!(
            Cron::parse("5/20 * * * *").unwrap().times()[..3],
            [(0, 5), (0, 25), (0, 45)]
        );
    }

    #[test]
    fn seven_is_sunday_too() {
        let cron = Cron::parse("0 9 * * 7").unwrap();
        assert_eq!(cron.only_weekdays(), Some(vec![0]));
        assert!(cron.matches(date(2026, 12, 6)));
    }

    #[test]
    fn either_day_field_matches_when_both_are_restricted() {
        // The 1st, or any Friday.
        let cron = Cron::parse("0 0 1 * 5").unwrap();
        assert!(cron.matches(date(2026, 12, 1)));
        assert!(cron.matches(date(2026, 12, 4)));
        assert!(!cron.matches(date(2026, 12, 2)));
        // A star with a step still counts as unrestricted.
        let cron = Cron::parse("0 0 */2 * 5").unwrap();
        assert!(!cron.matches(date(2026, 12, 3)));
        assert!(cron.matches(date(2026, 12, 4)));
    }

    #[test]
    fn says_what_is_wrong() {
        for (text, says) in [
            ("0 9 * *", "has 4"),
            ("60 * * * *", "minute"),
            ("0 24 * * *", "hour"),
            ("0 0 0 * *", "day of the month"),
            ("0 0 * 13 *", "month"),
            ("0 0 * * 8", "day of the week"),
            ("0 0 * * MON-SUN", "backwards"),
            ("*/0 * * * *", "step"),
            ("0 0 30 2 *", "never"),
        ] {
            let error = Cron::parse(text).unwrap_err();
            assert!(error.contains(says), "{text}: {error}");
        }
        assert!(Cron::parse("0 0 29 2 *").is_ok());
    }

    #[test]
    fn knows_when_it_is_a_plain_recurrence() {
        assert!(Cron::parse("30 8 * * *").unwrap().every_day());
        assert_eq!(
            Cron::parse("30 8 * * *").unwrap().single_time(),
            Some((8, 30))
        );
        assert_eq!(
            Cron::parse("0 9 * * 1,3").unwrap().only_weekdays(),
            Some(vec![1, 3])
        );
        assert_eq!(
            Cron::parse("0 9 15 * *").unwrap().only_day_of_month(),
            Some(15)
        );
        assert_eq!(Cron::parse("0 9 15 * 1").unwrap().only_day_of_month(), None);
        assert_eq!(
            Cron::parse("0 9 * 6 *").unwrap().single_time(),
            Some((9, 0))
        );
        assert!(!Cron::parse("0 9 * 6 *").unwrap().every_day());
        assert_eq!(Cron::parse("0 9,17 * * *").unwrap().single_time(), None);
    }
}
