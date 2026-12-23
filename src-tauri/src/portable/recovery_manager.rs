//! Individually inspectable recovery items. Workspace receipts make retries idempotent.
use super::{binding, execute, io, require_binding, transfer};
use crate::{
    error::{AppError, AppResult},
    models::UpdateTask,
    services,
};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};
use uuid::Uuid;

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Resource {
    pub name: String,
    pub size: u64,
    pub image: bool,
    pub error: Option<String>,
}
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub id: String,
    pub kind: String,
    pub source: String,
    pub status: String,
    pub title: String,
    pub saved_at: String,
    pub reason: String,
    pub binding_id: Option<String>,
    pub project_id: Option<String>,
    pub record_id: Option<String>,
    pub payload: Value,
    pub original: Value,
    pub current: Value,
    pub current_version: Option<String>,
    pub resources: Vec<Resource>,
    pub error: Option<String>,
}
struct Loaded {
    entry: Entry,
    manifest: Option<PathBuf>,
    record: Value,
    files: Vec<PathBuf>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DraftInput {
    pub id: String,
    pub kind: String,
    pub binding_id: Option<String>,
    pub project_id: Option<String>,
    pub record_id: Option<String>,
    pub payload: Value,
    pub original: Value,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolveInput {
    pub id: String,
    pub action: String,
    pub binding_id: Option<String>,
    pub kind: Option<String>,
    pub payload: Option<Value>,
    pub project_id: Option<String>,
    pub directory: Option<String>,
    pub current_version: Option<String>,
}
fn local(bootstrap: &Path, name: &str) -> PathBuf {
    bootstrap.parent().unwrap().join(name)
}
fn fingerprint(value: &Value) -> AppResult<String> {
    Ok(io::digest(
        &serde_json::to_vec(value).map_err(|_| io::invalid("恢复内容无效"))?,
    ))
}
fn key(relative: &str, record: &Value) -> String {
    io::digest(format!("{relative}:{}", record["id"].as_str().unwrap_or("invalid")).as_bytes())
}
fn handled(bootstrap: &Path, id: &str) -> AppResult<PathBuf> {
    if id.len() != 64 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(io::invalid("恢复项标识无效"));
    }
    io::path(&local(bootstrap, "recovered/items"), id)
}
fn image_name(name: &str) -> bool {
    matches!(
        Path::new(name)
            .extension()
            .and_then(|v| v.to_str())
            .unwrap_or("")
            .to_ascii_lowercase()
            .as_str(),
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp"
    )
}
fn capture_payload(text: &str) -> Value {
    json!({"title":if text.trim().is_empty(){"图片待办".into()}else{text.trim().lines().next().unwrap_or("").chars().take(200).collect::<String>()},"description":text,"priority":"low","status":"todo","projectId":null,"planDate":null,"dueAt":null,"reminderAt":null})
}
fn load(
    relative: &str,
    manifest: Option<PathBuf>,
    record: Value,
    parent: &Path,
    status: &str,
) -> Loaded {
    let legacy = record["kind"] == "recoveryDraft" && record["formatVersion"] == 1;
    let modern = record["kind"] == "pendingContent" && record["formatVersion"] == 2;
    let kind = if legacy {
        "task"
    } else {
        record["contentType"].as_str().unwrap_or("file")
    };
    let mut error = if legacy || (modern && matches!(kind, "task" | "note" | "file" | "directory"))
    {
        None
    } else {
        Some("恢复记录格式无效，原件已保留".into())
    };
    let payload = if legacy {
        capture_payload(record["text"].as_str().unwrap_or(""))
    } else {
        record["payload"].clone()
    };
    let resources = if legacy {
        record["images"].as_array().cloned().unwrap_or_else(|| {
            record["image"]
                .as_str()
                .map(|path| vec![json!({"path":path})])
                .unwrap_or_default()
        })
    } else {
        record["resources"].as_array().cloned().unwrap_or_default()
    };
    let mut files = vec![];
    let mut descriptors = vec![];
    for resource in resources {
        let name = resource["path"].as_str().unwrap_or("");
        let checked = (|| {
            let path = io::path(parent, name)?;
            let meta = fs::symlink_metadata(&path)?;
            if !meta.is_file() || services::files::is_link(&meta) {
                return Err(io::invalid("恢复附件不是普通文件"));
            }
            // Validate contents when processing/previewing, rather than hashing every file on each settings refresh.
            Ok((path, meta.len()))
        })();
        let (path, size, resource_error) = match checked {
            Ok((path, size)) => (path, size, None),
            Err(e) => {
                error = Some(e.message.clone());
                (PathBuf::new(), 0, Some(e.message))
            }
        };
        files.push(path);
        descriptors.push(Resource {
            name: resource["name"].as_str().unwrap_or(name).into(),
            size,
            image: image_name(name),
            error: resource_error,
        });
    }
    Loaded {
        entry: Entry {
            id: key(relative, &record),
            kind: kind.into(),
            source: if legacy {
                "capture".into()
            } else {
                record["source"].as_str().unwrap_or("editor").into()
            },
            status: status.into(),
            title: payload["title"]
                .as_str()
                .or_else(|| payload["name"].as_str())
                .unwrap_or("未命名内容")
                .to_string(),
            saved_at: record["savedAt"].as_str().unwrap_or("").into(),
            reason: record["reason"].as_str().unwrap_or("尚未保存的内容").into(),
            binding_id: record["bindingId"].as_str().map(str::to_owned),
            project_id: record["projectId"]
                .as_str()
                .or_else(|| payload["projectId"].as_str())
                .map(str::to_owned),
            record_id: record["recordId"].as_str().map(str::to_owned),
            payload,
            original: record["original"].clone(),
            current: Value::Null,
            current_version: None,
            resources: descriptors,
            error,
        },
        manifest,
        record,
        files,
    }
}
fn pending(bootstrap: &Path) -> AppResult<Vec<Loaded>> {
    cleanup_discarded(bootstrap)?;
    scan_pending(bootstrap, true)
}
fn scan_pending(bootstrap: &Path, normalize_loose: bool) -> AppResult<Vec<Loaded>> {
    let root = local(bootstrap, "recovery");
    if !root.exists() {
        return Ok(vec![]);
    }
    fn walk(root: &Path, dir: &Path, names: &mut Vec<String>, depth: usize) -> AppResult<()> {
        if depth > 64 || names.len() > 100_000 {
            return Err(io::invalid("恢复目录层级或条目过多"));
        }
        for child in fs::read_dir(dir)? {
            let child = child?;
            let metadata = fs::symlink_metadata(child.path())?;
            if services::files::is_link(&metadata) {
                continue;
            }
            if metadata.is_dir() {
                // User attachments named draft.json are not recovery manifests.
                if depth == 2 && dir.starts_with(root.join("items")) && child.file_name() == "files"
                {
                    continue;
                }
                walk(root, &child.path(), names, depth + 1)?;
            } else if child.file_name().to_string_lossy().ends_with("draft.json") {
                names.push(
                    child
                        .path()
                        .strip_prefix(root)
                        .unwrap()
                        .to_string_lossy()
                        .replace('\\', "/"),
                );
            }
        }
        Ok(())
    }
    let mut manifests = vec![];
    walk(&root, &root, &mut manifests, 0)?;
    let mut out = vec![];
    for relative in &manifests {
        let path = io::path(&root, relative)?;
        let record = io::read(&path).unwrap_or_else(|e| json!({"error":e.message}));
        if record["phase"] == "importing"
            && active_files()
                .lock()
                .map_err(|_| io::invalid("文件暂存状态不可用"))?
                .contains(record["id"].as_str().unwrap_or(""))
        {
            continue;
        }
        let mut item = load(
            relative,
            Some(path.clone()),
            record,
            path.parent().unwrap(),
            "pending",
        );
        if let Some(e) = item.record["error"].as_str() {
            item.entry.error = Some(e.into());
        }
        out.push(item);
    }
    let capture = io::path(&root, "unbound/capture.png")?;
    if normalize_loose && capture.is_file() && !out.iter().any(|item| item.files.contains(&capture))
    {
        let id = Uuid::new_v4().to_string();
        let relative = format!("unbound/capture-{id}-draft.json");
        let manifest = io::path(&root, &relative)?;
        let record = json!({"formatVersion":2,"kind":"pendingContent","contentType":"file","id":id,"source":"capture","savedAt":chrono::Utc::now().to_rfc3339(),"reason":"未绑定工作目录时暂存的图片","payload":{"name":"capture.png"},"resources":[{"path":"capture.png","sha256":io::hash(&capture)?}]});
        // Give each legacy loose capture its own durable identity before showing
        // it. A later image at the same filename must not reuse an old receipt.
        io::write(&manifest, &record)?;
        out.push(load(
            &relative,
            Some(manifest),
            record,
            capture.parent().unwrap(),
            "pending",
        ));
    }
    Ok(out)
}
// Deletion journals contain paths and hashes only, never a second copy of discarded content.
// Keeping the journal until cleanup completes makes interrupted deletion retryable.
fn clear_discarded_content(bootstrap: &Path, state: &Value) -> AppResult<()> {
    let root = local(bootstrap, "recovery");
    let relative = state["relative"]
        .as_str()
        .ok_or_else(|| io::invalid("清理记录路径无效"))?;
    let manifest = io::path(&root, relative)?;
    let exists = manifest.exists();
    if exists && Some(io::hash(&manifest)?.as_str()) != state["manifestHash"].as_str() {
        // A newer draft now occupies this location; its content belongs to that draft.
        return Ok(());
    }
    let others = scan_pending(bootstrap, false)?
        .into_iter()
        .filter(|item| item.manifest.as_ref() != Some(&manifest))
        .collect::<Vec<_>>();
    let parent = manifest.parent().unwrap();
    let parts = relative.split('/').collect::<Vec<_>>();
    let owned = parts.len() == 3
        && parts[0] == "items"
        && Uuid::parse_str(parts[1]).is_ok()
        && parts[2] == "draft.json";
    let shared_directory = others.iter().any(|item| {
        item.manifest
            .as_ref()
            .is_some_and(|p| p.starts_with(parent))
            || item.files.iter().any(|p| p.starts_with(parent))
    });
    if exists && owned && !shared_directory {
        fs::remove_dir_all(parent)?;
        return Ok(());
    }
    if let Some(resources) = state["resources"].as_array() {
        for resource in resources {
            let path = io::path(&root, resource["path"].as_str().unwrap_or(""))?;
            let shared = others
                .iter()
                .any(|item| item.files.contains(&path) || item.manifest.as_ref() == Some(&path));
            if !shared
                && path.is_file()
                && Some(io::hash(&path)?.as_str()) == resource["sha256"].as_str()
            {
                fs::remove_file(&path)?;
                prune_empty(&root, path.parent().unwrap());
            }
        }
    }
    if exists {
        fs::remove_file(&manifest)?;
    }
    prune_empty(&root, parent);
    Ok(())
}
fn prune_empty(root: &Path, directory: &Path) {
    let mut current = directory;
    while current != root && current.starts_with(root) {
        if fs::remove_dir(current).is_err() {
            break;
        }
        let Some(parent) = current.parent() else {
            break;
        };
        current = parent;
    }
}
fn discard(bootstrap: &Path, item: &Loaded) -> AppResult<()> {
    let root = local(bootstrap, "recovery");
    let manifest = item
        .manifest
        .as_ref()
        .ok_or_else(|| io::invalid("恢复记录不存在"))?;
    let relative = manifest
        .strip_prefix(&root)
        .map_err(|_| io::invalid("恢复记录位置无效"))?;
    let mut resources = vec![];
    for path in &item.files {
        if path.is_file() {
            let relative = path
                .strip_prefix(&root)
                .map_err(|_| io::invalid("恢复附件位置无效"))?;
            resources.push(json!({"path":relative.to_string_lossy().replace('\\', "/"),"sha256":io::hash(path)?}));
        }
    }
    let state = json!({"status":"discarding","relative":relative.to_string_lossy().replace('\\', "/"),"manifestHash":io::hash(manifest)?,"resources":resources});
    let directory = handled(bootstrap, &item.entry.id)?;
    io::write(&directory.join("state.json"), &state)?;
    clear_discarded_content(bootstrap, &state)?;
    remove_discarded_archive(&directory)?;
    Ok(())
}
fn remove_discarded_archive(directory: &Path) -> AppResult<()> {
    // Retain the journal until every content file is gone, even if cleanup is interrupted.
    for child in fs::read_dir(directory)? {
        let child = child?;
        if child.file_name() == "state.json" {
            continue;
        }
        if child.file_type()?.is_dir() {
            fs::remove_dir_all(child.path())?;
        } else {
            fs::remove_file(child.path())?;
        }
    }
    fs::remove_file(directory.join("state.json"))?;
    fs::remove_dir(directory)?;
    Ok(())
}
pub fn cleanup_discarded(bootstrap: &Path) -> AppResult<()> {
    let root = local(bootstrap, "recovered/items");
    if !root.is_dir() {
        return Ok(());
    }
    for child in fs::read_dir(&root)? {
        let child = child?;
        if !child.file_type()?.is_dir() {
            continue;
        }
        let id = child.file_name().to_string_lossy().into_owned();
        if id.len() != 64 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
            continue;
        }
        let directory = handled(bootstrap, &id)?;
        let state_path = io::path(&directory, "state.json")?;
        let Ok(mut state) = io::read(&state_path) else {
            continue;
        };
        if state["status"] != "discarded" && state["status"] != "discarding" {
            continue;
        }
        if state["status"] == "discarded" {
            let manifest = io::path(&directory, "draft.json")?;
            if manifest.is_file() {
                let record = io::read(&manifest).unwrap_or(Value::Null);
                let archived = load("archive", None, record, &directory, "discarded");
                let recovery = local(bootstrap, "recovery");
                let original = io::path(&recovery, state["relative"].as_str().unwrap_or(""))?;
                let mut resources = vec![];
                for path in archived.files.iter().filter(|p| p.is_file()) {
                    let name = path
                        .strip_prefix(&directory)
                        .map_err(|_| io::invalid("恢复附件位置无效"))?;
                    let target = io::path(
                        original.parent().unwrap(),
                        &name.to_string_lossy().replace('\\', "/"),
                    )?;
                    let relative = target
                        .strip_prefix(&recovery)
                        .map_err(|_| io::invalid("恢复附件位置无效"))?;
                    resources.push(json!({"path":relative.to_string_lossy().replace('\\', "/"),"sha256":io::hash(path)?}));
                }
                state["manifestHash"] = json!(io::hash(&manifest)?);
                state["resources"] = json!(resources);
                state["status"] = json!("discarding");
                // Persist paths before removing any original leftovers or archived files.
                io::write(&state_path, &state)?;
            }
        }
        clear_discarded_content(bootstrap, &state)?;
        remove_discarded_archive(&directory)?;
    }
    Ok(())
}
fn directory_items(bootstrap: &Path) -> AppResult<Vec<Entry>> {
    let Some(bound) = binding(bootstrap)? else {
        return Ok(vec![]);
    };
    let mut out = vec![];
    let base = Entry {
        id: format!("root:{}", bound.id),
        kind: "directory".into(),
        source: "binding".into(),
        status: "pending".into(),
        title: "工作目录需要重新绑定".into(),
        saved_at: String::new(),
        reason: "原工作目录无法访问，请选择移动或更名后的原目录".into(),
        binding_id: Some(bound.id.clone()),
        project_id: None,
        record_id: None,
        payload: json!({"path":bound.root}),
        original: Value::Null,
        current: Value::Null,
        current_version: None,
        resources: vec![],
        error: None,
    };
    if !bound.root.is_dir() {
        out.push(base);
        return Ok(out);
    }
    let config = match io::read(&io::path(&bound.root, "config.json")?) {
        Ok(v) => v,
        Err(_) => return Ok(out),
    };
    if config["workspaceId"] != bound.workspace_id {
        let mut item = base;
        item.reason = "当前位置的工作目录身份已变化，请重新绑定原目录".into();
        out.push(item);
        return Ok(out);
    }
    if let Some(projects) = config["projects"].as_array() {
        for project in projects {
            let Some(directory) = project["directory"].as_str() else {
                continue;
            };
            let path = io::path(&bound.root, directory)?;
            if !path.is_dir() {
                let mut item = base.clone();
                item.id = format!(
                    "project:{}:{}",
                    bound.id,
                    project["id"].as_str().unwrap_or("")
                );
                item.title = project["name"].as_str().unwrap_or(directory).into();
                item.project_id = project["id"].as_str().map(str::to_owned);
                item.payload = json!({"path":path});
                item.reason = "项目目录已移动或更名，请选择原项目目录重新绑定".into();
                out.push(item);
            }
        }
    }
    Ok(out)
}
pub fn list(bootstrap: &Path) -> AppResult<Vec<Entry>> {
    let mut items = pending(bootstrap)?;
    // Cache-backed reads permit preview while a workspace is unavailable.
    let current = execute(bootstrap, false, |db| {
        Ok((
            services::tasks::list(db)?,
            services::notes::list(db)?,
            services::data::pending(db)?,
        ))
    })
    .ok();
    let bound = binding(bootstrap)?;
    for item in &mut items {
        if item.entry.binding_id.as_deref() != bound.as_ref().map(|b| b.id.as_str()) {
            continue;
        }
        if let (Some((tasks, notes, _)), Some(id)) = (&current, &item.entry.record_id) {
            let value = if item.entry.kind == "task" {
                tasks
                    .iter()
                    .find(|t| &t.id == id && t.deleted_at.is_none())
                    .and_then(|v| serde_json::to_value(v).ok())
            } else {
                notes
                    .iter()
                    .find(|n| &n.id == id && n.deleted_at.is_none())
                    .and_then(|v| serde_json::to_value(v).ok())
            };
            if let Some(value) = value {
                item.entry.current_version = Some(fingerprint(&value)?);
                item.entry.current = value;
            }
        }
    }
    let mut out = items.into_iter().map(|i| i.entry).collect::<Vec<_>>();
    out.extend(directory_items(bootstrap)?);
    if let Some((_, _, operations)) = current {
        for op in operations {
            out.push(Entry {
                id: format!("operation:{}", op.id),
                kind: if op.kind.contains("project") {
                    "directory"
                } else {
                    "file"
                }
                .into(),
                source: "operation".into(),
                status: "pending".into(),
                title: match op.kind.as_str() {
                    "delete_file" => "未完成的文件删除",
                    "rename_project" => "未完成的项目更名",
                    "create_project" => "未完成的项目创建",
                    _ => "未完成的文件添加",
                }
                .into(),
                saved_at: op.created_at,
                reason: "上次文件操作中断，请核对后完成原操作".into(),
                binding_id: bound.as_ref().map(|b| b.id.clone()),
                project_id: None,
                record_id: Some(op.id),
                payload: json!({"path":op.target}),
                original: Value::Null,
                current: Value::Null,
                current_version: None,
                resources: vec![],
                error: None,
            });
        }
    }
    out.sort_by(|a, b| b.saved_at.cmp(&a.saved_at).then(a.id.cmp(&b.id)));
    Ok(out)
}
pub fn count(bootstrap: &Path) -> AppResult<usize> {
    Ok(list(bootstrap)?
        .iter()
        .filter(|i| i.status == "pending")
        .count())
}
pub fn save_draft(bootstrap: &Path, mut input: DraftInput) -> AppResult<String> {
    Uuid::parse_str(&input.id).map_err(|_| io::invalid("草稿标识无效"))?;
    if !matches!(input.kind.as_str(), "task" | "note")
        || serde_json::to_vec(&input.payload).map_or(true, |v| v.len() > 1024 * 1024)
    {
        return Err(io::invalid("暂存内容类型或大小无效"));
    }
    let mut resources = vec![];
    if input.kind == "note" {
        if !input.payload.is_object() {
            return Err(io::invalid("笔记草稿内容无效"));
        }
        if input.payload["attachments"]
            .as_array()
            .is_some_and(|a| !a.is_empty())
        {
            input.payload["draftId"] = json!(input.id);
        }
        for item in input.payload["attachments"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|a| a["fileId"].is_null())
        {
            let id = item["id"].as_str().unwrap_or("");
            let name = item["name"].as_str().unwrap_or("");
            if name.contains('/') {
                return Err(io::invalid("无效的笔记附件名称"));
            }
            let dir = services::note_files::staging(bootstrap, &input.id, id)?;
            if !io::path(&dir, name)?.is_file() {
                return Err(io::invalid("笔记附件尚未暂存"));
            }
            resources.push(
                json!({"path":format!("files/{id}/{name}"),"name":name,"sha256":item["sha256"]}),
            );
        }
    }
    let relative = format!("items/{}/draft.json", input.id);
    let record = json!({"formatVersion":2,"kind":"pendingContent","id":input.id,"contentType":input.kind,"source":"editor","savedAt":chrono::Utc::now().to_rfc3339(),"reason":"编辑内容尚未保存","bindingId":input.binding_id,"projectId":input.project_id,"recordId":input.record_id,"payload":input.payload,"original":input.original,"resources":resources});
    let path = io::path(&local(bootstrap, "recovery"), &relative)?;
    io::write(&path, &record)?;
    Ok(key(&relative, &record))
}
pub fn stage_file(
    bootstrap: &Path,
    id: &str,
    source: &Path,
    project: &str,
    binding_id: Option<&str>,
    directory: &str,
    reason: &str,
) -> AppResult<()> {
    Uuid::parse_str(id).map_err(|_| io::invalid("文件恢复标识无效"))?;
    let meta = fs::symlink_metadata(source)?;
    if !source.is_absolute() || !meta.is_file() || services::files::is_link(&meta) {
        return Err(io::invalid("只能暂存普通文件"));
    }
    let limit = if image_name(&source.to_string_lossy()) {
        services::files::IMAGE_LIMIT
    } else {
        services::files::FILE_LIMIT
    };
    if meta.len() > limit {
        return Err(AppError::new("FILE_TOO_LARGE", "文件超过允许添加的大小"));
    }
    let name = source
        .file_name()
        .and_then(|v| v.to_str())
        .ok_or_else(|| io::invalid("文件名称无效"))?;
    let dir = io::path(&local(bootstrap, "recovery"), &format!("items/{id}"))?;
    let target = io::path(&dir, &format!("files/{name}"))?;
    fs::create_dir_all(target.parent().unwrap())?;
    fs::copy(source, &target)?;
    let hash = io::hash(source)?;
    if io::hash(&target)? != hash {
        return Err(io::invalid("暂存文件校验失败，源文件已保留"));
    }
    io::write(
        &dir.join("draft.json"),
        &json!({"formatVersion":2,"kind":"pendingContent","contentType":"file","id":id,"source":"fileImport","bindingId":binding_id,"projectId":project,"reason":reason,"savedAt":chrono::Utc::now().to_rfc3339(),"payload":{"name":name,"directory":directory},"resources":[{"path":format!("files/{name}"),"name":name,"sha256":hash}]}),
    )
}
fn validate_files(item: &Loaded) -> AppResult<()> {
    if let Some(error) = &item.entry.error {
        return Err(io::invalid(error));
    }
    let resources = if item.record["kind"] == "recoveryDraft" {
        item.record["images"].as_array()
    } else {
        item.record["resources"].as_array()
    };
    for (index, path) in item.files.iter().enumerate() {
        let hash = io::hash(path)?;
        if let Some(expected) = resources
            .and_then(|r| r.get(index))
            .and_then(|r| r["sha256"].as_str())
        {
            if hash != expected {
                return Err(io::invalid("恢复附件校验失败，原件已保留"));
            }
        }
    }
    Ok(())
}
fn find(bootstrap: &Path, id: &str) -> AppResult<Loaded> {
    pending(bootstrap)?
        .into_iter()
        .find(|i| i.entry.id == id)
        .ok_or_else(|| AppError::new("RECOVERY_ITEM_NOT_FOUND", "恢复项已处理或不存在，请刷新"))
}
fn archive(bootstrap: &Path, item: &Loaded, status: &str) -> AppResult<()> {
    let dir = handled(bootstrap, &item.entry.id)?;
    fs::create_dir_all(&dir)?;
    let relative = item
        .manifest
        .as_ref()
        .and_then(|p| p.strip_prefix(local(bootstrap, "recovery")).ok())
        .map(|p| p.to_string_lossy().replace('\\', "/"))
        .unwrap_or_else(|| "unbound/capture.png".into());
    let names = if item.record["kind"] == "recoveryDraft" {
        item.record["images"]
            .as_array()
            .cloned()
            .unwrap_or_else(|| {
                item.record["image"]
                    .as_str()
                    .map(|p| vec![json!({"path":p})])
                    .unwrap_or_default()
            })
    } else {
        item.record["resources"]
            .as_array()
            .cloned()
            .unwrap_or_default()
    };
    // Copy each item's resources before retiring its manifest, never its entire parent directory.
    for (index, path) in item.files.iter().enumerate() {
        if !path.is_file() {
            continue;
        }
        let name = names
            .get(index)
            .and_then(|v| v["path"].as_str())
            .ok_or_else(|| io::invalid("恢复附件路径缺失"))?;
        let target = io::path(&dir, name)?;
        fs::create_dir_all(target.parent().unwrap())?;
        fs::copy(path, &target)?;
        if io::hash(path)? != io::hash(&target)? {
            return Err(io::invalid("归档校验失败，请重试"));
        }
    }
    if let Some(manifest) = &item.manifest {
        fs::copy(manifest, dir.join("draft.json"))?;
        if io::hash(manifest)? != io::hash(&dir.join("draft.json"))? {
            return Err(io::invalid("恢复稿归档校验失败"));
        }
    } else {
        io::write(&dir.join("draft.json"), &item.record)?;
    }
    io::write(
        &dir.join("state.json"),
        &json!({"status":status,"relative":relative,"at":chrono::Utc::now().to_rfc3339()}),
    )?;
    if let Some(manifest) = &item.manifest {
        fs::remove_file(manifest)?;
        let id = item.record["id"].as_str().unwrap_or("");
        if item.record["kind"] == "pendingContent"
            && Uuid::parse_str(id).is_ok()
            && relative == format!("items/{id}/draft.json")
        {
            fs::remove_dir_all(manifest.parent().unwrap())?;
        }
    }
    // The unbound image has no manifest of its own; retire it after the archive is durable.
    let loose = local(bootstrap, "recovery/unbound/capture.png");
    if item.files.contains(&loose) && loose.exists() {
        fs::remove_file(loose)?;
    }
    Ok(())
}
pub fn finish_draft(bootstrap: &Path, draft_id: &str) -> AppResult<()> {
    Uuid::parse_str(draft_id).map_err(|_| io::invalid("草稿标识无效"))?;
    let relative = format!("items/{draft_id}/draft.json");
    let path = io::path(&local(bootstrap, "recovery"), &relative)?;
    if !path.exists() {
        return Ok(());
    }
    let item = load(
        &relative,
        Some(path.clone()),
        io::read(&path)?,
        path.parent().unwrap(),
        "pending",
    );
    // Successful editor saves already have a verified copy in Files/Notes.
    // Only explicit recovery actions need to archive the original media.
    if item.entry.kind == "note" && item.entry.source == "editor" && !item.files.is_empty() {
        return discard(bootstrap, &item);
    }
    archive(bootstrap, &item, "saved")
}
pub fn preview(bootstrap: &Path, id: &str, index: usize) -> AppResult<Vec<u8>> {
    let items = pending(bootstrap)?;
    let item = items
        .into_iter()
        .find(|i| i.entry.id == id)
        .ok_or_else(|| io::invalid("恢复项不存在"))?;
    let file = item
        .files
        .get(index)
        .ok_or_else(|| io::invalid("恢复附件不存在"))?;
    if !item.entry.resources[index].image || fs::metadata(file)?.len() > 20 * 1024 * 1024 {
        return Err(io::invalid("此附件不支持图片预览"));
    }
    validate_files(&item)?;
    Ok(fs::read(file)?)
}
pub fn resolve(bootstrap: &Path, input: ResolveInput) -> AppResult<String> {
    if let Some(operation) = input.id.strip_prefix("operation:") {
        if input.action != "completeOperation" {
            return Err(io::invalid("请完成原文件操作"));
        }
        require_binding(bootstrap, input.binding_id.as_deref())?;
        execute(bootstrap, true, |db| services::data::recover(db, operation))?;
        return Ok("中断操作已处理".into());
    }
    if input.action == "discard" {
        // A stale window or a retry may refer to an item already retired by cleanup.
        // Validate the opaque ID; never remove archives belonging to completed restores.
        handled(bootstrap, &input.id)?;
        if let Some(item) = pending(bootstrap)?
            .into_iter()
            .find(|i| i.entry.id == input.id)
        {
            discard(bootstrap, &item)?;
            return Ok("已放弃恢复，暂存内容已清除".into());
        }
        return Ok("该项已处理，列表已更新".into());
    }
    let item = find(bootstrap, &input.id)?;
    if !matches!(input.action.as_str(), "create" | "update" | "file") {
        return Err(io::invalid("不支持的处理操作"));
    }
    require_binding(bootstrap, input.binding_id.as_deref())?;
    if input.binding_id.is_none() {
        return Err(io::invalid("请先选择可用的工作目录"));
    }
    validate_files(&item)?;
    let kind = input.kind.as_deref().unwrap_or(&item.entry.kind);
    if kind != item.entry.kind
        && !(item.entry.source == "capture"
            && matches!(item.entry.kind.as_str(), "task" | "note")
            && matches!(kind, "task" | "note")
            && item.files.is_empty())
    {
        return Err(io::invalid("此内容不能转换为所选类型"));
    }
    let receipt = format!("recovery_receipt:{}", item.entry.id);
    let result = execute(bootstrap, true, |db| {
        let existing: Option<String> = db
            .query_row("SELECT value FROM settings WHERE key=?1", [&receipt], |r| {
                r.get(0)
            })
            .optional()?;
        if let Some(message) = existing {
            return Ok(message);
        }
        let payload = input.payload.as_ref().unwrap_or(&item.entry.payload);
        let message = match kind {
            "task" => {
                let task_input: UpdateTask = serde_json::from_value(payload.clone())
                    .map_err(|_| io::invalid("待办内容无效"))?;
                let task = if input.action == "update" {
                    if item.entry.binding_id != input.binding_id {
                        return Err(io::invalid("只能更新原工作目录内的记录"));
                    }
                    let id = item
                        .entry
                        .record_id
                        .as_deref()
                        .ok_or_else(|| io::invalid("缺少原待办标识"))?;
                    let current = services::tasks::list(db)?
                        .into_iter()
                        .find(|t| t.id == id && t.deleted_at.is_none())
                        .ok_or_else(|| io::invalid("原待办不存在或已删除，请另存为新待办"))?;
                    if input.current_version.as_deref()
                        != Some(fingerprint(&serde_json::to_value(current).unwrap())?.as_str())
                    {
                        return Err(AppError::new(
                            "RECOVERY_CONFLICT",
                            "原待办已有新修改，请刷新并核对后再保存",
                        ));
                    }
                    services::tasks::update(db, id, task_input)?
                } else {
                    let draft =
                        services::preferences::get(db, "capture_draft")?.unwrap_or_default();
                    let project =
                        services::preferences::get(db, "capture_project")?.unwrap_or_default();
                    let task = super::save_capture_task(
                        db,
                        task_input,
                        None,
                        &Uuid::new_v4().to_string(),
                    )?;
                    services::preferences::set(db, "capture_draft", &draft)?;
                    services::preferences::set(db, "capture_project", &project)?;
                    db.execute("DELETE FROM settings WHERE key='_consume_capture'", [])?;
                    task
                };
                for file in &item.files {
                    services::attachments::import(db, &task.id, file)?;
                }
                if input.action == "update" {
                    "待办已更新"
                } else {
                    "待办已恢复添加"
                }
                .to_string()
            }
            "note" => {
                let mut note_input: services::notes::NoteInput =
                    serde_json::from_value(payload.clone())
                        .map_err(|_| io::invalid("笔记内容无效"))?;
                note_input.id = None;
                if input.action == "update" {
                    if item.entry.binding_id != input.binding_id {
                        return Err(io::invalid("只能更新原工作目录内的记录"));
                    }
                    let id = item
                        .entry
                        .record_id
                        .as_deref()
                        .ok_or_else(|| io::invalid("缺少原笔记标识"))?;
                    let current = services::notes::list(db)?
                        .into_iter()
                        .find(|n| n.id == id && n.deleted_at.is_none())
                        .ok_or_else(|| io::invalid("原笔记不存在或已删除，请另存为新笔记"))?;
                    if input.current_version.as_deref()
                        != Some(fingerprint(&serde_json::to_value(current).unwrap())?.as_str())
                    {
                        return Err(AppError::new(
                            "RECOVERY_CONFLICT",
                            "原笔记已有新修改，请刷新并核对后再保存",
                        ));
                    }
                    note_input.id = Some(id.into());
                }
                note_input.draft_id = item.record["id"].as_str().map(String::from);
                if item.entry.binding_id != input.binding_id
                    && note_input.attachments.iter().any(|a| a.file_id.is_some())
                {
                    return Err(io::invalid("包含原项目文件的笔记请在原工作目录恢复"));
                }
                services::notes::save(bootstrap, db, note_input)?;
                if input.action == "update" {
                    "笔记已更新"
                } else {
                    "笔记已恢复添加"
                }
                .into()
            }
            "file" => {
                let project = input
                    .project_id
                    .as_deref()
                    .ok_or_else(|| io::invalid("请选择目标项目"))?;
                if project == "__inbox__" {
                    return Err(io::invalid("请选择目标项目"));
                }
                for file in &item.files {
                    services::files::import_file_into(
                        db,
                        project,
                        file,
                        input.directory.as_deref().unwrap_or(""),
                        &AtomicBool::new(false),
                        |_, _| {},
                    )?;
                }
                if item.files.is_empty() {
                    return Err(io::invalid("没有可归入的文件"));
                }
                "文件已归入项目".into()
            }
            _ => return Err(io::invalid("请通过重新绑定处理目录")),
        };
        db.execute(
            "INSERT INTO settings(key,value) VALUES(?1,?2)",
            params![receipt, message],
        )?;
        Ok(message)
    })?;
    archive(bootstrap, &item, "processed")?;
    Ok(result)
}

/// Rebind a project by its durable identity. External folders are copied only
/// after the UI explicitly offers that action; the original always stays intact.
pub fn bind_project(
    bootstrap: &Path,
    project_id: &str,
    binding_id: &str,
    target: &Path,
    copy_external: bool,
) -> AppResult<()> {
    require_binding(bootstrap, Some(binding_id))?;
    let bound = binding(bootstrap)?.ok_or_else(|| io::invalid("请先绑定工作目录"))?;
    let _lock = io::lock(&bound.root)?;
    super::journal::recover(&bound.root)?;
    let config_path = io::path(&bound.root, "config.json")?;
    let before = io::read(&config_path)?;
    super::documents::check(&before, "workspace", Some(&bound.workspace_id))?;
    let project = super::documents::items(&before, "projects")?
        .iter()
        .find(|p| p["id"] == project_id)
        .ok_or_else(|| io::invalid("项目不存在"))?;
    if io::path(&bound.root, super::documents::text(project, "directory")?)?.exists() {
        return Err(io::invalid("原项目目录已可用，请刷新"));
    }
    if services::files::is_link(&fs::symlink_metadata(target)?) {
        return Err(io::invalid("不能绑定链接目录"));
    }
    let target = target.canonicalize()?;
    let selected_config = io::read(&io::path(&target, "config.json")?)?;
    let todo = io::read(&io::path(&target, "todo.json")?)?;
    super::documents::check(&selected_config, "project", Some(&bound.workspace_id))?;
    super::documents::check(&todo, "todos", Some(&bound.workspace_id))?;
    if selected_config["id"] != project_id
        || todo["owner"] != json!({"type":"project","id":project_id})
    {
        return Err(io::invalid("所选目录不是原项目，未修改绑定"));
    }
    let name = target
        .file_name()
        .and_then(|v| v.to_str())
        .ok_or_else(|| io::invalid("项目目录名称无效"))?;
    services::projects::normalized_name(name)?;
    if super::documents::items(&before, "projects")?
        .iter()
        .any(|p| p["id"] != project_id && p["directory"] == name)
    {
        return Err(io::invalid("该目录名称已被其他项目绑定"));
    }
    let destination = io::path(&bound.root, name)?;
    let external = target.parent() != Some(bound.root.as_path());
    let staged = if external {
        if !copy_external {
            return Err(io::invalid("所选目录不在工作目录下，请勾选复制后重新绑定"));
        }
        if destination.exists() {
            return Err(io::invalid(
                "工作目录下已有同名内容，请先核对或修改目录名称",
            ));
        }
        if target.starts_with(&bound.root) || bound.root.starts_with(&target) {
            return Err(io::invalid("所选目录与工作目录互相包含，无法复制"));
        }
        let stage = tempfile::Builder::new()
            .prefix(".project-manage-import-rebind-")
            .tempdir_in(&bound.root)?;
        let copy = stage.path().join(name);
        crate::services::safe_fs::copy_tree(&target, &copy)?;
        if transfer::inventory(&target)? != transfer::inventory(&copy)? {
            return Err(io::invalid("复制期间目录内容发生变化，原目录已保留"));
        }
        Some((stage, copy))
    } else {
        None
    };
    let mut after = before.clone();
    for p in after["projects"]
        .as_array_mut()
        .ok_or_else(|| io::invalid("项目列表无效"))?
    {
        if p["id"] == project_id {
            p["directory"] = json!(name);
        }
    }
    after = super::documents::envelope(Some(&before), after);
    // Rebinding can restore the same relative name. The filesystem change still
    // needs a new root revision so the transaction has a durable commit record.
    after["revision"] = json!(before["revision"].as_u64().unwrap_or(0) + 1);
    after["updatedAt"] = json!(chrono::Utc::now().to_rfc3339());
    let old_name = super::documents::text(project, "directory")?;
    let mut project_after = selected_config.clone();
    project_after["name"] = json!(name);
    project_after["directory"] = json!(name);
    project_after = super::documents::envelope(Some(&selected_config), project_after);
    let before_docs = super::documents::Documents::from([
        ("config.json".into(), before.clone()),
        (format!("{old_name}/config.json"), selected_config),
        (format!("{old_name}/todo.json"), todo.clone()),
    ]);
    let after_docs = super::documents::Documents::from([
        ("config.json".into(), after),
        (format!("{name}/config.json"), project_after),
        (format!("{name}/todo.json"), todo),
    ]);
    super::journal::begin(&bound.root, before_docs)?;
    let _scope = super::journal::scope();
    if let Some((_, copy)) = &staged {
        crate::services::safe_fs::rename_exclusive(copy, &destination)?;
    }
    if let Err(error) = super::journal::commit(after_docs) {
        if let Some((stage, _)) = staged {
            let _ = stage.keep();
        }
        return Err(error);
    }
    Ok(())
}

pub fn edit(bootstrap: &Path, id: &str, kind: &str, payload: Value) -> AppResult<()> {
    let item = find(bootstrap, id)?;
    if !matches!(kind, "task" | "note")
        || !(kind == item.entry.kind || item.entry.source == "capture" && item.files.is_empty())
    {
        return Err(io::invalid("此项不支持编辑为所选类型"));
    }
    if serde_json::to_vec(&payload).map_or(true, |v| v.len() > 1024 * 1024) {
        return Err(io::invalid("编辑内容过长"));
    }
    let manifest = item
        .manifest
        .ok_or_else(|| io::invalid("此项不支持文字编辑"))?;
    let mut record = item.record;
    let resources = if record["kind"] == "recoveryDraft" {
        record["images"].as_array().cloned().unwrap_or_else(|| {
            record["image"]
                .as_str()
                .map(|p| vec![json!({"path":p})])
                .unwrap_or_default()
        })
    } else {
        record["resources"].as_array().cloned().unwrap_or_default()
    };
    record["formatVersion"] = json!(2);
    record["kind"] = json!("pendingContent");
    record["source"] = json!(item.entry.source);
    record["contentType"] = json!(kind);
    record["payload"] = payload;
    record["resources"] = json!(resources);
    record["savedAt"] = json!(chrono::Utc::now().to_rfc3339());
    io::write(&manifest, &record)
}

#[cfg(test)]
#[path = "recovery_checks.rs"]
mod tests;

fn process_token() -> &'static str {
    static TOKEN: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    TOKEN.get_or_init(|| Uuid::new_v4().to_string())
}
/// Publish an immutable recovery copy before the project import can be interrupted.
pub fn begin_file(
    bootstrap: &Path,
    id: &str,
    source: &Path,
    project: &str,
    binding_id: Option<&str>,
    directory: &str,
) -> AppResult<String> {
    stage_file(
        bootstrap,
        id,
        source,
        project,
        binding_id,
        directory,
        "文件添加中断，尚未归入项目",
    )?;
    let relative = format!("items/{id}/draft.json");
    let path = io::path(&local(bootstrap, "recovery"), &relative)?;
    let mut record = io::read(&path)?;
    record["phase"] = json!("importing");
    record["processToken"] = json!(process_token());
    io::write(&path, &record)?;
    active_files()
        .lock()
        .map_err(|_| io::invalid("文件暂存状态不可用"))?
        .insert(id.into());
    Ok(key(&relative, &record))
}
pub fn fail_file(bootstrap: &Path, id: &str, reason: &str) -> AppResult<()> {
    Uuid::parse_str(id).map_err(|_| io::invalid("文件恢复标识无效"))?;
    let path = io::path(
        &local(bootstrap, "recovery"),
        &format!("items/{id}/draft.json"),
    )?;
    let mut record = io::read(&path)?;
    record["phase"] = json!("pending");
    record["reason"] = json!(reason);
    io::write(&path, &record)
}

fn active_files() -> &'static std::sync::Mutex<std::collections::HashSet<String>> {
    static ACTIVE: std::sync::OnceLock<std::sync::Mutex<std::collections::HashSet<String>>> =
        std::sync::OnceLock::new();
    ACTIVE.get_or_init(Default::default)
}
pub fn end_file(id: &str) {
    if let Ok(mut active) = active_files().lock() {
        active.remove(id);
    }
}
/// Successful/canceled ordinary imports no longer need their temporary copy.
/// This is separate from an explicit recovery, whose original remains archived.
pub fn retire_file(bootstrap: &Path, id: &str) -> AppResult<()> {
    Uuid::parse_str(id).map_err(|_| io::invalid("文件暂存标识无效"))?;
    let dir = io::path(&local(bootstrap, "recovery"), &format!("items/{id}"))?;
    if !dir.exists() {
        return Ok(());
    }
    let record = io::read(&dir.join("draft.json"))?;
    if record["id"] != id || record["source"] != "fileImport" {
        return Err(io::invalid("文件暂存身份无效，已保留"));
    }
    fs::remove_dir_all(dir)?;
    Ok(())
}
