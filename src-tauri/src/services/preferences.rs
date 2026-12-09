//! Validated preferences; portable workspaces persist them via the JSON repository.
use crate::error::{AppError, AppResult};
use rusqlite::{Connection, OptionalExtension};

fn validate_key(key: &str) -> AppResult<()> {
    if !matches!(
        key,
        "appearance"
            | "theme_color"
            | "capture_project"
            | "capture_draft"
            | "changelog_seen"
            | "strict_offline"
            | "project_sort"
    ) {
        return Err(AppError::new("INVALID_PREFERENCE", "不支持的本地配置项"));
    }
    Ok(())
}
pub fn valid_theme_color(value: &str) -> bool {
    value.len() == 7
        && value.starts_with('#')
        && value.as_bytes()[1..].iter().all(u8::is_ascii_hexdigit)
}
fn valid_project_sort(value: &str) -> bool {
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct ProjectSort {
        mode: String,
        order: Vec<String>,
    }
    if value.len() > 512_000 {
        return false;
    }
    let Ok(sort) = serde_json::from_str::<ProjectSort>(value) else {
        return false;
    };
    let mut ids = std::collections::HashSet::new();
    matches!(
        sort.mode.as_str(),
        "manual" | "name-asc" | "name-desc" | "created-desc" | "created-asc"
    ) && sort.order.len() <= 10_000
        && sort
            .order
            .iter()
            .all(|id| uuid::Uuid::parse_str(id).is_ok() && ids.insert(id))
}
pub fn get(db: &Connection, key: &str) -> AppResult<Option<String>> {
    validate_key(key)?;
    Ok(db
        .query_row(
            "SELECT value FROM settings WHERE key=?1",
            [format!("preference:{key}")],
            |r| r.get(0),
        )
        .optional()?)
}
pub fn set(db: &Connection, key: &str, value: &str) -> AppResult<()> {
    validate_key(key)?;
    let valid = match key {
        "strict_offline" => matches!(value, "true" | "false"),
        "appearance" => matches!(value, "light" | "dark" | "system"),
        "theme_color" => valid_theme_color(value),
        "capture_project" => value.is_empty() || uuid::Uuid::parse_str(value).is_ok(),
        "capture_draft" => value.len() <= 100_000,
        "project_sort" => valid_project_sort(value),
        "changelog_seen" => {
            let parts: Vec<_> = value.split('.').collect();
            parts.len() == 3
                && parts.iter().all(|part| {
                    !part.is_empty()
                        && (part.len() == 1 || !part.starts_with('0'))
                        && part.bytes().all(|byte| byte.is_ascii_digit())
                        && part.parse::<u16>().is_ok()
                })
        }
        _ => false,
    };
    if !valid {
        return Err(AppError::new(
            "INVALID_PREFERENCE",
            "本地配置内容无效或过长",
        ));
    }
    db.execute("INSERT INTO settings(key,value) VALUES(?1,?2) ON CONFLICT(key) DO UPDATE SET value=excluded.value", [format!("preference:{key}"),value.to_string()])?;
    Ok(())
}

#[cfg(test)]
mod theme_color_tests {
    use super::*;
    use crate::{db, portable::documents};
    use serde_json::json;

    fn database() -> (tempfile::TempDir, Connection) {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("preferences.sqlite");
        db::initialize(&path).unwrap();
        let db = db::connect(&path).unwrap();
        std::fs::create_dir(temp.path().join("Files")).unwrap();
        (temp, db)
    }

    #[test]
    fn validates_theme_color_before_persisting() {
        let (_temp, db) = database();
        for valid in ["#1677ff", "#000000", "#FFFFFF", "#aAbBcC"] {
            set(&db, "theme_color", valid).unwrap();
            assert_eq!(get(&db, "theme_color").unwrap().as_deref(), Some(valid));
        }
        for invalid in [
            "",
            "#fff",
            "1677ff",
            "#1677ff00",
            "#gggggg",
            "var(--accent)",
            "#红色蓝",
            "#fff;--",
        ] {
            assert!(set(&db, "theme_color", invalid).is_err());
        }
        assert_eq!(get(&db, "theme_color").unwrap().as_deref(), Some("#aAbBcC"));
    }

    #[test]
    fn theme_color_survives_portable_export_and_restore() {
        let (temp, mut db) = database();
        set(&db, "appearance", "dark").unwrap();
        set(&db, "theme_color", "#722ed1").unwrap();
        let docs = documents::export(&db, temp.path(), &documents::Documents::new()).unwrap();
        assert_eq!(docs["config.json"]["preferences"]["themeColor"], "#722ed1");
        assert!(docs["config.json"]["preferences"]["extra"]
            .get("preference:theme_color")
            .is_none());
        set(&db, "theme_color", "#1677ff").unwrap();
        documents::hydrate(&mut db, temp.path(), &docs).unwrap();
        assert_eq!(get(&db, "theme_color").unwrap().as_deref(), Some("#722ed1"));
        assert_eq!(get(&db, "appearance").unwrap().as_deref(), Some("dark"));
    }

    #[test]
    fn older_and_invalid_workspace_colors_fall_back_without_changing_appearance() {
        let (temp, mut db) = database();
        set(&db, "appearance", "light").unwrap();
        let original = documents::export(&db, temp.path(), &documents::Documents::new()).unwrap();
        assert_eq!(
            original["config.json"]["preferences"]["themeColor"],
            "#1677ff"
        );
        for color in [
            None,
            Some(json!("invalid")),
            Some(json!("#fff00000")),
            Some(json!(42)),
        ] {
            let mut docs = original.clone();
            let prefs = docs.get_mut("config.json").unwrap()["preferences"]
                .as_object_mut()
                .unwrap();
            prefs.remove("themeColor");
            if let Some(color) = color {
                prefs.insert("themeColor".into(), color);
            }
            prefs.insert(
                "extra".into(),
                json!({"preference:theme_color":"invalid","theme_color":"invalid"}),
            );
            documents::hydrate(&mut db, temp.path(), &docs).unwrap();
            assert_eq!(get(&db, "theme_color").unwrap().as_deref(), Some("#1677ff"));
            assert_eq!(get(&db, "appearance").unwrap().as_deref(), Some("light"));
        }
        let mut docs = original;
        docs.get_mut("config.json").unwrap()["preferences"]["themeColor"] = json!("#722ED1");
        documents::hydrate(&mut db, temp.path(), &docs).unwrap();
        assert_eq!(get(&db, "theme_color").unwrap().as_deref(), Some("#722ed1"));
    }
}
