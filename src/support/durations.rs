//! ISO-8601 durations as the PHP twin reads them (`Durations::parse`): `P[nY][nM][nW][nD][T[nH][nM][nS]]`,
//! whole numbers only, at least one part, positive. Total seconds follow Carbon's factors (a
//! month is four weeks, a year twelve months); adding a duration to an instant is calendar
//! arithmetic, as `CarbonImmutable::add()` is.

use std::fmt::Write as _;

use laravel::time::Timestamp;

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
        (duration.total_seconds() > 0).then_some(duration)
    }

    /// The length in seconds with Carbon's factors (a month is 28 days, a year 336).
    #[must_use]
    pub const fn total_seconds(&self) -> i64 {
        let days = self.years * 336 + self.months * 28 + self.weeks * 7 + self.days;
        days * 86_400 + self.hours * 3_600 + self.minutes * 60 + self.seconds
    }

    /// `at` plus this duration, in calendar arithmetic (UTC).
    #[must_use]
    pub fn after(&self, at: Timestamp) -> Timestamp {
        use laravel::time::civil::DateTime;
        let utc = laravel::time::tz::TimeZone::UTC;
        let civil: DateTime = at.to_zoned_datetime(utc.clone()).datetime();
        let span = laravel::time::Span::new()
            .years(self.years)
            .months(self.months)
            .weeks(self.weeks)
            .days(self.days)
            .hours(self.hours)
            .minutes(self.minutes)
            .seconds(self.seconds);
        civil
            .checked_add(span)
            .ok()
            .and_then(|moved| moved.to_zoned_datetime(utc).ok())
            .map_or(at, |zoned| zoned.timestamp())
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
}
