//! Reassociate renamed project directories by durable project identity.
use super::{documents, io, journal};
use crate::error::AppResult;
use serde_json::json;
use std::{collections::BTreeMap, fs, path::Path};

pub fn projects(root: &Path) -> AppResult<()> {
    let original = io::read(&io::path(root, "config.json")?)?;
    documents::check(&original, "workspace", None)?;
    let workspace_id = documents::text(&original, "workspaceId")?;
    let registered = documents::items(&original, "projects")?;
    let mut changes = BTreeMap::new();
    for project in registered {
        let old = documents::text(project, "directory")?;
        io::relative(old)?;
        if root.join(old).is_dir() {
            continue;
        }
        let mut candidates = Vec::new();
        for entry in fs::read_dir(root)? {
            let entry = entry?;
            let metadata = fs::symlink_metadata(entry.path())?;
            if !metadata.is_dir() || crate::services::files::is_link(&metadata) {
                continue;
            }
            let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            if crate::services::projects::normalized_name(&name).is_err()
                || registered.iter().any(|p| p["directory"] == name)
            {
                continue;
            }
            let Ok(meta) = io::path(&entry.path(), "config.json").and_then(|path| io::read(&path))
            else {
                continue;
            };
            let Ok(todo) = io::path(&entry.path(), "todo.json").and_then(|path| io::read(&path))
            else {
                continue;
            };
            if meta["kind"] == "project"
                && meta["workspaceId"] == workspace_id
                && meta["id"] == project["id"]
                && todo["kind"] == "todos"
                && todo["workspaceId"] == workspace_id
                && todo["owner"]["id"] == project["id"]
                && todo["owner"]["type"] == "project"
            {
                candidates.push(name);
            }
        }
        // A copied project must never be picked arbitrarily.
        if candidates.len() == 1 {
            changes.insert(old.to_string(), candidates.remove(0));
        }
    }
    if changes.is_empty() {
        return Ok(());
    }
    let mut before = documents::Documents::from([("config.json".into(), original.clone())]);
    for project in registered {
        let old = documents::text(project, "directory")?;
        let actual = changes.get(old).map(String::as_str).unwrap_or(old);
        for (name, kind) in [("config.json", "project"), ("todo.json", "todos")] {
            let value = io::read(&io::path(root, &format!("{actual}/{name}"))?)?;
            documents::check(&value, kind, Some(workspace_id))?;
            before.insert(format!("{old}/{name}"), value);
        }
    }
    let todo = io::read(&root.join("todo.json"))?;
    documents::check(&todo, "todos", Some(workspace_id))?;
    before.insert("todo.json".into(), todo);
    for draft in documents::items(&original, "drafts")? {
        let name = documents::text(draft, "document")?;
        let value = io::read(&io::path(root, name)?)?;
        documents::check(&value, "draft", Some(workspace_id))?;
        before.insert(name.into(), value);
    }
    let mut after = documents::Documents::new();
    for (path, value) in &before {
        let mut value = value.clone();
        let mut target = path.clone();
        for (old, new) in &changes {
            if let Some(suffix) = path.strip_prefix(&format!("{old}/")) {
                target = format!("{new}/{suffix}");
                if suffix == "config.json" {
                    value["name"] = json!(new);
                    value["directory"] = json!(new);
                    value = documents::envelope(Some(&before[path]), value);
                }
            }
        }
        after.insert(target, value);
    }
    for project in after.get_mut("config.json").unwrap()["projects"]
        .as_array_mut()
        .unwrap()
    {
        if let Some(new) = changes.get(project["directory"].as_str().unwrap_or("")) {
            project["directory"] = json!(new);
        }
    }
    super::finish_documents(&mut after)?;
    journal::begin(root, before)?;
    let _scope = journal::scope();
    journal::commit(after)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        db,
        models::{CreateProject, CreateTask},
        portable, services,
    };
    use std::{path::PathBuf, sync::atomic::AtomicBool};

    struct Fixture {
        _temp: tempfile::TempDir,
        bootstrap: PathBuf,
        root: PathBuf,
        project: String,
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
        let root = root.canonicalize().unwrap();
        let project = portable::execute(&bootstrap, true, |db| {
            services::projects::create(
                db,
                CreateProject {
                    name: "项目A".into(),
                    description: "".into(),
                    color: "#1677ff".into(),
                    ..Default::default()
                },
            )
        })
        .unwrap()
        .id;
        Fixture {
            _temp: temp,
            bootstrap,
            root,
            project,
        }
    }
    fn files(f: &Fixture) -> Vec<crate::models::ProjectFile> {
        portable::execute(&f.bootstrap, true, |db| {
            services::files::scan(db, &f.project)
        })
        .unwrap()
    }
    #[test]
    fn project_rename_rebinds_identity_without_moving_files_or_losing_tasks() {
        let f = fixture();
        let task = portable::execute(&f.bootstrap, true, |db| {
            services::tasks::create(
                db,
                CreateTask {
                    title: "保留待办".into(),
                    project_id: Some(f.project.clone()),
                    priority: "low".into(),
                    plan_date: None,
                },
            )
        })
        .unwrap();
        fs::write(f.root.join("项目A/Files/保留.txt"), b"original").unwrap();
        let original = files(&f).remove(0);
        fs::rename(f.root.join("项目A"), f.root.join("项目B")).unwrap();
        let projects =
            portable::execute(&f.bootstrap, false, |db| services::projects::list(db)).unwrap();
        assert_eq!(projects[0].id, f.project);
        assert_eq!(projects[0].name, "项目B");
        assert!(!f.root.join("项目A").exists());
        assert_eq!(
            fs::read(f.root.join("项目B/Files/保留.txt")).unwrap(),
            b"original"
        );
        assert_eq!(files(&f)[0].id, original.id);
        assert_eq!(
            portable::execute(&f.bootstrap, false, |db| services::tasks::list(db)).unwrap()[0].id,
            task.id
        );
        assert!(!f.bootstrap.parent().unwrap().join("recovery").exists());
    }
    #[test]
    fn ambiguous_project_copies_do_not_rebind_or_overwrite_metadata() {
        let f = fixture();
        let original = fs::read(f.root.join("config.json")).unwrap();
        fs::rename(f.root.join("项目A"), f.root.join("项目B")).unwrap();
        fs::create_dir(f.root.join("项目C")).unwrap();
        for name in ["config.json", "todo.json"] {
            fs::copy(
                f.root.join("项目B").join(name),
                f.root.join("项目C").join(name),
            )
            .unwrap();
        }
        projects(&f.root).unwrap();
        assert_eq!(fs::read(f.root.join("config.json")).unwrap(), original);
        assert!(!f.root.join("项目A").exists());
    }
    #[test]
    fn legacy_duplicate_content_does_not_choose_an_arbitrary_attachment() {
        let f = fixture();
        let root = f.root.join("项目A/Files");
        fs::write(root.join("original.txt"), b"duplicate").unwrap();
        let original = files(&f).remove(0);
        let config = f.root.join("项目A/config.json");
        let mut metadata = io::read(&config).unwrap();
        metadata["files"][0]
            .as_object_mut()
            .unwrap()
            .remove("fileIdentity");
        io::write(&config, &metadata).unwrap();
        fs::write(root.join("copy-a.txt"), b"duplicate").unwrap();
        fs::write(root.join("copy-b.txt"), b"duplicate").unwrap();
        fs::remove_file(root.join("original.txt")).unwrap();
        let current = files(&f);
        assert_eq!(current.len(), 2);
        assert!(current.iter().all(|file| file.id != original.id));
    }
    #[test]
    fn workspace_root_rename_and_explicit_relocation_keep_the_same_binding() {
        let f = fixture();
        let original = portable::binding(&f.bootstrap).unwrap().unwrap();
        let renamed = f.root.with_file_name("renamed");
        fs::rename(&f.root, &renamed).unwrap();
        let rebound = portable::binding(&f.bootstrap).unwrap().unwrap();
        assert_eq!(rebound.root, renamed);
        assert_eq!(rebound.id, original.id);
        let parent = f._temp.path().join("another-parent");
        fs::create_dir(&parent).unwrap();
        let moved = parent.join("moved");
        fs::rename(&renamed, &moved).unwrap();
        let status = portable::location::rebind(&f.bootstrap, &moved).unwrap();
        assert_eq!(status.binding_id.as_deref(), Some(original.id.as_str()));
        assert_eq!(
            status.root_path.as_deref(),
            moved.canonicalize().unwrap().to_str()
        );
        assert!(portable::execute(&f.bootstrap, false, |db| services::projects::list(db)).is_ok());
    }
    #[test]
    fn renamed_and_moved_files_preserve_attachment_ids_and_scan_current_contents() {
        let f = fixture();
        let root = f.root.join("项目A/Files");
        fs::write(root.join("a.txt"), b"a").unwrap();
        fs::write(root.join("b.txt"), b"b").unwrap();
        let original = files(&f);
        let a = original.iter().find(|v| v.name == "a.txt").unwrap();
        let b = original.iter().find(|v| v.name == "b.txt").unwrap();
        let task = portable::execute(&f.bootstrap, true, |db| {
            let task = services::tasks::create(
                db,
                CreateTask {
                    title: "附件".into(),
                    project_id: Some(f.project.clone()),
                    priority: "low".into(),
                    plan_date: None,
                },
            )?;
            services::attachments::link(db, &task.id, &a.id)?;
            Ok(task)
        })
        .unwrap();
        fs::create_dir(root.join("folder")).unwrap();
        fs::rename(root.join("a.txt"), root.join("folder/renamed.txt")).unwrap();
        let moved = files(&f);
        assert_eq!(
            moved.iter().find(|v| v.id == a.id).unwrap().relative_path,
            "folder/renamed.txt"
        );
        let links = portable::execute(&f.bootstrap, false, |db| {
            services::attachments::list(db, &task.id)
        })
        .unwrap();
        assert_eq!(
            links.iter().map(|f| f.id.clone()).collect::<Vec<_>>(),
            vec![a.id.clone()]
        );
        fs::write(root.join("folder/renamed.txt"), b"edited externally").unwrap();
        files(&f);
        let destination = f._temp.path().join("backups");
        fs::create_dir(&destination).unwrap();
        portable::transfer::backup(&f.bootstrap, &destination).unwrap();
        fs::remove_file(root.join("b.txt")).unwrap();
        assert!(!files(&f).iter().any(|v| v.id == b.id));
        assert_eq!(files(&f).len(), 1);
    }
    #[test]
    fn filename_swaps_keep_file_identity() {
        let f = fixture();
        let root = f.root.join("项目A/Files");
        fs::write(root.join("a.txt"), b"a").unwrap();
        fs::write(root.join("b.txt"), b"b").unwrap();
        let old = files(&f);
        let a = old.iter().find(|v| v.name == "a.txt").unwrap();
        fs::rename(root.join("a.txt"), root.join("temp")).unwrap();
        fs::rename(root.join("b.txt"), root.join("a.txt")).unwrap();
        fs::rename(root.join("temp"), root.join("b.txt")).unwrap();
        let current = files(&f);
        assert_eq!(current.iter().find(|v| v.id == a.id).unwrap().name, "b.txt");
    }
    #[test]
    fn folders_can_be_created_browsed_and_receive_files_without_path_escape() {
        let f = fixture();
        portable::execute(&f.bootstrap, true, |db| {
            services::files::create_directory(db, &f.project, "", "资料")
        })
        .unwrap();
        portable::execute(&f.bootstrap, true, |db| {
            services::files::create_directory(db, &f.project, "资料", "子目录")
        })
        .unwrap();
        let dirs = portable::execute(&f.bootstrap, false, |db| {
            services::files::directories(db, &f.project)
        })
        .unwrap();
        assert_eq!(dirs, vec!["资料", "资料/子目录"]);
        let source = f._temp.path().join("source.txt");
        fs::write(&source, b"inside folder").unwrap();
        let imported = portable::execute(&f.bootstrap, true, |db| {
            services::files::import_file_into(
                db,
                &f.project,
                &source,
                "资料/子目录",
                &AtomicBool::new(false),
                |_, _| {},
            )
        })
        .unwrap();
        assert_eq!(imported.relative_path, "资料/子目录/source.txt");
        assert!(
            portable::execute(&f.bootstrap, true, |db| services::files::create_directory(
                db, &f.project, "", "资料"
            ))
            .is_err()
        );
        assert!(
            portable::execute(&f.bootstrap, true, |db| services::files::create_directory(
                db, &f.project, "../", "escape"
            ))
            .is_err()
        );
        assert!(!f.root.join("escape").exists());
    }
    #[test]
    fn directory_choices_exclude_bound_projects_and_merge_selected_directory() {
        let f = fixture();
        fs::create_dir(f.root.join("已有目录")).unwrap();
        fs::write(f.root.join("已有目录/existing.txt"), b"keep").unwrap();
        let entries =
            portable::execute(&f.bootstrap, false, |db| portable::location::entries(db)).unwrap();
        assert!(!entries.iter().any(|entry| entry.name == "项目A"));
        let selected = entries
            .into_iter()
            .find(|entry| entry.name == "已有目录")
            .unwrap()
            .directory_merge
            .unwrap();
        let created = portable::execute(&f.bootstrap, true, |db| {
            services::projects::create(
                db,
                CreateProject {
                    name: "已有目录".into(),
                    description: "".into(),
                    color: "#1677ff".into(),
                    directory_merge: Some(selected),
                    ..Default::default()
                },
            )
        })
        .unwrap();
        assert_eq!(created.name, "已有目录");
        assert_eq!(
            fs::read(f.root.join("已有目录/Files/existing.txt")).unwrap(),
            b"keep"
        );
        let entries =
            portable::execute(&f.bootstrap, false, |db| portable::location::entries(db)).unwrap();
        assert!(!entries.iter().any(|entry| entry.name == "已有目录"));
    }
}
