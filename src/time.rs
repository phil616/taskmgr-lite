use anyhow::{Result, bail};
use chrono::{DateTime, FixedOffset, NaiveDate, NaiveDateTime, TimeZone, Utc};

use crate::model::DisplayUnit;

pub type Instant = DateTime<Utc>;

/// Keep the original application's Beijing civil time for input, display and daily reminders.
pub fn beijing() -> FixedOffset {
    FixedOffset::east_opt(8 * 3600).unwrap()
}

pub fn date(t: Instant) -> NaiveDate {
    t.with_timezone(&beijing()).date_naive()
}

pub fn format(t: Instant) -> String {
    t.with_timezone(&beijing()).format("%Y-%m-%d %H:%M").to_string()
}

pub fn precise(t: Instant) -> String {
    t.with_timezone(&beijing()).format("%Y-%m-%d %H:%M:%S").to_string()
}

pub fn parse(input: &str) -> Result<Instant> {
    let s = input.trim();
    if let Ok(t) = DateTime::parse_from_rfc3339(s) {
        return Ok(t.with_timezone(&Utc));
    }
    let s = s.replace('T', " ");
    let naive = NaiveDateTime::parse_from_str(&s, "%Y-%m-%d %H:%M:%S%.f")
        .or_else(|_| NaiveDateTime::parse_from_str(&s, "%Y-%m-%d %H:%M"))
        .or_else(|_| NaiveDate::parse_from_str(&s, "%Y-%m-%d").map(|d| d.into()));
    if let Ok(dt) = naive
        && let Some(t) = beijing().from_local_datetime(&dt).single()
    {
        return Ok(t.with_timezone(&Utc));
    }
    bail!("请输入有效的北京时间，如 2027-03-01 09:30")
}

pub fn duration(seconds: i64, unit: DisplayUnit) -> String {
    let seconds = seconds.unsigned_abs();
    let (days, hours, minutes, seconds) = (seconds / 86400, seconds / 3600, seconds / 60, seconds % 60);
    let mut parts = Vec::new();
    if unit == DisplayUnit::Days && days > 0 {
        parts.push(format!("{days} 天"));
    }
    if matches!(unit, DisplayUnit::Days | DisplayUnit::Hours) {
        let h = if unit == DisplayUnit::Days { hours % 24 } else { hours };
        if h > 0 {
            parts.push(format!("{h} 小时"));
        }
    }
    if unit == DisplayUnit::Seconds {
        return format!("{} 秒", minutes * 60 + seconds);
    }
    let m = if unit == DisplayUnit::Minutes { minutes } else { minutes % 60 };
    if m > 0 {
        parts.push(format!("{m} 分钟"));
    }
    if minutes == 0 || (hours == 0 && seconds != 0) {
        parts.push(format!("{seconds} 秒"));
    }
    parts.join(" ")
}
