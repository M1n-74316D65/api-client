use crate::types::{FileEntry, HttpMethod, SavedAuth, SavedRequest};
use anyhow::{Context, Result, bail};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

const MAX_SCAN_DEPTH: usize = 5;

/// Write `content` to a sibling temp file and atomically rename it into `path`.
pub fn atomic_write(path: &Path, content: &[u8]) -> Result<()> {
    static NEXT_TMP_ID: AtomicU64 = AtomicU64::new(1);

    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent)
        .with_context(|| format!("Failed to create folder {}", parent.display()))?;

    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("request.json");
    let seq = NEXT_TMP_ID.fetch_add(1, Ordering::Relaxed);
    let tmp_path = path.with_file_name(format!(".{file_name}.{}.{seq}.tmp", std::process::id()));

    if let Err(err) = std::fs::write(&tmp_path, content) {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(err).with_context(|| format!("Failed to write {}", tmp_path.display()));
    }

    if let Err(err) = std::fs::rename(&tmp_path, path) {
        let _ = std::fs::remove_file(&tmp_path);
        return Err(err).with_context(|| format!("Failed to replace {}", path.display()));
    }

    Ok(())
}

/// Recursively scan a workspace folder for valid saved `.json` request files.
pub fn scan_folder(folder: &Path) -> Vec<FileEntry> {
    let mut saved_requests = Vec::new();
    scan_dir_recursive(folder, folder, 0, &mut saved_requests);

    saved_requests.sort_by(|a, b| {
        a.relative_dir
            .as_deref()
            .unwrap_or("")
            .cmp(b.relative_dir.as_deref().unwrap_or(""))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            .then_with(|| a.path.cmp(&b.path))
    });
    saved_requests
}

fn scan_dir_recursive(root: &Path, dir: &Path, depth: usize, out: &mut Vec<FileEntry>) {
    if depth > MAX_SCAN_DEPTH {
        return;
    }

    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };

    for entry in entries.flatten() {
        let path = entry.path();
        let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if path.is_dir() {
            if file_name.starts_with('.') || file_name == "node_modules" || file_name == "target" {
                continue;
            }
            scan_dir_recursive(root, &path, depth + 1, out);
            continue;
        }
        if !path.is_file() {
            continue;
        }

        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        if !ext.eq_ignore_ascii_case("json") {
            continue;
        }

        let Ok(req) = load_saved_request(&path) else {
            continue;
        };

        let fallback_name = path
            .file_stem()
            .and_then(|n| n.to_str())
            .unwrap_or("Untitled")
            .to_string();
        let name = if req.name.trim().is_empty() {
            fallback_name
        } else {
            req.name
        };
        let method = Some(HttpMethod::from_str_lossy(&req.method));
        let relative_dir = dir
            .strip_prefix(root)
            .ok()
            .filter(|p| !p.as_os_str().is_empty())
            .map(|p| p.to_string_lossy().replace('\\', "/"));

        out.push(FileEntry {
            name,
            path,
            method,
            relative_dir,
        });
    }
}

/// Load a saved request from disk.
pub fn load_saved_request(path: &Path) -> Result<SavedRequest> {
    let content = std::fs::read_to_string(path)
        .with_context(|| format!("Failed to read request file {}", path.display()))?;
    let request = serde_json::from_str::<SavedRequest>(&content)
        .with_context(|| format!("Failed to parse request JSON {}", path.display()))?;
    Ok(request)
}

/// Load `KEY=VALUE` pairs from `<folder>/.env` if present.
pub fn load_dotenv_file(folder: &Path) -> BTreeMap<String, String> {
    let mut vars = BTreeMap::new();
    let Ok(content) = std::fs::read_to_string(folder.join(".env")) else {
        return vars;
    };

    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line = line.strip_prefix("export ").unwrap_or(line).trim();
        let Some((raw_key, raw_value)) = line.split_once('=') else {
            continue;
        };
        let key = raw_key.trim();
        if key.is_empty() {
            continue;
        }
        let mut value = raw_value.trim().to_string();
        if value.len() >= 2
            && ((value.starts_with('"') && value.ends_with('"'))
                || (value.starts_with('\'') && value.ends_with('\'')))
        {
            value = value[1..value.len() - 1].to_string();
        }
        vars.insert(key.to_string(), value);
    }

    vars
}

/// Replace `{{VAR}}` placeholders in `input` using `vars`, leaving unknown keys intact.
pub fn interpolate_env_vars(input: &str, vars: &BTreeMap<String, String>) -> String {
    if vars.is_empty() || !input.contains("{{") {
        return input.to_string();
    }

    let mut out = String::with_capacity(input.len());
    let mut rest = input;

    while let Some(start) = rest.find("{{") {
        out.push_str(&rest[..start]);
        let after_open = &rest[start + 2..];
        if let Some(end) = after_open.find("}}") {
            let key = after_open[..end].trim();
            if let Some(val) = vars.get(key) {
                out.push_str(val);
            } else {
                out.push_str("{{");
                out.push_str(&after_open[..end]);
                out.push_str("}}");
            }
            rest = &after_open[end + 2..];
        } else {
            out.push_str(&rest[start..]);
            return out;
        }
    }

    out.push_str(rest);
    out
}

/// Convert an arbitrary request name into a safe filename stem.
pub fn safe_file_stem(name: &str) -> String {
    let mut stem = String::with_capacity(name.len());
    let mut last_dash = false;
    for ch in name.trim().chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            stem.push(ch);
            last_dash = false;
        } else if !last_dash && !stem.is_empty() {
            stem.push('-');
            last_dash = true;
        }
    }
    let trimmed = stem.trim_matches('-').to_string();
    if trimmed.is_empty() {
        "request".to_string()
    } else {
        trimmed
    }
}

/// Save a request to disk atomically, overwriting `existing_path` when provided
/// or creating a unique file.
pub fn save_request_file(
    folder: &Path,
    existing_path: Option<&Path>,
    request: &SavedRequest,
) -> Result<PathBuf> {
    std::fs::create_dir_all(folder)
        .with_context(|| format!("Failed to create folder {}", folder.display()))?;

    let target_path = if let Some(path) = existing_path {
        path.to_path_buf()
    } else {
        let stem = safe_file_stem(&request.name);
        let mut candidate = folder.join(format!("{stem}.json"));
        let mut suffix = 2usize;
        while candidate.exists() {
            candidate = folder.join(format!("{stem}-{suffix}.json"));
            suffix += 1;
        }
        candidate
    };

    let json = serde_json::to_string_pretty(request).context("Failed to serialize request")?;
    atomic_write(&target_path, json.as_bytes())?;
    Ok(target_path)
}

/// Rename a request file on disk and update its `name` field inside the JSON payload.
pub fn rename_request_file(old_path: &Path, new_name: &str) -> Result<PathBuf> {
    let trimmed_name = new_name.trim();
    if trimmed_name.is_empty() {
        bail!("Request name cannot be empty");
    }

    let parent = old_path
        .parent()
        .context("Request file has no parent folder")?;
    let stem = safe_file_stem(trimmed_name);
    let new_path = parent.join(format!("{stem}.json"));

    if new_path != old_path && new_path.exists() {
        bail!("A request file named \"{stem}.json\" already exists");
    }

    let updated_json = match load_saved_request(old_path) {
        Ok(mut req) => {
            req.name = trimmed_name.to_string();
            Some(serde_json::to_string_pretty(&req)?)
        }
        Err(_) => None,
    };

    if new_path != old_path {
        std::fs::rename(old_path, &new_path)
            .with_context(|| format!("Failed to rename {}", old_path.display()))?;
    }

    if let Some(json) = updated_json {
        atomic_write(&new_path, json.as_bytes())?;
    }

    Ok(new_path)
}

/// Delete a saved request file at `path`.
pub fn delete_request_file(path: &Path) -> Result<()> {
    std::fs::remove_file(path).with_context(|| format!("Failed to delete {}", path.display()))?;
    Ok(())
}

/// UTF-8 byte-safe percent-encoding for query parameters.
pub fn percent_encode(input: &str) -> String {
    let mut encoded = String::with_capacity(input.len());
    for byte in input.as_bytes() {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                encoded.push(*byte as char);
            }
            b' ' => encoded.push('+'),
            _ => encoded.push_str(&format!("%{:02X}", byte)),
        }
    }
    encoded
}

/// Append enabled query parameters to a base URL while preserving any `#fragment`.
pub fn build_url_with_params(base_url: &str, params: &[(String, String)]) -> String {
    let trimmed = base_url.trim();
    if trimmed.is_empty() || params.is_empty() {
        return trimmed.to_string();
    }

    let query = params
        .iter()
        .filter(|(k, _)| !k.trim().is_empty())
        .map(|(k, v)| format!("{}={}", percent_encode(k), percent_encode(v)))
        .collect::<Vec<_>>()
        .join("&");

    if query.is_empty() {
        return trimmed.to_string();
    }

    let (without_fragment, fragment) = match trimmed.split_once('#') {
        Some((base, frag)) => (base, Some(frag)),
        None => (trimmed, None),
    };

    let joined = if without_fragment.contains('?') {
        if without_fragment.ends_with('?') || without_fragment.ends_with('&') {
            format!("{without_fragment}{query}")
        } else {
            format!("{without_fragment}&{query}")
        }
    } else {
        format!("{without_fragment}?{query}")
    };

    match fragment {
        Some(frag) => format!("{joined}#{frag}"),
        None => joined,
    }
}

/// Standard RFC 4648 base64 encoder (used for HTTP Basic auth headers).
pub fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;

        out.push(TABLE[((n >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((n >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(n & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

/// Apply configured authentication headers unless explicitly overridden by user headers.
pub fn apply_auth_headers(auth: &SavedAuth, headers: &mut Vec<(String, String)>) {
    let has_header = |name: &str| {
        headers
            .iter()
            .any(|(k, _)| k.trim().eq_ignore_ascii_case(name))
    };

    match auth {
        SavedAuth::None => {}
        SavedAuth::Bearer { token } => {
            if !token.trim().is_empty() && !has_header("Authorization") {
                headers.push((
                    "Authorization".to_string(),
                    format!("Bearer {}", token.trim()),
                ));
            }
        }
        SavedAuth::Basic { username, password } => {
            if (!username.is_empty() || !password.is_empty()) && !has_header("Authorization") {
                let creds = format!("{username}:{password}");
                let encoded = base64_encode(creds.as_bytes());
                headers.push(("Authorization".to_string(), format!("Basic {encoded}")));
            }
        }
        SavedAuth::ApiKey { header_name, value } => {
            let name = header_name.trim();
            if !name.is_empty() && !value.is_empty() && !has_header(name) {
                headers.push((name.to_string(), value.clone()));
            }
        }
    }
}

fn shell_single_quote(value: &str) -> String {
    if value.is_empty() {
        return "''".to_string();
    }
    format!("'{}'", value.replace('\'', "'\"'\"'"))
}

/// Format the current request as a POSIX-safe `curl` command.
pub fn build_curl_command(
    method: HttpMethod,
    url: &str,
    headers: &[(String, String)],
    body: &str,
) -> String {
    let head = match method {
        HttpMethod::Head => "curl -I".to_string(),
        _ => format!("curl -X {}", method.as_str()),
    };
    let mut parts = vec![head];
    parts.push(shell_single_quote(url));
    for (key, value) in headers {
        if !key.trim().is_empty() {
            parts.push(format!(
                "-H {}",
                shell_single_quote(&format!("{key}: {value}"))
            ));
        }
    }
    if !body.is_empty() && method.supports_body() {
        parts.push(format!("--data-raw {}", shell_single_quote(body)));
    }
    parts.join(" \\\n  ")
}

/// Format a byte count into human-readable units.
pub fn format_size(bytes: usize) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    let bytes_f = bytes as f64;

    if bytes_f >= MB {
        format!("{:.1} MB", bytes_f / MB)
    } else if bytes_f >= KB {
        format!("{:.1} KB", bytes_f / KB)
    } else {
        format!("{bytes} B")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::SavedKeyValue;

    #[test]
    fn percent_encodes_utf8_bytes_correctly() {
        assert_eq!(percent_encode("hello world"), "hello+world");
        assert_eq!(percent_encode("a&b=c"), "a%26b%3Dc");
        assert_eq!(percent_encode("café"), "caf%C3%A9");
    }

    #[test]
    fn build_url_handles_existing_query_and_fragment() {
        let params = vec![
            ("page".to_string(), "1".to_string()),
            ("q".to_string(), "rust gpui".to_string()),
        ];
        assert_eq!(
            build_url_with_params("https://example.com/search", &params),
            "https://example.com/search?page=1&q=rust+gpui"
        );
        assert_eq!(
            build_url_with_params("https://example.com/search?sort=asc", &params),
            "https://example.com/search?sort=asc&page=1&q=rust+gpui"
        );
        assert_eq!(
            build_url_with_params("https://example.com/docs?v=2#section-1", &params),
            "https://example.com/docs?v=2&page=1&q=rust+gpui#section-1"
        );
        assert_eq!(
            build_url_with_params("https://example.com/docs#top", &params),
            "https://example.com/docs?page=1&q=rust+gpui#top"
        );
    }

    #[test]
    fn base64_encodes_rfc4648_vectors() {
        assert_eq!(base64_encode(b""), "");
        assert_eq!(base64_encode(b"f"), "Zg==");
        assert_eq!(base64_encode(b"fo"), "Zm8=");
        assert_eq!(base64_encode(b"foo"), "Zm9v");
        assert_eq!(base64_encode(b"user:pass"), "dXNlcjpwYXNz");
    }

    #[test]
    fn auth_headers_respect_explicit_overrides() {
        let mut headers = Vec::new();
        apply_auth_headers(
            &SavedAuth::Bearer {
                token: "tok".to_string(),
            },
            &mut headers,
        );
        assert_eq!(
            headers,
            vec![("Authorization".to_string(), "Bearer tok".to_string())]
        );

        let mut overridden = vec![("authorization".to_string(), "Custom xyz".to_string())];
        apply_auth_headers(
            &SavedAuth::Basic {
                username: "u".to_string(),
                password: "p".to_string(),
            },
            &mut overridden,
        );
        assert_eq!(overridden.len(), 1);

        let mut apikey_headers = Vec::new();
        apply_auth_headers(
            &SavedAuth::ApiKey {
                header_name: "X-API-Key".to_string(),
                value: "k123".to_string(),
            },
            &mut apikey_headers,
        );
        assert_eq!(
            apikey_headers,
            vec![("X-API-Key".to_string(), "k123".to_string())]
        );
    }

    #[test]
    fn build_curl_handles_head_single_quotes_and_at_prefix() {
        let cmd = build_curl_command(
            HttpMethod::Post,
            "https://api.example.com/items?q=a",
            &[("Content-Type".to_string(), "application/json".to_string())],
            "@payload 'test'",
        );
        assert!(cmd.contains("curl -X POST"));
        assert!(cmd.contains("'https://api.example.com/items?q=a'"));
        assert!(cmd.contains("-H 'Content-Type: application/json'"));
        assert!(cmd.contains("--data-raw '@payload '\"'\"'test'\"'\"''"));

        let head_cmd = build_curl_command(
            HttpMethod::Head,
            "https://api.example.com/health",
            &[],
            "ignored",
        );
        assert!(head_cmd.starts_with("curl -I"));
        assert!(!head_cmd.contains("-X HEAD"));
        assert!(!head_cmd.contains("--data-raw"));
    }

    #[test]
    fn dotenv_loading_and_interpolation_work() {
        let dir = tempfile::tempdir().expect("temp dir");
        std::fs::write(
            dir.path().join(".env"),
            "# comment\nBASE_URL=https://api.example.com\nexport API_TOKEN=\"secret-99\"\nQUOTED='abc=123'\n",
        )
        .unwrap();

        let vars = load_dotenv_file(dir.path());
        assert_eq!(vars.get("BASE_URL").unwrap(), "https://api.example.com");
        assert_eq!(vars.get("API_TOKEN").unwrap(), "secret-99");
        assert_eq!(vars.get("QUOTED").unwrap(), "abc=123");

        assert_eq!(
            interpolate_env_vars(
                "{{BASE_URL}}/users?token={{ API_TOKEN }}&keep={{UNKNOWN}}",
                &vars
            ),
            "https://api.example.com/users?token=secret-99&keep={{UNKNOWN}}"
        );
    }

    #[test]
    fn scan_folder_recurses_subfolders_and_skips_unrelated_json() {
        let dir = tempfile::tempdir().expect("temp dir");
        std::fs::write(dir.path().join("package.json"), "{\"name\":\"web\"}").unwrap();
        std::fs::create_dir_all(dir.path().join("users")).unwrap();
        std::fs::create_dir_all(dir.path().join(".git")).unwrap();

        let root_req = SavedRequest {
            name: "Health".to_string(),
            method: "GET".to_string(),
            url: "https://example.com/health".to_string(),
            params: Vec::new(),
            headers: Vec::new(),
            auth: SavedAuth::None,
            body: String::new(),
        };
        let sub_req = SavedRequest {
            name: "List Users".to_string(),
            ..root_req.clone()
        };
        let hidden_req = SavedRequest {
            name: "Hidden".to_string(),
            ..root_req.clone()
        };

        save_request_file(dir.path(), None, &root_req).unwrap();
        save_request_file(&dir.path().join("users"), None, &sub_req).unwrap();
        save_request_file(&dir.path().join(".git"), None, &hidden_req).unwrap();

        let scanned = scan_folder(dir.path());
        assert_eq!(scanned.len(), 2);
        assert_eq!(scanned[0].name, "Health");
        assert_eq!(scanned[0].relative_dir, None);
        assert_eq!(scanned[1].name, "List Users");
        assert_eq!(scanned[1].relative_dir.as_deref(), Some("users"));
    }

    #[test]
    fn save_scan_rename_and_delete_request_lifecycle() {
        let dir = tempfile::tempdir().expect("temp dir");
        let req = SavedRequest {
            name: "Get Users".to_string(),
            method: "GET".to_string(),
            url: "https://httpbin.org/get".to_string(),
            params: vec![SavedKeyValue {
                key: "limit".to_string(),
                value: "10".to_string(),
                enabled: true,
            }],
            headers: vec![SavedKeyValue {
                key: "Accept".to_string(),
                value: "application/json".to_string(),
                enabled: true,
            }],
            auth: SavedAuth::None,
            body: String::new(),
        };

        let path1 = save_request_file(dir.path(), None, &req).expect("save first");
        assert_eq!(path1.file_name().unwrap(), "Get-Users.json");

        // Saving a second new request with the same name produces a unique filename.
        let path2 = save_request_file(dir.path(), None, &req).expect("save collision");
        assert_eq!(path2.file_name().unwrap(), "Get-Users-2.json");

        let scanned = scan_folder(dir.path());
        assert_eq!(scanned.len(), 2);
        assert_eq!(scanned[0].method, Some(HttpMethod::Get));

        let renamed = rename_request_file(&path2, "List Posts").expect("rename");
        assert_eq!(renamed.file_name().unwrap(), "List-Posts.json");
        assert!(!path2.exists());
        let loaded = load_saved_request(&renamed).expect("load renamed");
        assert_eq!(loaded.name, "List Posts");

        delete_request_file(&renamed).expect("delete");
        assert!(!renamed.exists());
    }
}
