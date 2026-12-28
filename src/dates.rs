//! Calendar arithmetic the office's periods need, over the family's civil dates.

use pk_cli_core::dates::{civil_from_days, days_from_civil, Civil};

/// The same day `months` later, or the month's last day where it has no such day.
pub fn add_months((y, m, d): Civil, months: i64) -> Civil {
    let total = days_month_index(y, m) + months;
    let (year, month) = (total.div_euclid(12), total.rem_euclid(12) + 1);
    let first = days_from_civil((year as _, month as _, 1));
    let next = days_from_civil(if month == 12 {
        ((year + 1) as _, 1, 1)
    } else {
        (year as _, (month + 1) as _, 1)
    });
    civil_from_days(first + (i64::from(d) - 1).min(next - first - 1))
}

fn days_month_index(y: impl Into<i64>, m: impl Into<i64>) -> i64 {
    y.into() * 12 + m.into() - 1
}

/// "Saturday" or "Sunday", for a date on one.
pub fn weekend(date: Civil) -> Option<&'static str> {
    // 1970-01-01 was a Thursday.
    match (days_from_civil(date) + 4).rem_euclid(7) {
        0 => Some("Sunday"),
        6 => Some("Saturday"),
        _ => None,
    }
}

/// The status page's `Sep. 25, 2007`.
pub fn parse_page_date(text: &str) -> Option<Civil> {
    const MONTHS: [&str; 12] = [
        "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
    ];
    let mut parts = text.split([' ', ',', '.']).filter(|p| !p.is_empty());
    let name = parts.next()?.get(..3)?.to_lowercase();
    let month = MONTHS.iter().position(|m| *m == name)? as i64 + 1;
    let day: i64 = parts.next()?.parse().ok()?;
    let year: i64 = parts.next()?.parse().ok()?;
    let date = pk_cli_core::dates::parse_iso(&format!("{year:04}-{month:02}-{day:02}")).ok()?;
    // A day the month does not have comes back as another date.
    (civil_from_days(days_from_civil(date)) == date).then_some(date)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn months_clamp_to_the_last_day() {
        assert_eq!(add_months((2026, 8, 31), 6), (2027, 2, 28));
        assert_eq!(add_months((2027, 8, 31), 6), (2028, 2, 29));
        assert_eq!(add_months((2026, 12, 15), 3), (2027, 3, 15));
        assert_eq!(add_months((2026, 11, 30), 1), (2026, 12, 30));
        assert_eq!(add_months((2020, 2, 29), 60), (2025, 2, 28));
    }

    #[test]
    fn weekends_and_page_dates() {
        assert_eq!(weekend((2026, 12, 27)), Some("Sunday"));
        assert_eq!(weekend((2026, 12, 26)), Some("Saturday"));
        assert_eq!(weekend((2026, 12, 28)), None);
        assert_eq!(parse_page_date("Sep. 25, 2007"), Some((2007, 9, 25)));
        assert_eq!(parse_page_date("May 01, 2020"), Some((2020, 5, 1)));
        assert_eq!(parse_page_date("Feb. 30, 2020"), None);
        assert_eq!(parse_page_date(""), None);
    }
}
