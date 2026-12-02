use std::sync::mpsc;

use serde::Deserialize;

pub const GITHUB_LATEST_RELEASE_API_HOST: &str = "api.github.com";
pub const GITHUB_LATEST_RELEASE_API_PATH: &str = "/repos/kodokbakar/Soundboard/releases/latest";
pub const GITHUB_LATEST_RELEASE_API_URL: &str =
    "https://api.github.com/repos/kodokbakar/Soundboard/releases/latest";
pub const ALLOWED_RELEASE_URL_PREFIX: &str = "https://github.com/kodokbakar/Soundboard/";
pub const MAX_RESPONSE_BYTES: usize = 256 * 1024;
pub const MAX_RELEASE_NOTES_CHARS: usize = 4096;
pub const HTTP_TIMEOUT_MS: i32 = 5_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateInfo {
    pub version: String,
    pub tag_name: String,
    pub html_url: String,
    pub release_notes: Option<String>,
}

pub type UpdateCheckResult = Result<Option<UpdateInfo>, String>;

#[derive(Debug, Deserialize)]
struct GitHubReleasePayload {
    #[serde(default)]
    tag_name: String,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
}

pub fn parse_semver(tag: &str) -> Option<(u64, u64, u64)> {
    let trimmed = tag.trim();
    let without_v = trimmed
        .strip_prefix('v')
        .or_else(|| trimmed.strip_prefix('V'))
        .unwrap_or(trimmed);
    let mut parts = without_v.split('.');
    let major_str = parts.next()?;
    let minor_str = parts.next()?;
    let patch_str = parts.next()?;
    if parts.next().is_some() {
        return None;
    }
    if major_str.is_empty()
        || minor_str.is_empty()
        || patch_str.is_empty()
        || !major_str.bytes().all(|b| b.is_ascii_digit())
        || !minor_str.bytes().all(|b| b.is_ascii_digit())
        || !patch_str.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let major = major_str.parse::<u64>().ok()?;
    let minor = minor_str.parse::<u64>().ok()?;
    let patch = patch_str.parse::<u64>().ok()?;
    Some((major, minor, patch))
}

pub fn is_newer_version(latest: &str, current: &str) -> bool {
    match (parse_semver(latest), parse_semver(current)) {
        (Some(l), Some(c)) => l > c,
        _ => false,
    }
}

pub fn is_valid_release_url(url: &str) -> bool {
    if url.is_empty()
        || url.chars().any(|c| {
            c.is_whitespace() || c.is_control() || matches!(c, '\\' | '"' | '\'' | '<' | '>')
        })
    {
        return false;
    }
    url.strip_prefix(ALLOWED_RELEASE_URL_PREFIX)
        .is_some_and(|suffix| !suffix.is_empty())
}

pub fn open_release_url(url: &str) -> Result<(), String> {
    if !is_valid_release_url(url) {
        return Err(format!("Refused to open untrusted release URL: {url}"));
    }

    #[cfg(target_os = "windows")]
    {
        use windows::Win32::UI::Shell::ShellExecuteW;
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
        use windows::core::{PCWSTR, w};

        let wide: Vec<u16> = url.encode_utf16().chain(std::iter::once(0)).collect();
        // SAFETY: `wide` is null-terminated UTF-16 and outlives the `ShellExecuteW` call.
        let res = unsafe {
            ShellExecuteW(
                None,
                w!("open"),
                PCWSTR(wide.as_ptr()),
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            )
        };
        if (res.0 as isize) <= 32 {
            return Err(format!(
                "Failed to open release URL in browser (ShellExecuteW code {}).",
                res.0 as isize
            ));
        }
        Ok(())
    }

    #[cfg(target_os = "macos")]
    {
        let status = std::process::Command::new("open")
            .arg(url)
            .status()
            .map_err(|e| format!("Failed to launch browser via open: {e}"))?;
        if !status.success() {
            return Err(format!("open exited with status {status}"));
        }
        Ok(())
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let status = std::process::Command::new("xdg-open")
            .arg(url)
            .status()
            .map_err(|e| format!("Failed to launch browser via xdg-open: {e}"))?;
        if !status.success() {
            return Err(format!("xdg-open exited with status {status}"));
        }
        Ok(())
    }
}

fn truncate_release_notes(raw: Option<String>) -> Option<String> {
    let trimmed = raw?.trim().to_string();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.chars().count() <= MAX_RELEASE_NOTES_CHARS {
        return Some(trimmed);
    }
    let byte_idx = trimmed
        .char_indices()
        .nth(MAX_RELEASE_NOTES_CHARS)
        .map(|(idx, _)| idx)
        .unwrap_or(trimmed.len());
    let truncated = trimmed[..byte_idx].trim_end();
    Some(format!("{truncated}..."))
}

pub fn parse_github_release_json(body: &str, current_version: &str) -> UpdateCheckResult {
    let payload: GitHubReleasePayload = serde_json::from_str(body)
        .map_err(|e| format!("Failed to parse GitHub release JSON: {e}"))?;

    if payload.draft || payload.prerelease {
        return Ok(None);
    }

    let tag_name = payload.tag_name.trim().to_string();
    let Some((major, minor, patch)) = parse_semver(&tag_name) else {
        return Ok(None);
    };

    if !is_newer_version(&tag_name, current_version) {
        return Ok(None);
    }

    let html_url = payload.html_url.trim().to_string();
    if !is_valid_release_url(&html_url) {
        return Err(format!(
            "Invalid release URL in GitHub response: {html_url}"
        ));
    }

    Ok(Some(UpdateInfo {
        version: format!("{major}.{minor}.{patch}"),
        tag_name,
        html_url,
        release_notes: truncate_release_notes(payload.body),
    }))
}

#[cfg(target_os = "windows")]
pub fn fetch_latest_release_json() -> Result<String, String> {
    use std::ffi::c_void;
    use windows::Win32::Networking::WinHttp::{
        WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE, WINHTTP_QUERY_FLAG_NUMBER,
        WINHTTP_QUERY_STATUS_CODE, WinHttpCloseHandle, WinHttpConnect, WinHttpOpen,
        WinHttpOpenRequest, WinHttpQueryDataAvailable, WinHttpQueryHeaders, WinHttpReadData,
        WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetTimeouts,
    };
    use windows::core::{PCWSTR, w};

    struct WinHttpHandle(*mut c_void);

    impl Drop for WinHttpHandle {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: `self.0` is a valid non-null HINTERNET handle owned by this wrapper.
                let _ = unsafe { WinHttpCloseHandle(self.0) };
            }
        }
    }

    let user_agent_str = format!("soundboard-kb/{}", env!("CARGO_PKG_VERSION"));
    let user_agent_wide: Vec<u16> = user_agent_str
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let host_wide: Vec<u16> = GITHUB_LATEST_RELEASE_API_HOST
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let path_wide: Vec<u16> = GITHUB_LATEST_RELEASE_API_PATH
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();

    // SAFETY: Null-terminated UTF-16 strings outlive the WinHTTP calls, and every non-null handle
    // is wrapped in `WinHttpHandle` for RAII cleanup.
    unsafe {
        let session_raw = WinHttpOpen(
            PCWSTR(user_agent_wide.as_ptr()),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        );
        if session_raw.is_null() {
            return Err("WinHttpOpen failed".to_string());
        }
        let session = WinHttpHandle(session_raw);

        WinHttpSetTimeouts(
            session.0,
            HTTP_TIMEOUT_MS,
            HTTP_TIMEOUT_MS,
            HTTP_TIMEOUT_MS,
            HTTP_TIMEOUT_MS,
        )
        .map_err(|e| format!("WinHttpSetTimeouts failed: {e}"))?;

        let connect_raw = WinHttpConnect(session.0, PCWSTR(host_wide.as_ptr()), 443, 0);
        if connect_raw.is_null() {
            return Err("WinHttpConnect failed".to_string());
        }
        let connect = WinHttpHandle(connect_raw);

        let request_raw = WinHttpOpenRequest(
            connect.0,
            w!("GET"),
            PCWSTR(path_wide.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        );
        if request_raw.is_null() {
            return Err("WinHttpOpenRequest failed".to_string());
        }
        let request = WinHttpHandle(request_raw);

        let headers_str =
            format!("Accept: application/vnd.github+json\r\nUser-Agent: {user_agent_str}\r\n");
        let headers_wide: Vec<u16> = headers_str
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();

        WinHttpSendRequest(
            request.0,
            Some(&headers_wide[..headers_wide.len() - 1]),
            None,
            0,
            0,
            0,
        )
        .map_err(|e| format!("WinHttpSendRequest failed: {e}"))?;

        WinHttpReceiveResponse(request.0, std::ptr::null_mut())
            .map_err(|e| format!("WinHttpReceiveResponse failed: {e}"))?;

        let mut status_code: u32 = 0;
        let mut status_size: u32 = std::mem::size_of::<u32>() as u32;
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&raw mut status_code).cast()),
            &raw mut status_size,
            std::ptr::null_mut(),
        )
        .map_err(|e| format!("WinHttpQueryHeaders failed: {e}"))?;

        if status_code != 200 {
            return Err(format!("GitHub API returned HTTP {status_code}"));
        }

        let mut body = Vec::new();
        loop {
            let mut available: u32 = 0;
            WinHttpQueryDataAvailable(request.0, &raw mut available)
                .map_err(|e| format!("WinHttpQueryDataAvailable failed: {e}"))?;
            if available == 0 {
                break;
            }
            let remaining = MAX_RESPONSE_BYTES.saturating_sub(body.len());
            if remaining == 0 {
                return Err("GitHub release response exceeded size limit".to_string());
            }
            let to_read = (available as usize).min(remaining);
            let mut chunk = vec![0u8; to_read];
            let mut read_bytes: u32 = 0;
            WinHttpReadData(
                request.0,
                chunk.as_mut_ptr().cast(),
                to_read as u32,
                &raw mut read_bytes,
            )
            .map_err(|e| format!("WinHttpReadData failed: {e}"))?;
            if read_bytes == 0 {
                break;
            }
            body.extend_from_slice(&chunk[..read_bytes as usize]);
        }

        String::from_utf8(body).map_err(|e| format!("GitHub release response was not UTF-8: {e}"))
    }
}

#[cfg(not(target_os = "windows"))]
pub fn fetch_latest_release_json() -> Result<String, String> {
    let output = std::process::Command::new("curl")
        .args([
            "-fsSL",
            "--max-time",
            "5",
            "--max-filesize",
            "262144",
            "-H",
            "Accept: application/vnd.github+json",
            "-A",
            concat!("soundboard-kb/", env!("CARGO_PKG_VERSION")),
            GITHUB_LATEST_RELEASE_API_URL,
        ])
        .output()
        .map_err(|e| format!("Failed to run curl: {e}"))?;

    if !output.status.success() {
        return Err(format!("curl failed with status {}", output.status));
    }
    if output.stdout.len() > MAX_RESPONSE_BYTES {
        return Err("GitHub release response exceeded size limit".to_string());
    }
    String::from_utf8(output.stdout)
        .map_err(|e| format!("GitHub release response was not UTF-8: {e}"))
}

pub fn spawn_update_check_with<Fetch, Wake>(
    current_version: String,
    fetcher: Fetch,
    wake: Wake,
) -> mpsc::Receiver<UpdateCheckResult>
where
    Fetch: FnOnce() -> Result<String, String> + Send + 'static,
    Wake: FnOnce() + Send + 'static,
{
    let (tx, rx) = mpsc::channel();
    let _ = std::thread::Builder::new()
        .name("soundboard-updater".to_string())
        .spawn(move || {
            let result =
                fetcher().and_then(|json| parse_github_release_json(&json, &current_version));
            let _ = tx.send(result);
            wake();
        });
    rx
}

pub fn spawn_update_check<Wake>(
    current_version: String,
    wake: Wake,
) -> mpsc::Receiver<UpdateCheckResult>
where
    Wake: FnOnce() + Send + 'static,
{
    spawn_update_check_with(current_version, fetch_latest_release_json, wake)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };

    #[test]
    fn parse_semver_accepts_valid_and_rejects_invalid() {
        assert_eq!(parse_semver("1.0.3"), Some((1, 0, 3)));
        assert_eq!(parse_semver("v1.0.3"), Some((1, 0, 3)));
        assert_eq!(parse_semver(" V2.10.0 "), Some((2, 10, 0)));

        assert_eq!(parse_semver(""), None);
        assert_eq!(parse_semver("1.0"), None);
        assert_eq!(parse_semver("1.0.3.4"), None);
        assert_eq!(parse_semver("v1.0.3-beta.1"), None);
        assert_eq!(parse_semver("1.a.3"), None);
        assert_eq!(parse_semver("vv1.0.3"), None);
    }

    #[test]
    fn is_newer_version_compares_semver_triples() {
        assert!(is_newer_version("v1.0.4", "1.0.3"));
        assert!(is_newer_version("1.1.0", "1.0.9"));
        assert!(is_newer_version("2.0.0", "1.99.99"));
        assert!(!is_newer_version("v1.0.3", "1.0.3"));
        assert!(!is_newer_version("1.0.2", "1.0.3"));
        assert!(!is_newer_version("invalid", "1.0.3"));
    }

    #[test]
    fn is_valid_release_url_enforces_prefix_and_safe_chars() {
        assert!(is_valid_release_url(
            "https://github.com/kodokbakar/Soundboard/releases/tag/v1.0.4"
        ));
        assert!(!is_valid_release_url(""));
        assert!(!is_valid_release_url(ALLOWED_RELEASE_URL_PREFIX));
        assert!(!is_valid_release_url(
            "https://evil.example/kodokbakar/Soundboard/releases/tag/v1.0.4"
        ));
        assert!(!is_valid_release_url(
            "https://github.com/kodokbakar/Soundboard/releases/tag/v1.0.4?q=a b"
        ));
        assert!(!is_valid_release_url(
            "https://github.com/kodokbakar/Soundboard/releases/tag/v1.0.4\"foo"
        ));
        assert!(!is_valid_release_url(
            "https://github.com/kodokbakar/Soundboard/releases/tag/v1.0.4\\bar"
        ));
        assert!(!is_valid_release_url(
            "https://github.com/kodokbakar/Soundboard/releases/tag/v1.0.4<script>"
        ));
    }

    #[test]
    fn open_release_url_rejects_untrusted_url() {
        let err = open_release_url("https://example.com/releases/v1.0.4").unwrap_err();
        assert!(err.contains("Refused to open untrusted release URL"));
    }

    #[test]
    fn parse_github_release_json_handles_valid_equal_draft_prerelease_and_truncation() {
        let valid_json = r#"{
            "tag_name": "v1.0.4",
            "html_url": "https://github.com/kodokbakar/Soundboard/releases/tag/v1.0.4",
            "body": "  Fixed audio glitch  ",
            "draft": false,
            "prerelease": false
        }"#;
        let info = parse_github_release_json(valid_json, "1.0.3")
            .unwrap()
            .expect("should report newer release");
        assert_eq!(info.version, "1.0.4");
        assert_eq!(info.tag_name, "v1.0.4");
        assert_eq!(
            info.html_url,
            "https://github.com/kodokbakar/Soundboard/releases/tag/v1.0.4"
        );
        assert_eq!(info.release_notes.as_deref(), Some("Fixed audio glitch"));

        // Equal or older returns Ok(None)
        assert_eq!(parse_github_release_json(valid_json, "1.0.4"), Ok(None));
        assert_eq!(parse_github_release_json(valid_json, "1.1.0"), Ok(None));

        // Draft and prerelease return Ok(None)
        let draft_json = r#"{
            "tag_name": "v1.0.4",
            "html_url": "https://github.com/kodokbakar/Soundboard/releases/tag/v1.0.4",
            "draft": true,
            "prerelease": false
        }"#;
        assert_eq!(parse_github_release_json(draft_json, "1.0.3"), Ok(None));

        let pre_json = r#"{
            "tag_name": "v1.0.4",
            "html_url": "https://github.com/kodokbakar/Soundboard/releases/tag/v1.0.4",
            "draft": false,
            "prerelease": true
        }"#;
        assert_eq!(parse_github_release_json(pre_json, "1.0.3"), Ok(None));

        // Invalid URL returns Err
        let bad_url_json = r#"{
            "tag_name": "v1.0.4",
            "html_url": "https://evil.example/v1.0.4",
            "draft": false,
            "prerelease": false
        }"#;
        assert!(parse_github_release_json(bad_url_json, "1.0.3").is_err());

        // UTF-8 multi-byte truncation on char boundary
        let long_notes: String = "é".repeat(MAX_RELEASE_NOTES_CHARS + 50);
        let long_json = serde_json::json!({
            "tag_name": "v1.0.4",
            "html_url": "https://github.com/kodokbakar/Soundboard/releases/tag/v1.0.4",
            "body": long_notes,
            "draft": false,
            "prerelease": false
        })
        .to_string();
        let truncated = parse_github_release_json(&long_json, "1.0.3")
            .unwrap()
            .unwrap()
            .release_notes
            .unwrap();
        assert!(truncated.ends_with("..."));
        assert_eq!(truncated.chars().count(), MAX_RELEASE_NOTES_CHARS + 3);
    }

    #[test]
    fn spawn_update_check_with_wakes_on_success_and_error() {
        let woke_ok = Arc::new(AtomicBool::new(false));
        let woke_ok_clone = Arc::clone(&woke_ok);
        let rx_ok = spawn_update_check_with(
            "1.0.3".to_string(),
            || {
                Ok(r#"{
                    "tag_name": "v1.0.5",
                    "html_url": "https://github.com/kodokbakar/Soundboard/releases/tag/v1.0.5",
                    "draft": false,
                    "prerelease": false
                }"#
                .to_string())
            },
            move || woke_ok_clone.store(true, Ordering::SeqCst),
        );
        let res_ok = rx_ok.recv().expect("channel result");
        assert!(res_ok.unwrap().is_some());
        // Wait briefly for wake() right after tx.send()
        for _ in 0..50 {
            if woke_ok.load(Ordering::SeqCst) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert!(woke_ok.load(Ordering::SeqCst));

        let woke_err = Arc::new(AtomicBool::new(false));
        let woke_err_clone = Arc::clone(&woke_err);
        let rx_err = spawn_update_check_with(
            "1.0.3".to_string(),
            || Err("offline".to_string()),
            move || woke_err_clone.store(true, Ordering::SeqCst),
        );
        let res_err = rx_err.recv().expect("channel err result");
        assert!(res_err.is_err());
        for _ in 0..50 {
            if woke_err.load(Ordering::SeqCst) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert!(woke_err.load(Ordering::SeqCst));
    }
}
