use anyhow::{Result, anyhow};
use chrono::{DateTime, Local, NaiveDate, NaiveTime, TimeZone};
use regex::Regex;

pub fn parse_user_time(value: &str) -> Result<DateTime<Local>> {
    let today = Local::now().date_naive();
    local_datetime(today, parse_time_of_day(value)?)
}

/// Parses a user-supplied time that may include a date.
///
/// Accepts `HH:MM[:SS][am|pm]` (placed on `default_date`),
/// `YYYY-MM-DD HH:MM[:SS][am|pm]`, `YYYY-MM-DDTHH:MM[:SS]`, or RFC 3339.
pub fn parse_user_datetime(value: &str, default_date: NaiveDate) -> Result<DateTime<Local>> {
    let value = value.trim();
    if let Ok(datetime) = DateTime::parse_from_rfc3339(value) {
        return Ok(datetime.with_timezone(&Local));
    }
    let pattern = Regex::new(r"^(\d{4}-\d{2}-\d{2})(?:\s+|T)(.+)$").unwrap();
    if let Some(captures) = pattern.captures(value) {
        let date = parse_date(&captures[1])?;
        return local_datetime(date, parse_time_of_day(&captures[2])?);
    }
    local_datetime(default_date, parse_time_of_day(value)?)
}

pub fn parse_date(value: &str) -> Result<NaiveDate> {
    NaiveDate::parse_from_str(value.trim(), "%Y-%m-%d")
        .map_err(|_| anyhow!("Invalid date format {value:?}. Use YYYY-MM-DD"))
}

/// Moves `datetime` to `date`, keeping its local time of day.
pub fn with_date(datetime: DateTime<Local>, date: NaiveDate) -> Result<DateTime<Local>> {
    local_datetime(date, datetime.time())
}

fn local_datetime(date: NaiveDate, time: NaiveTime) -> Result<DateTime<Local>> {
    Local
        .from_local_datetime(&date.and_time(time))
        .single()
        .ok_or_else(|| anyhow!("Invalid local time"))
}

fn parse_time_of_day(value: &str) -> Result<NaiveTime> {
    let pattern = Regex::new(r"(?i)^(\d{1,2}):(\d{2})(?::(\d{2}))?\s*((?:am|pm)?)$").unwrap();
    let Some(captures) = pattern.captures(value.trim()) else {
        return Err(anyhow!(
            "Invalid time format. Use HH:MM or HH:MM:SS with optional AM/PM, optionally preceded by YYYY-MM-DD"
        ));
    };

    let mut hours: u32 = captures[1].parse()?;
    let minutes: u32 = captures[2].parse()?;
    let seconds: u32 = captures.get(3).map_or(Ok(0), |m| m.as_str().parse())?;
    let meridiem = captures
        .get(4)
        .map_or("", |m| m.as_str())
        .to_ascii_uppercase();

    if !meridiem.is_empty() && hours > 12 {
        return Err(anyhow!("Hours cannot exceed 12 in 12-hour format"));
    }
    if meridiem == "PM" && hours < 12 {
        hours += 12;
    } else if meridiem == "AM" && hours == 12 {
        hours = 0;
    }
    if hours > 23 {
        return Err(anyhow!("Hours cannot exceed 23"));
    }
    if minutes > 59 {
        return Err(anyhow!("Minutes cannot exceed 59"));
    }
    if seconds > 59 {
        return Err(anyhow!("Seconds cannot exceed 59"));
    }

    NaiveTime::from_hms_opt(hours, minutes, seconds).ok_or_else(|| anyhow!("Invalid time format"))
}

pub fn adjust_stop_time(
    start_time: DateTime<Local>,
    stop_time: DateTime<Local>,
) -> DateTime<Local> {
    if start_time.date_naive() < stop_time.date_naive() {
        let candidate =
            Local.from_local_datetime(&start_time.date_naive().and_time(stop_time.time()));
        if let Some(candidate) = candidate.single() {
            if candidate > start_time {
                return candidate;
            }
        }
    }
    stop_time
}

#[cfg(test)]
mod tests {
    use super::parse_user_datetime;
    use chrono::{Local, NaiveDate, TimeZone};

    fn date() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 6, 1).unwrap()
    }

    #[test]
    fn bare_time_uses_default_date() {
        assert_eq!(
            parse_user_datetime("2:30pm", date()).unwrap(),
            Local.with_ymd_and_hms(2026, 6, 1, 14, 30, 0).unwrap()
        );
    }

    #[test]
    fn date_and_time_forms_are_accepted() {
        let expected = Local.with_ymd_and_hms(2026, 5, 3, 9, 15, 0).unwrap();
        assert_eq!(
            parse_user_datetime("2026-05-03 09:15", date()).unwrap(),
            expected
        );
        assert_eq!(
            parse_user_datetime("2026-05-03T09:15:00", date()).unwrap(),
            expected
        );
        assert_eq!(
            parse_user_datetime("2026-05-03 9:15am", date()).unwrap(),
            expected
        );
        let rfc = expected.to_rfc3339();
        assert_eq!(parse_user_datetime(&rfc, date()).unwrap(), expected);
    }

    #[test]
    fn invalid_values_are_rejected() {
        assert!(parse_user_datetime("tomorrow", date()).is_err());
        assert!(parse_user_datetime("2026-13-01 09:00", date()).is_err());
        assert!(parse_user_datetime("25:00", date()).is_err());
    }
}
