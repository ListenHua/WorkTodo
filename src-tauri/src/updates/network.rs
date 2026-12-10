//! Native HTTPS requests keep network permissions out of the webview. Both supported
//! platforms ship curl; use its system TLS validation and ignore user curl config.
use crate::error::{AppError, AppResult};
use std::{
    path::Path,
    process::{Child, Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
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
            "--retry",
            "2",
            "--retry-delay",
            "1",
            "--retry-connrefused",
            "--retry-max-time",
            &timeout.to_string(),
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
            "%{http_code} %{http_connect}",
            "--output",
        ])
        .arg(target)
        .args(["--url", url])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    super::proxy::configure(&mut command);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    let mut transfer = Transfer(command.spawn().map_err(|_| {
        AppError::new("UPDATE_NETWORK", "无法启动系统下载服务，请前往发布页面下载")
    })?);
    let started = Instant::now();
    let mut downloaded = 0;
    loop {
        if canceled.load(Ordering::SeqCst) {
            return Err(AppError::new("UPDATE_CANCELED", "下载已取消"));
        }
        // curl's max-time applies per attempt. Bound the complete retry sequence too.
        if started.elapsed() >= Duration::from_secs(timeout) {
            return Err(transfer_error(Some(28), 0));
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
            let mut codes = code.split_whitespace();
            let code = codes
                .next()
                .and_then(|value| value.parse::<u16>().ok())
                .unwrap_or(0);
            let tunnel = codes
                .next()
                .and_then(|value| value.parse::<u16>().ok())
                .unwrap_or(0);
            if code == 407 || tunnel == 407 {
                return Err(transfer_error(status.code(), 407));
            }
            if status.success() || matches!(code, 403 | 404 | 429) {
                return Ok(code);
            }
            return Err(transfer_error(status.code(), code));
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

fn transfer_error(exit: Option<i32>, status: u16) -> AppError {
    let (code, message) = if status == 407 || exit == Some(97) {
        (
            "UPDATE_PROXY",
            "无法连接代理或代理需要认证，请检查代理客户端；也可用浏览器下载",
        )
    } else {
        match exit {
            Some(5) => ("UPDATE_PROXY", "无法解析代理地址，请检查系统代理设置；也可用浏览器下载"),
            Some(6) => ("UPDATE_DNS", "无法解析 GitHub 地址，请检查代理的 DNS 设置；也可用浏览器下载"),
            Some(7) => ("UPDATE_CONNECT", "无法建立更新连接，请检查代理是否运行、系统代理或 TUN 模式是否开启；也可用浏览器下载"),
            Some(28) => ("UPDATE_TIMEOUT", "连接 GitHub 超时，请检查系统代理或 TUN 模式；使用 PAC 自动代理或浏览器代理时，可用浏览器下载"),
            Some(35 | 60) => ("UPDATE_TLS", "更新连接的 TLS 或证书验证失败，请检查系统时间和代理证书设置；也可用浏览器下载"),
            Some(23) => ("FILESYSTEM_ERROR", "无法保存安装包，请检查磁盘空间和缓存目录权限"),
            Some(63) => ("UPDATE_SIZE", "下载内容超出预期大小，已停止下载"),
            _ => ("UPDATE_NETWORK", "无法从 GitHub 获取更新，请检查系统代理或 TUN 模式；使用 PAC 自动代理或浏览器代理时，可用浏览器下载"),
        }
    };
    AppError::new(code, message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failures_distinguish_proxy_dns_tls_timeout_and_storage() {
        for (exit, status, expected) in [
            (5, 0, "UPDATE_PROXY"),
            (6, 0, "UPDATE_DNS"),
            (7, 0, "UPDATE_CONNECT"),
            (28, 0, "UPDATE_TIMEOUT"),
            (35, 0, "UPDATE_TLS"),
            (60, 0, "UPDATE_TLS"),
            (56, 407, "UPDATE_PROXY"),
            (97, 0, "UPDATE_PROXY"),
            (23, 0, "FILESYSTEM_ERROR"),
            (63, 0, "UPDATE_SIZE"),
            (56, 0, "UPDATE_NETWORK"),
        ] {
            assert_eq!(transfer_error(Some(exit), status).code, expected);
        }
    }
}
