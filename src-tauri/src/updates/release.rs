use crate::error::{AppError, AppResult};
use serde::{Deserialize, Serialize};

pub const REPOSITORY: &str = "ListenHua/WorkTodo";
pub const RELEASES_URL: &str = "https://github.com/ListenHua/WorkTodo/releases/latest";
pub const MAX_PACKAGE_SIZE: u64 = 2 * 1024 * 1024 * 1024;

#[derive(Clone, Deserialize, Serialize)]
pub struct GithubRelease {
    pub tag_name: String,
    pub draft: bool,
    pub prerelease: bool,
    pub body: Option<String>,
    pub published_at: Option<String>,
    pub assets: Vec<GithubAsset>,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct GithubAsset {
    pub name: String,
    pub size: u64,
    pub browser_download_url: String,
    pub digest: Option<String>,
    pub state: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Installer {
    pub name: String,
    pub size: u64,
    pub url: String,
    pub sha256: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Release {
    pub version: String,
    pub notes: String,
    pub published_at: Option<String>,
    pub installer: Option<Installer>,
    pub unavailable_reason: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckResult {
    pub latest_version: Option<String>,
    pub update: Option<Release>,
}

pub fn version_parts(version: &str) -> Option<[u16; 3]> {
    let parts: Vec<_> = version.split('.').collect();
    if parts.len() != 3 {
        return None;
    }
    let mut result = [0; 3];
    for (index, part) in parts.iter().enumerate() {
        if part.is_empty()
            || (part.len() > 1 && part.starts_with('0'))
            || !part.bytes().all(|byte| byte.is_ascii_digit())
        {
            return None;
        }
        result[index] = part.parse().ok()?;
    }
    (result[0] <= 255 && result[1] <= 255).then_some(result)
}

fn expected_installer(version: &str, os: &str, arch: &str) -> Option<String> {
    let suffix = match (os, arch) {
        ("macos", "aarch64" | "x86_64") => "dmg",
        ("windows", "x86_64" | "aarch64") => "exe",
        _ => return None,
    };
    Some(if suffix == "exe" {
        format!("WorkTodo_{version}_{os}_{arch}-setup.exe")
    } else {
        format!("WorkTodo_{version}_{os}_{arch}.dmg")
    })
}

pub fn select_release(
    github: GithubRelease,
    current: &str,
    os: &str,
    arch: &str,
) -> AppResult<CheckResult> {
    let invalid = || AppError::new("UPDATE_METADATA", "发布版本信息无效，请前往发布页面查看");
    let version = github
        .tag_name
        .strip_prefix('v')
        .unwrap_or(&github.tag_name);
    let latest = version_parts(version).ok_or_else(invalid)?;
    let installed = version_parts(current).ok_or_else(invalid)?;
    if github.draft || github.prerelease {
        return Err(invalid());
    }
    if latest <= installed {
        return Ok(CheckResult {
            latest_version: Some(version.into()),
            update: None,
        });
    }
    let expected = expected_installer(version, os, arch);
    let matching: Vec<_> = github
        .assets
        .iter()
        .filter(|asset| expected.as_deref() == Some(asset.name.as_str()))
        .collect();
    // Do not accept a ZIP, another architecture, a partial upload, or an arbitrary URL.
    let installer = if matching.len() == 1 {
        let asset = matching[0];
        let expected_url = format!(
            "https://github.com/{REPOSITORY}/releases/download/{}/{}",
            github.tag_name, asset.name
        );
        asset
            .digest
            .as_deref()
            .and_then(|digest| digest.strip_prefix("sha256:"))
            .filter(|digest| digest.len() == 64 && digest.bytes().all(|b| b.is_ascii_hexdigit()))
            .filter(|_| {
                asset.state == "uploaded"
                    && asset.size > 0
                    && asset.size <= MAX_PACKAGE_SIZE
                    && asset.browser_download_url == expected_url
            })
            .map(|digest| Installer {
                name: asset.name.clone(),
                size: asset.size,
                url: expected_url,
                sha256: digest.to_ascii_lowercase(),
            })
    } else {
        None
    };
    let unavailable_reason = installer.is_none().then(|| {
        if matching.is_empty() {
            "该版本尚未提供适合当前系统和架构的安装包，请前往发布页面查看".into()
        } else {
            "安装包尚未就绪或缺少 SHA-256 校验信息，请前往发布页面查看".into()
        }
    });
    Ok(CheckResult {
        latest_version: Some(version.into()),
        update: Some(Release {
            version: version.into(),
            notes: github.body.unwrap_or_default(),
            published_at: github.published_at,
            installer,
            unavailable_reason,
        }),
    })
}

#[cfg(test)]
mod tests;
