//! Native HTTPS requests keep network permissions out of the webview. Both supported
//! platforms ship curl; use its system TLS validation and ignore user curl config.
use crate::error::{AppError, AppResult};
use std::{
    path::Path,
    process::{Child, Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

struct Transfer(Child);
impl Drop for Transfer {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

pub fn fetch(
    url: &str,
    target: &Path,
    limit: u64,
    timeout: u64,
    canceled: &AtomicBool,
    mut progress: impl FnMut(u64),
) -> AppResult<u16> {
    #[cfg(target_os = "windows")]
    let executable = std::path::PathBuf::from(
        std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into()),
    )
    .join("System32/curl.exe");
    #[cfg(not(target_os = "windows"))]
    let executable = Path::new("/usr/bin/curl");
    let mut command = Command::new(executable);
    command
        .args([
            "--disable",
            "--silent",
            "--fail",
            "--location",
            "--max-redirs",
            "5",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--connect-timeout",
            "10",
            "--max-time",
            &timeout.to_string(),
            "--speed-time",
            "30",
            "--speed-limit",
            "1",
            "--max-filesize",
            &limit.to_string(),
            "--user-agent",
            "WorkTodo update checker",
            "--header",
            "Accept: application/vnd.github+json",
            "--header",
            "X-GitHub-Api-Version: 2022-11-28",
            "--write-out",
            "%{http_code}",
            "--output",
        ])
        .arg(target)
        .args(["--url", url])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    let mut transfer = Transfer(command.spawn().map_err(|_| {
        AppError::new("UPDATE_NETWORK", "无法启动系统下载服务，请前往发布页面下载")
    })?);
    let mut downloaded = 0;
    loop {
        if canceled.load(Ordering::SeqCst) {
            return Err(AppError::new("UPDATE_CANCELED", "下载已取消"));
        }
        let size = match std::fs::metadata(target) {
            Ok(metadata) => metadata.len(),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => 0,
            Err(error) => return Err(error.into()),
        };
        if size > limit {
            return Err(AppError::new(
                "UPDATE_SIZE",
                "下载内容超出预期大小，已停止下载",
            ));
        }
        if size != downloaded {
            downloaded = size;
            progress(downloaded);
        }
        if let Some(status) = transfer.0.try_wait()? {
            use std::io::Read;
            let mut code = String::new();
            if let Some(stdout) = transfer.0.stdout.take() {
                stdout.take(16).read_to_string(&mut code)?;
            }
            let code = code.trim().parse::<u16>().unwrap_or(0);
            if status.success() || matches!(code, 403 | 404 | 429) {
                return Ok(code);
            }
            let message = if status.code() == Some(28) {
                "连接 GitHub 超时，请检查网络后重试，或前往发布页面下载"
            } else if status.code() == Some(23) {
                "无法保存安装包，请检查磁盘空间和缓存目录权限"
            } else {
                "无法从 GitHub 获取更新，请检查网络后重试，或前往发布页面下载"
            };
            return Err(AppError::new("UPDATE_NETWORK", message));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

pub fn require_ok(status: u16) -> AppResult<()> {
    match status {
        200 => Ok(()),
        403 | 429 => Err(AppError::new(
            "UPDATE_RATE_LIMIT",
            "GitHub 暂时限制了请求，请稍后重试，或前往发布页面下载",
        )),
        404 => Err(AppError::new(
            "UPDATE_NOT_FOUND",
            "发布内容暂不可用，请稍后重试或前往发布页面查看",
        )),
        _ => Err(AppError::new(
            "UPDATE_NETWORK",
            "GitHub 更新服务暂不可用，请稍后重试",
        )),
    }
}
