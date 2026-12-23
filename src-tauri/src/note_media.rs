//! Only workspace file IDs or a specific staged attachment are addressable.
use crate::{
    commands::IO_LOCK,
    error::AppResult,
    portable::{
        self,
        io::{self, invalid},
    },
    services::{files, note_files},
};
use std::{
    fs,
    io::{Read, Seek, SeekFrom},
    path::Path,
};
use tauri::http::{Request, Response};

fn mime(name: &str) -> Option<&'static str> {
    files::image_mime(name).or_else(|| {
        match name.rsplit('.').next()?.to_ascii_lowercase().as_str() {
            "mp4" | "m4v" => Some("video/mp4"),
            "webm" => Some("video/webm"),
            "mov" => Some("video/quicktime"),
            "ogv" => Some("video/ogg"),
            "mp3" => Some("audio/mpeg"),
            "wav" => Some("audio/wav"),
            "m4a" => Some("audio/mp4"),
            "ogg" => Some("audio/ogg"),
            "flac" => Some("audio/flac"),
            "aac" => Some("audio/aac"),
            _ => None,
        }
    })
}
fn open(bootstrap: &Path, key: &str) -> AppResult<(fs::File, &'static str)> {
    let _guard = IO_LOCK.lock().map_err(|_| invalid("附件暂不可用"))?;
    let parts = key.split('~').collect::<Vec<_>>();
    portable::require_binding(bootstrap, parts.first().copied())?;
    let path = match parts.as_slice() {
        [_, "draft", draft, id] => {
            let directory = note_files::staging(bootstrap, draft, id)?;
            let entry = fs::read_dir(&directory)?
                .next()
                .ok_or_else(|| invalid("附件不存在"))??;
            io::path(&directory, &entry.file_name().to_string_lossy())?
        }
        [_, project, file] => {
            portable::execute(bootstrap, false, |db| files::resolve(db, project, file))?
        }
        _ => return Err(invalid("附件无效")),
    };
    let kind = mime(&path.to_string_lossy()).ok_or_else(|| invalid("不支持预览的格式"))?;
    let meta = fs::symlink_metadata(&path)?;
    if !meta.is_file()
        || files::is_link(&meta)
        || meta.len()
            > if kind.starts_with("image/") {
                files::IMAGE_LIMIT
            } else {
                files::FILE_LIMIT
            }
    {
        return Err(invalid("附件不可用"));
    }
    Ok((fs::File::open(path)?, kind))
}
fn range(value: &str, len: u64) -> Option<(u64, u64)> {
    let (a, b) = value.strip_prefix("bytes=")?.split_once('-')?;
    let last = len.checked_sub(1)?;
    let start = if a.is_empty() {
        len.saturating_sub(b.parse().ok()?)
    } else {
        a.parse().ok()?
    };
    let end = if b.is_empty() || a.is_empty() {
        last
    } else {
        last.min(b.parse().ok()?)
    };
    (start <= end).then_some((start, end.min(start.saturating_add(4 * 1024 * 1024 - 1))))
}
pub fn serve(bootstrap: &Path, request: Request<Vec<u8>>) -> AppResult<Response<Vec<u8>>> {
    let (mut file, kind) = open(bootstrap, request.uri().path().trim_start_matches('/'))?;
    let len = file.metadata()?.len();
    let mut response = Response::builder()
        .header("Content-Type", kind)
        .header("Accept-Ranges", "bytes")
        .header("X-Content-Type-Options", "nosniff")
        .header("Cache-Control", "no-store");
    let count = if let Some(header) = request.headers().get("Range") {
        let Some((start, end)) = range(header.to_str().unwrap_or(""), len) else {
            return Ok(response
                .status(416)
                .header("Content-Range", format!("bytes */{len}"))
                .body(vec![])
                .unwrap());
        };
        file.seek(SeekFrom::Start(start))?;
        response = response
            .status(206)
            .header("Content-Range", format!("bytes {start}-{end}/{len}"));
        end - start + 1
    } else {
        len
    };
    let mut bytes = vec![];
    if request.method() != "HEAD" {
        file.take(count).read_to_end(&mut bytes)?;
    }
    Ok(response
        .header("Content-Length", count)
        .body(bytes)
        .unwrap())
}
