use super::*;

fn github() -> GithubRelease {
    serde_json::from_value(serde_json::json!({
        "tag_name": "v0.0.9",
        "draft": false,
        "prerelease": false,
        "body": "更新说明\n<script>alert(1)</script>",
        "published_at": "2026-12-09T00:00:00Z",
        "assets": [
            {"name":"WorkTodo_0.0.9_macos_aarch64.dmg", "size":1024, "state":"uploaded",
             "browser_download_url":"https://github.com/ListenHua/WorkTodo/releases/download/v0.0.9/WorkTodo_0.0.9_macos_aarch64.dmg", "digest":format!("sha256:{}", "ab".repeat(32))},
            {"name":"WorkTodo_0.0.9_windows_x86_64-setup.exe", "size":2048, "state":"uploaded",
             "browser_download_url":"https://github.com/ListenHua/WorkTodo/releases/download/v0.0.9/WorkTodo_0.0.9_windows_x86_64-setup.exe", "digest":format!("sha256:{}", "cd".repeat(32))},
            {"name":"WorkTodo_0.0.9_windows_x86_64.app.zip", "size":2048, "state":"uploaded",
             "browser_download_url":"https://github.com/ListenHua/WorkTodo/releases/download/v0.0.9/WorkTodo_0.0.9_windows_x86_64.app.zip", "digest":format!("sha256:{}", "ef".repeat(32))}
        ]
    })).unwrap()
}
fn selected(release: GithubRelease) -> Release {
    select_release(release, "0.0.8", "macos", "aarch64")
        .unwrap()
        .update
        .unwrap()
}

#[test]
fn numeric_versions_prevent_lexical_comparison_and_downgrades() {
    assert!(select_release(github(), "0.0.8", "macos", "aarch64")
        .unwrap()
        .update
        .is_some());
    for current in ["0.0.9", "0.0.10", "0.1.0", "1.0.0"] {
        assert!(select_release(github(), current, "macos", "aarch64")
            .unwrap()
            .update
            .is_none());
    }
    let mut release = github();
    release.tag_name = "v0.0.10".into();
    assert_eq!(selected(release).version, "0.0.10");
}

#[test]
fn rejects_drafts_prereleases_and_invalid_tags() {
    for tag in [
        "v0.0.9-beta.1",
        "v01.0.0",
        "v1.2",
        "v1.2.3/../../",
        "v256.0.0",
        "v1.1.65536",
    ] {
        let mut release = github();
        release.tag_name = tag.into();
        assert!(select_release(release, "0.0.8", "macos", "aarch64").is_err());
    }
    let mut release = github();
    release.draft = true;
    assert!(select_release(release, "0.0.8", "macos", "aarch64").is_err());
    let mut release = github();
    release.prerelease = true;
    assert!(select_release(release, "0.0.8", "macos", "aarch64").is_err());
}

#[test]
fn selects_exact_platform_installer_and_preserves_notes_as_text() {
    let mac = selected(github());
    assert_eq!(
        mac.installer.unwrap().name,
        "WorkTodo_0.0.9_macos_aarch64.dmg"
    );
    assert!(mac.notes.contains("<script>"));
    let windows = select_release(github(), "0.0.8", "windows", "x86_64")
        .unwrap()
        .update
        .unwrap();
    assert_eq!(
        windows.installer.unwrap().name,
        "WorkTodo_0.0.9_windows_x86_64-setup.exe"
    );
    for (os, arch) in [
        ("macos", "x86_64"),
        ("windows", "aarch64"),
        ("linux", "x86_64"),
    ] {
        let release = select_release(github(), "0.0.8", os, arch)
            .unwrap()
            .update
            .unwrap();
        assert!(release.installer.is_none());
        assert!(release.unavailable_reason.is_some());
    }
}

#[test]
fn never_falls_back_to_zip_or_another_architecture() {
    let mut release = github();
    release.assets.retain(|asset| asset.name.ends_with(".zip"));
    let release = select_release(release, "0.0.8", "windows", "x86_64")
        .unwrap()
        .update
        .unwrap();
    assert!(release.installer.is_none());
}

#[test]
fn refuses_missing_or_malformed_checksums() {
    for digest in [
        None,
        Some("sha256:abcd".into()),
        Some(format!("md5:{}", "ab".repeat(32))),
        Some(format!("sha256:{}", "z".repeat(64))),
    ] {
        let mut release = github();
        release.assets[0].digest = digest;
        assert!(selected(release).installer.is_none());
    }
}

#[test]
fn refuses_untrusted_urls_duplicate_assets_and_incomplete_uploads() {
    for url in [
        "https://evil.example/installer.dmg",
        "http://github.com/ListenHua/WorkTodo/releases/download/v0.0.9/WorkTodo_0.0.9_macos_aarch64.dmg",
        "https://github.com/other/repo/releases/download/v0.0.9/WorkTodo_0.0.9_macos_aarch64.dmg",
    ] {
        let mut release = github();
        release.assets[0].browser_download_url = url.into();
        assert!(selected(release).installer.is_none());
    }
    let mut release = github();
    release.assets.push(release.assets[0].clone());
    assert!(selected(release).installer.is_none());
    let mut release = github();
    release.assets[0].state = "new".into();
    assert!(selected(release).installer.is_none());
    for size in [0, MAX_PACKAGE_SIZE + 1] {
        let mut release = github();
        release.assets[0].size = size;
        assert!(selected(release).installer.is_none());
    }
}
