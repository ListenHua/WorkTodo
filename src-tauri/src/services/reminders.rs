use crate::{
    error::{AppError, AppResult},
    models::{DesktopSettings, Reminder},
};
use chrono::{DateTime, Utc};
use rusqlite::{params, Connection, OptionalExtension};
use uuid::Uuid;
pub fn settings(db: &Connection) -> AppResult<DesktopSettings> {
    let json: Option<String> = db
        .query_row(
            "SELECT value FROM settings WHERE key='desktop_settings'",
            [],
            |r| r.get(0),
        )
        .optional()?;
    match json {
        Some(json) => parse_settings(
            serde_json::from_str(&json)
                .map_err(|_| AppError::new("INVALID_SETTINGS", "桌面设置无效"))?,
        ),
        None => Ok(DesktopSettings::default()),
    }
}
pub fn parse_settings(mut value: serde_json::Value) -> AppResult<DesktopSettings> {
    use tauri_plugin_global_shortcut::Shortcut;
    let legacy = value.get("toggleShortcut").is_none();
    let legacy_notes = value.get("noteShortcut").is_none();
    let capture = value["captureTrigger"]
        .as_str()
        .and_then(|key| key.parse::<Shortcut>().ok());
    let defaults = DesktopSettings::default();
    // Upgrade the built-in default while preserving existing custom capture bindings.
    if legacy
        && value["shortcut"] == "CommandOrControl+Shift+Space"
        && capture != defaults.shortcut.parse::<Shortcut>().ok()
    {
        value["shortcut"] = serde_json::Value::String(defaults.shortcut);
    }
    let mut settings: DesktopSettings = serde_json::from_value(value)
        .map_err(|_| AppError::new("INVALID_SETTINGS", "桌面设置无效"))?;
    // A newly introduced default must not invalidate a workspace that already uses that key.
    if legacy {
        let toggle = settings.toggle_shortcut.parse::<Shortcut>().ok();
        if toggle.is_some()
            && (toggle == settings.shortcut.parse::<Shortcut>().ok() || toggle == capture)
        {
            settings.toggle_shortcut.clear();
        }
    }
    if legacy_notes {
        let note = settings.note_shortcut.parse::<Shortcut>().ok();
        if note.is_some()
            && (note == settings.shortcut.parse::<Shortcut>().ok()
                || note == settings.toggle_shortcut.parse::<Shortcut>().ok()
                || note == capture)
        {
            settings.note_shortcut.clear();
        }
    }
    Ok(settings)
}
pub fn validate_settings(input: &DesktopSettings) -> AppResult<()> {
    use tauri_plugin_global_shortcut::Shortcut;
    crate::shortcuts::bindings(input)?;
    let copy_shortcut: Shortcut = "CommandOrControl+C".parse().unwrap();
    if input
        .shortcut
        .parse::<Shortcut>()
        .is_ok_and(|quick| quick == copy_shortcut)
    {
        return Err(AppError::new(
            "SHORTCUT_CONFLICT",
            "快速添加不能占用系统复制快捷键",
        ));
    }
    #[cfg(target_os = "windows")]
    if crate::middle_capture::mouse_button(&input.capture_trigger).is_some_and(|button| button > 4)
    {
        return Err(AppError::new(
            "INVALID_SETTINGS",
            "Windows 仅支持系统识别的五个标准鼠标按键，请在鼠标驱动中映射后使用",
        ));
    }
    if crate::middle_capture::mouse_button(&input.capture_trigger).is_none() {
        if input.capture_trigger.len() > 120 {
            return Err(AppError::new("INVALID_SETTINGS", "采集快捷键过长"));
        }
        let shortcut = input.capture_trigger.parse::<Shortcut>().map_err(|_| {
            AppError::new(
                "INVALID_SETTINGS",
                "采集快捷键无效，请使用如 Alt+Shift+D 的组合",
            )
        })?;
        if shortcut == copy_shortcut {
            return Err(AppError::new(
                "SHORTCUT_CONFLICT",
                "采集不能占用系统复制快捷键，请更换组合",
            ));
        }
        let function_number = shortcut
            .key
            .to_string()
            .strip_prefix('F')
            .and_then(|key| key.parse::<u8>().ok());
        // F21–F24 have no keycode mapping in the current macOS hotkey implementation.
        if function_number.is_some_and(|number| number > 20) {
            return Err(AppError::new(
                "INVALID_SETTINGS",
                "功能键仅支持 F1–F20，请更换按键",
            ));
        }
        let function_key = matches!(function_number, Some(1..=20));
        if shortcut.mods.is_empty() && !function_key {
            return Err(AppError::new(
                "INVALID_SETTINGS",
                "采集快捷键需包含 Ctrl、Alt、Shift 或 Command/Win，或使用 F1–F20",
            ));
        }
        if [&input.shortcut, &input.toggle_shortcut]
            .iter()
            .any(|value| {
                value
                    .parse::<Shortcut>()
                    .is_ok_and(|global| global == shortcut)
            })
        {
            return Err(AppError::new(
                "SHORTCUT_CONFLICT",
                "采集快捷键不能与快捷添加待办或显示/隐藏窗口快捷键相同",
            ));
        }
    }

    if input.middle_hold_ms > 9999 || input.shortcut.len() > 120 {
        return Err(AppError::new(
            "INVALID_SETTINGS",
            "长按阈值需为 0–9999 毫秒",
        ));
    }
    Ok(())
}
pub fn save_settings(db: &Connection, input: &DesktopSettings) -> AppResult<()> {
    validate_settings(input)?;
    let json = serde_json::to_string(input)
        .map_err(|_| AppError::new("INVALID_SETTINGS", "无法保存设置"))?;
    db.execute(
        "INSERT OR REPLACE INTO settings(key,value) VALUES('desktop_settings',?1)",
        [json],
    )?;
    Ok(())
}
pub fn list(db: &Connection) -> AppResult<Vec<Reminder>> {
    let mut stmt=db.prepare("SELECT r.id,r.task_id,t.title,r.remind_at,r.state,r.read_at FROM reminders r JOIN tasks t ON t.id=r.task_id WHERE t.deleted_at IS NULL ORDER BY r.remind_at DESC")?;
    let rows = stmt
        .query_map([], |r| {
            Ok(Reminder {
                id: r.get(0)?,
                task_id: r.get(1)?,
                title: r.get(2)?,
                remind_at: r.get(3)?,
                state: r.get(4)?,
                read_at: r.get(5)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}
pub fn schedule(db: &Connection, task_id: &str, at: Option<&str>) -> AppResult<()> {
    let active:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM tasks t LEFT JOIN projects p ON p.id=t.project_id WHERE t.id=?1 AND t.deleted_at IS NULL AND t.status IN ('todo','doing') AND (t.project_id IS NULL OR p.status='active'))",[task_id],|r|r.get(0))?;
    if !active {
        return Err(AppError::new(
            "TASK_UNAVAILABLE",
            "只有进行中项目的未完成待办可以设置提醒",
        ));
    }
    let Some(at) = at else { return Ok(()) };
    let at = DateTime::parse_from_rfc3339(at)
        .map_err(|_| AppError::new("INVALID_DATE", "提醒时间无效"))?
        .with_timezone(&Utc);
    if at <= Utc::now() {
        return Err(AppError::new("INVALID_DATE", "请选择未来的提醒时间"));
    }
    let at = at.to_rfc3339();
    let exists:bool=db.query_row("SELECT EXISTS(SELECT 1 FROM reminders WHERE task_id=?1 AND remind_at=?2 AND state='pending')",params![task_id,at],|r|r.get(0))?;
    if !exists {
        db.execute(
            "INSERT INTO reminders(id,task_id,remind_at) VALUES(?1,?2,?3)",
            params![Uuid::new_v4().to_string(), task_id, at],
        )?;
    }
    Ok(())
}
pub fn action(db: &Connection, id: &str, action: &str) -> AppResult<()> {
    match action {
        "delete" => {
            db.execute("DELETE FROM reminders WHERE id=?1", [id])?;
        }
        "read" => {
            db.execute(
                "UPDATE reminders SET read_at=?2 WHERE id=?1",
                params![id, Utc::now().to_rfc3339()],
            )?;
        }
        "dismiss" => {
            db.execute(
                "UPDATE reminders SET state='dismissed',read_at=?2 WHERE id=?1",
                params![id, Utc::now().to_rfc3339()],
            )?;
        }
        "retry" => {
            let available: bool = db.query_row(
                "SELECT EXISTS(SELECT 1 FROM reminders r JOIN tasks t ON t.id=r.task_id LEFT JOIN projects p ON p.id=t.project_id WHERE r.id=?1 AND t.deleted_at IS NULL AND t.status IN ('todo','doing') AND (t.project_id IS NULL OR p.status='active'))",
                [id], |row| row.get(0),
            )?;
            if !available {
                return Err(AppError::new(
                    "TASK_UNAVAILABLE",
                    "只有未完成待办可以再次提醒",
                ));
            }
            db.execute(
                "UPDATE reminders SET state='pending',read_at=NULL,sent_at=NULL WHERE id=?1",
                [id],
            )?;
        }
        "snooze" => {
            let task: String =
                db.query_row("SELECT task_id FROM reminders WHERE id=?1", [id], |r| {
                    r.get(0)
                })?;
            let transaction = db.unchecked_transaction()?;
            schedule(
                &transaction,
                &task,
                Some(&(Utc::now() + chrono::Duration::minutes(10)).to_rfc3339()),
            )?;
            transaction.execute(
                "UPDATE reminders SET state='dismissed',read_at=?2 WHERE id=?1",
                params![id, Utc::now().to_rfc3339()],
            )?;
            transaction.commit()?;
        }
        _ => return Err(AppError::new("INVALID_ACTION", "提醒操作无效")),
    };
    Ok(())
}
pub fn due(db: &Connection, now: &str) -> AppResult<Vec<(i32, Reminder)>> {
    let mut stmt=db.prepare("SELECT r.rowid,r.id,r.task_id,t.title,r.remind_at FROM reminders r JOIN tasks t ON t.id=r.task_id LEFT JOIN projects p ON p.id=t.project_id WHERE r.state='pending' AND julianday(r.remind_at)<=julianday(?1) AND t.deleted_at IS NULL AND t.status IN ('todo','doing') AND (t.project_id IS NULL OR p.status='active') ORDER BY julianday(r.remind_at) LIMIT 5")?;
    let rows = stmt
        .query_map([now], |r| {
            Ok((
                r.get(0)?,
                Reminder {
                    id: r.get(1)?,
                    task_id: r.get(2)?,
                    title: r.get(3)?,
                    remind_at: r.get(4)?,
                    state: "pending".into(),
                    read_at: None,
                },
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

#[cfg(test)]
mod settings_tests {
    use super::*;
    #[test]
    fn capture_hold_duration_accepts_four_digits_and_preserves_saved_value_on_error() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch("CREATE TABLE settings(key TEXT PRIMARY KEY, value TEXT NOT NULL)")
            .unwrap();
        let mut input = DesktopSettings::default();
        for hold_ms in [0, 1, 299, 300, 3001, 9999] {
            input.middle_hold_ms = hold_ms;
            save_settings(&db, &input).unwrap();
            assert_eq!(settings(&db).unwrap().middle_hold_ms, hold_ms);
        }
        for hold_ms in [10000, u64::MAX] {
            input.middle_hold_ms = hold_ms;
            assert!(save_settings(&db, &input).is_err());
            assert_eq!(settings(&db).unwrap().middle_hold_ms, 9999);
        }
    }
    #[test]
    fn existing_shortcut_bindings_survive_note_shortcut_upgrade() {
        let defaults = DesktopSettings::default();
        let mut old = serde_json::to_value(&defaults).unwrap();
        old.as_object_mut().unwrap().remove("noteShortcut");
        old["shortcut"] = serde_json::json!(defaults.note_shortcut);
        let settings = parse_settings(old).unwrap();
        assert_eq!(settings.shortcut, defaults.note_shortcut);
        assert!(settings.note_shortcut.is_empty());
        validate_settings(&settings).unwrap();
    }
    #[test]
    fn default_note_shortcut_is_added_to_unconflicted_settings() {
        let defaults = DesktopSettings::default();
        let mut old = serde_json::to_value(&defaults).unwrap();
        old.as_object_mut().unwrap().remove("noteShortcut");
        let settings = parse_settings(old).unwrap();
        assert_eq!(settings.note_shortcut, defaults.note_shortcut);
        validate_settings(&settings).unwrap();
    }
}
