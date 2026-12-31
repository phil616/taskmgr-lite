use anyhow::Result;
use chrono::TimeDelta;
use taskmgr_lite::{
    model::{Alert, DisplayUnit, Kind, Level, Status, Unit},
    reminders,
    time::{self, parse},
};

#[test]
fn beijing_input_and_offsets_describe_the_same_instant() -> Result<()> {
    let leap_day = parse("2028-02-29")?;
    assert_eq!(leap_day, parse("2028-02-28T16:00:00Z")?);
    assert_eq!(leap_day, parse("2028-02-29T00:00:00+08:00")?);
    assert_eq!(leap_day, parse(" 2028-02-29 00:00 ")?);
    assert_eq!(time::precise(leap_day - TimeDelta::seconds(1)), "2028-02-28 23:59:59");
    assert_eq!(time::format(leap_day), "2028-02-29 00:00");
    assert!(parse("2027-02-29").is_err());
    assert!(parse("2028-02-29 25:00").is_err());
    assert!(parse("not a date").is_err());
    Ok(())
}

#[test]
fn time_display_counts_in_the_selected_unit() -> Result<()> {
    let now = parse("2027-05-01 10:00")?;
    let mut elapsed = Unit::new("持续时间", Kind::TimeUp);
    elapsed.start_time = Some(now - TimeDelta::seconds(93_785));
    for (unit, expected) in [
        (DisplayUnit::Days, "1 天 2 小时 3 分钟"),
        (DisplayUnit::Hours, "26 小时 3 分钟"),
        (DisplayUnit::Minutes, "1563 分钟"),
        (DisplayUnit::Seconds, "93785 秒"),
    ] {
        elapsed.display_unit = unit;
        assert_eq!(elapsed.display(now), expected);
    }
    elapsed.start_time = Some(now + TimeDelta::seconds(49));
    elapsed.remind_after_days = vec![0];
    assert_eq!(elapsed.display(now), "距开始 49 秒");
    assert!(reminders::due(&elapsed, now).is_none());
    assert!(reminders::due(&elapsed, now + TimeDelta::milliseconds(48_999)).is_none());
    assert_eq!(elapsed.display(now + TimeDelta::seconds(49)), "0 秒");
    Ok(())
}

#[test]
fn dashboard_and_reminders_use_their_own_deadline_thresholds() -> Result<()> {
    let deadline = parse("2027-05-16 08:00:00")?;
    let mut item = Unit::new("里程碑", Kind::TimeDown);
    item.created_at = deadline - TimeDelta::days(14);
    item.target_time = Some(deadline);
    let week = deadline - TimeDelta::days(7);
    assert_eq!(item.progress(week), Some(0.5));
    assert_eq!(item.alert(week - TimeDelta::seconds(1)), None);
    assert_eq!(item.alert(week), Some(Alert::Soon));
    assert_eq!(item.alert(deadline - TimeDelta::days(1)), Some(Alert::Urgent));
    assert_eq!(item.alert(deadline), Some(Alert::Expired));
    assert!(reminders::due(&item, week).is_none());
    assert_eq!(reminders::due(&item, deadline).unwrap().notification.level, Level::Critical);
    item.remind_before_days = vec![7];
    assert_eq!(reminders::due(&item, week).unwrap().notification.level, Level::Warning);
    assert_eq!(
        reminders::due(&item, deadline - TimeDelta::hours(24)).unwrap().notification.level,
        Level::Critical
    );
    for status in [Status::Completed, Status::Archived, Status::Paused] {
        item.status = status;
        assert!(item.alert(deadline).is_none());
        assert!(reminders::due(&item, deadline).is_none());
    }
    Ok(())
}
