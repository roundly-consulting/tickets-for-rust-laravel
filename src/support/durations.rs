//! ISO-8601 durations as the PHP twin reads them (`Durations::parse`): `P[nY][nM][nW][nD][T[nH][nM][nS]]`,
//! whole numbers only, at least one part, positive. Total seconds follow Carbon's factors (a
//! month is four weeks, a year twelve months); adding a duration to an instant is calendar
//! arithmetic in the application's zone, as `CarbonImmutable::add()` is.
//!
//! Unlike PHP, a part too large for a calendar span (past about 20,000 years) is not a duration,
//! and a sum past the calendar (year 9999) is `None`.

use std::fmt::Write as _;

use laravel::time::Timestamp;
use laravel::time::tz::TimeZone;

/// A parsed, positive ISO-8601 duration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Duration {
    /// Years.
    pub years: i64,
    /// Months.
    pub months: i64,
    /// Weeks.
    pub weeks: i64,
    /// Days.
    pub days: i64,
    /// Hours.
    pub hours: i64,
    /// Minutes.
    pub minutes: i64,
    /// Seconds.
    pub seconds: i64,
}

impl Duration {
    /// Parses `value`; `None` for anything but a positive duration in the strict form.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        let rest = value.strip_prefix('P')?;
        if rest.is_empty() {
            return None;
        }
        let (date, time) = match rest.split_once('T') {
            Some((date, time)) => {
                if time.is_empty() || !time.starts_with(|c: char| c.is_ascii_digit()) {
                    return None;
                }
                (date, Some(time))
            }
            None => (rest, None),
        };
        let mut duration = Self::default();
        let date_parts = parts(date, &['Y', 'M', 'W', 'D'])?;
        for (unit, number) in date_parts {
            match unit {
                'Y' => duration.years = number,
                'M' => duration.months = number,
                'W' => duration.weeks = number,
                _ => duration.days = number,
            }
        }
        if let Some(time) = time {
            for (unit, number) in parts(time, &['H', 'M', 'S'])? {
                match unit {
                    'H' => duration.hours = number,
                    'M' => duration.minutes = number,
                    _ => duration.seconds = number,
                }
            }
        }
        (duration.fits() && duration.checked_seconds().is_some_and(|seconds| seconds > 0)).then_some(duration)
    }

    /// Whether every part fits a calendar span (jiff's setters panic past it).
    fn fits(&self) -> bool {
        laravel::time::Span::new()
            .try_years(self.years)
            .and_then(|span| span.try_months(self.months))
            .and_then(|span| span.try_weeks(self.weeks))
            .and_then(|span| span.try_days(self.days))
            .and_then(|span| span.try_hours(self.hours))
            .and_then(|span| span.try_minutes(self.minutes))
            .and_then(|span| span.try_seconds(self.seconds))
            .is_ok()
    }

    fn checked_seconds(&self) -> Option<i64> {
        let days = self
            .years
            .checked_mul(336)?
            .checked_add(self.months.checked_mul(28)?)?
            .checked_add(self.weeks.checked_mul(7)?)?
            .checked_add(self.days)?;
        days.checked_mul(86_400)?
            .checked_add(self.hours.checked_mul(3_600)?)?
            .checked_add(self.minutes.checked_mul(60)?)?
            .checked_add(self.seconds)
    }

    /// The length in seconds with Carbon's factors (a month is 28 days, a year 336), saturating.
    #[must_use]
    pub fn total_seconds(&self) -> i64 {
        self.checked_seconds().unwrap_or(i64::MAX)
    }

    /// `at` plus this duration in the application's zone (`APP_TIMEZONE`, the PHP `app.timezone`),
    /// as Carbon adds it; `None` past the calendar.
    #[must_use]
    pub fn after(&self, at: Timestamp) -> Option<Timestamp> {
        self.after_in(at, &crate::config::TicketsConfig::current().app_zone())
    }

    /// `at` plus this duration in `zone`, as `CarbonImmutable::add()` does: years and months
    /// move the month and let a day past its end overflow into the next (Jan 31 + `P1M` is
    /// Mar 3), weeks and days are calendar days (23 or 25 hours across a DST change), and the time
    /// part is elapsed time. `None` past the calendar.
    #[must_use]
    pub fn after_in(&self, at: Timestamp, zone: &TimeZone) -> Option<Timestamp> {
        use laravel::time::civil::Date;
        let local = at.to_zoned_datetime(zone.clone()).datetime();
        let months = i64::from(local.year())
            .checked_mul(12)?
            .checked_add(i64::from(local.month()) - 1)?
            .checked_add(self.years.checked_mul(12)?)?
            .checked_add(self.months)?;
        let year = i16::try_from(months.div_euclid(12)).ok()?;
        let month = i8::try_from(months.rem_euclid(12) + 1).ok()?;
        let first = Date::new(year, month, 1).ok()?;
        let days = i64::from(local.day()) - 1 + self.weeks.checked_mul(7)? + self.days;
        let date = first
            .checked_add(laravel::time::Span::new().try_days(days).ok()?)
            .ok()?;
        let moved = date.to_datetime(local.time()).to_zoned_datetime(zone.clone()).ok()?;
        let clock = laravel::time::SignedDuration::from_secs(
            self.hours
                .checked_mul(3_600)?
                .checked_add(self.minutes.checked_mul(60)?)?
                .checked_add(self.seconds)?,
        );
        moved.timestamp().checked_add(clock).ok()
    }

    /// The duration as the ISO-8601 text it was parsed from (normalised).
    #[must_use]
    pub fn to_iso(&self) -> String {
        let mut out = String::from("P");
        for (number, unit) in [
            (self.years, 'Y'),
            (self.months, 'M'),
            (self.weeks, 'W'),
            (self.days, 'D'),
        ] {
            if number > 0 {
                let _ = write!(out, "{number}{unit}");
            }
        }
        if self.hours + self.minutes + self.seconds > 0 {
            out.push('T');
            for (number, unit) in [(self.hours, 'H'), (self.minutes, 'M'), (self.seconds, 'S')] {
                if number > 0 {
                    let _ = write!(out, "{number}{unit}");
                }
            }
        }
        out
    }
}

/// `text` as `<digits><unit>` pairs, units in `order`, each at most once.
fn parts(text: &str, order: &[char]) -> Option<Vec<(char, i64)>> {
    let mut found = Vec::new();
    let mut next = 0;
    let mut digits = String::new();
    for c in text.chars() {
        if c.is_ascii_digit() {
            digits.push(c);
            continue;
        }
        if digits.is_empty() {
            return None;
        }
        let position = order.iter().skip(next).position(|unit| *unit == c)? + next;
        next = position + 1;
        found.push((c, digits.parse().ok()?));
        digits.clear();
    }
    digits.is_empty().then_some(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strict_forms_only() {
        assert_eq!(Duration::parse("P7D").map(|d| d.total_seconds()), Some(604_800));
        assert_eq!(
            Duration::parse("P1Y2M3DT4H5M6S").map(|d| d.total_seconds()),
            Some(34_142_706)
        );
        for bad in ["P", "PT", "P0D", "7 days", "p7d", "P1DT", "PT1.5H", "-P1D", "P1D2Y"] {
            assert_eq!(Duration::parse(bad), None, "{bad}");
        }
        assert_eq!(Duration::parse("P1DT2H").map(|d| d.to_iso()), Some("P1DT2H".to_owned()));
    }

    fn at(text: &str) -> Timestamp {
        text.parse().unwrap_or_else(|error| panic!("{error}"))
    }

    // A5/B5: jiff's span setters panic out of range; such a duration is no duration.
    #[test]
    fn out_of_range_parts_are_refused() {
        for huge in [
            "P20000Y",
            "PT999999999999H",
            "P99999999D",
            "P9999999999999999999Y",
            "PT99999999999999999S",
        ] {
            assert_eq!(Duration::parse(huge), None, "{huge}");
        }
    }

    // B6: past the calendar the sum is `None`, never "now".
    #[test]
    fn a_sum_past_the_calendar_is_none() {
        let now = at("2026-12-05T10:00:00Z");
        assert_eq!(
            Duration::parse("P9000Y").and_then(|d| d.after_in(now, &TimeZone::UTC)),
            None
        );
        assert!(
            Duration::parse("P900Y")
                .and_then(|d| d.after_in(now, &TimeZone::UTC))
                .is_some()
        );
    }

    // A27: Carbon's `add()`: months overflow into the next month, days are calendar days in the
    // application's zone, the time part is elapsed time.
    #[test]
    fn adds_as_carbon_does() {
        let add = |iso: &str, from: &str, zone: &str| {
            let zone = TimeZone::get(zone).unwrap_or_else(|error| panic!("{error}"));
            Duration::parse(iso)
                .and_then(|d| d.after_in(at(from), &zone))
                .map(|moved| moved.to_string())
        };
        assert_eq!(
            add("P1M", "2026-01-31T09:00:00Z", "UTC").as_deref(),
            Some("2026-03-03T09:00:00Z")
        );
        assert_eq!(
            add("P1Y", "2024-02-29T09:00:00Z", "UTC").as_deref(),
            Some("2025-03-01T09:00:00Z")
        );
        // Bratislava springs forward on 2026-03-29: one calendar day is 23 hours there.
        assert_eq!(
            add("P1D", "2026-03-28T11:00:00Z", "Europe/Bratislava").as_deref(),
            Some("2026-03-29T10:00:00Z")
        );
        assert_eq!(
            add("PT24H", "2026-03-28T11:00:00Z", "Europe/Bratislava").as_deref(),
            Some("2026-03-29T11:00:00Z")
        );
        assert_eq!(
            add("P1W2DT3H", "2026-01-01T00:00:00Z", "UTC").as_deref(),
            Some("2026-01-10T03:00:00Z")
        );
    }
}
