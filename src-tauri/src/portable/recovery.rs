//! Emergency drafts stay on this device and are never reported as a workspace save.
use super::{binding, io};
use crate::error::AppResult;
use serde_json::json;
use std::{
    fs,
    path::{Path, PathBuf},
};
use uuid::Uuid;

pub fn save(
    bootstrap: &Path,
    expected: Option<&str>,
    text: Option<&str>,
    image: Option<&Path>,
    reason: &str,
) -> AppResult<PathBuf> {
    let current = binding(bootstrap)?;
    let label = expected
        .or_else(|| current.as_ref().map(|b| b.id.as_str()))
        .unwrap_or("unbound");
    if label != "unbound" {
        Uuid::parse_str(label).map_err(|_| io::invalid("恢复稿绑定标识无效"))?;
    }
    let dir = bootstrap.parent().unwrap().join("recovery").join(label);
    let file = dir.join("draft.json");
    let mut draft = if file.exists() {
        io::read(&file)?
    } else {
        json!({"formatVersion":1,"kind":"recoveryDraft","id":Uuid::new_v4().to_string(),"bindingId":label,"text":"","image":null})
    };
    draft["reason"] = json!(reason);
    draft["savedAt"] = json!(chrono::Utc::now().to_rfc3339());
    if let Some(text) = text {
        draft["text"] = json!(text);
    }
    if let Some(source) = image {
        // Publish the resource before the recovery manifest; preserve every captured image.
        let name = format!("{}.png", Uuid::new_v4());
        let target = dir.join(&name);
        io::atomic(&target, &fs::read(source)?)?;
        let mut images = draft["images"].as_array().cloned().unwrap_or_default();
        images.push(json!({"path":name,"sha256":io::hash(&target)?}));
        draft["images"] = json!(images);
        draft["image"] = json!(target.file_name().unwrap().to_string_lossy());
        io::write(&file, &draft)?;
        return Ok(target);
    }
    io::write(&file, &draft)?;
    Ok(file)
}
pub fn count(bootstrap: &Path) -> AppResult<usize> {
    super::recovery_manager::count(bootstrap)
}
