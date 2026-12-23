use super::files;
use crate::{
    error::AppResult,
    portable::io::{self, invalid},
};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};
use uuid::Uuid;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Attachment {
    pub id: String,
    pub name: String,
    pub size: u64,
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
}
fn category(name: &str) -> (&'static str, &'static str) {
    if files::image_mime(name).is_some() {
        return ("image", "Images");
    }
    match name
        .rsplit('.')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "mp4" | "webm" | "mov" | "m4v" | "ogv" | "mkv" | "avi" => ("video", "Videos"),
        "mp3" | "wav" | "m4a" | "ogg" | "flac" | "aac" => ("audio", "Audios"),
        _ => ("file", "Files"),
    }
}
fn uuid(s: &str) -> AppResult<()> {
    Uuid::parse_str(s)
        .map(|_| ())
        .map_err(|_| invalid("笔记附件标识无效"))
}
pub fn staging(bootstrap: &Path, draft: &str, id: &str) -> AppResult<PathBuf> {
    uuid(draft)?;
    uuid(id)?;
    io::path(
        bootstrap.parent().unwrap(),
        &format!("recovery/items/{draft}/files/{id}"),
    )
}
pub fn stage(
    bootstrap: &Path,
    draft: &str,
    source: Option<&Path>,
    name: &str,
    bytes: Option<Vec<u8>>,
) -> AppResult<Attachment> {
    files::validate_name(name)?;
    let id = Uuid::new_v4().to_string();
    let dir = staging(bootstrap, draft, &id)?;
    let target = io::path(&dir, name)?;
    let (kind, _) = category(name);
    let limit = if kind == "image" {
        files::IMAGE_LIMIT
    } else {
        files::FILE_LIMIT
    };
    let size = if let Some(path) = source {
        let meta = fs::symlink_metadata(path)?;
        if !path.is_absolute()
            || !meta.is_file()
            || files::is_link(&meta)
            || path.file_name().and_then(|n| n.to_str()) != Some(name)
        {
            return Err(invalid("只能插入普通文件"));
        }
        meta.len()
    } else {
        bytes.as_ref().ok_or_else(|| invalid("缺少附件内容"))?.len() as u64
    };
    if size > limit {
        return Err(invalid("图片不能超过 20 MB，其他文件不能超过 200 MB"));
    }
    fs::create_dir_all(&dir)?;
    let mut temp = tempfile::NamedTempFile::new_in(&dir)?;
    if let Some(path) = source {
        std::io::copy(&mut fs::File::open(path)?, &mut temp)?;
    } else if let Some(data) = bytes {
        std::io::Write::write_all(&mut temp, &data)?;
    }
    let hash = io::hash(temp.path())?;
    if temp.as_file().metadata()?.len() != size
        || source.map(io::hash).transpose()?.is_some_and(|h| h != hash)
    {
        return Err(invalid("暂存文件校验失败"));
    }
    temp.persist_noclobber(target).map_err(|e| e.error)?;
    Ok(Attachment {
        id,
        name: name.into(),
        size,
        kind: kind.into(),
        sha256: Some(hash),
        file_id: None,
        project_id: None,
    })
}
fn destination(db: &Connection, project: &str, note: &str, name: &str) -> AppResult<String> {
    uuid(note)?;
    let mut parent = String::new();
    for part in ["Notes", note, category(name).1] {
        let current = files::directory(db, project, &parent)?;
        if io::path(&current, part)?.exists() {
            if !parent.is_empty() {
                parent.push('/');
            }
            parent.push_str(part);
            files::directory(db, project, &parent)?;
        } else {
            parent = files::create_directory(db, project, &parent, part)?;
        }
    }
    Ok(parent)
}
// Imports participate in the workspace journal. Existing files stay in place on
// reassignment: another task or note may still refer to the original file ID.
pub fn commit(
    db: &mut Connection,
    bootstrap: &Path,
    draft: Option<&str>,
    note: &str,
    project: &str,
    items: &mut [Attachment],
) -> AppResult<()> {
    let mut ids = std::collections::HashSet::new();
    for a in items {
        uuid(&a.id)?;
        if !ids.insert(a.id.clone()) {
            return Err(invalid("笔记附件标识重复"));
        }
        let source = if let Some(fid) = &a.file_id {
            let owner = a
                .project_id
                .as_deref()
                .ok_or_else(|| invalid("缺少附件所属项目"))?;
            // Detaching an unavailable/deleted project must not make the
            // surviving unassigned note impossible to edit.
            if owner == project
                || (project == "__inbox__"
                    && !db.query_row(
                        "SELECT EXISTS(SELECT 1 FROM projects WHERE id=?1)",
                        [owner],
                        |r| r.get::<_, bool>(0),
                    )?)
            {
                continue;
            }
            files::resolve(db, owner, fid)
                .map_err(|_| invalid("附件不存在，无法更换所属项目，请重新关联或移除引用"))?
        } else {
            files::validate_name(&a.name)?;
            let source = io::path(&staging(bootstrap, draft.unwrap_or(""), &a.id)?, &a.name)?;
            if Some(io::hash(&source)?) != a.sha256 {
                return Err(invalid("暂存附件校验失败，请重新插入"));
            }
            source
        };
        let directory = destination(db, project, note, &a.name)?;
        let file = files::import_file_into(
            db,
            project,
            &source,
            &directory,
            &AtomicBool::new(false),
            |_, _| {},
        )?;
        let target = files::resolve(db, project, &file.id)?;
        if io::hash(&source)? != io::hash(&target)? {
            return Err(invalid("笔记附件复制校验失败"));
        }
        a.kind = category(&file.name).0.into();
        a.name = file.name;
        a.size = file.size;
        a.file_id = Some(file.id);
        a.project_id = Some(project.into());
        a.sha256 = None;
    }
    Ok(())
}
