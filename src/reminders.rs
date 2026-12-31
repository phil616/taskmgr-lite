//! Reminder policy. Only active units participate. A late scan (e.g. on
//! startup) evaluates the thresholds at the time of the scan.
use crate::{
    model::{Id, Kind, Level, Notification, Status, Unit},
    time::{self, Instant},
};

/// Keep delivery details from the same snapshot as the notification. A later
/// edit to the unit must not change the deadline or threshold in the email.
pub struct Reminder {
    pub notification: Notification,
    pub(crate) title: String,
    pub(crate) details: Vec<(&'static str, String)>,
}

pub fn due(unit: &Unit, now: Instant) -> Option<Reminder> {
    if unit.status != Status::Active {
        return None;
    }
    let mut details = Vec::new();
    let (level, reason) = match unit.kind {
        Kind::TimeDown => {
            let target = unit.target_time?;
            if target <= now {
                details.push(("截止时间", time::precise(target)));
                (Level::Critical, "已超期".to_string())
            } else {
                let days = (target - now).num_days();
                let limit =
                    unit.remind_before_days.iter().copied().filter(|&d| days <= i64::from(d)).min()?;
                details.push(("截止时间", time::precise(target)));
                details.push(("提醒阈值", format!("剩余天数 ≤ {limit} 天")));
                let level = if days <= 1 { Level::Critical } else { Level::Warning };
                (level, format!("距到期还剩 {}", unit.display(now)))
            }
        }
        Kind::TimeUp => {
            let start = unit.start_time?;
            if start > now {
                return None;
            }
            let days = (now - start).num_days();
            let limit = unit.remind_after_days.iter().copied().filter(|&d| days >= i64::from(d)).max()?;
            details.push(("开始时间", time::precise(start)));
            details.push(("提醒阈值", format!("持续天数 ≥ {limit} 天")));
            (Level::Warning, format!("已持续 {}", unit.display(now)))
        }
        Kind::CountDown | Kind::CountUp => {
            let value = unit.current_value?;
            let limit = unit.remind_on_values.iter().copied().filter(|&v| value >= v).max()?;
            let suffix =
                if unit.unit_label.is_empty() { String::new() } else { format!(" {}", unit.unit_label) };
            details.push(("提醒阈值", format!("当前值 ≥ {}{suffix}", limit.normalize())));
            (Level::Info, format!("当前值已达 {}{suffix}", value.normalize()))
        }
    };
    details.push(("计时类型", unit.kind.label().into()));
    details.push(("触发时间", time::precise(now)));
    Some(Reminder {
        notification: Notification {
            id: Id::new_v4(),
            unit_id: unit.id,
            level,
            message: format!("[{}] {}", unit.title, reason.trim_end()),
            is_read: false,
            triggered_at: now,
            read_at: None,
        },
        title: unit.title.clone(),
        details,
    })
}
