//! Date input and output: the date forms the API accepts (Laravel's `date` rule and Carbon's
//! parser for the common forms) and the ISO-8601 form the wire carries.

use laravel::time::civil::{Date, DateTime};
use laravel::time::tz::TimeZone;
use laravel::time::{Timestamp, ZonedDateTime};

/// Parses `text` as an instant: RFC 3339 (`2026-01-05T09:00:00+00:00`), a date-time
/// (`2026-01-05 09:00:00`, `2026-01-05T09:00`) or a date (`2026-01-05`, midnight), the last two
/// in UTC.
pub(crate) fn parse(text: &str) -> Option<Timestamp> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    if let Ok(timestamp) = text.parse::<Timestamp>() {
        return Some(timestamp);
    }
    if let Ok(zoned) = text.parse::<ZonedDateTime>() {
        return Some(zoned.timestamp());
    }
    let normalised = text.replacen(' ', "T", 1);
    if let Ok(datetime) = normalised.parse::<DateTime>() {
        return datetime
            .to_zoned_datetime(TimeZone::UTC)
            .ok()
            .map(|zoned| zoned.timestamp());
    }
    if let Ok(date) = text.parse::<Date>() {
        return date
            .to_zoned_datetime(TimeZone::UTC)
            .ok()
            .map(|zoned| zoned.timestamp());
    }
    None
}

/// Parses a date-only filter bound: its start of day (`from`) or its last instant (`to`).
pub(crate) fn day_bound(text: &str, end: bool) -> Option<Timestamp> {
    let text = text.trim();
    if let Ok(date) = text.parse::<Date>() {
        let zoned = date.to_zoned_datetime(TimeZone::UTC).ok()?;
        return if end {
            // The last instant of the day: rows keep sub-second timestamps, so a bound at
            // 23:59:59 would miss one stored later in that second (Carbon's `endOfDay`).
            zoned
                .checked_add(laravel::time::Span::new().days(1))
                .ok()
                .map(|next| next.timestamp() - laravel::time::SignedDuration::from_nanos(1))
        } else {
            Some(zoned.timestamp())
        };
    }
    parse(text)
}

/// The instant as Carbon's `toIso8601String()` in UTC (`2026-01-05T09:00:00+00:00`).
pub(crate) fn iso(at: Timestamp) -> String {
    at.to_zoned_datetime(TimeZone::UTC)
        .strftime("%Y-%m-%dT%H:%M:%S+00:00")
        .to_string()
}

/// [`iso`] for an optional instant.
pub(crate) fn iso_option(at: Option<Timestamp>) -> Option<String> {
    at.map(iso)
}

/// Now, in UTC, truncated to the whole second (the timestamps the PHP twin stores).
pub(crate) fn now() -> Timestamp {
    let now = laravel::now().timestamp();
    Timestamp::from_second(now.as_second()).unwrap_or(now)
}

/// `at` truncated to the whole second.
pub(crate) fn whole_second(at: Timestamp) -> Timestamp {
    Timestamp::from_second(at.as_second()).unwrap_or(at)
}

/// Whether `text` is a date without a time (`2026-01-05`).
pub(crate) fn is_whole_day(text: &str) -> bool {
    let text = text.trim();
    text.len() == 10
        && text.bytes().enumerate().all(|(index, byte)| {
            if index == 4 || index == 7 {
                byte == b'-'
            } else {
                byte.is_ascii_digit()
            }
        })
}
