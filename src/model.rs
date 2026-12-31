use anyhow::{Result, ensure};
use chrono::{TimeDelta, Utc};
use rusqlite::types::{Assign, FromSql, FromSqlError, FromSqlResult, ToSql, ValueRef};
use rust_decimal::{Decimal, prelude::ToPrimitive};
use serde::{Deserialize, Deserializer, Serialize};
use uuid::Uuid;

use crate::time::{self, Instant};

pub type Id = Uuid;

// Go's JSON encoder represented nil slices as null in the original backups.
pub(crate) fn nullable_list<'de, T: Deserialize<'de>, D: Deserializer<'de>>(
    de: D,
) -> Result<Vec<T>, D::Error> {
    Ok(Option::<Vec<T>>::deserialize(de)?.unwrap_or_default())
}

macro_rules! choices {
    ($name:ident { $($variant:ident => ($key:literal, $label:literal)),+ $(,)? }) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        pub enum $name {
            $(#[serde(rename = $key)] $variant),+
        }

        impl $name {
            pub const ALL: &'static [Self] = &[$(Self::$variant),+];
            pub fn label(self) -> &'static str {
                match self { $(Self::$variant => $label),+ }
            }
            pub fn key(self) -> &'static str {
                match self { $(Self::$variant => $key),+ }
            }
        }

        impl ToSql for $name {
            fn to_sql(&self, out: Assign<'_>) -> rusqlite::Result<()> {
                out.assign_transient_text(self.key())
            }
        }

        impl FromSql for $name {
            fn column_result(value: ValueRef<'_>) -> FromSqlResult<Self> {
                match value.as_str()? {
                    $($key => Ok(Self::$variant),)+
                    _ => Err(FromSqlError::InvalidType),
                }
            }
        }
    };
}

choices!(Kind {
    TimeDown => ("time_countdown", "时间倒计时"),
    TimeUp => ("time_countup", "时间正计时"),
    CountDown => ("count_countdown", "数值倒计时"),
    CountUp => ("count_countup", "数值正计时"),
});
choices!(Status {
    Active => ("active", "激活"),
    Paused => ("paused", "暂停"),
    Completed => ("completed", "已完成"),
    Archived => ("archived", "已归档"),
});
choices!(Priority {
    Low => ("low", "低"),
    Normal => ("normal", "普通"),
    High => ("high", "高"),
    Critical => ("critical", "紧急"),
});
choices!(DisplayUnit {
    Days => ("days", "天"),
    Hours => ("hours", "小时"),
    Minutes => ("minutes", "分钟"),
    Seconds => ("seconds", "秒"),
});
choices!(Level {
    Info => ("info", "信息"),
    Warning => ("warning", "预警"),
    Critical => ("critical", "紧急"),
});
choices!(CertKind {
    X509 => ("x509", "X.509"),
    Gpg => ("gpg", "GPG"),
});

impl Kind {
    pub fn is_count(self) -> bool {
        matches!(self, Self::CountDown | Self::CountUp)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Project {
    pub id: Id,
    pub title: String,
    pub description: String,
    pub status: Status,
    pub color: String,
    pub icon: String,
    pub sort_order: i64,
    pub created_at: Instant,
    pub updated_at: Instant,
}

impl Project {
    pub fn new(title: impl Into<String>) -> Self {
        let now = Utc::now();
        Self {
            id: Id::new_v4(),
            title: title.into(),
            description: String::new(),
            status: Status::Active,
            color: String::new(),
            icon: String::new(),
            sort_order: 0,
            created_at: now,
            updated_at: now,
        }
    }

    pub fn validate(&self) -> Result<()> {
        validate_title(&self.title)?;
        ensure!(self.description.chars().count() <= 10_000, "项目介绍不能超过 10000 个字符");
        ensure!(self.status != Status::Paused, "项目不支持暂停状态");
        ensure!(self.icon.chars().count() <= 64, "项目图标不能超过 64 个字符");
        Ok(())
    }
}

fn validate_title(title: &str) -> Result<()> {
    ensure!(!title.trim().is_empty(), "请填写标题");
    ensure!(title.chars().count() <= 128, "标题不能超过 128 个字符");
    Ok(())
}

/// Project membership and timing are independent. Multiple todos may follow
/// the same clock, so checking one off never mutates its timer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Todo {
    pub id: Id,
    pub project_id: Option<Id>,
    pub unit_id: Option<Id>,
    pub title: String,
    #[serde(default)]
    pub description: String,
    pub completed_at: Option<Instant>,
    pub created_at: Instant,
    pub updated_at: Instant,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TodoTiming {
    Deadline { at: Instant, remaining: TimeDelta },
    Duration { start: Instant, elapsed: TimeDelta },
}

impl Todo {
    pub fn new(title: impl Into<String>) -> Self {
        let now = Utc::now();
        Self {
            id: Id::new_v4(),
            project_id: None,
            unit_id: None,
            title: title.into(),
            description: String::new(),
            completed_at: None,
            created_at: now,
            updated_at: now,
        }
    }

    pub fn validate(&self) -> Result<()> {
        validate_title(&self.title)?;
        ensure!(!self.title.contains(['\r', '\n']), "待办标题只能有一行");
        ensure!(self.description.chars().count() <= 10_000, "待办描述不能超过 10000 个字符");
        Ok(())
    }

    /// Always follow the timer's current reference. A finished todo stops
    /// accumulating time at completion, even if other todos keep counting.
    pub fn timing(&self, unit: &Unit, now: Instant) -> Option<TodoTiming> {
        if self.unit_id != Some(unit.id) {
            return None;
        }
        let end = self.completed_at.unwrap_or(now);
        let t = unit.reference_time()?;
        match unit.kind {
            Kind::TimeDown => Some(TodoTiming::Deadline { at: t, remaining: t - end }),
            Kind::TimeUp => Some(TodoTiming::Duration { start: t, elapsed: end - t }),
            _ => None,
        }
    }

    pub fn belongs_to(&self, owner: Owner) -> bool {
        match owner {
            Owner::Project(id) => self.project_id == Some(id),
            Owner::Unit(id) => self.unit_id == Some(id),
        }
    }

    pub fn matches(&self, lowercase_query: &str) -> bool {
        lowercase_query.is_empty()
            || self.title.to_lowercase().contains(lowercase_query)
            || self.description.to_lowercase().contains(lowercase_query)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Unit {
    pub id: Id,
    pub project_id: Option<Id>,
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(rename = "type")]
    pub kind: Kind,
    pub status: Status,
    pub priority: Priority,
    #[serde(default, deserialize_with = "nullable_list")]
    pub tags: Vec<String>,
    #[serde(default)]
    pub color: String,

    pub target_time: Option<Instant>,
    pub start_time: Option<Instant>,
    #[serde(default = "days")]
    pub display_unit: DisplayUnit,
    #[serde(default, deserialize_with = "nullable_list")]
    pub remind_before_days: Vec<u32>,
    #[serde(default, deserialize_with = "nullable_list")]
    pub remind_after_days: Vec<u32>,

    pub current_value: Option<Decimal>,
    pub target_value: Option<Decimal>,
    #[serde(default = "one")]
    pub step: Decimal,
    #[serde(default)]
    pub unit_label: String,
    #[serde(default)]
    pub allow_exceed: bool,
    #[serde(default, deserialize_with = "nullable_list")]
    pub remind_on_values: Vec<Decimal>,
    pub created_at: Instant,
    pub updated_at: Instant,
}

fn days() -> DisplayUnit {
    DisplayUnit::Days
}
fn one() -> Decimal {
    Decimal::ONE
}

impl Unit {
    pub fn new(title: impl Into<String>, kind: Kind) -> Self {
        let now = Utc::now();
        Self {
            id: Id::new_v4(),
            project_id: None,
            title: title.into(),
            description: String::new(),
            kind,
            status: Status::Active,
            priority: Priority::Normal,
            tags: Vec::new(),
            color: String::new(),
            target_time: None,
            start_time: None,
            display_unit: DisplayUnit::Days,
            remind_before_days: Vec::new(),
            remind_after_days: Vec::new(),
            current_value: kind.is_count().then_some(Decimal::ZERO),
            target_value: None,
            step: Decimal::ONE,
            unit_label: String::new(),
            allow_exceed: false,
            remind_on_values: Vec::new(),
            created_at: now,
            updated_at: now,
        }
    }

    pub fn validate(&self) -> Result<()> {
        validate_title(&self.title)?;
        ensure!(self.description.chars().count() <= 2048, "单元描述不能超过 2048 个字符");
        ensure!(self.unit_label.chars().count() <= 20, "单位标签不能超过 20 个字符");
        if self.kind.is_count() {
            ensure!(self.step > Decimal::ZERO, "步长必须大于 0");
        }
        Ok(())
    }

    pub fn check_value(&self, next: Decimal) -> Result<()> {
        ensure!(self.kind.is_count(), "仅数值单元支持调整数值");
        if self.kind == Kind::CountDown
            && !self.allow_exceed
            && let Some(target) = self.target_value
        {
            ensure!(next <= target, "不允许超出目标值 {target}");
        }
        Ok(())
    }

    pub fn reference_time(&self) -> Option<Instant> {
        match self.kind {
            Kind::TimeDown => self.target_time,
            Kind::TimeUp => self.start_time,
            _ => None,
        }
    }

    pub fn value(&self) -> Decimal {
        self.current_value.unwrap_or_default()
    }

    pub fn alert(&self, now: Instant) -> Option<Alert> {
        if self.status != Status::Active || self.kind != Kind::TimeDown {
            return None;
        }
        let remaining = self.target_time? - now;
        if remaining <= TimeDelta::zero() {
            Some(Alert::Expired)
        } else if remaining <= TimeDelta::days(1) {
            Some(Alert::Urgent)
        } else if remaining <= TimeDelta::days(7) {
            Some(Alert::Soon)
        } else {
            None
        }
    }

    /// Fraction elapsed for a deadline, or completed for a numeric goal.
    pub fn progress(&self, now: Instant) -> Option<f32> {
        let fraction = match self.kind {
            Kind::TimeDown => {
                let total = (self.target_time? - self.created_at).num_milliseconds();
                if total <= 0 {
                    1.0
                } else {
                    (now - self.created_at).num_milliseconds() as f64 / total as f64
                }
            }
            Kind::CountDown => {
                let target = self.target_value?;
                if target <= Decimal::ZERO {
                    return None;
                }
                self.value().to_f64()? / target.to_f64()?
            }
            _ => return None,
        };
        Some(fraction.clamp(0., 1.) as f32)
    }

    pub fn display(&self, now: Instant) -> String {
        match self.kind {
            Kind::TimeDown => match self.target_time {
                Some(t) if t <= now => "已超期".into(),
                Some(t) => time::duration((t - now).num_seconds().max(1), self.display_unit),
                None => "未设截止时间".into(),
            },
            Kind::TimeUp => match self.start_time {
                Some(t) if t > now => {
                    format!("距开始 {}", time::duration((t - now).num_seconds().max(1), self.display_unit))
                }
                Some(t) => time::duration((now - t).num_seconds(), self.display_unit),
                None => "未设开始时间".into(),
            },
            Kind::CountDown | Kind::CountUp => {
                let mut amount = self.value().normalize().to_string();
                if self.kind == Kind::CountDown
                    && let Some(target) = self.target_value
                {
                    amount.push_str(&format!(" / {}", target.normalize()));
                }
                if !self.unit_label.is_empty() {
                    amount.push(' ');
                    amount.push_str(&self.unit_label);
                }
                amount
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Alert {
    Expired,
    Urgent,
    Soon,
}

impl Alert {
    pub fn label(self) -> &'static str {
        match self {
            Self::Expired => "已超期",
            Self::Urgent => "紧急",
            Self::Soon => "即将到期",
        }
    }
}

#[derive(Default, Debug, PartialEq, Eq)]
pub struct Summary {
    pub active: usize,
    pub paused: usize,
    pub completed: usize,
    pub archived: usize,
    pub expiring: usize,
    pub expired: usize,
}

impl Summary {
    pub fn total(&self) -> usize {
        self.active + self.paused + self.completed + self.archived
    }

    pub fn of<'a>(units: impl IntoIterator<Item = &'a Unit>, now: Instant) -> Self {
        let mut out = Self::default();
        for unit in units {
            match unit.status {
                Status::Active => out.active += 1,
                Status::Paused => out.paused += 1,
                Status::Completed => out.completed += 1,
                Status::Archived => out.archived += 1,
            }
            match unit.alert(now) {
                Some(Alert::Expired) => out.expired += 1,
                Some(_) => out.expiring += 1,
                None => (),
            }
        }
        out
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UnitLog {
    pub id: Id,
    pub unit_id: Id,
    pub delta: Decimal,
    pub value_before: Decimal,
    pub value_after: Decimal,
    pub note: String,
    pub operated_at: Instant,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Notification {
    pub id: Id,
    pub unit_id: Id,
    pub level: Level,
    pub message: String,
    pub is_read: bool,
    pub triggered_at: Instant,
    pub read_at: Option<Instant>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Attachment {
    pub id: Id,
    pub filename: String,
    pub content_type: String,
    pub size: u64,
    pub created_at: Instant,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "owner_type", content = "owner_id", rename_all = "lowercase")]
pub enum Owner {
    Project(Id),
    Unit(Id),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Link {
    pub id: Id,
    pub attachment_id: Id,
    #[serde(flatten)]
    pub owner: Owner,
    pub created_at: Instant,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Certificate {
    pub id: Id,
    pub attachment_id: Id,
    #[serde(rename = "type")]
    pub kind: CertKind,
    pub common_name: String,
    pub subject: String,
    pub issuer: String,
    pub serial_number: String,
    pub fingerprint: String,
    pub algorithm: String,
    #[serde(default, deserialize_with = "nullable_list")]
    pub dns_names: Vec<String>,
    #[serde(default, deserialize_with = "nullable_list")]
    pub emails: Vec<String>,
    #[serde(default, deserialize_with = "nullable_list")]
    pub user_ids: Vec<String>,
    pub not_before: Instant,
    pub expires_at: Option<Instant>,
    pub revoked: bool,
    pub countdown_unit_id: Option<Id>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Validity {
    Revoked,
    Future,
    Unlimited,
    Expired,
    Expiring,
    Valid,
}

impl Certificate {
    pub fn name(&self) -> &str {
        if !self.common_name.is_empty() {
            &self.common_name
        } else if !self.subject.is_empty() {
            &self.subject
        } else {
            &self.fingerprint
        }
    }

    pub fn validity(&self, now: Instant) -> Validity {
        if self.revoked {
            return Validity::Revoked;
        }
        if now < self.not_before {
            return Validity::Future;
        }
        match self.expires_at {
            None => Validity::Unlimited,
            Some(exp) if exp <= now => Validity::Expired,
            Some(exp) if exp - now <= TimeDelta::days(30) => Validity::Expiring,
            _ => Validity::Valid,
        }
    }
}
