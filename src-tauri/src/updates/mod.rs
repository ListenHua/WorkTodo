mod network;
mod proxy;
mod release;

use crate::{
    commands::{AppState, IO_LOCK},
    error::{AppError, AppResult},
};
use release::{CheckResult, GithubRelease, Installer, Release, RELEASES_URL, REPOSITORY};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::{SystemTime, UNIX_EPOCH},
};
use tauri::{ipc::Channel, AppHandle, Manager, WebviewWindow};
use tauri_plugin_opener::OpenerExt;

const METADATA_LIMIT: u64 = 2 * 1024 * 1024;
const CHECK_INTERVAL: u64 = 24 * 60 * 60;

#[derive(Default)]
pub struct UpdateState {
    busy: Arc<AtomicBool>,
    canceled: AtomicBool,
    available: Mutex<Option<Release>>,
    downloaded: Mutex<Option<Downloaded>>,
}
struct Downloaded {
    _directory: tempfile::TempDir,
    file: PathBuf,
    installer: Installer,
}
struct BusyGuard(Arc<AtomicBool>);
impl Drop for BusyGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}
impl UpdateState {
    fn enter(&self) -> AppResult<BusyGuard> {
        self.busy
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .map_err(|_| AppError::new("UPDATE_BUSY", "正在处理更新，请稍候"))?;
        self.canceled.store(false, Ordering::SeqCst);
        Ok(BusyGuard(self.busy.clone()))
    }
    pub fn cancel(&self) {
        self.canceled.store(true, Ordering::SeqCst);
    }
}
fn worker_error() -> AppError {
    AppError::new("UPDATE_WORKER", "更新操作中断，请重试")
}
fn main_window(window: &WebviewWindow) -> AppResult<()> {
    if window.label() != "main" {
        return Err(AppError::new("UPDATE_WINDOW", "请在主窗口中检查更新"));
    }
    Ok(())
}
fn require_online(app: &AppHandle) -> AppResult<()> {
    let _guard = IO_LOCK.lock().map_err(|_| worker_error())?;
    if crate::portable::strict_offline(&app.state::<AppState>().db_path)? {
        return Err(AppError::new(
            "OFFLINE_MODE",
            "严格离线已开启，请关闭后再检查或下载更新",
        ));
    }
    Ok(())
}
fn cache_directory(app: &AppHandle) -> AppResult<PathBuf> {
    let directory = app
        .path()
        .app_cache_dir()
        .map_err(|_| worker_error())?
        .join("updates");
    fs::create_dir_all(&directory)?;
    Ok(directory)
}
#[derive(Deserialize, Serialize)]
struct CachedCheck {
    checked_at: u64,
    release: Option<GithubRelease>,
}
fn timestamp() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
fn read_cache(file: &Path) -> Option<CachedCheck> {
    if fs::metadata(file).ok()?.len() > METADATA_LIMIT {
        return None;
    }
    let bytes = fs::read(file).ok()?;
    let cached: CachedCheck = serde_json::from_slice(&bytes).ok()?;
    let age = timestamp().checked_sub(cached.checked_at)?;
    (age < CHECK_INTERVAL).then_some(cached)
}
fn fetch_release(app: &AppHandle, manual: bool) -> AppResult<Option<GithubRelease>> {
    let directory = cache_directory(app)?;
    let cache = directory.join("latest.json");
    if !manual {
        if let Some(cached) = read_cache(&cache) {
            return Ok(cached.release);
        }
    }
    let temporary = tempfile::NamedTempFile::new_in(&directory)?;
    let status = network::fetch(
        &format!("https://api.github.com/repos/{REPOSITORY}/releases/latest"),
        temporary.path(),
        METADATA_LIMIT,
        25,
        &app.state::<UpdateState>().canceled,
        |_| {},
    )?;
    // A repository without any public stable release is a valid first-use state.
    let release = if status == 404 {
        None
    } else {
        network::require_ok(status)?;
        Some(
            serde_json::from_slice::<GithubRelease>(&fs::read(temporary.path())?).map_err(
                |_| AppError::new("UPDATE_METADATA", "无法读取 GitHub 发布信息，请稍后重试"),
            )?,
        )
    };
    // Validate before caching; failures and malformed responses must never suppress retries.
    if let Some(value) = &release {
        release::select_release(
            value.clone(),
            &app.package_info().version.to_string(),
            std::env::consts::OS,
            std::env::consts::ARCH,
        )?;
    }
    if let Ok(bytes) = serde_json::to_vec(&CachedCheck {
        checked_at: timestamp(),
        release: release.clone(),
    }) {
        // A cache write failure does not turn a successful online check into an error.
        let _ = fs::write(cache, bytes);
    }
    Ok(release)
}

#[tauri::command]
pub async fn updates_check(
    app: AppHandle,
    window: WebviewWindow,
    manual: bool,
) -> AppResult<CheckResult> {
    main_window(&window)?;
    let guard = app.state::<UpdateState>().enter()?;
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = guard;
        require_online(&app)?;
        let result = match fetch_release(&app, manual)? {
            Some(github) => release::select_release(
                github,
                &app.package_info().version.to_string(),
                std::env::consts::OS,
                std::env::consts::ARCH,
            )?,
            None => CheckResult {
                latest_version: None,
                update: None,
            },
        };
        let state = app.state::<UpdateState>();
        let mut downloaded = state.downloaded.lock().map_err(|_| worker_error())?;
        let same = downloaded.as_ref().is_some_and(|saved| {
            result
                .update
                .as_ref()
                .and_then(|update| update.installer.as_ref())
                .is_some_and(|installer| {
                    installer.url == saved.installer.url
                        && installer.sha256 == saved.installer.sha256
                })
        });
        if !same {
            *downloaded = None;
        }
        *state.available.lock().map_err(|_| worker_error())? = result.update.clone();
        Ok(result)
    })
    .await
    .map_err(|_| worker_error())?
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadProgress {
    phase: &'static str,
    downloaded: u64,
    total: u64,
}
fn checksum(file: &Path, canceled: &AtomicBool) -> AppResult<String> {
    let mut file = File::open(file)?;
    let mut hasher = Sha256::new();
    let mut buffer = [0; 64 * 1024];
    loop {
        if canceled.load(Ordering::SeqCst) {
            return Err(AppError::new("UPDATE_CANCELED", "下载已取消"));
        }
        let count = file.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        hasher.update(&buffer[..count]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}
fn verify(file: &Path, installer: &Installer, canceled: &AtomicBool) -> AppResult<()> {
    if fs::metadata(file)?.len() != installer.size || checksum(file, canceled)? != installer.sha256
    {
        return Err(AppError::new(
            "UPDATE_CHECKSUM",
            "安装包校验失败，请重新下载",
        ));
    }
    Ok(())
}

#[tauri::command]
pub async fn updates_download(
    app: AppHandle,
    window: WebviewWindow,
    on_progress: Channel<DownloadProgress>,
) -> AppResult<()> {
    main_window(&window)?;
    let guard = app.state::<UpdateState>().enter()?;
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = guard;
        require_online(&app)?;
        let state = app.state::<UpdateState>();
        let installer = state
            .available
            .lock()
            .map_err(|_| worker_error())?
            .as_ref()
            .and_then(|release| release.installer.clone())
            .ok_or_else(|| AppError::new("UPDATE_UNAVAILABLE", "请先检查更新并确认安装包可用"))?;
        *state.downloaded.lock().map_err(|_| worker_error())? = None;
        let directory = tempfile::Builder::new()
            .prefix("worktodo-")
            .tempdir_in(cache_directory(&app)?)?;
        let partial = directory.path().join("download.part");
        let status = network::fetch(
            &installer.url,
            &partial,
            installer.size,
            1800,
            &state.canceled,
            |downloaded| {
                let _ = on_progress.send(DownloadProgress {
                    phase: "downloading",
                    downloaded,
                    total: installer.size,
                });
            },
        )?;
        network::require_ok(status)?;
        let _ = on_progress.send(DownloadProgress {
            phase: "verifying",
            downloaded: installer.size,
            total: installer.size,
        });
        verify(&partial, &installer, &state.canceled)?;
        let file = directory.path().join(&installer.name);
        fs::rename(partial, &file)?;
        *state.downloaded.lock().map_err(|_| worker_error())? = Some(Downloaded {
            _directory: directory,
            file,
            installer,
        });
        Ok(())
    })
    .await
    .map_err(|_| worker_error())?
}

#[tauri::command]
pub fn updates_cancel(app: AppHandle, window: WebviewWindow) -> AppResult<()> {
    main_window(&window)?;
    app.state::<UpdateState>().cancel();
    Ok(())
}

#[tauri::command]
pub async fn updates_open_installer(app: AppHandle, window: WebviewWindow) -> AppResult<()> {
    main_window(&window)?;
    let guard = app.state::<UpdateState>().enter()?;
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = guard;
        let state = app.state::<UpdateState>();
        let downloaded = state.downloaded.lock().map_err(|_| worker_error())?;
        let saved = downloaded
            .as_ref()
            .ok_or_else(|| AppError::new("UPDATE_UNAVAILABLE", "请先下载安装包"))?;
        // Recheck immediately before handing the installer to the OS.
        verify(&saved.file, &saved.installer, &state.canceled)?;
        app.opener()
            .open_path(saved.file.to_string_lossy(), None::<&str>)
            .map_err(|_| {
                AppError::new(
                    "UPDATE_OPEN",
                    "无法打开安装包，请重新下载或前往发布页面下载",
                )
            })
    })
    .await
    .map_err(|_| worker_error())?
}

#[tauri::command]
pub async fn updates_open_release(app: AppHandle, window: WebviewWindow) -> AppResult<()> {
    main_window(&window)?;
    tauri::async_runtime::spawn_blocking(move || {
        require_online(&app)?;
        app.opener()
            .open_url(RELEASES_URL, None::<&str>)
            .map_err(|_| AppError::new("UPDATE_OPEN", "无法打开发布页面，请检查默认浏览器"))
    })
    .await
    .map_err(|_| worker_error())?
}

/// Open only the installer already validated from the fixed GitHub repository.
/// The browser owns this download; it is never marked as locally verified here.
#[tauri::command]
pub async fn updates_open_browser_download(app: AppHandle, window: WebviewWindow) -> AppResult<()> {
    main_window(&window)?;
    tauri::async_runtime::spawn_blocking(move || {
        require_online(&app)?;
        let installer = app
            .state::<UpdateState>()
            .available
            .lock()
            .map_err(|_| worker_error())?
            .as_ref()
            .and_then(|release| release.installer.clone())
            .ok_or_else(|| AppError::new("UPDATE_UNAVAILABLE", "请先检查更新并确认安装包可用"))?;
        app.opener()
            .open_url(&installer.url, None::<&str>)
            .map_err(|_| AppError::new("UPDATE_OPEN", "无法打开下载链接，请检查默认浏览器"))
    })
    .await
    .map_err(|_| worker_error())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checksum_rejects_truncation_tampering_and_cancellation() {
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("installer.dmg");
        fs::write(&file, b"abc").unwrap();
        let installer = Installer {
            name: "installer.dmg".into(),
            size: 3,
            url: String::new(),
            sha256: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad".into(),
        };
        let canceled = AtomicBool::new(false);
        assert!(verify(&file, &installer, &canceled).is_ok());
        fs::write(&file, b"abd").unwrap();
        assert_eq!(
            verify(&file, &installer, &canceled).unwrap_err().code,
            "UPDATE_CHECKSUM"
        );
        fs::write(&file, b"ab").unwrap();
        assert_eq!(
            verify(&file, &installer, &canceled).unwrap_err().code,
            "UPDATE_CHECKSUM"
        );
        fs::write(&file, b"abc").unwrap();
        canceled.store(true, Ordering::SeqCst);
        assert_eq!(
            verify(&file, &installer, &canceled).unwrap_err().code,
            "UPDATE_CANCELED"
        );
    }

    #[test]
    fn operation_guard_serializes_check_download_and_install() {
        let state = UpdateState::default();
        let guard = state.enter().unwrap();
        assert!(state.enter().is_err());
        state.cancel();
        assert!(state.canceled.load(Ordering::SeqCst));
        drop(guard);
        let _guard = state.enter().unwrap();
        assert!(!state.canceled.load(Ordering::SeqCst));
    }

    #[test]
    fn cache_expires_and_does_not_accept_future_timestamps_or_invalid_json() {
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("latest.json");
        for checked_at in [
            timestamp() - CHECK_INTERVAL - 1,
            timestamp() + CHECK_INTERVAL,
        ] {
            fs::write(
                &file,
                serde_json::to_vec(&CachedCheck {
                    checked_at,
                    release: None,
                })
                .unwrap(),
            )
            .unwrap();
            assert!(read_cache(&file).is_none());
        }
        fs::write(&file, b"not json").unwrap();
        assert!(read_cache(&file).is_none());
        fs::write(
            &file,
            serde_json::to_vec(&CachedCheck {
                checked_at: timestamp(),
                release: None,
            })
            .unwrap(),
        )
        .unwrap();
        assert!(read_cache(&file).is_some());
        assert!(network::require_ok(200).is_ok());
        assert_eq!(
            network::require_ok(429).unwrap_err().code,
            "UPDATE_RATE_LIMIT"
        );
        assert_eq!(
            network::require_ok(404).unwrap_err().code,
            "UPDATE_NOT_FOUND"
        );
    }
}

#[cfg(test)]
mod live_tests {
    use super::*;

    #[test]
    #[ignore = "Downloads the current public installer from GitHub; run explicitly with network access"]
    fn live_github_metadata_download_and_checksum() {
        let directory = tempfile::tempdir().unwrap();
        let canceled = AtomicBool::new(false);
        let metadata = directory.path().join("release.json");
        let status = network::fetch(
            &format!("https://api.github.com/repos/{REPOSITORY}/releases/latest"),
            &metadata,
            METADATA_LIMIT,
            25,
            &canceled,
            |_| {},
        )
        .unwrap();
        network::require_ok(status).unwrap();
        let github = serde_json::from_slice::<GithubRelease>(&fs::read(metadata).unwrap()).unwrap();
        let result = release::select_release(
            github,
            "0.0.0",
            std::env::consts::OS,
            std::env::consts::ARCH,
        )
        .unwrap();
        let installer = result
            .update
            .unwrap()
            .installer
            .expect("Public release must include a matching installer with a digest");
        let package = directory.path().join(&installer.name);
        let status = network::fetch(
            &installer.url,
            &package,
            installer.size,
            600,
            &canceled,
            |_| {},
        )
        .unwrap();
        network::require_ok(status).unwrap();
        verify(&package, &installer, &canceled).unwrap();
        println!(
            "Verified public installer: {} ({} bytes)",
            installer.name, installer.size
        );
    }
}
