use crate::{
    error::{AppError, AppResult},
    models::{TrashAction, TrashFailure, TrashRequest, TrashResult},
};
use chrono::{DateTime, Utc};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

const KEY: &str = "work_notes";
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkNote {
    pub id: String,
    pub project_id: Option<String>,
    pub title: String,
    pub content: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub format: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attachments: Vec<super::note_files::Attachment>,
    pub created_at: String,
    pub updated_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deleted_at: Option<String>,
}
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct NoteInput {
    pub draft_id: Option<String>,
    pub id: Option<String>,
    pub project_id: Option<String>,
    pub title: String,
    pub content: String,
    pub format: Option<String>,
    #[serde(default)]
    pub attachments: Vec<super::note_files::Attachment>,
}
fn invalid(message: &str) -> AppError {
    AppError::new("INVALID_NOTE", message)
}
pub fn list(db: &Connection) -> AppResult<Vec<WorkNote>> {
    let raw: Option<String> = db
        .query_row("SELECT value FROM settings WHERE key=?1", [KEY], |row| {
            row.get(0)
        })
        .optional()?;
    let mut notes: Vec<WorkNote> = serde_json::from_str(raw.as_deref().unwrap_or("[]"))
        .map_err(|_| invalid("笔记数据无效，未修改原数据"))?;
    let mut ids = std::collections::HashSet::new();
    for note in &mut notes {
        if Uuid::parse_str(&note.id).is_err()
            || !ids.insert(note.id.clone())
            || note.title.trim().is_empty()
            || note.title.chars().count() > 200
            || note.content.chars().count() > 100_000
            || DateTime::parse_from_rfc3339(&note.created_at).is_err()
            || DateTime::parse_from_rfc3339(&note.updated_at).is_err()
            || note
                .deleted_at
                .as_ref()
                .is_some_and(|deleted| DateTime::parse_from_rfc3339(deleted).is_err())
        {
            return Err(invalid("笔记数据无效，未修改原数据"));
        }
        if let Some(id) = &note.project_id {
            let exists: bool = db.query_row(
                "SELECT EXISTS(SELECT 1 FROM projects WHERE id=?1)",
                [id],
                |row| row.get(0),
            )?;
            if !exists {
                note.project_id = None;
            }
        }
    }
    notes.sort_by(|a, b| b.updated_at.cmp(&a.updated_at).then(a.id.cmp(&b.id)));
    Ok(notes)
}
fn persist(db: &Connection, notes: &[WorkNote]) -> AppResult<()> {
    let raw = serde_json::to_string(notes).map_err(|_| invalid("无法保存笔记"))?;
    db.execute(
        "INSERT OR REPLACE INTO settings(key,value) VALUES(?1,?2)",
        params![KEY, raw],
    )?;
    Ok(())
}
pub fn save(
    bootstrap: &std::path::Path,
    db: &mut Connection,
    mut input: NoteInput,
) -> AppResult<WorkNote> {
    if !matches!(input.format.as_deref(), None | Some("text" | "markdown")) {
        return Err(invalid("笔记格式无效"));
    }
    let title = input.title.trim();
    if title.is_empty() || title.chars().count() > 200 {
        return Err(invalid("笔记标题需为 1–200 字"));
    }
    if input.content.chars().count() > 100_000 {
        return Err(invalid("笔记正文不能超过 100000 字"));
    }
    if let Some(id) = &input.project_id {
        let exists: bool = db.query_row(
            "SELECT EXISTS(SELECT 1 FROM projects WHERE id=?1)",
            [id],
            |row| row.get(0),
        )?;
        if !exists {
            return Err(invalid("关联项目不存在"));
        }
    }
    let mut notes = list(db)?;
    let index = input.id.as_ref().and_then(|id| {
        notes
            .iter()
            .position(|note| &note.id == id && note.deleted_at.is_none())
    });
    if input.id.is_some() && index.is_none() {
        return Err(invalid("笔记不存在或已删除"));
    }
    let now = Utc::now().to_rfc3339();
    let id = input.id.unwrap_or_else(|| Uuid::new_v4().to_string());
    input
        .attachments
        .retain(|a| input.content.contains(&format!("attachment://{}", a.id)));
    super::note_files::commit(
        db,
        bootstrap,
        input.draft_id.as_deref(),
        &id,
        input.project_id.as_deref().unwrap_or("__inbox__"),
        &mut input.attachments,
    )?;
    let note = WorkNote {
        id,
        format: input.format,
        attachments: input.attachments,
        project_id: input.project_id,
        title: title.into(),
        content: input.content,
        created_at: index
            .map(|i| notes[i].created_at.clone())
            .unwrap_or_else(|| now.clone()),
        updated_at: now,
        deleted_at: None,
    };
    if let Some(index) = index {
        notes[index] = note.clone();
    } else {
        notes.insert(0, note.clone());
    }
    persist(db, &notes)?;
    Ok(note)
}
pub fn delete(db: &Connection, id: &str) -> AppResult<()> {
    let mut notes = list(db)?;
    let index = notes
        .iter()
        .position(|note| note.id == id && note.deleted_at.is_none())
        .ok_or_else(|| invalid("笔记不存在或已删除"))?;
    notes[index].deleted_at = Some(Utc::now().to_rfc3339());
    persist(db, &notes)
}

// Operate only on the explicit deleted-note snapshot confirmed by the user.
pub fn manage_trash(db: &Connection, input: TrashRequest) -> AppResult<TrashResult> {
    let mut notes = list(db)?;
    let mut result = TrashResult::default();
    let mut seen = std::collections::HashSet::new();
    for id in input.ids {
        if !seen.insert(id.clone()) {
            continue;
        }
        let Some(index) = notes
            .iter()
            .position(|note| note.id == id && note.deleted_at.is_some())
        else {
            result.failed.push(TrashFailure {
                id,
                message: "笔记已恢复或不在回收站中".into(),
            });
            continue;
        };
        match input.action {
            TrashAction::Restore => notes[index].deleted_at = None,
            TrashAction::Purge => {
                notes.remove(index);
            }
        }
        result.succeeded_ids.push(id);
    }
    if !result.succeeded_ids.is_empty() {
        persist(db, &notes)?;
    }
    Ok(result)
}

// Preserve notes when their project is deleted, and save the detached association atomically.
pub fn detach_project(db: &Connection, id: &str) -> AppResult<()> {
    let mut notes = list(db)?;
    for note in &mut notes {
        if note.project_id.as_deref() == Some(id) {
            note.project_id = None;
        }
    }
    persist(db, &notes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        db,
        models::CreateTask,
        portable::{documents, io},
        services,
    };

    fn save(db: &mut Connection, input: NoteInput) -> AppResult<WorkNote> {
        let path = std::path::PathBuf::from(db.path().unwrap());
        super::save(&path, db, input)
    }
    fn database() -> (tempfile::TempDir, Connection) {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("cache.db");
        db::initialize(&path).unwrap();
        (root, db::connect(&path).unwrap())
    }
    fn input(id: Option<String>, project_id: Option<String>, title: &str) -> NoteInput {
        NoteInput {
            id,
            project_id,
            title: title.into(),
            content: "工作记录\n下一步：继续验证".into(),
            ..Default::default()
        }
    }
    fn project(db: &Connection) -> String {
        let id = Uuid::new_v4().to_string();
        db.execute("INSERT INTO projects(id,name,normalized_name,directory_relpath,color,created_at) VALUES(?1,'项目','项目','项目','#1677ff',?2)", params![id, Utc::now().to_rfc3339()]).unwrap();
        id
    }
    #[test]
    fn note_edits_preserve_identity_and_validate_before_writing() {
        let (_root, mut db) = database();
        let project = project(&db);
        let note = save(&mut db, input(None, Some(project.clone()), "  笔记  ")).unwrap();
        assert_eq!(note.title, "笔记");
        assert_eq!(
            list(&db).unwrap()[0].project_id.as_deref(),
            Some(project.as_str())
        );
        assert!(save(&mut db, input(None, None, "   ")).is_err());
        assert!(save(&mut db, input(None, None, &"字".repeat(201))).is_err());
        assert!(save(&mut db, input(None, Some("missing".into()), "不可保存")).is_err());
        assert!(save(
            &mut db,
            input(Some(Uuid::new_v4().to_string()), None, "已被删除")
        )
        .is_err());
        assert_eq!(list(&db).unwrap().len(), 1);
        let updated = save(&mut db, input(Some(note.id.clone()), None, "修改后的笔记")).unwrap();
        assert_eq!(updated.id, note.id);
        assert_eq!(updated.created_at, note.created_at);
        assert!(updated.project_id.is_none());
        delete(&db, &note.id).unwrap();
        let deleted = list(&db).unwrap().remove(0);
        assert!(deleted.deleted_at.is_some());
        assert_eq!(deleted.content, updated.content);
        assert_eq!(deleted.updated_at, updated.updated_at);
        assert!(delete(&db, &note.id).is_err());
        assert!(save(&mut db, input(Some(note.id), None, "旧表单不能重新创建")).is_err());
    }
    #[test]
    fn project_deletion_keeps_note_content_and_detaches_project() {
        let (_root, mut db) = database();
        let project = project(&db);
        let note = save(&mut db, input(None, Some(project.clone()), "项目记录")).unwrap();
        services::projects::delete(&mut db, &project).unwrap();
        let notes = list(&db).unwrap();
        assert_eq!(notes.len(), 1);
        assert!(notes[0].project_id.is_none());
        assert_eq!(notes[0].content, note.content);
        let raw: String = db
            .query_row("SELECT value FROM settings WHERE key=?1", [KEY], |row| {
                row.get(0)
            })
            .unwrap();
        let stored: Vec<WorkNote> = serde_json::from_str(&raw).unwrap();
        assert!(stored[0].project_id.is_none());
    }
    #[test]
    fn portable_documents_restore_notes_and_keep_reminder_deletions() {
        let (root, mut db) = database();
        let note = save(&mut db, input(None, None, "可迁移笔记")).unwrap();
        let task = services::tasks::create(
            &db,
            CreateTask {
                title: "待办".into(),
                project_id: None,
                priority: "low".into(),
                plan_date: None,
            },
        )
        .unwrap();
        let future = (Utc::now() + chrono::Duration::hours(1)).to_rfc3339();
        services::reminders::schedule(&db, &task.id, Some(&future)).unwrap();
        let reminder = services::reminders::list(&db).unwrap().remove(0);
        let old = documents::export(&db, root.path(), &documents::Documents::new()).unwrap();
        services::reminders::action(&db, &reminder.id, "delete").unwrap();
        let exported = documents::export(&db, root.path(), &old).unwrap();
        for (path, value) in &exported {
            io::write(&root.path().join(path), value).unwrap();
        }
        let loaded = documents::load(root.path()).unwrap();
        let (_cache_root, mut restored) = database();
        documents::hydrate(&mut restored, root.path(), &loaded).unwrap();
        let notes = list(&restored).unwrap();
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].id, note.id);
        assert_eq!(notes[0].content, note.content);
        assert!(services::reminders::list(&restored).unwrap().is_empty());
        assert_eq!(services::tasks::list(&restored).unwrap()[0].id, task.id);
        // Re-exporting the hydrated cache must not resurrect a deleted reminder.
        let again = documents::export(&restored, root.path(), &loaded).unwrap();
        assert_eq!(
            again["todo.json"]["tasks"][0]["reminders"],
            serde_json::json!([])
        );
    }
    fn trash_request(ids: Vec<String>, action: TrashAction) -> TrashRequest {
        TrashRequest {
            ids,
            action,
            binding_id: "test".into(),
            restore_to_inbox: false,
        }
    }
    #[test]
    fn trash_operations_only_change_selected_deleted_notes() {
        let (_root, mut db) = database();
        let project = project(&db);
        let first = save(&mut db, input(None, Some(project.clone()), "恢复笔记")).unwrap();
        let second = save(&mut db, input(None, None, "保留在回收站")).unwrap();
        let active = save(&mut db, input(None, None, "正常笔记")).unwrap();
        delete(&db, &first.id).unwrap();
        delete(&db, &second.id).unwrap();
        let restored = manage_trash(
            &db,
            trash_request(
                vec![
                    first.id.clone(),
                    first.id.clone(),
                    active.id.clone(),
                    "missing".into(),
                ],
                TrashAction::Restore,
            ),
        )
        .unwrap();
        assert_eq!(restored.succeeded_ids, vec![first.id.clone()]);
        assert_eq!(restored.failed.len(), 2);
        let notes = list(&db).unwrap();
        let note = notes.iter().find(|note| note.id == first.id).unwrap();
        assert!(note.deleted_at.is_none());
        assert_eq!(note.project_id.as_deref(), Some(project.as_str()));
        assert_eq!(note.content, first.content);
        assert_eq!(note.created_at, first.created_at);
        assert_eq!(note.updated_at, first.updated_at);
        assert!(notes
            .iter()
            .find(|note| note.id == second.id)
            .unwrap()
            .deleted_at
            .is_some());
        let purged = manage_trash(
            &db,
            trash_request(
                vec![second.id.clone(), active.id.clone(), first.id.clone()],
                TrashAction::Purge,
            ),
        )
        .unwrap();
        assert_eq!(purged.succeeded_ids, vec![second.id.clone()]);
        assert_eq!(purged.failed.len(), 2);
        let remaining = list(&db).unwrap();
        assert_eq!(remaining.len(), 2);
        assert!(remaining.iter().all(|note| note.deleted_at.is_none()));
        assert!(save(
            &mut db,
            input(Some(second.id), None, "彻底删除后旧表单不能重建")
        )
        .is_err());
    }
    #[test]
    fn deleted_notes_survive_portable_reload_and_purge_does_not_resurrect_them() {
        let (root, mut db) = database();
        let project = project(&db);
        let note = save(&mut db, input(None, Some(project.clone()), "可恢复笔记")).unwrap();
        delete(&db, &note.id).unwrap();
        services::projects::delete(&mut db, &project).unwrap();
        let deleted_at = list(&db).unwrap()[0].deleted_at.clone();
        let exported = documents::export(&db, root.path(), &documents::Documents::new()).unwrap();
        for (path, value) in &exported {
            io::write(&root.path().join(path), value).unwrap();
        }
        let loaded = documents::load(root.path()).unwrap();
        let (_cache_root, mut restored) = database();
        documents::hydrate(&mut restored, root.path(), &loaded).unwrap();
        let deleted = list(&restored).unwrap().remove(0);
        assert_eq!(deleted.deleted_at, deleted_at);
        assert!(deleted.project_id.is_none());
        assert_eq!(deleted.content, note.content);
        manage_trash(
            &restored,
            trash_request(vec![note.id.clone()], TrashAction::Restore),
        )
        .unwrap();
        let active = list(&restored).unwrap().remove(0);
        assert!(active.deleted_at.is_none());
        assert!(active.project_id.is_none());
        assert_eq!(active.content, note.content);
        delete(&restored, &note.id).unwrap();
        manage_trash(&restored, trash_request(vec![note.id], TrashAction::Purge)).unwrap();
        let exported = documents::export(&restored, root.path(), &loaded).unwrap();
        for (path, value) in &exported {
            io::write(&root.path().join(path), value).unwrap();
        }
        let loaded = documents::load(root.path()).unwrap();
        documents::hydrate(&mut db, root.path(), &loaded).unwrap();
        assert!(list(&db).unwrap().is_empty());
    }
    #[test]
    fn legacy_notes_load_and_invalid_deleted_timestamp_is_never_overwritten() {
        let (_root, mut db) = database();
        let note = save(&mut db, input(None, None, "旧版本笔记")).unwrap();
        let mut raw = serde_json::to_value(vec![note]).unwrap();
        raw[0].as_object_mut().unwrap().remove("deletedAt");
        db.execute(
            "UPDATE settings SET value=?1 WHERE key=?2",
            params![raw.to_string(), KEY],
        )
        .unwrap();
        assert!(list(&db).unwrap()[0].deleted_at.is_none());
        raw[0]["deletedAt"] = serde_json::json!("invalid");
        let invalid = raw.to_string();
        db.execute(
            "UPDATE settings SET value=?1 WHERE key=?2",
            params![invalid, KEY],
        )
        .unwrap();
        assert!(manage_trash(&db, trash_request(vec![], TrashAction::Purge)).is_err());
        let stored: String = db
            .query_row("SELECT value FROM settings WHERE key=?1", [KEY], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(stored, invalid);
    }
    #[test]
    fn corrupt_note_storage_is_never_overwritten() {
        let (_root, mut db) = database();
        db.execute("INSERT INTO settings(key,value) VALUES(?1,'broken')", [KEY])
            .unwrap();
        assert!(save(&mut db, input(None, None, "不能覆盖原件")).is_err());
        assert!(delete(&db, "missing").is_err());
        let raw: String = db
            .query_row("SELECT value FROM settings WHERE key=?1", [KEY], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(raw, "broken");
    }
}
