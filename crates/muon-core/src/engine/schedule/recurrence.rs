//! When a recurring schedule comes round (docs/scheduled-threads.md §9).
//! Pure: every function takes the time zone and the moment it measures
//! from. Times of day are civil times in the schedule's zone, resolved
//! the way calendars do it: a time that a DST change skips runs just after
//! the gap (2:30 becomes 3:30 when clocks jump from 2:00 to 3:00), and a
//! time that happens twice runs once, the first time. "Every N hours"
//! counts real hours instead, so it keeps its rhythm across a change.

use jiff::civil::{Date, DateTime};
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};

use super::cron::Cron;
use crate::protocol::{Millis, Recurrence, TimeOfDay};

/// How close together runs may come: each one starts a thread and a turn.
const MIN_GAP: Millis = 15 * 60_000;
/// How far a DST change can move a civil time, at most.
const MOST_SHIFT: SignedDuration = SignedDuration::from_hours(3);
/// The longest wait for a cron day: February 29th of a leap year, eight
/// years away across a century that isn't one.
const CRON_DAYS: u32 = 9 * 366;

/// The zone named `name`, from the system's time zone database.
pub(crate) fn time_zone(name: &str) -> Result<TimeZone, String> {
    TimeZone::get(name).map_err(|_| format!("\"{name}\" isn't a time zone Muon knows."))
}

/// This machine's time zone, by its IANA name; `UTC` when it has none.
pub(crate) fn system_time_zone() -> String {
    TimeZone::system().iana_name().unwrap_or("UTC").to_owned()
}

/// The recurrence, checked and tidied (weekdays in order, once each), or
/// what's wrong with it in words for the user.
pub(crate) fn check(recurrence: Recurrence) -> Result<Recurrence, String> {
    let checked = match recurrence {
        Recurrence::Daily { at } => Recurrence::Daily { at: time(at)? },
        Recurrence::Weekly { mut days, at } => {
            days.sort_unstable();
            days.dedup();
            if days.is_empty() {
                return Err("Pick at least one day of the week.".into());
            }
            if days.iter().any(|d| *d > 6) {
                return Err("Days of the week are 0 (Sunday) to 6 (Saturday).".into());
            }
            Recurrence::Weekly {
                days,
                at: time(at)?,
            }
        }
        Recurrence::EveryHours { hours, from } => {
            if !(1..=24 * 31).contains(&hours) {
                return Err("Every 1 to 744 hours.".into());
            }
            Recurrence::EveryHours { hours, from }
        }
        Recurrence::Monthly { day, at } => {
            if !(1..=31).contains(&day) {
                return Err("The day of the month is from 1 to 31.".into());
            }
            Recurrence::Monthly { day, at: time(at)? }
        }
        Recurrence::Cron { expression } => {
            Cron::parse(&expression)?;
            Recurrence::Cron {
                expression: expression.split_whitespace().collect::<Vec<_>>().join(" "),
            }
        }
    };
    if comes_too_often(&checked) {
        return Err("Runs can't come closer together than every 15 minutes.".into());
    }
    Ok(checked)
}

/// A cron expression as a plain recurrence when it is one ("0 9 * * 1"
/// is every Monday at 9:00), so it reads plainly and edits with the
/// plain choices; otherwise as cron.
pub(crate) fn from_cron(expression: &str) -> Result<Recurrence, String> {
    let cron = Cron::parse(expression)?;
    let plain = cron.single_time().and_then(|(hour, minute)| {
        let at = TimeOfDay { hour, minute };
        if cron.every_day() {
            return Some(Recurrence::Daily { at });
        }
        if let Some(days) = cron.only_weekdays() {
            return Some(match days.len() {
                7 => Recurrence::Daily { at },
                _ => Recurrence::Weekly { days, at },
            });
        }
        // Cron skips months without the day; a plain monthly one runs on
        // their last day instead, so only days every month has carry over.
        cron.only_day_of_month()
            .filter(|day| *day <= 28)
            .map(|day| Recurrence::Monthly { day, at })
    });
    check(plain.unwrap_or_else(|| Recurrence::Cron {
        expression: expression.to_owned(),
    }))
}

/// The first run strictly after `after`; `None` if it never comes again.
pub(crate) fn next_after(
    recurrence: &Recurrence,
    zone: &TimeZone,
    after: Millis,
) -> Option<Millis> {
    let after_ts = timestamp(after)?;
    let at = |t: &TimeOfDay| [(t.hour, t.minute)];
    let next = match recurrence {
        Recurrence::Daily { at: t } => next_on_days(zone, after_ts, 2, |_| true, &at(t)),
        Recurrence::Weekly { days, at: t } => next_on_days(
            zone,
            after_ts,
            9,
            |date| days.contains(&(date.weekday().to_sunday_zero_offset() as u8)),
            &at(t),
        ),
        Recurrence::Monthly { day, at: t } => next_on_days(
            zone,
            after_ts,
            64,
            |date| date.day() as u8 == (*day).min(date.days_in_month() as u8),
            &at(t),
        ),
        Recurrence::EveryHours { hours, from } => {
            let step = Millis::from(*hours) * 3_600_000;
            return Some(match after.checked_sub(*from) {
                None => *from,
                Some(since) => from + (since / step + 1) * step,
            });
        }
        Recurrence::Cron { expression } => {
            let cron = Cron::parse(expression).ok()?;
            next_on_days(
                zone,
                after_ts,
                CRON_DAYS,
                |d| cron.matches(d),
                &cron.times(),
            )
        }
    }?;
    u64::try_from(next.as_millisecond()).ok()
}

/// The last run at or before `now`, for a schedule whose next run was `due`
/// (at or before `now`): when Muon was closed through several, the one
/// that counts is the latest.
pub(crate) fn latest_due(
    recurrence: &Recurrence,
    zone: &TimeZone,
    due: Millis,
    now: Millis,
) -> Millis {
    if let Recurrence::EveryHours { hours, from } = recurrence {
        let step = Millis::from(*hours) * 3_600_000;
        return match now.checked_sub(*from) {
            Some(since) => (from + since / step * step).max(due),
            None => due,
        };
    }
    // Look back over ever longer stretches, so a run every 15 minutes and
    // one a year both take a few steps.
    for days in [1, 40, 400, u64::from(CRON_DAYS)] {
        let since = now
            .saturating_sub(days * 86_400_000)
            .max(due.saturating_sub(1));
        let Some(mut latest) = next_after(recurrence, zone, since).filter(|n| *n <= now) else {
            continue;
        };
        while let Some(next) = next_after(recurrence, zone, latest).filter(|n| *n <= now) {
            latest = next;
        }
        return latest;
    }
    due
}

/// How it repeats, for agents and notes: "every Monday at 9:00".
pub(crate) fn describe(recurrence: &Recurrence) -> String {
    match recurrence {
        Recurrence::Daily { at } => format!("every day at {}", clock(at)),
        Recurrence::Weekly { days, at } => format!("{} at {}", on_days(days), clock(at)),
        Recurrence::EveryHours { hours: 1, .. } => "every hour".into(),
        Recurrence::EveryHours { hours, .. } => format!("every {hours} hours"),
        Recurrence::Monthly { day, at } => {
            format!("on the {} of every month at {}", ordinal(*day), clock(at))
        }
        Recurrence::Cron { expression } => format!("on the cron schedule `{expression}`"),
    }
}

/// A run's day for its thread's title: "Mon Dec 7".
pub(crate) fn run_day(at: Millis, zone: &TimeZone) -> String {
    let Some(ts) = timestamp(at) else {
        return String::new();
    };
    ts.to_zoned(zone.clone()).strftime("%a %b %-d").to_string()
}

/// A run's moment for people: "Mon Dec 7, 9:00".
pub(crate) fn run_time(at: Millis, zone: &TimeZone) -> String {
    let Some(ts) = timestamp(at) else {
        return String::new();
    };
    ts.to_zoned(zone.clone())
        .strftime("%a %b %-d, %-H:%M")
        .to_string()
}

fn timestamp(at: Millis) -> Option<Timestamp> {
    Timestamp::from_millisecond(i64::try_from(at).ok()?).ok()
}

fn time(at: TimeOfDay) -> Result<TimeOfDay, String> {
    if at.hour > 23 || at.minute > 59 {
        return Err(format!("{}:{:02} isn't a time of day.", at.hour, at.minute));
    }
    Ok(at)
}

/// The earliest time on a day `matches` that maps to a moment after
/// `after`, looking at most `days` days ahead. Each civil time is resolved
/// in `zone` on its own, since a DST change can push it past later ones.
fn next_on_days(
    zone: &TimeZone,
    after: Timestamp,
    days: u32,
    matches: impl Fn(Date) -> bool,
    times: &[(u8, u8)],
) -> Option<Timestamp> {
    let after_civil = zone.to_datetime(after);
    // Times this much before `after` on the clock can't come after it.
    let too_early = after_civil.saturating_sub(MOST_SHIFT);
    // From the day before: a late time there can be pushed past midnight.
    let mut date = after_civil.date().yesterday().ok()?;
    for _ in 0..days + 1 {
        if matches(date) {
            let mut best: Option<(Timestamp, DateTime)> = None;
            for &(hour, minute) in times {
                let civil = date.at(hour as i8, minute as i8, 0, 0);
                if civil < too_early {
                    continue;
                }
                if best.is_some_and(|(_, b)| civil > b.saturating_add(MOST_SHIFT)) {
                    break;
                }
                let Ok(at) = zone.to_timestamp(civil) else {
                    continue;
                };
                if at > after && best.is_none_or(|(b, _)| at < b) {
                    best = Some((at, civil));
                }
            }
            if let Some((at, _)) = best {
                return Some(at);
            }
        }
        date = date.tomorrow().ok()?;
    }
    None
}

/// Whether two of its next few runs come closer than [`MIN_GAP`].
fn comes_too_often(recurrence: &Recurrence) -> bool {
    let zone = TimeZone::UTC;
    // A fixed start, so the answer doesn't depend on today.
    let mut at = 1_798_761_600_000; // 2027-01-01T00:00:00Z
    let mut previous: Option<Millis> = None;
    for _ in 0..6 {
        let Some(next) = next_after(recurrence, &zone, at) else {
            return false;
        };
        if previous.is_some_and(|p| next - p < MIN_GAP) {
            return true;
        }
        previous = Some(next);
        at = next;
    }
    false
}

fn clock(at: &TimeOfDay) -> String {
    format!("{}:{:02}", at.hour, at.minute)
}

const DAY_NAMES: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];

/// "every Monday", "on weekdays", "every Monday and Thursday".
fn on_days(days: &[u8]) -> String {
    match days {
        [1, 2, 3, 4, 5] => "on weekdays".into(),
        [0, 6] => "on weekends".into(),
        [0, 1, 2, 3, 4, 5, 6] => "every day".into(),
        _ => {
            let names: Vec<&str> = days
                .iter()
                .filter_map(|d| DAY_NAMES.get(*d as usize).copied())
                .collect();
            match names.split_last() {
                Some((last, [])) => format!("every {last}"),
                Some((last, rest)) => format!("every {} and {last}", rest.join(", ")),
                None => "never".into(),
            }
        }
    }
}

fn ordinal(n: u8) -> String {
    let suffix = match (n % 10, n % 100) {
        (1, 11) | (2, 12) | (3, 13) => "th",
        (1, _) => "st",
        (2, _) => "nd",
        (3, _) => "rd",
        _ => "th",
    };
    format!("{n}{suffix}")
}

#[cfg(test)]
mod tests {
    use super::*;

    const NINE: TimeOfDay = TimeOfDay { hour: 9, minute: 0 };

    fn zone(name: &str) -> TimeZone {
        time_zone(name).unwrap()
    }

    /// Ms since the epoch for a civil time in `zone` (`2026-12-07T09:00`).
    fn at(zone: &TimeZone, civil: &str) -> Millis {
        let civil: DateTime = civil.parse().unwrap();
        zone.to_timestamp(civil).unwrap().as_millisecond() as Millis
    }

    /// `ms` as an RFC 3339 time with the zone's offset then.
    fn show(zone: &TimeZone, ms: Millis) -> String {
        timestamp(ms)
            .unwrap()
            .to_zoned(zone.clone())
            .strftime("%Y-%m-%dT%H:%M%:z")
            .to_string()
    }

    /// The next `n` runs after the civil time `from`, shown in `zone`.
    fn runs(recurrence: &Recurrence, zone: &TimeZone, from: &str, n: usize) -> Vec<String> {
        let mut now = at(zone, from);
        let mut out = Vec::new();
        for _ in 0..n {
            now = next_after(recurrence, zone, now).unwrap();
            out.push(show(zone, now));
        }
        out
    }

    #[test]
    fn daily_runs_at_its_time_today_or_tomorrow() {
        let berlin = zone("Europe/Berlin");
        let daily = Recurrence::Daily { at: NINE };
        assert_eq!(
            runs(&daily, &berlin, "2026-12-07T08:59", 2),
            ["2026-12-07T09:00+01:00", "2026-12-08T09:00+01:00"]
        );
        // Exactly at its time, the next run is tomorrow's.
        assert_eq!(
            runs(&daily, &berlin, "2026-12-07T09:00", 1),
            ["2026-12-08T09:00+01:00"]
        );
    }

    #[test]
    fn weekly_runs_on_each_chosen_day() {
        let tokyo = zone("Asia/Tokyo");
        // Monday and Thursday at 17:30; 2026-12-07 is a Monday.
        let weekly = Recurrence::Weekly {
            days: vec![1, 4],
            at: TimeOfDay {
                hour: 17,
                minute: 30,
            },
        };
        assert_eq!(
            runs(&weekly, &tokyo, "2026-12-07T18:00", 3),
            [
                "2026-12-10T17:30+09:00",
                "2026-12-14T17:30+09:00",
                "2026-12-17T17:30+09:00"
            ]
        );
        // Sunday is 0.
        let sundays = Recurrence::Weekly {
            days: vec![0],
            at: NINE,
        };
        assert_eq!(
            runs(&sundays, &tokyo, "2026-12-06T09:00", 1),
            ["2026-12-13T09:00+09:00"]
        );
    }

    #[test]
    fn every_n_hours_counts_real_hours_from_its_start() {
        let utc = TimeZone::UTC;
        let from = at(&utc, "2026-12-07T09:00");
        let every = Recurrence::EveryHours { hours: 5, from };
        assert_eq!(next_after(&every, &utc, from - 1), Some(from));
        assert_eq!(
            runs(&every, &utc, "2026-12-07T09:00", 4),
            [
                "2026-12-07T14:00+00:00",
                "2026-12-07T19:00+00:00",
                "2026-12-08T00:00+00:00",
                "2026-12-08T05:00+00:00"
            ]
        );
        // Before it starts, the first run is its start.
        assert_eq!(
            runs(&every, &utc, "2026-12-01T00:00", 1),
            ["2026-12-07T09:00+00:00"]
        );
    }

    #[test]
    fn monthly_runs_on_the_last_day_of_shorter_months() {
        let utc = TimeZone::UTC;
        let monthly = Recurrence::Monthly { day: 31, at: NINE };
        assert_eq!(
            runs(&monthly, &utc, "2027-01-15T00:00", 4),
            [
                "2027-01-31T09:00+00:00",
                "2027-02-28T09:00+00:00",
                "2027-03-31T09:00+00:00",
                "2027-04-30T09:00+00:00"
            ]
        );
        // A leap year's February has a 29th.
        let the_30th = Recurrence::Monthly { day: 30, at: NINE };
        assert_eq!(
            runs(&the_30th, &utc, "2028-02-01T00:00", 1),
            ["2028-02-29T09:00+00:00"]
        );
        let the_1st = Recurrence::Monthly { day: 1, at: NINE };
        assert_eq!(
            runs(&the_1st, &utc, "2026-12-01T09:00", 2),
            ["2027-01-01T09:00+00:00", "2027-02-01T09:00+00:00"]
        );
    }

    #[test]
    fn cron_expressions_run_in_the_schedules_zone() {
        let new_york = zone("America/New_York");
        let cron = Recurrence::Cron {
            expression: "30 8 * * 1-5".into(),
        };
        // Friday evening: next is Monday morning.
        assert_eq!(
            runs(&cron, &new_york, "2026-12-11T18:00", 2),
            ["2026-12-14T08:30-05:00", "2026-12-15T08:30-05:00"]
        );
        let quarterly = Recurrence::Cron {
            expression: "0 0 1 */3 *".into(),
        };
        assert_eq!(
            runs(&quarterly, &new_york, "2026-12-08T00:00", 2),
            ["2027-01-01T00:00-05:00", "2027-04-01T00:00-04:00"]
        );
        // February 29th, years apart.
        let leap = Recurrence::Cron {
            expression: "0 12 29 2 *".into(),
        };
        assert_eq!(
            runs(&leap, &new_york, "2026-12-08T00:00", 2),
            ["2028-02-29T12:00-05:00", "2032-02-29T12:00-05:00"]
        );
    }

    #[test]
    fn a_time_skipped_by_dst_runs_just_after_the_gap() {
        // Clocks in New York jump from 2:00 to 3:00 on 2027-03-14.
        let new_york = zone("America/New_York");
        let daily = Recurrence::Daily {
            at: TimeOfDay {
                hour: 2,
                minute: 30,
            },
        };
        assert_eq!(
            runs(&daily, &new_york, "2027-03-13T12:00", 3),
            [
                "2027-03-14T03:30-04:00",
                "2027-03-15T02:30-04:00",
                "2027-03-16T02:30-04:00"
            ]
        );
        // A 9:00 schedule stays at 9:00 on the clock across the change.
        let nine = Recurrence::Daily { at: NINE };
        assert_eq!(
            runs(&nine, &new_york, "2027-03-13T12:00", 2),
            ["2027-03-14T09:00-04:00", "2027-03-15T09:00-04:00"]
        );
    }

    #[test]
    fn a_time_that_happens_twice_runs_once() {
        // Clocks in Berlin go back from 3:00 to 2:00 on 2027-10-31.
        let berlin = zone("Europe/Berlin");
        let daily = Recurrence::Daily {
            at: TimeOfDay {
                hour: 2,
                minute: 30,
            },
        };
        assert_eq!(
            runs(&daily, &berlin, "2027-10-30T12:00", 2),
            ["2027-10-31T02:30+02:00", "2027-11-01T02:30+01:00"]
        );
        // Hourly cron: 2:00 once, then 3:00.
        let hourly = Recurrence::Cron {
            expression: "0 * * * *".into(),
        };
        assert_eq!(
            runs(&hourly, &berlin, "2027-10-31T01:30", 3),
            [
                "2027-10-31T02:00+02:00",
                "2027-10-31T03:00+01:00",
                "2027-10-31T04:00+01:00"
            ]
        );
    }

    #[test]
    fn every_n_hours_keeps_real_time_across_dst() {
        let berlin = zone("Europe/Berlin");
        let from = at(&berlin, "2027-03-27T20:00");
        let every = Recurrence::EveryHours { hours: 12, from };
        // Clocks jump forward at 2:00 on the 28th: 12 real hours later is 9:00 on the clock.
        assert_eq!(
            runs(&every, &berlin, "2027-03-27T20:00", 2),
            ["2027-03-28T09:00+02:00", "2027-03-28T21:00+02:00"]
        );
    }

    #[test]
    fn the_latest_missed_run_is_the_one_that_counts() {
        let utc = TimeZone::UTC;
        let weekly = Recurrence::Weekly {
            days: vec![1],
            at: NINE,
        };
        let first = at(&utc, "2026-12-07T09:00");
        let now = at(&utc, "2026-12-30T12:00");
        assert_eq!(
            show(&utc, latest_due(&weekly, &utc, first, now)),
            "2026-12-28T09:00+00:00"
        );
        // Nothing later than `due` yet: it's `due`.
        assert_eq!(latest_due(&weekly, &utc, first, first + 1000), first);
        let every = Recurrence::EveryHours {
            hours: 2,
            from: first,
        };
        assert_eq!(
            show(
                &utc,
                latest_due(&every, &utc, first, first + 5 * 3_600_000 + 1)
            ),
            "2026-12-07T13:00+00:00"
        );
        let cron = Recurrence::Cron {
            expression: "*/15 * * * *".into(),
        };
        let later = at(&utc, "2027-03-01T10:07");
        assert_eq!(
            show(&utc, latest_due(&cron, &utc, first, later)),
            "2027-03-01T10:00+00:00"
        );
    }

    #[test]
    fn plain_cron_expressions_become_plain_recurrences() {
        assert_eq!(
            from_cron("0 9 * * 1").unwrap(),
            Recurrence::Weekly {
                days: vec![1],
                at: NINE
            }
        );
        assert_eq!(
            from_cron("0 9 * * *").unwrap(),
            Recurrence::Daily { at: NINE }
        );
        assert_eq!(
            from_cron("0 9 * * 0-6").unwrap(),
            Recurrence::Daily { at: NINE }
        );
        assert_eq!(
            from_cron("0 9 1 * *").unwrap(),
            Recurrence::Monthly { day: 1, at: NINE }
        );
        // Cron skips months without a 31st; plain monthly wouldn't.
        assert!(matches!(
            from_cron("0 9 31 * *").unwrap(),
            Recurrence::Cron { .. }
        ));
        assert_eq!(
            from_cron("0  9,17 * * 1").unwrap(),
            Recurrence::Cron {
                expression: "0 9,17 * * 1".into()
            }
        );
    }

    #[test]
    fn checks_say_what_is_wrong() {
        let wrong = [
            Recurrence::Daily {
                at: TimeOfDay {
                    hour: 24,
                    minute: 0,
                },
            },
            Recurrence::Weekly {
                days: vec![],
                at: NINE,
            },
            Recurrence::Weekly {
                days: vec![7],
                at: NINE,
            },
            Recurrence::Monthly { day: 0, at: NINE },
            Recurrence::EveryHours { hours: 0, from: 0 },
            Recurrence::Cron {
                expression: "*/5 * * * *".into(),
            },
            Recurrence::Cron {
                expression: "0 9 * *".into(),
            },
        ];
        for recurrence in wrong {
            assert!(check(recurrence.clone()).is_err(), "{recurrence:?}");
        }
        assert_eq!(
            check(Recurrence::Weekly {
                days: vec![4, 1, 4],
                at: NINE
            })
            .unwrap(),
            Recurrence::Weekly {
                days: vec![1, 4],
                at: NINE
            }
        );
        assert!(
            check(Recurrence::Cron {
                expression: "*/15 * * * *".into()
            })
            .is_ok()
        );
        assert!(time_zone("Mars/Olympus").is_err());
    }

    #[test]
    fn describes_itself_plainly() {
        let weekly = |days: Vec<u8>| describe(&Recurrence::Weekly { days, at: NINE });
        assert_eq!(weekly(vec![1]), "every Monday at 9:00");
        assert_eq!(weekly(vec![1, 4]), "every Monday and Thursday at 9:00");
        assert_eq!(weekly(vec![1, 2, 3, 4, 5]), "on weekdays at 9:00");
        assert_eq!(
            describe(&Recurrence::Monthly { day: 2, at: NINE }),
            "on the 2nd of every month at 9:00"
        );
        assert_eq!(ordinal(11), "11th");
        assert_eq!(ordinal(23), "23rd");
        let utc = TimeZone::UTC;
        let monday = at(&utc, "2026-12-07T09:00");
        assert_eq!(run_day(monday, &utc), "Mon Dec 7");
        assert_eq!(run_time(monday, &utc), "Mon Dec 7, 9:00");
    }
}
