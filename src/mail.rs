//! Optional outbound SMTP. Credentials never enter the database or backups.
use std::{env, time::Duration};

use anyhow::{Context, Result};
use lettre::{
    Message, SmtpTransport, Transport,
    message::{Mailbox, MultiPart},
    transport::smtp::authentication::Credentials,
};

use crate::{model::Level, reminders::Reminder};

pub fn configured() -> bool {
    ["TASK_MANAGER_SMTP_HOST", "TASK_MANAGER_SMTP_FROM"]
        .iter()
        .all(|k| env::var(k).is_ok_and(|s| !s.trim().is_empty()))
}

pub fn validate_address(address: &str) -> Result<Mailbox> {
    address.trim().parse().context("请输入有效的收件邮箱")
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

fn compose(item: &Reminder) -> (String, String, String) {
    let notice = &item.notification;
    let color = match notice.level {
        Level::Info => "#305fdb",
        Level::Warning => "#b25a0c",
        Level::Critical => "#c83948",
    };
    let heading = format!("Taskmgr Lite · {}通知", notice.level.label());
    let title = item.title.replace(['\r', '\n'], " ");
    let subject = format!("【{heading}】{title}");
    let mut text = format!("{}\n", notice.message);
    let mut html = format!(
        "<div style='max-width:580px;margin:auto;color:#19263b;font:15px/1.6 sans-serif'>\
        <h2 style='color:{color}'>{heading}</h2><p>{}</p><table cellpadding='6'>",
        escape(&notice.message)
    );
    for (label, value) in &item.details {
        text.push_str(&format!("\n{label}　{value}"));
        html.push_str(&format!(
            "<tr><th align='left' style='color:#576879'>{label}</th><td>{}</td></tr>",
            escape(value)
        ));
    }
    text.push_str("\n\n时间均为北京时间。");
    html.push_str("</table><p style='color:#576879'>时间均为北京时间。</p></div>");
    (subject, text, html)
}

pub fn send(to: &str, items: &[Reminder]) -> Result<()> {
    let to = validate_address(to)?;
    let host = env::var("TASK_MANAGER_SMTP_HOST").context("未配置邮件服务器")?;
    let from: Mailbox =
        env::var("TASK_MANAGER_SMTP_FROM").context("未配置发件地址")?.parse().context("发件地址无效")?;
    let port: u16 = env::var("TASK_MANAGER_SMTP_PORT")
        .unwrap_or_else(|_| "587".into())
        .parse()
        .context("SMTP 端口无效")?;
    let mut server =
        if port == 465 { SmtpTransport::relay(&host)? } else { SmtpTransport::starttls_relay(&host)? }
            .port(port)
            .timeout(Some(Duration::from_secs(15)));
    if let Ok(user) = env::var("TASK_MANAGER_SMTP_USERNAME")
        && !user.is_empty()
    {
        let password = env::var("TASK_MANAGER_SMTP_PASSWORD").context("未配置 SMTP 密码")?;
        server = server.credentials(Credentials::new(user, password));
    }
    let transport = server.build();
    let deliver = |subject: String, text: String, html: String| -> Result<()> {
        let mail = Message::builder()
            .from(from.clone())
            .to(to.clone())
            .subject(subject)
            .multipart(MultiPart::alternative_plain_html(text, html))?;
        transport.send(&mail).context("邮件未送达，请检查 SMTP 配置")?;
        Ok(())
    };
    if items.is_empty() {
        let message = "本地应用的邮件提醒已配置成功。";
        return deliver("【Taskmgr Lite】邮件通知测试".into(), message.into(), format!("<p>{message}</p>"));
    }
    for item in items {
        let (subject, text, html) = compose(item);
        deliver(subject, text, html)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        model::{Kind, Unit},
        reminders::due,
        time::parse,
    };
    use chrono::TimeDelta;
    use rust_decimal::Decimal;

    #[test]
    fn message_includes_the_trigger_snapshot_and_escapes_user_text() -> Result<()> {
        let now = parse("2027-02-08 18:20")?;
        let mut item = Unit::new("升级 <入口> & 库\n新版", Kind::TimeDown);
        item.target_time = Some(now + TimeDelta::days(3));
        item.remind_before_days = vec![30, 1, 7];
        let snapshot = due(&item, now).unwrap();
        item.target_time = Some(now);
        let (subject, text, html) = compose(&snapshot);
        assert_eq!(subject, "【Taskmgr Lite · 预警通知】升级 <入口> & 库 新版");
        assert!(html.contains("升级 &lt;入口&gt; &amp; 库"));
        assert!(!html.contains("<入口>"));
        for body in [text, html] {
            assert!(body.contains("2027-02-11 18:20:00"));
            assert!(body.contains("剩余天数 ≤ 7 天"));
            assert!(body.contains("时间倒计时"));
        }
        assert!(compose(&due(&item, now).unwrap()).1.contains("已超期"));
        Ok(())
    }

    #[test]
    fn elapsed_and_decimal_thresholds_match_the_closest_crossed_value() -> Result<()> {
        let now = parse("2027-01-02")?;
        let mut elapsed = Unit::new("运行", Kind::TimeUp);
        elapsed.start_time = Some(now - TimeDelta::days(16));
        elapsed.remind_after_days = vec![15, 1, 30];
        let (_, text, _) = compose(&due(&elapsed, now).unwrap());
        assert!(text.contains("2026-12-17 00:00:00"));
        assert!(text.contains("持续天数 ≥ 15 天"));
        let mut counter = Unit::new("里程", Kind::CountUp);
        counter.current_value = Some(Decimal::new(53, 1));
        counter.unit_label = "公里".into();
        counter.remind_on_values = vec![Decimal::ONE, Decimal::new(51, 1), Decimal::TEN];
        let (_, text, _) = compose(&due(&counter, now).unwrap());
        assert!(text.contains("当前值 ≥ 5.1 公里"));
        assert!(text.contains("当前值已达 5.3 公里"));
        Ok(())
    }
}
