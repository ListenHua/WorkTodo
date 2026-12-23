use super::*;
use crate::{
    db,
    models::{CreateProject, CreateTask},
    portable,
};

struct Fixture {
    _temp: tempfile::TempDir,
    bootstrap: PathBuf,
    root: PathBuf,
    binding: String,
}
fn fixture() -> Fixture {
    let temp = tempfile::tempdir().unwrap();
    let device = temp.path().join("device");
    fs::create_dir(&device).unwrap();
    let bootstrap = device.join("app.db");
    db::initialize(&bootstrap).unwrap();
    let root = temp.path().join("workspace");
    fs::create_dir(&root).unwrap();
    portable::location::select(&bootstrap, &root).unwrap();
    let binding = portable::binding(&bootstrap).unwrap().unwrap().id;
    Fixture {
        _temp: temp,
        bootstrap,
        root,
        binding,
    }
}
fn draft(f: &Fixture, kind: &str, title: &str, record: Option<&str>, original: Value) -> String {
    save_draft(
        &f.bootstrap,
        DraftInput {
            id: Uuid::new_v4().to_string(),
            kind: kind.into(),
            binding_id: Some(f.binding.clone()),
            project_id: None,
            record_id: record.map(str::to_owned),
            payload: if kind == "note" {
                json!({"title":title,"content":"未保存正文","projectId":null})
            } else {
                capture_payload(title)
            },
            original,
        },
    )
    .unwrap()
}
fn input(f: &Fixture, id: &str, action: &str) -> ResolveInput {
    serde_json::from_value(json!({"id":id,"action":action,"bindingId":f.binding})).unwrap()
}
fn project(f: &Fixture) -> String {
    execute(&f.bootstrap, true, |db| {
        services::projects::create(
            db,
            CreateProject {
                name: "测试项目".into(),
                description: String::new(),
                color: "#18a058".into(),
                directory_merge: None,
                links: None,
                tags: None,
                status: None,
                pending_policy: None,
            },
        )
    })
    .unwrap()
    .id
}
fn tasks(f: &Fixture) -> Vec<crate::models::Task> {
    execute(&f.bootstrap, false, |db| services::tasks::list(db)).unwrap()
}

#[test]
fn legacy_capture_is_one_item_and_archiving_does_not_retire_siblings() {
    let f = fixture();
    let dir = local(&f.bootstrap, "recovery/legacy");
    fs::create_dir_all(dir.join("sibling")).unwrap();
    fs::write(dir.join("capture.png"), b"image fixture").unwrap();
    let text = format!("标题\n{}", "正文".repeat(300));
    let raw = json!({"formatVersion":1,"kind":"recoveryDraft","id":Uuid::new_v4(),"text":text,"bindingId":f.binding,"images":[{"path":"capture.png","sha256":io::hash(&dir.join("capture.png")).unwrap()}]});
    io::write(&dir.join("draft.json"), &raw).unwrap();
    io::write(&dir.join("sibling/draft.json"),&json!({"formatVersion":1,"kind":"recoveryDraft","id":Uuid::new_v4(),"text":"另一项","images":[]})).unwrap();
    assert_eq!(count(&f.bootstrap).unwrap(), 2);
    let item = list(&f.bootstrap)
        .unwrap()
        .into_iter()
        .find(|i| i.payload["description"] == text)
        .unwrap();
    assert_eq!(item.resources.len(), 1);
    resolve(&f.bootstrap, input(&f, &item.id, "create")).unwrap();
    assert_eq!(count(&f.bootstrap).unwrap(), 1);
    assert!(dir.join("sibling/draft.json").is_file());
    let recovered = tasks(&f);
    assert_eq!(recovered.len(), 1);
    assert_eq!(recovered[0].description, text);
    assert_eq!(
        execute(&f.bootstrap, false, |db| services::attachments::list(
            db,
            &recovered[0].id
        ))
        .unwrap()
        .len(),
        1
    );
}
#[test]
fn note_update_detects_intervening_changes_and_create_never_overwrites() {
    let f = fixture();
    let note = execute(&f.bootstrap, true, |db| {
        services::notes::save(
            &f.bootstrap,
            db,
            services::notes::NoteInput {
                id: None,
                project_id: None,
                title: "原笔记".into(),
                content: "原正文".into(),
                ..Default::default()
            },
        )
    })
    .unwrap();
    let id = draft(
        &f,
        "note",
        "恢复笔记",
        Some(&note.id),
        serde_json::to_value(&note).unwrap(),
    );
    let version = list(&f.bootstrap)
        .unwrap()
        .into_iter()
        .find(|i| i.id == id)
        .unwrap()
        .current_version;
    execute(&f.bootstrap, true, |db| {
        services::notes::save(
            &f.bootstrap,
            db,
            services::notes::NoteInput {
                id: Some(note.id.clone()),
                project_id: None,
                title: "较新的修改".into(),
                content: "请勿覆盖".into(),
                ..Default::default()
            },
        )
    })
    .unwrap();
    let mut request = input(&f, &id, "update");
    request.current_version = version;
    assert_eq!(
        resolve(&f.bootstrap, request).unwrap_err().code,
        "RECOVERY_CONFLICT"
    );
    assert_eq!(
        execute(&f.bootstrap, false, |db| services::notes::list(db)).unwrap()[0].content,
        "请勿覆盖"
    );
    let entry = list(&f.bootstrap)
        .unwrap()
        .into_iter()
        .find(|i| i.id == id)
        .unwrap();
    let mut request = input(&f, &id, "update");
    request.current_version = entry.current_version;
    resolve(&f.bootstrap, request).unwrap();
    let notes = execute(&f.bootstrap, false, |db| services::notes::list(db)).unwrap();
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].title, "恢复笔记");
    let id = draft(&f, "note", "另存", Some(&note.id), Value::Null);
    let mut request = input(&f, &id, "create");
    request.payload =
        Some(json!({"id":note.id,"title":"另存","content":"新副本","projectId":null}));
    resolve(&f.bootstrap, request).unwrap();
    assert_eq!(
        execute(&f.bootstrap, false, |db| services::notes::list(db))
            .unwrap()
            .len(),
        2
    );
}
#[test]
fn receipt_survives_workspace_reload_and_prevents_duplicate_after_archive_failure() {
    let f = fixture();
    execute(&f.bootstrap, true, |db| {
        services::preferences::set(db, "capture_draft", "正在输入的其他草稿")
    })
    .unwrap();
    let id = draft(&f, "task", "只恢复一次", None, Value::Null);
    let blocked = handled(&f.bootstrap, &id).unwrap();
    fs::create_dir_all(blocked.parent().unwrap()).unwrap();
    fs::write(&blocked, b"block archive").unwrap();
    assert!(resolve(&f.bootstrap, input(&f, &id, "create")).is_err());
    assert_eq!(tasks(&f).len(), 1);
    fs::remove_file(&blocked).unwrap();
    // execute() rehydrates from JSON; receipts must survive the disposable cache.
    fs::remove_file(portable::cache_path(
        &f.bootstrap,
        &portable::binding(&f.bootstrap).unwrap().unwrap(),
    ))
    .unwrap();
    resolve(&f.bootstrap, input(&f, &id, "create")).unwrap();
    assert_eq!(tasks(&f).len(), 1);
    assert_eq!(count(&f.bootstrap).unwrap(), 0);
    assert_eq!(
        execute(&f.bootstrap, false, |db| services::preferences::get(
            db,
            "capture_draft"
        ))
        .unwrap()
        .as_deref(),
        Some("正在输入的其他草稿")
    );
}
#[test]
fn files_go_to_selected_subdirectory_and_duplicate_names_are_preserved() {
    let f = fixture();
    let project = project(&f);
    execute(&f.bootstrap, true, |db| {
        services::files::create_directory(db, &project, "", "目标")
    })
    .unwrap();
    let source = f._temp.path().join("example.txt");
    fs::write(&source, b"original file").unwrap();
    for _ in 0..2 {
        stage_file(
            &f.bootstrap,
            &Uuid::new_v4().to_string(),
            &source,
            &project,
            Some(&f.binding),
            "",
            "文件添加中断",
        )
        .unwrap();
        let item = list(&f.bootstrap)
            .unwrap()
            .into_iter()
            .find(|i| i.kind == "file")
            .unwrap();
        let mut request = input(&f, &item.id, "file");
        request.project_id = Some(project.clone());
        request.directory = Some("目标".into());
        resolve(&f.bootstrap, request).unwrap();
    }
    let files = execute(&f.bootstrap, false, |db| {
        services::files::list(db, &project)
    })
    .unwrap();
    assert_eq!(files.len(), 2);
    assert!(files.iter().all(|f| f.relative_path.starts_with("目标/")));
    assert_ne!(files[0].relative_path, files[1].relative_path);
    assert_eq!(fs::read(&source).unwrap(), b"original file");
}
#[test]
fn corrupt_attachment_blocks_only_its_item_and_discard_is_permanent() {
    let f = fixture();
    let project = project(&f);
    let source = f._temp.path().join("example.txt");
    fs::write(&source, b"original").unwrap();
    let uuid = Uuid::new_v4().to_string();
    stage_file(
        &f.bootstrap,
        &uuid,
        &source,
        &project,
        Some(&f.binding),
        "",
        "中断",
    )
    .unwrap();
    let item = list(&f.bootstrap)
        .unwrap()
        .into_iter()
        .find(|i| i.kind == "file")
        .unwrap();
    fs::write(
        local(
            &f.bootstrap,
            &format!("recovery/items/{uuid}/files/example.txt"),
        ),
        b"tampered",
    )
    .unwrap();
    let mut request = input(&f, &item.id, "file");
    request.project_id = Some(project.clone());
    assert!(resolve(&f.bootstrap, request).is_err());
    assert_eq!(
        execute(&f.bootstrap, false, |db| services::files::list(
            db, &project
        ))
        .unwrap()
        .len(),
        0
    );
    let note = draft(&f, "note", "其他项可继续", None, Value::Null);
    resolve(&f.bootstrap, input(&f, &note, "create")).unwrap();
    resolve(&f.bootstrap, input(&f, &item.id, "discard")).unwrap();
    assert_eq!(count(&f.bootstrap).unwrap(), 0);
    assert!(list(&f.bootstrap).unwrap().is_empty());
    assert!(!local(&f.bootstrap, &format!("recovery/items/{uuid}")).exists());
    assert!(!handled(&f.bootstrap, &item.id).unwrap().exists());
    assert!(
        source.is_file(),
        "discard must preserve the external source file"
    );
}

#[test]
fn malformed_manifest_can_be_permanently_discarded() {
    let f = fixture();
    let path = local(&f.bootstrap, "recovery/bad/draft.json");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, b"{invalid json and original user data").unwrap();
    let other = draft(&f, "note", "保留其他笔记", None, Value::Null);
    let item = list(&f.bootstrap)
        .unwrap()
        .into_iter()
        .find(|i| i.error.is_some())
        .unwrap();
    resolve(&f.bootstrap, input(&f, &item.id, "discard")).unwrap();
    assert!(!path.exists());
    assert!(!handled(&f.bootstrap, &item.id).unwrap().exists());
    let remaining = list(&f.bootstrap).unwrap();
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].id, other);
}

#[test]
fn draft_scope_is_frozen_and_updating_a_different_workspace_is_rejected() {
    let f = fixture();
    let id = draft(
        &f,
        "note",
        "旧目录暂存",
        Some(&Uuid::new_v4().to_string()),
        Value::Null,
    );
    let next = f._temp.path().join("another");
    fs::create_dir(&next).unwrap();
    portable::location::select(&f.bootstrap, &next).unwrap();
    let new_binding = portable::binding(&f.bootstrap).unwrap().unwrap().id;
    assert!(list(&f.bootstrap)
        .unwrap()
        .iter()
        .any(|i| i.id == id && i.binding_id.as_deref() == Some(f.binding.as_str())));
    assert!(resolve(&f.bootstrap, input(&f, &id, "create")).is_err());
    let mut request = input(&f, &id, "update");
    request.binding_id = Some(new_binding.clone());
    assert!(resolve(&f.bootstrap, request).is_err());
    let mut request = input(&f, &id, "create");
    request.binding_id = Some(new_binding);
    resolve(&f.bootstrap, request).unwrap();
    assert_eq!(
        execute(&f.bootstrap, false, |db| services::notes::list(db))
            .unwrap()
            .len(),
        1
    );
}
#[test]
fn missing_project_rebind_validates_identity_and_requires_explicit_external_copy() {
    let f = fixture();
    let project = project(&f);
    let folder = execute(&f.bootstrap, false, |db| {
        services::projects::folder(db, &project)
    })
    .unwrap();
    let outside = f._temp.path().join("outside");
    fs::create_dir(&outside).unwrap();
    let moved = outside.join(folder.file_name().unwrap());
    fs::rename(&folder, &moved).unwrap();
    assert!(list(&f.bootstrap)
        .unwrap()
        .iter()
        .any(|i| i.source == "binding" && i.project_id.as_deref() == Some(project.as_str())));
    assert!(bind_project(&f.bootstrap, &project, &f.binding, &moved, false).is_err());
    bind_project(&f.bootstrap, &project, &f.binding, &moved, true).unwrap();
    assert!(moved.is_dir());
    assert!(f.root.is_dir());
    assert!(folder.is_dir());
    assert!(!list(&f.bootstrap)
        .unwrap()
        .iter()
        .any(|i| i.source == "binding"));
    assert_eq!(
        execute(&f.bootstrap, false, |db| services::projects::list(db))
            .unwrap()
            .len(),
        1
    );
}
#[test]
fn recovered_task_update_keeps_id_and_deleted_records_are_never_updated() {
    let f = fixture();
    let task = execute(&f.bootstrap, true, |db| {
        services::tasks::create(
            db,
            CreateTask {
                title: "原待办".into(),
                project_id: None,
                priority: "low".into(),
                plan_date: None,
            },
        )
    })
    .unwrap();
    let id = draft(
        &f,
        "task",
        "新待办内容",
        Some(&task.id),
        serde_json::to_value(&task).unwrap(),
    );
    let entry = list(&f.bootstrap)
        .unwrap()
        .into_iter()
        .find(|i| i.id == id)
        .unwrap();
    let mut request = input(&f, &id, "update");
    request.current_version = entry.current_version;
    resolve(&f.bootstrap, request).unwrap();
    assert_eq!(tasks(&f).len(), 1);
    assert_eq!(tasks(&f)[0].id, task.id);
    let id = draft(&f, "task", "不复活已删除待办", Some(&task.id), Value::Null);
    execute(&f.bootstrap, true, |db| {
        services::tasks::trash(db, &task.id, false)
    })
    .unwrap();
    assert!(resolve(&f.bootstrap, input(&f, &id, "update")).is_err());
    assert!(tasks(&f)[0].deleted_at.is_some());
}

#[test]
fn in_flight_import_is_hidden_but_interrupted_copy_remains_recoverable() {
    let f = fixture();
    let project = project(&f);
    let source = f._temp.path().join("owned.txt");
    fs::write(&source, b"immutable snapshot").unwrap();
    let id = Uuid::new_v4().to_string();
    begin_file(&f.bootstrap, &id, &source, &project, Some(&f.binding), "").unwrap();
    assert_eq!(count(&f.bootstrap).unwrap(), 0);
    // A restarted process has no in-memory active import; the immutable copy is visible.
    end_file(&id);
    assert_eq!(count(&f.bootstrap).unwrap(), 1);
    fs::write(&source, b"later external changes").unwrap();
    let item = list(&f.bootstrap)
        .unwrap()
        .into_iter()
        .find(|i| i.kind == "file")
        .unwrap();
    let mut request = input(&f, &item.id, "file");
    request.project_id = Some(project.clone());
    resolve(&f.bootstrap, request).unwrap();
    let folder = execute(&f.bootstrap, false, |db| {
        services::files::folder(db, &project)
    })
    .unwrap();
    assert_eq!(
        fs::read(folder.join("owned.txt")).unwrap(),
        b"immutable snapshot"
    );
}

#[test]
fn renamed_external_project_rebind_updates_its_metadata_without_changing_source() {
    let f = fixture();
    let project = project(&f);
    let folder = execute(&f.bootstrap, false, |db| {
        services::projects::folder(db, &project)
    })
    .unwrap();
    let outside = f._temp.path().join("outside");
    fs::create_dir(&outside).unwrap();
    let moved = outside.join("更名后的项目");
    fs::rename(&folder, &moved).unwrap();
    let original = fs::read(moved.join("config.json")).unwrap();
    bind_project(&f.bootstrap, &project, &f.binding, &moved, true).unwrap();
    let config = portable::documents::load(&f.root).unwrap();
    assert_eq!(config["更名后的项目/config.json"]["name"], "更名后的项目");
    assert_eq!(fs::read(moved.join("config.json")).unwrap(), original);
    assert_eq!(
        execute(&f.bootstrap, false, |db| services::projects::list(db))
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn subsequent_loose_images_at_the_same_path_do_not_share_receipts() {
    let f = fixture();
    let project = project(&f);
    let path = local(&f.bootstrap, "recovery/unbound/capture.png");
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut keys = vec![];
    for bytes in [b"first image".as_slice(), b"second image".as_slice()] {
        fs::write(&path, bytes).unwrap();
        let item = list(&f.bootstrap)
            .unwrap()
            .into_iter()
            .find(|i| i.kind == "file")
            .unwrap();
        keys.push(item.id.clone());
        let mut request = input(&f, &item.id, "file");
        request.project_id = Some(project.clone());
        resolve(&f.bootstrap, request).unwrap();
        assert_eq!(count(&f.bootstrap).unwrap(), 0);
    }
    assert_ne!(keys[0], keys[1]);
    assert_eq!(
        execute(&f.bootstrap, false, |db| services::files::list(
            db, &project
        ))
        .unwrap()
        .len(),
        2
    );
}

#[test]
fn missing_attachment_can_be_permanently_discarded() {
    let f = fixture();
    let directory = local(&f.bootstrap, "recovery/missing");
    fs::create_dir_all(&directory).unwrap();
    io::write(&directory.join("draft.json"), &json!({"formatVersion":1,"kind":"recoveryDraft","id":Uuid::new_v4(),"text":"附件已丢失","images":[{"path":"missing.png"}]})).unwrap();
    let item = list(&f.bootstrap).unwrap().remove(0);
    assert!(item.error.is_some());
    resolve(&f.bootstrap, input(&f, &item.id, "discard")).unwrap();
    assert!(list(&f.bootstrap).unwrap().is_empty());
    assert!(!directory.exists());
    assert!(!handled(&f.bootstrap, &item.id).unwrap().exists());
}

#[test]
fn edited_text_capture_can_switch_back_from_note_to_task() {
    let f = fixture();
    let directory = local(&f.bootstrap, "recovery/text");
    fs::create_dir_all(&directory).unwrap();
    io::write(&directory.join("draft.json"), &json!({"formatVersion":1,"kind":"recoveryDraft","id":Uuid::new_v4(),"text":"标题\n全部正文","images":[]})).unwrap();
    let id = list(&f.bootstrap).unwrap().remove(0).id;
    edit(
        &f.bootstrap,
        &id,
        "note",
        json!({"title":"编辑笔记","content":"保留全部正文","projectId":null}),
    )
    .unwrap();
    let mut request = input(&f, &id, "create");
    request.kind = Some("task".into());
    let mut payload = capture_payload("保留全部正文");
    payload["title"] = json!("再次保存为待办");
    request.payload = Some(payload);
    resolve(&f.bootstrap, request).unwrap();
    assert_eq!(tasks(&f)[0].description, "保留全部正文");
    assert_eq!(tasks(&f)[0].title, "再次保存为待办");
}

#[test]
fn discard_preserves_shared_legacy_resources_until_last_reference() {
    let f = fixture();
    let directory = local(&f.bootstrap, "recovery/shared");
    fs::create_dir_all(&directory).unwrap();
    fs::write(directory.join("shared.png"), b"shared image").unwrap();
    for name in ["first-draft.json", "second-draft.json"] {
        io::write(&directory.join(name), &json!({"formatVersion":1,"kind":"recoveryDraft","id":Uuid::new_v4(),"text":name,"images":[{"path":"shared.png"}]})).unwrap();
    }
    let items = list(&f.bootstrap).unwrap();
    resolve(&f.bootstrap, input(&f, &items[0].id, "discard")).unwrap();
    assert!(directory.join("shared.png").is_file());
    assert_eq!(list(&f.bootstrap).unwrap().len(), 1);
    resolve(&f.bootstrap, input(&f, &items[1].id, "discard")).unwrap();
    assert!(!directory.exists());
    assert!(list(&f.bootstrap).unwrap().is_empty());
}

#[test]
fn old_discarded_capture_is_purged_without_resurrection_or_deleting_saved_archives() {
    let f = fixture();
    let directory = local(&f.bootstrap, "recovery/unbound");
    fs::create_dir_all(&directory).unwrap();
    fs::write(directory.join("capture.png"), b"old image").unwrap();
    io::write(&directory.join("draft.json"), &json!({"formatVersion":1,"kind":"recoveryDraft","id":Uuid::new_v4(),"text":"old capture","images":[{"path":"capture.png"}]})).unwrap();
    let item = pending(&f.bootstrap).unwrap().remove(0);
    archive(&f.bootstrap, &item, "discarded").unwrap();
    // Old legacy implementations could leave a loose attachment after archiving.
    fs::write(directory.join("capture.png"), b"old image").unwrap();
    let saved = draft(&f, "note", "已保存副本", None, Value::Null);
    let saved_item = find(&f.bootstrap, &saved).unwrap();
    archive(&f.bootstrap, &saved_item, "saved").unwrap();
    cleanup_discarded(&f.bootstrap).unwrap();
    assert!(!handled(&f.bootstrap, &item.entry.id).unwrap().exists());
    assert!(list(&f.bootstrap).unwrap().is_empty());
    assert!(!handled(&f.bootstrap, &item.entry.id).unwrap().exists());
    assert!(!directory.join("capture.png").exists());
    assert!(handled(&f.bootstrap, &saved)
        .unwrap()
        .join("draft.json")
        .is_file());
}

#[test]
fn old_discarded_archive_preserves_new_content_at_the_same_location() {
    let f = fixture();
    let directory = local(&f.bootstrap, "recovery/legacy");
    fs::create_dir_all(&directory).unwrap();
    let path = directory.join("draft.json");
    io::write(&path, &json!({"formatVersion":1,"kind":"recoveryDraft","id":Uuid::new_v4(),"text":"old","images":[{"path":"image.png"}]})).unwrap();
    fs::write(directory.join("image.png"), b"old image").unwrap();
    let item = pending(&f.bootstrap).unwrap().remove(0);
    archive(&f.bootstrap, &item, "discarded").unwrap();
    io::write(&path, &json!({"formatVersion":1,"kind":"recoveryDraft","id":Uuid::new_v4(),"text":"new","images":[{"path":"image.png"}]})).unwrap();
    fs::write(directory.join("image.png"), b"new image").unwrap();
    assert_eq!(list(&f.bootstrap).unwrap().len(), 1);
    assert_eq!(fs::read(directory.join("image.png")).unwrap(), b"new image");
    assert_eq!(io::read(&path).unwrap()["text"], "new");
    assert!(!handled(&f.bootstrap, &item.entry.id).unwrap().exists());
}

#[test]
fn deletion_journal_retries_after_partial_cleanup() {
    let f = fixture();
    let id = draft(&f, "note", "放弃内容", None, Value::Null);
    let item = find(&f.bootstrap, &id).unwrap();
    let manifest = item.manifest.unwrap();
    let attachment = manifest.parent().unwrap().join("remaining.png");
    fs::write(&attachment, b"partially deleted item").unwrap();
    let root = local(&f.bootstrap, "recovery");
    let directory = handled(&f.bootstrap, &id).unwrap();
    io::write(&directory.join("state.json"), &json!({"status":"discarding","relative":manifest.strip_prefix(&root).unwrap().to_string_lossy(),"manifestHash":io::hash(&manifest).unwrap(),"resources":[{"path":attachment.strip_prefix(&root).unwrap().to_string_lossy(),"sha256":io::hash(&attachment).unwrap()}]})).unwrap();
    // Simulate an interrupted cleanup with the manifest gone and an attachment still present.
    fs::remove_file(&manifest).unwrap();
    assert!(list(&f.bootstrap).unwrap().is_empty());
    assert!(!attachment.exists());
    assert!(!manifest.parent().unwrap().exists());
    assert!(!directory.exists());
    assert!(list(&f.bootstrap).unwrap().is_empty());
}

#[test]
fn migrating_discarded_legacy_item_preserves_another_items_shared_attachment() {
    let f = fixture();
    let directory = local(&f.bootstrap, "recovery/shared");
    fs::create_dir_all(&directory).unwrap();
    fs::write(directory.join("image.png"), b"shared").unwrap();
    for name in ["one-draft.json", "two-draft.json"] {
        io::write(&directory.join(name), &json!({"formatVersion":1,"kind":"recoveryDraft","id":Uuid::new_v4(),"text":name,"images":[{"path":"image.png"}]})).unwrap();
    }
    let items = pending(&f.bootstrap).unwrap();
    archive(&f.bootstrap, &items[0], "discarded").unwrap();
    let remaining = list(&f.bootstrap).unwrap();
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].id, items[1].entry.id);
    assert!(directory.join("image.png").is_file());
    assert!(!handled(&f.bootstrap, &items[0].entry.id).unwrap().exists());
}

#[test]
fn old_discarded_capture_preserves_a_new_loose_image_at_the_same_filename() {
    let f = fixture();
    let directory = local(&f.bootstrap, "recovery/unbound");
    fs::create_dir_all(&directory).unwrap();
    fs::write(directory.join("capture.png"), b"old image").unwrap();
    let item = pending(&f.bootstrap).unwrap().remove(0);
    archive(&f.bootstrap, &item, "discarded").unwrap();
    fs::write(directory.join("capture.png"), b"new image").unwrap();
    let remaining = list(&f.bootstrap).unwrap();
    assert_eq!(remaining.len(), 1);
    assert_ne!(remaining[0].id, item.entry.id);
    assert_eq!(
        fs::read(directory.join("capture.png")).unwrap(),
        b"new image"
    );
    assert!(!handled(&f.bootstrap, &item.entry.id).unwrap().exists());
}

#[test]
fn modern_item_discard_does_not_remove_a_nested_sibling_draft() {
    let f = fixture();
    let id = draft(&f, "note", "放弃此笔记", None, Value::Null);
    let item = find(&f.bootstrap, &id).unwrap();
    let directory = item.manifest.as_ref().unwrap().parent().unwrap();
    fs::write(directory.join("image.png"), b"sibling").unwrap();
    io::write(&directory.join("sibling-draft.json"), &json!({"formatVersion":1,"kind":"recoveryDraft","id":Uuid::new_v4(),"text":"保留此待办","images":[{"path":"image.png"}]})).unwrap();
    resolve(&f.bootstrap, input(&f, &id, "discard")).unwrap();
    let remaining = list(&f.bootstrap).unwrap();
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].title, "保留此待办");
    assert!(directory.join("image.png").is_file());
    resolve(&f.bootstrap, input(&f, &remaining[0].id, "discard")).unwrap();
    assert!(!directory.exists());
}

#[test]
fn stale_discard_of_a_legacy_discarded_item_is_idempotent_and_purges_the_copy() {
    let f = fixture();
    let id = draft(&f, "note", "旧版已放弃内容", None, Value::Null);
    let item = find(&f.bootstrap, &id).unwrap();
    archive(&f.bootstrap, &item, "discarded").unwrap();
    assert!(handled(&f.bootstrap, &id).unwrap().exists());
    resolve(&f.bootstrap, input(&f, &id, "discard")).unwrap();
    resolve(&f.bootstrap, input(&f, &id, "discard")).unwrap();
    assert!(list(&f.bootstrap).unwrap().is_empty());
    assert!(!handled(&f.bootstrap, &id).unwrap().exists());
}

#[test]
fn repeated_discard_never_removes_other_drafts_or_processed_archives() {
    let f = fixture();
    let discarded = draft(&f, "note", "重复放弃", None, Value::Null);
    let processed = draft(&f, "note", "已恢复", None, Value::Null);
    resolve(&f.bootstrap, input(&f, &processed, "create")).unwrap();
    let other = draft(&f, "note", "保留此笔记", None, Value::Null);
    resolve(&f.bootstrap, input(&f, &discarded, "discard")).unwrap();
    resolve(&f.bootstrap, input(&f, &discarded, "discard")).unwrap();
    resolve(&f.bootstrap, input(&f, &processed, "discard")).unwrap();
    assert!(handled(&f.bootstrap, &processed)
        .unwrap()
        .join("draft.json")
        .is_file());
    let remaining = list(&f.bootstrap).unwrap();
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].id, other);
    assert!(resolve(&f.bootstrap, input(&f, "root:not-a-draft", "discard")).is_err());
    assert_eq!(
        resolve(&f.bootstrap, input(&f, &discarded, "create"))
            .unwrap_err()
            .code,
        "RECOVERY_ITEM_NOT_FOUND"
    );
}

#[test]
fn startup_settings_uses_local_cache_without_rebinding_an_unavailable_workspace() {
    let f = fixture();
    execute(&f.bootstrap, true, |db| {
        let mut settings = services::reminders::settings(db)?;
        settings.middle_hold_ms = 700;
        services::reminders::save_settings(db, &settings)
    })
    .unwrap();
    let device = f.bootstrap.with_file_name("device.json");
    let before = fs::read(&device).unwrap();
    fs::rename(&f.root, f.root.with_file_name("moved-workspace")).unwrap();
    let settings = portable::startup_settings(&f.bootstrap).unwrap();
    assert_eq!(settings.middle_hold_ms, 700);
    assert_eq!(
        fs::read(device).unwrap(),
        before,
        "startup must not scan or rebind the workspace"
    );
    assert!(!f.root.exists());
}

#[test]
fn markdown_draft_attachments_follow_note_and_survive_trash() {
    let f = fixture();
    let draft = Uuid::new_v4().to_string();
    let project = project(&f);
    let source = f.root.parent().unwrap().join("draft.json");
    fs::write(&source, b"not a draft").unwrap();
    let a = services::note_files::stage(&f.bootstrap, &draft, Some(&source), "draft.json", None)
        .unwrap();
    let b = services::note_files::stage(
        &f.bootstrap,
        &draft,
        None,
        "粘贴.png",
        Some(b"screenshot".to_vec()),
    )
    .unwrap();
    let contents = format!(
        "## 记录\n[附件](attachment://{})\n![截图](attachment://{})",
        a.id, b.id
    );
    let payload =
        json!({"title":"笔记","content":contents,"format":"markdown","attachments":[a,b]});
    let id = save_draft(
        &f.bootstrap,
        DraftInput {
            id: draft,
            kind: "note".into(),
            binding_id: Some(f.binding.clone()),
            record_id: None,
            project_id: None,
            original: Value::Null,
            payload,
        },
    )
    .unwrap();
    let entries = list(&f.bootstrap).unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].resources.len(), 2);
    resolve(&f.bootstrap, input(&f, &id, "create")).unwrap();
    let note = execute(&f.bootstrap, false, |db| services::notes::list(db))
        .unwrap()
        .remove(0);
    assert_eq!(note.format.as_deref(), Some("markdown"));
    assert_eq!(note.attachments.len(), 2);
    let old = f
        .root
        .join(format!("Files/Notes/{}/Files/draft.json", note.id));
    assert_eq!(fs::read(&old).unwrap(), b"not a draft");
    let moved = execute(&f.bootstrap, true, |db| {
        let mut input: services::notes::NoteInput = serde_json::from_value(json!(note)).unwrap();
        input.project_id = Some(project.clone());
        services::notes::save(&f.bootstrap, db, input)
    })
    .unwrap();
    assert_eq!(note.content, moved.content);
    assert!(old.exists());
    assert_eq!(moved.attachments[1].id, b.id);
    assert_ne!(moved.attachments[1].file_id, note.attachments[1].file_id);
    execute(&f.bootstrap, true, |db| {
        services::notes::delete(db, &note.id)
    })
    .unwrap();
    execute(&f.bootstrap, false, |db| {
        let deleted = services::notes::list(db)?.remove(0);
        assert!(deleted.deleted_at.is_some());
        let file = services::files::resolve(
            db,
            &project,
            deleted.attachments[1].file_id.as_ref().unwrap(),
        )?;
        assert!(file.ends_with(format!("Notes/{}/Images/粘贴.png", note.id)));
        assert_eq!(fs::read(file)?, b"screenshot");
        Ok(())
    })
    .unwrap();
}

#[test]
fn note_media_is_scoped_seekable_and_detaches_without_deleting_files() {
    let f = fixture();
    let draft = Uuid::new_v4().to_string();
    let attachment = services::note_files::stage(
        &f.bootstrap,
        &draft,
        None,
        "demo.mp4",
        Some(b"test video".to_vec()),
    )
    .unwrap();
    let staged = services::note_files::staging(&f.bootstrap, &draft, &attachment.id)
        .unwrap()
        .join(&attachment.name);
    let content = format!("[视频](attachment://{})", attachment.id);
    let payload = json!({"title":"视频笔记","format":"markdown","draftId":draft,"content":content,"attachments":[attachment]});
    save_draft(
        &f.bootstrap,
        DraftInput {
            id: draft.clone(),
            kind: "note".into(),
            binding_id: Some(f.binding.clone()),
            record_id: None,
            project_id: None,
            original: Value::Null,
            payload: payload.clone(),
        },
    )
    .unwrap();
    let media = |path: &str, range: &str| {
        crate::note_media::serve(
            &f.bootstrap,
            tauri::http::Request::builder()
                .uri(format!("note-media://localhost/{path}"))
                .header("Range", range)
                .body(vec![])
                .unwrap(),
        )
    };
    let key = format!("{}~draft~{}~{}", f.binding, draft, attachment.id);
    assert_eq!(media(&key, "bytes=0-1").unwrap().body(), b"te");
    assert!(media(
        &format!("other~draft~{}~{}", draft, attachment.id),
        "bytes=0-1"
    )
    .is_err());
    assert!(services::note_files::staging(&f.bootstrap, &draft, "../bad").is_err());
    let save = |data: Value| {
        execute(&f.bootstrap, true, |db| {
            services::notes::save(&f.bootstrap, db, serde_json::from_value(data).unwrap())
        })
    };
    let mut invalid = payload.clone();
    invalid["attachments"][0]["sha256"] = json!("mismatch");
    assert!(save(invalid).is_err());
    assert!(staged.is_file());
    let note = save(payload).unwrap();
    finish_draft(&f.bootstrap, &draft).unwrap();
    assert!(!staged.exists());
    assert!(list(&f.bootstrap).unwrap().is_empty());
    let file = note.attachments[0].file_id.as_ref().unwrap();
    let key = format!("{}~__inbox__~{file}", f.binding);
    let response = media(&key, "bytes=5-").unwrap();
    assert_eq!(response.status(), 206);
    assert_eq!(response.headers()["Content-Type"], "video/mp4");
    assert_eq!(response.body(), b"video");
    assert_eq!(media(&key, "bytes=11-").unwrap().status(), 416);
    let mut data = json!(note);
    data["content"] = json!("删除附件引用");
    assert!(save(data).unwrap().attachments.is_empty());
    assert_eq!(media(&key, "bytes=-5").unwrap().body(), b"video");
}
