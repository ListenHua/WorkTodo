//! Desktop apps do not inherit a browser's proxy configuration. Keep curl's
//! environment-proxy precedence, and explicitly pass the OS manual proxy otherwise.
use std::process::Command;

#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct ProxySettings {
    pub proxy: Option<String>,
    pub bypass: Option<String>,
}

fn has_proxy_environment(read: impl Fn(&str) -> Option<String>) -> bool {
    ["https_proxy", "HTTPS_PROXY", "all_proxy", "ALL_PROXY"]
        .iter()
        .any(|key| read(key).is_some_and(|value| !value.is_empty()))
}

pub(super) fn configure(command: &mut Command) {
    if has_proxy_environment(|key| std::env::var(key).ok()) {
        return;
    }
    let settings = system_settings();
    if let Some(proxy) = settings.proxy {
        command.args(["--proxy", &proxy]);
        // An explicit environment exclusion list takes precedence over the OS list.
        if std::env::var_os("no_proxy").is_none() && std::env::var_os("NO_PROXY").is_none() {
            if let Some(bypass) = settings.bypass {
                command.args(["--noproxy", &bypass]);
            }
        }
    }
}

fn proxy_url(server: &str, port: Option<&str>, socks: bool) -> Option<String> {
    let server = server.trim();
    if server.is_empty() || server.chars().any(char::is_whitespace) {
        return None;
    }
    let address = match port {
        Some(port) => {
            let port = port.parse::<u16>().ok().filter(|port| *port > 0)?;
            let host = if server.contains(':') && !server.starts_with('[') {
                format!("[{server}]")
            } else {
                server.to_string()
            };
            format!("{host}:{port}")
        }
        None => server.to_string(),
    };
    let address = if address.contains("://") {
        address
    } else {
        format!("{}://{address}", if socks { "socks5h" } else { "http" })
    };
    let url = tauri::Url::parse(&address).ok()?;
    (matches!(
        url.scheme(),
        "http" | "https" | "socks4" | "socks4a" | "socks5" | "socks5h"
    ) && url.host_str().is_some()
        && matches!(url.path(), "" | "/")
        && url.port() != Some(0)
        && url.query().is_none()
        && url.fragment().is_none())
    .then_some(address)
}

fn bypass_list<'a>(entries: impl Iterator<Item = &'a str>) -> Option<String> {
    let entries: Vec<_> = entries
        .map(str::trim)
        .filter(|entry| !entry.is_empty() && !entry.eq_ignore_ascii_case("<local>"))
        // curl uses .example.com for a domain and its subdomains.
        .map(|entry| {
            entry
                .strip_prefix('*')
                .filter(|rest| rest.starts_with('.'))
                .unwrap_or(entry)
        })
        .collect();
    (!entries.is_empty()).then(|| entries.join(","))
}

#[cfg(any(target_os = "macos", test))]
fn macos_settings(output: &str) -> ProxySettings {
    // Only top-level keys; scoped interfaces may contain unrelated proxy settings.
    let value = |key: &str| {
        output.lines().find_map(|line| {
            line.strip_prefix("  ")?
                .strip_prefix(key)?
                .strip_prefix(" : ")
                .map(str::trim)
        })
    };
    let proxy = if value("HTTPSEnable") == Some("1") {
        value("HTTPSProxy").and_then(|host| proxy_url(host, value("HTTPSPort"), false))
    } else if value("SOCKSEnable") == Some("1") {
        value("SOCKSProxy").and_then(|host| proxy_url(host, value("SOCKSPort"), true))
    } else {
        None
    };
    let exceptions = output
        .lines()
        .skip_while(|line| *line != "  ExceptionsList : <array> {")
        .skip(1)
        .take_while(|line| *line != "  }")
        .filter_map(|line| line.trim().split_once(" : ").map(|(_, value)| value));
    ProxySettings {
        proxy,
        bypass: bypass_list(exceptions),
    }
}

#[cfg(any(target_os = "windows", test))]
fn windows_settings(output: &str) -> ProxySettings {
    let value = |key: &str, kind: &str| {
        output.lines().find_map(|line| {
            let line = line.trim().strip_prefix(key)?;
            if !line.starts_with(char::is_whitespace) {
                return None;
            }
            line.trim_start().strip_prefix(kind).map(str::trim)
        })
    };
    if value("ProxyEnable", "REG_DWORD") != Some("0x1") {
        return ProxySettings::default();
    }
    let server = value("ProxyServer", "REG_SZ").unwrap_or_default();
    let proxy = if server.contains('=') {
        let mut protocols = server
            .split(';')
            .filter_map(|entry| entry.trim().split_once('='));
        protocols
            .clone()
            .find(|(protocol, _)| protocol.eq_ignore_ascii_case("https"))
            .and_then(|(_, server)| proxy_url(server, None, false))
            .or_else(|| {
                protocols
                    .find(|(protocol, _)| protocol.eq_ignore_ascii_case("socks"))
                    .and_then(|(_, server)| proxy_url(server, None, true))
            })
    } else {
        proxy_url(server, None, false)
    };
    ProxySettings {
        proxy,
        bypass: value("ProxyOverride", "REG_SZ").and_then(|value| bypass_list(value.split(';'))),
    }
}

#[cfg(target_os = "macos")]
fn system_settings() -> ProxySettings {
    Command::new("/usr/sbin/scutil")
        .arg("--proxy")
        .output()
        .ok()
        .filter(|output| output.status.success())
        .map(|output| macos_settings(&String::from_utf8_lossy(&output.stdout)))
        .unwrap_or_default()
}

#[cfg(target_os = "windows")]
fn system_settings() -> ProxySettings {
    use std::os::windows::process::CommandExt;
    let executable = std::path::PathBuf::from(
        std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into()),
    )
    .join("System32/reg.exe");
    Command::new(executable)
        .args([
            "query",
            "HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Internet Settings",
        ])
        .creation_flags(0x08000000)
        .output()
        .ok()
        .filter(|output| output.status.success())
        .map(|output| windows_settings(&String::from_utf8_lossy(&output.stdout)))
        .unwrap_or_default()
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn system_settings() -> ProxySettings {
    ProxySettings::default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_environment_proxy_wins_over_system_settings() {
        for key in ["https_proxy", "HTTPS_PROXY", "all_proxy", "ALL_PROXY"] {
            assert!(has_proxy_environment(
                |candidate| (candidate == key).then(|| "http://localhost:7890".into())
            ));
        }
        assert!(!has_proxy_environment(|_| None));
        assert!(!has_proxy_environment(|_| Some(String::new())));
        assert!(!has_proxy_environment(
            |key| (key == "http_proxy").then(|| "http://localhost:7890".into())
        ));
    }

    #[test]
    fn macos_reads_https_proxy_and_bypass_without_using_scoped_values() {
        let settings = macos_settings("<dictionary> {\n  HTTPSEnable : 1\n  HTTPSProxy : 127.0.0.1\n  HTTPSPort : 7890\n  ExceptionsList : <array> {\n    0 : *.local\n    1 : 127.0.0.1\n  }\n  __SCOPED__ : <dictionary> {\n    HTTPSEnable : 1\n    HTTPSProxy : wrong.example\n  }\n}");
        assert_eq!(settings.proxy.as_deref(), Some("http://127.0.0.1:7890"));
        assert_eq!(settings.bypass.as_deref(), Some(".local,127.0.0.1"));
        assert_eq!(macos_settings("  __SCOPED__ : <dictionary> {\n    HTTPSEnable : 1\n    HTTPSProxy : wrong.example\n  }"), ProxySettings::default());
    }

    #[test]
    fn macos_socks_resolves_remote_dns_and_disabled_proxies_are_ignored() {
        let settings = macos_settings(
            "  HTTPSEnable : 0\n  SOCKSEnable : 1\n  SOCKSProxy : ::1\n  SOCKSPort : 1080",
        );
        assert_eq!(settings.proxy.as_deref(), Some("socks5h://[::1]:1080"));
        assert!(
            macos_settings("  HTTPSEnable : 0\n  HTTPSProxy : 127.0.0.1\n  HTTPSPort : 7890")
                .proxy
                .is_none()
        );
        assert!(macos_settings("  ProxyAutoConfigEnable : 1\n  ProxyAutoConfigURLString : https://example.com/proxy.pac").proxy.is_none());
    }

    #[test]
    fn windows_reads_global_and_per_protocol_proxies() {
        let prefix = "    ProxyEnable    REG_DWORD    0x1\n    ProxyServer    REG_SZ    ";
        let settings = windows_settings(&format!("{prefix}http=127.0.0.1:7890;https=127.0.0.1:7891;socks=127.0.0.1:1080\n    ProxyOverride    REG_SZ    *.local;<local>;localhost"));
        assert_eq!(settings.proxy.as_deref(), Some("http://127.0.0.1:7891"));
        assert_eq!(settings.bypass.as_deref(), Some(".local,localhost"));
        assert_eq!(
            windows_settings(&format!("{prefix}127.0.0.1:7890"))
                .proxy
                .as_deref(),
            Some("http://127.0.0.1:7890")
        );
        assert_eq!(
            windows_settings(&format!("{prefix}socks=127.0.0.1:1080"))
                .proxy
                .as_deref(),
            Some("socks5h://127.0.0.1:1080")
        );
        assert!(windows_settings(&format!("{prefix}http=127.0.0.1:7890"))
            .proxy
            .is_none());
        assert!(
            windows_settings("ProxyEnable REG_DWORD 0x0\nProxyServer REG_SZ 127.0.0.1:7890")
                .proxy
                .is_none()
        );
    }

    #[test]
    fn invalid_proxy_addresses_are_rejected() {
        for server in [
            "",
            "local host:1234",
            "file:///tmp/proxy",
            "http://localhost:0/path",
            "http://localhost?token=secret",
        ] {
            assert!(proxy_url(server, None, false).is_none(), "{server}");
        }
        assert!(proxy_url("localhost", Some("0"), false).is_none());
        assert!(proxy_url("localhost", Some("70000"), false).is_none());
    }
}
