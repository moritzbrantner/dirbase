//! Date and date-time parsing for `date` and `datetime` columns.
//!
//! `date` values use `%Y-%m-%d`. `datetime` values must be RFC 3339, the
//! format chrono's `parse_from_rfc3339` accepted: jiff's own parser also takes
//! wider ISO 8601/Temporal forms (missing seconds, basic format, bracketed time
//! zones), so a syntax check keeps validation exactly as strict as before.

use std::sync::LazyLock;

use jiff::{Timestamp, civil::Date};
use regex::Regex;

static RFC3339: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^\d{4}-\d{2}-\d{2}[Tt ]\d{2}:\d{2}:\d{2}(\.\d+)?([Zz]|[+-]\d{2}:\d{2})$")
        .expect("valid RFC 3339 pattern")
});

/// Parses a `date` column value (`YYYY-MM-DD`).
pub(crate) fn parse_date(text: &str) -> Result<Date, String> {
    Date::strptime("%Y-%m-%d", text).map_err(|err| err.to_string())
}

/// Parses an RFC 3339 `datetime` column value into an instant.
pub(crate) fn parse_rfc3339(text: &str) -> Result<Timestamp, String> {
    if !RFC3339.is_match(text) {
        return Err("expected an RFC 3339 date-time such as 2024-01-31T12:00:00Z".to_string());
    }
    text.parse::<Timestamp>().map_err(|err| err.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_follow_the_year_month_day_format() {
        for valid in ["2024-01-01", "2024-1-1", "2024-02-29"] {
            assert!(parse_date(valid).is_ok(), "{valid}");
        }
        for invalid in ["2024-02-30", "20240101", "2024-01-01T00:00:00", "2023-02-29"] {
            assert!(parse_date(invalid).is_err(), "{invalid}");
        }
    }

    #[test]
    fn datetimes_accept_rfc3339_only() {
        for valid in [
            "2024-01-01T00:00:00Z",
            "2024-01-01T00:00:00.123Z",
            "2024-01-01T00:00:00+02:00",
            "2024-01-01T00:00:00-00:00",
            "2024-01-01t00:00:00z",
            "2024-01-01 00:00:00Z",
        ] {
            assert!(parse_rfc3339(valid).is_ok(), "{valid}");
        }
        for invalid in [
            "2024-01-01",
            "2024-01-01T00:00:00",
            "2024-01-01T00:00Z",
            "2024-01-01T00:00:00+0200",
            "2024-01-01T00:00:00Z[UTC]",
            "20240101T000000Z",
            "2024-01-01T00:00:00,5Z",
            "2024-01-01T24:00:00Z",
        ] {
            assert!(parse_rfc3339(invalid).is_err(), "{invalid}");
        }
    }

    #[test]
    fn datetimes_compare_as_instants() {
        let utc = parse_rfc3339("2024-01-01T10:00:00Z").unwrap();
        let offset = parse_rfc3339("2024-01-01T12:00:00+02:00").unwrap();
        assert_eq!(utc, offset);
    }
}
