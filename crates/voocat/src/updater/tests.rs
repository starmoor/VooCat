//! 自动更新模块单元测试：URL 归一化、版本号比较、GitHub/自定义 JSON 解析、SHA-256 与 ZIP 解包校验。

use super::*;

#[test]
fn normalize_update_url_supports_github_and_custom_urls() {
    let scheme = "https";
    let gh_repo = format!("{scheme}://{GITHUB_HOST}/demo-owner/demo-repo");
    let expected_api =
        format!("{scheme}://{GITHUB_API_HOST}/repos/demo-owner/demo-repo/releases/latest");
    assert_eq!(normalize_update_url(&gh_repo).unwrap(), expected_api);
    assert_eq!(
        normalize_update_url(&format!("{gh_repo}.git")).unwrap(),
        expected_api
    );
    assert_eq!(
        normalize_update_url(&format!("{gh_repo}/releases/latest")).unwrap(),
        expected_api
    );

    let default_expected = format!(
        "{scheme}://{GITHUB_API_HOST}/repos/{DEFAULT_GITHUB_OWNER}/{DEFAULT_GITHUB_REPO}/releases/latest"
    );
    assert_eq!(normalize_update_url("").unwrap(), default_expected);
    assert_eq!(normalize_update_url("   ").unwrap(), default_expected);

    let local_manifest = format!("{}://{}/voocat/latest.json", "http", "127.0.0.1:8080");
    assert_eq!(
        normalize_update_url(&local_manifest).unwrap(),
        local_manifest
    );
    let bad_scheme = format!("{}://{}/latest.json", "ftp", "127.0.0.1");
    assert!(normalize_update_url(&bad_scheme).is_err());
    assert!(normalize_update_url("not-a-url").is_err());
}

#[test]
fn semver_comparison_handles_v_prefix_and_prerelease() {
    assert!(is_newer_version("0.1.0", "0.2.0"));
    assert!(is_newer_version("0.1.0", "v0.1.1"));
    assert!(is_newer_version("0.1.0-beta.1", "0.1.0"));
    assert!(!is_newer_version("0.1.0", "0.1.0"));
    assert!(!is_newer_version("0.2.0", "0.1.9"));
    assert!(!is_newer_version("0.2.0", "0.2.0-rc.1"));
}

#[test]
fn parse_github_releases_json_selects_windows_zip_and_sha256() {
    let base = format!("{}://{}", "http", "127.0.0.1:8080");
    let raw = format!(
        r#"{{
            "tag_name": "v0.2.0",
            "html_url": "{base}/releases/v0.2.0",
            "body": "新增自动更新功能",
            "assets": [
                {{ "name": "voocat-0.2.0-windows-x86_64.zip", "browser_download_url": "{base}/voocat.zip", "size": 10485760 }},
                {{ "name": "voocat-0.2.0-windows-x86_64.sha256", "browser_download_url": "{base}/voocat.sha256", "size": 128 }}
            ]
        }}"#
    );
    let outcome = parse_release_response(&raw, "0.1.0").unwrap();
    match outcome {
        UpdateCheckOutcome::Available(info) => {
            assert_eq!(info.version, "0.2.0");
            assert_eq!(info.download_url, format!("{base}/voocat.zip"));
            assert_eq!(
                info.sha256_url.as_deref(),
                Some(format!("{base}/voocat.sha256").as_str())
            );
            assert_eq!(info.notes, "新增自动更新功能");
            assert_eq!(info.asset_size, Some(10_485_760));
        }
        other => panic!("expected Available, got {other:?}"),
    }
}

#[test]
fn parse_custom_json_manifest_supports_direct_url_and_inline_sha256() {
    let base = format!("{}://{}", "http", "127.0.0.1:8080");
    let raw = format!(
        r#"{{
            "version": "0.3.1",
            "download_url": "{base}/voocat-0.3.1.zip",
            "sha256": "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
            "notes": "自托管镜像发布"
        }}"#
    );
    let outcome = parse_release_response(&raw, "0.3.0").unwrap();
    match outcome {
        UpdateCheckOutcome::Available(info) => {
            assert_eq!(info.version, "0.3.1");
            assert_eq!(info.download_url, format!("{base}/voocat-0.3.1.zip"));
            assert!(info.inline_sha256.is_some());
        }
        other => panic!("expected Available, got {other:?}"),
    }
}

#[test]
fn parse_releases_array_skips_drafts_and_handles_prerelease_fallback() {
    let base = format!("{}://{}", "http", "127.0.0.1:8080");
    let latest_api = format!(
        "{}://{GITHUB_API_HOST}/repos/{DEFAULT_GITHUB_OWNER}/{DEFAULT_GITHUB_REPO}/releases/latest",
        "https"
    );
    let expected_list = format!(
        "{}://{GITHUB_API_HOST}/repos/{DEFAULT_GITHUB_OWNER}/{DEFAULT_GITHUB_REPO}/releases?per_page=10",
        "https"
    );
    assert_eq!(
        releases_list_fallback_url(&latest_api).as_deref(),
        Some(expected_list.as_str())
    );
    assert_eq!(
        releases_list_fallback_url(&format!("{base}/latest.json")),
        None
    );

    let list_json = format!(
        r#"[
            {{ "draft": true, "tag_name": "v9.9.9", "assets": [] }},
            {{
                "draft": false,
                "tag_name": "v0.1.0-beta.2",
                "body": "测试预发布",
                "assets": [
                    {{ "name": "voocat-windows.zip", "browser_download_url": "{base}/beta2.zip" }}
                ]
            }}
        ]"#
    );
    // 当前 0.1.0-beta.1 可检测到 beta.2
    match parse_release_response(&list_json, "0.1.0-beta.1").unwrap() {
        UpdateCheckOutcome::Available(info) => assert_eq!(info.version, "0.1.0-beta.2"),
        other => panic!("expected Available, got {other:?}"),
    }
    // 当前 0.1.0 高于 0.1.0-beta.2，返回已是最新
    match parse_release_response(&list_json, "0.1.0").unwrap() {
        UpdateCheckOutcome::UpToDate { latest_version, .. } => {
            assert_eq!(latest_version, "0.1.0-beta.2");
        }
        other => panic!("expected UpToDate, got {other:?}"),
    }
    // 空列表（尚无任何 Release）返回已是最新
    match parse_release_response("[]", "0.1.0").unwrap() {
        UpdateCheckOutcome::UpToDate {
            current_version,
            latest_version,
        } => {
            assert_eq!(current_version, "0.1.0");
            assert_eq!(latest_version, "0.1.0");
        }
        other => panic!("expected UpToDate, got {other:?}"),
    }
}

#[test]
fn sha256_matches_nist_vectors() {
    assert_eq!(
        sha256::sha256_hex(b""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(
        sha256::sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
}

#[test]
fn zip_extractor_reads_deflated_voocat_exe() {
    use flate2::{Compression, write::DeflateEncoder};
    use std::io::Write as _;

    let fake_exe = b"MZ\x90\x00voocat-test-binary-payload-0123456789".to_vec();
    let mut enc = DeflateEncoder::new(Vec::new(), Compression::default());
    enc.write_all(&fake_exe).unwrap();
    let deflated = enc.finish().unwrap();

    let name = b"voocat-0.2.0-windows-x86_64/voocat.exe";
    let mut zip = Vec::new();
    zip.extend_from_slice(&[0x50, 0x4b, 0x03, 0x04]);
    zip.extend_from_slice(&20u16.to_le_bytes());
    zip.extend_from_slice(&0u16.to_le_bytes());
    zip.extend_from_slice(&8u16.to_le_bytes());
    zip.extend_from_slice(&0u16.to_le_bytes());
    zip.extend_from_slice(&0u16.to_le_bytes());
    zip.extend_from_slice(&0u32.to_le_bytes());
    zip.extend_from_slice(&(deflated.len() as u32).to_le_bytes());
    zip.extend_from_slice(&(fake_exe.len() as u32).to_le_bytes());
    zip.extend_from_slice(&(name.len() as u16).to_le_bytes());
    zip.extend_from_slice(&0u16.to_le_bytes());
    zip.extend_from_slice(name);
    zip.extend_from_slice(&deflated);

    let cd_offset = zip.len() as u32;
    zip.extend_from_slice(&[0x50, 0x4b, 0x01, 0x02]);
    zip.extend_from_slice(&20u16.to_le_bytes());
    zip.extend_from_slice(&20u16.to_le_bytes());
    zip.extend_from_slice(&0u16.to_le_bytes());
    zip.extend_from_slice(&8u16.to_le_bytes());
    zip.extend_from_slice(&0u16.to_le_bytes());
    zip.extend_from_slice(&0u16.to_le_bytes());
    zip.extend_from_slice(&0u32.to_le_bytes());
    zip.extend_from_slice(&(deflated.len() as u32).to_le_bytes());
    zip.extend_from_slice(&(fake_exe.len() as u32).to_le_bytes());
    zip.extend_from_slice(&(name.len() as u16).to_le_bytes());
    zip.extend_from_slice(&0u16.to_le_bytes());
    zip.extend_from_slice(&0u16.to_le_bytes());
    zip.extend_from_slice(&0u16.to_le_bytes());
    zip.extend_from_slice(&0u16.to_le_bytes());
    zip.extend_from_slice(&0u32.to_le_bytes());
    zip.extend_from_slice(&0u32.to_le_bytes());
    zip.extend_from_slice(name);
    let cd_size = (zip.len() as u32) - cd_offset;

    zip.extend_from_slice(&[0x50, 0x4b, 0x05, 0x06]);
    zip.extend_from_slice(&0u16.to_le_bytes());
    zip.extend_from_slice(&0u16.to_le_bytes());
    zip.extend_from_slice(&1u16.to_le_bytes());
    zip.extend_from_slice(&1u16.to_le_bytes());
    zip.extend_from_slice(&cd_size.to_le_bytes());
    zip.extend_from_slice(&cd_offset.to_le_bytes());
    zip.extend_from_slice(&0u16.to_le_bytes());

    let extracted = zip_extract::extract_voocat_exe(&zip).unwrap();
    assert_eq!(extracted, fake_exe);
}

#[test]
fn semver_prerelease_numeric_and_extra_segment_edge_cases() {
    // SemVer 2.0.0 §11.4：预发布数字段按数值比较（beta.10 > beta.2）
    assert!(is_newer_version("0.1.0-beta.2", "0.1.0-beta.10"));
    assert!(!is_newer_version("0.1.0-beta.10", "0.1.0-beta.2"));
    assert!(is_newer_version("1.0.0-alpha", "1.0.0-alpha.1"));
    assert!(is_newer_version("1.0.0-alpha.1", "1.0.0-alpha.beta"));
    assert!(is_newer_version("1.0.0-1", "1.0.0-alpha"));
    assert!(!is_newer_version("1.0.0-alpha", "1.0.0-1"));
    // 非法多段版本号应被拒绝（返回 false，不误报可更新）
    assert!(!is_newer_version("0.1.0", "0.2.0.1"));
    assert!(!is_newer_version("0.1.0", "0.2.0.foo"));
    assert!(!is_newer_version("0.1.0.extra", "0.2.0"));
}

#[test]
fn release_response_and_installer_reject_invalid_url_schemes() {
    let bad_dl = r#"{
        "version": "9.9.9",
        "download_url": "file:///etc/passwd",
        "notes": "bad scheme"
    }"#;
    assert!(parse_release_response(bad_dl, "0.1.0").is_err());

    let base = format!("{}://{}", "http", "127.0.0.1:8080");
    let bad_sha = format!(
        r#"{{
            "version": "9.9.9",
            "download_url": "{base}/voocat.zip",
            "sha256_url": "ftp://127.0.0.1/voocat.sha256"
        }}"#
    );
    assert!(parse_release_response(&bad_sha, "0.1.0").is_err());

    let bad_page = format!(
        r#"{{
            "version": "9.9.9",
            "download_url": "{base}/voocat.zip",
            "page_url": "javascript:alert(1)"
        }}"#
    );
    match parse_release_response(&bad_page, "0.1.0").unwrap() {
        UpdateCheckOutcome::Available(info) => assert!(info.page_url.is_none()),
        other => panic!("expected Available, got {other:?}"),
    }

    assert!(install::download_and_verify_exe("file:///tmp/x.exe", None, None).is_err());
    assert!(!is_valid_http_url("https://example.com/a b"));
    assert!(!is_valid_http_url("https://example.com/a\nb"));
}

#[test]
fn sanitize_version_and_size_limit_and_zip_path_safety() {
    assert_eq!(
        install::sanitize_version_for_filename("0.2.0-rc.1"),
        "0.2.0-rc.1"
    );
    assert_eq!(
        install::sanitize_version_for_filename("../../evil"),
        "latest"
    );
    assert_eq!(install::sanitize_version_for_filename("0.2..0"), "latest");
    assert_eq!(install::sanitize_version_for_filename("///"), "latest");

    assert_eq!(install::format_size_limit(64 * 1024), "64 KB");
    assert_eq!(install::format_size_limit(128 * 1024 * 1024), "128 MB");

    assert!(zip_extract::is_target_exe_entry("voocat.exe"));
    assert!(zip_extract::is_target_exe_entry("voocat-0.2.0/voocat.exe"));
    assert!(!zip_extract::is_target_exe_entry("../voocat.exe"));
    assert!(!zip_extract::is_target_exe_entry("/voocat.exe"));
    assert!(!zip_extract::is_target_exe_entry("\\voocat.exe"));
    assert!(!zip_extract::is_target_exe_entry("C:voocat.exe"));
    assert!(!zip_extract::is_target_exe_entry("dir/voo\0cat.exe"));
}

#[test]
fn build_update_candidates_prefers_mirror_with_github_fallback() {
    let gh_api = format!(
        "{}://{GITHUB_API_HOST}/repos/{DEFAULT_GITHUB_OWNER}/{DEFAULT_GITHUB_REPO}/releases/latest",
        "https"
    );
    let mirror = format!("{}://{}/voocat/latest.json", "http", "127.0.0.1:9090");
    let custom = format!("{}://{}/custom.json", "http", "127.0.0.1:8080");

    assert_eq!(
        build_update_candidates("", Some(&mirror)).unwrap(),
        vec![mirror.clone(), gh_api.clone()]
    );
    assert_eq!(
        build_update_candidates("", None).unwrap(),
        vec![gh_api.clone()]
    );
    assert_eq!(
        build_update_candidates("", Some(&github_default_update_url())).unwrap(),
        vec![gh_api]
    );
    assert_eq!(
        build_update_candidates(&custom, Some(&mirror)).unwrap(),
        vec![custom]
    );
}

#[test]
fn format_download_progress_reports_size_percent_and_speed() {
    let known = install::format_download_progress(
        2 * 1024 * 1024,
        Some(4 * 1024 * 1024),
        Duration::from_secs(2),
    );
    assert!(known.contains("2.00 / 4.00 MB"), "{known}");
    assert!(known.contains("50%"), "{known}");
    assert!(known.contains("1.0 MB/s"), "{known}");

    let unknown = install::format_download_progress(512 * 1024, None, Duration::from_secs(2));
    assert!(unknown.contains("0.50 MB"), "{unknown}");
    assert!(unknown.contains("256 KB/s"), "{unknown}");

    let init = install::format_download_progress(0, Some(5 * 1024 * 1024), Duration::ZERO);
    assert!(init.contains("0%"), "{init}");
    assert!(init.contains("计算中"), "{init}");
}
