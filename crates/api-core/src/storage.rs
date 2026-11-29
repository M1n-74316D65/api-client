use crate::types::{HttpMethod, SavedRequest};
use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

const MAX_SCAN_DEPTH: usize = 6;

/// Hierarchical node in a scanned workspace folder.
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkspaceNode {
    pub id: PathBuf,
    pub name: String,
    pub kind: WorkspaceNodeKind,
}

impl WorkspaceNode {
    pub fn new(id: PathBuf, name: impl Into<String>, kind: WorkspaceNodeKind) -> Self {
        Self {
            id,
            name: name.into(),
            kind,
        }
    }

    pub fn is_folder(&self) -> bool {
        matches!(self.kind, WorkspaceNodeKind::Folder { .. })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WorkspaceNodeKind {
    Folder { children: Vec<WorkspaceNode> },
    Request { method: HttpMethod },
}

/// Write `content` to a sibling temp file and atomically rename it into `path`.
pub fn atomic_write(path: &Path, content: &[u8]) -> Result<()> {
    static NEXT_TMP_ID: AtomicU64 = AtomicU64::new(1);

    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent)
        .with_context(|| format!("Failed to create folder {}", parent.display()))?;

    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("file.tmp");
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

/// Recursively scan a workspace folder into a hierarchical tree of folders and valid `.json` requests.
pub fn scan_workspace_tree(root: &Path) -> Vec<WorkspaceNode> {
    scan_dir_tree(root, 0)
}

fn scan_dir_tree(dir: &Path, depth: usize) -> Vec<WorkspaceNode> {
    if depth > MAX_SCAN_DEPTH {
        return Vec::new();
    }

    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };

    let mut folders = Vec::new();
    let mut requests = Vec::new();

    for entry in entries.flatten() {
        let path = entry.path();
        let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if path.is_dir() {
            if file_name.starts_with('.') || file_name == "node_modules" || file_name == "target" {
                continue;
            }
            let children = scan_dir_tree(&path, depth + 1);
            if !children.is_empty() {
                folders.push(WorkspaceNode::new(
                    path.clone(),
                    file_name,
                    WorkspaceNodeKind::Folder { children },
                ));
            }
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
        let method = HttpMethod::from_str_lossy(&req.method);
        requests.push(WorkspaceNode::new(
            path,
            name,
            WorkspaceNodeKind::Request { method },
        ));
    }

    folders.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.id.cmp(&b.id))
    });
    requests.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.id.cmp(&b.id))
    });

    folders.extend(requests);
    folders
}

/// Load a saved request from disk.
pub fn load_saved_request(path: &Path) -> Result<SavedRequest> {
    let content = std::fs::read_to_string(path)
        .with_context(|| format!("Failed to read request file {}", path.display()))?;
    let request = serde_json::from_str::<SavedRequest>(&content)
        .with_context(|| format!("Failed to parse request JSON {}", path.display()))?;
    Ok(request)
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
/// or creating a unique file inside `folder`.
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

/// Create a subfolder inside `parent` using a safe folder name.
pub fn create_subfolder(parent: &Path, name: &str) -> Result<PathBuf> {
    let stem = safe_file_stem(name);
    let target = parent.join(&stem);
    if target.exists() {
        bail!("Folder \"{stem}\" already exists");
    }
    std::fs::create_dir_all(&target)
        .with_context(|| format!("Failed to create folder {}", target.display()))?;
    Ok(target)
}

/// Generate a Git-compatible unified diff patch between two text snapshots.
pub fn unified_text_diff(file_name: &str, old: &str, new: &str) -> String {
    let diff = similar::TextDiff::from_lines(old, new);
    let body = diff
        .unified_diff()
        .context_radius(3)
        .header(&format!("a/{file_name}"), &format!("b/{file_name}"))
        .to_string();
    if body.is_empty() {
        String::new()
    } else {
        format!("diff --git a/{file_name} b/{file_name}\n{body}")
    }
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

/// Persisted application preferences and workspace state.
#[non_exhaustive]
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
pub struct AppConfig {
    pub last_opened_folder: Option<PathBuf>,
    #[serde(default)]
    pub theme_mode: Option<String>,
    #[serde(default)]
    pub sidebar_visible: Option<bool>,
    #[serde(default)]
    pub split_layout: Option<String>,
    #[serde(default)]
    pub timeout_secs: Option<u64>,
    #[serde(default)]
    pub follow_redirects: Option<bool>,
    #[serde(default)]
    pub allow_insecure_tls: Option<bool>,
    #[serde(default)]
    pub use_cookies: Option<bool>,
    #[serde(default)]
    pub proxy_url: Option<String>,
    #[serde(default)]
    pub font_size_px: Option<f32>,
    #[serde(default)]
    pub sidebar_width_rem: Option<f32>,
    #[serde(default)]
    pub split_ratio: Option<f32>,
    #[serde(default)]
    pub active_env: Option<String>,
    #[serde(default)]
    pub open_tabs: Vec<PathBuf>,
    #[serde(default)]
    pub soft_wrap: Option<bool>,
}

impl AppConfig {
    pub fn path() -> PathBuf {
        dirs::config_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("api-client")
            .join("config.json")
    }

    pub fn load() -> Self {
        Self::load_from(&Self::path())
    }

    pub fn load_from(path: &Path) -> Self {
        if let Ok(content) = std::fs::read_to_string(path) {
            serde_json::from_str(&content).unwrap_or_default()
        } else {
            Self::default()
        }
    }

    pub fn save(&self) {
        self.save_to(&Self::path());
    }

    pub fn save_to(&self, path: &Path) {
        if let Ok(content) = serde_json::to_string_pretty(self) {
            let _ = atomic_write(path, content.as_bytes());
        }
    }
}

/// Single HTTP execution history entry.
#[non_exhaustive]
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct HistoryEntry {
    pub id: u64,
    pub timestamp_unix_ms: u64,
    pub method: HttpMethod,
    pub url: String,
    pub status_code: Option<u16>,
    pub elapsed_ms: u128,
    pub size_bytes: usize,
}

impl HistoryEntry {
    pub fn new(
        id: u64,
        timestamp_unix_ms: u64,
        method: HttpMethod,
        url: impl Into<String>,
        status_code: Option<u16>,
        elapsed_ms: u128,
        size_bytes: usize,
    ) -> Self {
        Self {
            id,
            timestamp_unix_ms,
            method,
            url: url.into(),
            status_code,
            elapsed_ms,
            size_bytes,
        }
    }
}

/// Append-only JSONL history store.
#[derive(Clone, Debug)]
pub struct HistoryStore {
    path: PathBuf,
}

impl HistoryStore {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    pub fn default_path() -> PathBuf {
        dirs::data_local_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .join("api-client")
            .join("history.jsonl")
    }

    pub fn append(&self, entry: &HistoryEntry) -> Result<()> {
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut line = serde_json::to_string(entry)?;
        line.push('\n');
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)?;
        file.write_all(line.as_bytes())?;
        Ok(())
    }

    pub fn load_recent(&self, limit: usize) -> Vec<HistoryEntry> {
        let Ok(content) = std::fs::read_to_string(&self.path) else {
            return Vec::new();
        };
        let mut entries: Vec<HistoryEntry> = content
            .lines()
            .filter_map(|line| serde_json::from_str::<HistoryEntry>(line).ok())
            .collect();
        entries.reverse();
        entries.truncate(limit);
        entries
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::SavedAuth;

    #[test]
    fn scan_workspace_tree_builds_nested_folder_hierarchy() {
        let dir = tempfile::tempdir().expect("temp dir");
        std::fs::write(dir.path().join("package.json"), "{\"name\":\"web\"}").unwrap();
        std::fs::create_dir_all(dir.path().join("users")).unwrap();
        std::fs::create_dir_all(dir.path().join(".git")).unwrap();
        std::fs::create_dir_all(dir.path().join("empty_dir")).unwrap();

        let mut root_req = SavedRequest::new("Health", "GET", "https://example.com/health");
        root_req.auth = SavedAuth::None;
        let sub_req = SavedRequest::new("List Users", "GET", "https://example.com/users");
        let hidden_req = SavedRequest::new("Hidden", "GET", "https://example.com/hidden");

        save_request_file(dir.path(), None, &root_req).unwrap();
        save_request_file(&dir.path().join("users"), None, &sub_req).unwrap();
        save_request_file(&dir.path().join(".git"), None, &hidden_req).unwrap();

        let tree = scan_workspace_tree(dir.path());
        assert_eq!(tree.len(), 2);
        assert!(tree[0].is_folder());
        assert_eq!(tree[0].name, "users");
        match &tree[0].kind {
            WorkspaceNodeKind::Folder { children } => {
                assert_eq!(children.len(), 1);
                assert_eq!(children[0].name, "List Users");
            }
            _ => panic!("expected folder"),
        }
        assert_eq!(tree[1].name, "Health");
    }

    #[test]
    fn history_store_appends_and_returns_most_recent_first() {
        let dir = tempfile::tempdir().expect("temp dir");
        let store = HistoryStore::new(dir.path().join("history.jsonl"));
        for i in 1..=5u64 {
            store
                .append(&HistoryEntry::new(
                    i,
                    i * 1000,
                    HttpMethod::Get,
                    format!("https://example.com/{i}"),
                    Some(200),
                    10 + i as u128,
                    42,
                ))
                .unwrap();
        }
        let recent = store.load_recent(3);
        assert_eq!(recent.len(), 3);
        assert_eq!(recent[0].id, 5);
        assert_eq!(recent[1].id, 4);
        assert_eq!(recent[2].id, 3);
    }

    #[test]
    fn round_trip_config_with_v2_fields() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("config.json");
        let cfg = AppConfig {
            font_size_px: Some(16.0),
            sidebar_width_rem: Some(18.0),
            split_ratio: Some(0.5),
            active_env: Some("staging".to_string()),
            use_cookies: Some(true),
            ..Default::default()
        };
        cfg.save_to(&path);
        let loaded = AppConfig::load_from(&path);
        assert_eq!(loaded, cfg);
    }
}
