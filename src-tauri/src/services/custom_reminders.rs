use crate::error::{AppError, AppResult};
use chrono::{DateTime, Datelike, Duration, Local, NaiveTime, TimeZone, Utc};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

// Stored in workspace preferences.extra; retain the original key for existing reminders.
const KEY: &str = "repeating_reminders";
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Rule {
    pub id: String,
    pub title: String,
    pub days: Vec<u32>,
    pub mode: String,
    #[serde(default)]
    pub scheduled_at: Option<String>,
    pub time: String,
    pub interval_minutes: u32,
    pub start_time: String,
    pub end_time: String,
    pub enabled: bool,
    pub next_at: Option<String>,
    pub delivery_id: String,
    pub last_sent_at: Option<String>,
}
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuleInput {
    pub id: Option<String>,
    pub title: String,
    pub days: Vec<u32>,
    pub mode: String,
    #[serde(default)]
    pub scheduled_at: Option<String>,
    pub time: String,
    pub interval_minutes: u32,
    pub start_time: String,
    pub end_time: String,
    pub enabled: bool,
}
fn invalid(message: &str) -> AppError {
    AppError::new("INVALID_REMINDER", message)
}
fn time(value: &str) -> AppResult<NaiveTime> {
    if value.len() != 5 {
        return Err(invalid("请选择有效的提醒时间"));
    }
    NaiveTime::parse_from_str(value, "%H:%M").map_err(|_| invalid("请选择有效的提醒时间"))
}
fn validate(rule: &Rule) -> AppResult<()> {
    if rule.title.trim().is_empty() || rule.title.chars().count() > 120 {
        return Err(invalid("请输入 1 至 120 字的提醒内容"));
    }
    if rule.mode == "once" {
        DateTime::parse_from_rfc3339(
            rule.scheduled_at
                .as_deref()
                .ok_or_else(|| invalid("请选择提醒日期和时间"))?,
        )
        .map_err(|_| invalid("提醒日期和时间无效"))?;
        return Ok(());
    }
    if rule.days.is_empty() || rule.days.iter().any(|day| *day > 6) {
        return Err(invalid("请至少选择一个重复日期"));
    }
    time(&rule.time)?;
    let (start, end) = (time(&rule.start_time)?, time(&rule.end_time)?);
    if !["fixed", "interval"].contains(&rule.mode.as_str()) {
        return Err(invalid("提醒方式无效"));
    }
    if rule.mode == "interval" && (start > end || !(1..=1440).contains(&rule.interval_minutes)) {
        return Err(invalid("间隔须为 1 至 1440 分钟，结束时间不能早于开始时间"));
    }
    Ok(())
}
// Iterate wall-clock slots, not UTC durations: workdays and fixed times follow local dates,
// including daylight-saving transitions. Nonexistent local times are skipped.
pub fn next_at<T: TimeZone>(rule: &Rule, after: DateTime<T>) -> AppResult<String> {
    validate(rule)?;
    if rule.mode == "once" {
        let at = DateTime::parse_from_rfc3339(rule.scheduled_at.as_deref().unwrap())
            .map_err(|_| invalid("提醒日期和时间无效"))?;
        if at <= after {
            return Err(invalid("请选择未来的提醒时间"));
        }
        return Ok(at.with_timezone(&Utc).to_rfc3339());
    }
    let start = time(if rule.mode == "fixed" {
        &rule.time
    } else {
        &rule.start_time
    })?;
    let end = time(if rule.mode == "fixed" {
        &rule.time
    } else {
        &rule.end_time
    })?;
    let zone = after.timezone();
    for offset in 0..=14 {
        let date = after.date_naive() + Duration::days(offset);
        if !rule.days.contains(&date.weekday().num_days_from_monday()) {
            continue;
        }
        let mut slot = date.and_time(start);
        let limit = date.and_time(end);
        while slot <= limit {
            let result = zone.from_local_datetime(&slot);
            if let Some(candidate) = result.earliest().filter(|at| *at > after) {
                return Ok(candidate.with_timezone(&Utc).to_rfc3339());
            }
            slot += Duration::minutes(if rule.mode == "fixed" {
                1440
            } else {
                rule.interval_minutes as i64
            });
        }
    }
    Err(invalid("无法计算下一次提醒时间"))
}
pub fn list(db: &Connection) -> AppResult<Vec<Rule>> {
    let raw: Option<String> = db
        .query_row("SELECT value FROM settings WHERE key=?1", [KEY], |row| {
            row.get(0)
        })
        .optional()?;
    let rules: Vec<Rule> = match raw {
        Some(raw) => serde_json::from_str(&raw).map_err(|_| invalid("提醒数据无效"))?,
        None => Vec::new(),
    };
    for rule in &rules {
        validate(rule)?;
        Uuid::parse_str(&rule.id).map_err(|_| invalid("提醒 ID 无效"))?;
        Uuid::parse_str(&rule.delivery_id).map_err(|_| invalid("提醒发送 ID 无效"))?;
        if let Some(at) = &rule.next_at {
            DateTime::parse_from_rfc3339(at).map_err(|_| invalid("下次提醒时间无效"))?;
        } else if rule.enabled {
            return Err(invalid("提醒缺少下次提醒时间"));
        }
    }
    Ok(rules)
}
fn persist(db: &Connection, rules: &[Rule]) -> AppResult<()> {
    let raw = serde_json::to_string(rules).map_err(|_| invalid("无法保存提醒"))?;
    db.execute(
        "INSERT OR REPLACE INTO settings(key,value) VALUES(?1,?2)",
        params![KEY, raw],
    )?;
    Ok(())
}
pub fn save(db: &Connection, input: RuleInput) -> AppResult<Rule> {
    let mut rules = list(db)?;
    let previous = input
        .id
        .as_ref()
        .and_then(|id| rules.iter().find(|rule| &rule.id == id));
    if input.id.is_some() && previous.is_none() {
        return Err(invalid("该提醒已被删除，请刷新"));
    }
    let last_sent_at = if input.mode == "once" {
        None
    } else {
        previous.and_then(|r| r.last_sent_at.clone())
    };
    let mut rule = Rule {
        id: input.id.unwrap_or_else(|| Uuid::new_v4().to_string()),
        title: input.title.trim().to_owned(),
        days: input.days,
        mode: input.mode,
        scheduled_at: input.scheduled_at,
        time: input.time,
        interval_minutes: input.interval_minutes,
        start_time: input.start_time,
        end_time: input.end_time,
        enabled: input.enabled,
        next_at: None,
        delivery_id: Uuid::new_v4().to_string(),
        last_sent_at,
    };
    rule.days.sort_unstable();
    rule.days.dedup();
    validate(&rule)?;
    if rule.enabled {
        rule.next_at = Some(next_at(&rule, Local::now())?);
    }
    if let Some(index) = rules.iter().position(|r| r.id == rule.id) {
        rules[index] = rule.clone();
    } else {
        rules.insert(0, rule.clone());
    }
    persist(db, &rules)?;
    Ok(rule)
}
pub fn action(db: &Connection, id: &str, action: &str) -> AppResult<()> {
    let mut rules = list(db)?;
    let index = rules
        .iter()
        .position(|r| r.id == id)
        .ok_or_else(|| invalid("提醒不存在"))?;
    match action {
        "delete" => {
            rules.remove(index);
        }
        "pause" => {
            rules[index].enabled = false;
            rules[index].next_at = None;
        }
        "resume" => {
            if rules[index].mode == "once" && rules[index].last_sent_at.is_some() {
                return Err(invalid("已发送的单次提醒请编辑后重新设置时间"));
            }
            rules[index].next_at = Some(next_at(&rules[index], Local::now())?);
            rules[index].delivery_id = Uuid::new_v4().to_string();
            rules[index].enabled = true;
        }
        _ => return Err(invalid("提醒操作无效")),
    }
    persist(db, &rules)
}
pub fn due<T: TimeZone>(db: &Connection, now: DateTime<T>) -> AppResult<(Vec<Rule>, bool)> {
    let mut rules = list(db)?;
    let mut due = Vec::new();
    let mut changed = false;
    for rule in &mut rules {
        if !rule.enabled {
            continue;
        }
        let Some(at) = rule
            .next_at
            .as_ref()
            .and_then(|at| DateTime::parse_from_rfc3339(at).ok())
        else {
            continue;
        };
        if at > now {
            continue;
        }
        if rule.mode == "once" {
            due.push(rule.clone());
            continue;
        }
        let local_at = at.with_timezone(&now.timezone());
        let current_minute = now.time().format("%H:%M").to_string();
        // Do not send a missed Friday reminder on the weekend, or interval reminders
        // outside their selected daily window. Resume with at most one valid occurrence.
        if local_at.date_naive() != now.date_naive()
            || !rule.days.contains(&now.weekday().num_days_from_monday())
            || (rule.mode == "interval"
                && (current_minute < rule.start_time || current_minute > rule.end_time))
        {
            rule.next_at = Some(next_at(rule, now.clone())?);
            rule.delivery_id = Uuid::new_v4().to_string();
            changed = true;
        } else {
            due.push(rule.clone());
        }
    }
    if changed {
        persist(db, &rules)?;
    }
    Ok((due, changed))
}
pub fn delivered<T: TimeZone>(db: &Connection, id: &str, now: DateTime<T>) -> AppResult<()> {
    let mut rules = list(db)?;
    if let Some(rule) = rules.iter_mut().find(|r| r.id == id) {
        if rule.mode == "once" {
            rule.enabled = false;
            rule.next_at = None;
        } else {
            rule.next_at = Some(next_at(rule, now.clone())?);
        }
        rule.last_sent_at = Some(now.with_timezone(&Utc).to_rfc3339());
        rule.delivery_id = Uuid::new_v4().to_string();
    }
    persist(db, &rules)
}
