use gpui_kit::component::{Theme, ThemeMode, input::InputState};
use gpui_kit::{Entity, Hsla, WindowAppearance};
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// HTTP methods supported by the client.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HttpMethod {
    Get,
    Post,
    Put,
    Patch,
    Delete,
    Head,
    Options,
}

impl HttpMethod {
    pub const ALL: &'static [HttpMethod] = &[
        HttpMethod::Get,
        HttpMethod::Post,
        HttpMethod::Put,
        HttpMethod::Patch,
        HttpMethod::Delete,
        HttpMethod::Head,
        HttpMethod::Options,
    ];

    pub fn as_str(&self) -> &'static str {
        match self {
            HttpMethod::Get => "GET",
            HttpMethod::Post => "POST",
            HttpMethod::Put => "PUT",
            HttpMethod::Patch => "PATCH",
            HttpMethod::Delete => "DELETE",
            HttpMethod::Head => "HEAD",
            HttpMethod::Options => "OPTIONS",
        }
    }

    pub fn from_str_lossy(value: &str) -> Self {
        match value.trim().to_ascii_uppercase().as_str() {
            "POST" => HttpMethod::Post,
            "PUT" => HttpMethod::Put,
            "PATCH" => HttpMethod::Patch,
            "DELETE" => HttpMethod::Delete,
            "HEAD" => HttpMethod::Head,
            "OPTIONS" => HttpMethod::Options,
            _ => HttpMethod::Get,
        }
    }

    pub fn index(&self) -> usize {
        Self::ALL.iter().position(|m| m == self).unwrap_or(0)
    }

    pub fn supports_body(&self) -> bool {
        matches!(self, HttpMethod::Post | HttpMethod::Put | HttpMethod::Patch)
    }

    /// Map the HTTP method to a semantic theme token color.
    pub fn semantic_color(&self, theme: &Theme) -> Hsla {
        match self {
            HttpMethod::Get => theme.success,
            HttpMethod::Post => theme.info,
            HttpMethod::Put | HttpMethod::Patch => theme.warning,
            HttpMethod::Delete => theme.danger,
            HttpMethod::Head | HttpMethod::Options => theme.muted_foreground,
        }
    }
}

/// Request editor tabs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RequestTab {
    Params,
    Headers,
    Auth,
    Body,
}

/// Response viewer tabs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResponseTab {
    Body,
    Headers,
}

/// Sidebar navigation tabs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SidebarTab {
    Files,
    Git,
}

/// User-selected appearance preference (`System` follows OS light/dark mode).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ThemePreference {
    #[default]
    System,
    Light,
    Dark,
}

impl ThemePreference {
    pub fn from_config(value: Option<&str>) -> Self {
        match value {
            Some("light") => ThemePreference::Light,
            Some("dark") => ThemePreference::Dark,
            _ => ThemePreference::System,
        }
    }

    pub fn as_config(&self) -> &'static str {
        match self {
            ThemePreference::System => "system",
            ThemePreference::Light => "light",
            ThemePreference::Dark => "dark",
        }
    }

    pub fn index(&self) -> usize {
        match self {
            ThemePreference::System => 0,
            ThemePreference::Light => 1,
            ThemePreference::Dark => 2,
        }
    }

    pub fn from_index(ix: usize) -> Self {
        match ix {
            1 => ThemePreference::Light,
            2 => ThemePreference::Dark,
            _ => ThemePreference::System,
        }
    }

    pub fn next(&self) -> Self {
        match self {
            ThemePreference::System => ThemePreference::Light,
            ThemePreference::Light => ThemePreference::Dark,
            ThemePreference::Dark => ThemePreference::System,
        }
    }

    pub fn resolve(&self, appearance: WindowAppearance) -> ThemeMode {
        match self {
            ThemePreference::Light => ThemeMode::Light,
            ThemePreference::Dark => ThemeMode::Dark,
            ThemePreference::System => ThemeMode::from(appearance),
        }
    }
}

/// Split arrangement between request composer and response inspector.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SplitLayout {
    #[default]
    Horizontal,
    Vertical,
}

impl SplitLayout {
    pub fn from_config(value: Option<&str>) -> Self {
        match value {
            Some("vertical") => SplitLayout::Vertical,
            _ => SplitLayout::Horizontal,
        }
    }

    pub fn as_config(&self) -> &'static str {
        match self {
            SplitLayout::Horizontal => "horizontal",
            SplitLayout::Vertical => "vertical",
        }
    }
}

/// Authentication mode selected in the Auth tab.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AuthKind {
    #[default]
    None,
    Bearer,
    Basic,
    ApiKey,
}

impl AuthKind {
    pub fn from_index(ix: usize) -> Self {
        match ix {
            1 => AuthKind::Bearer,
            2 => AuthKind::Basic,
            3 => AuthKind::ApiKey,
            _ => AuthKind::None,
        }
    }

    pub fn index(&self) -> usize {
        match self {
            AuthKind::None => 0,
            AuthKind::Bearer => 1,
            AuthKind::Basic => 2,
            AuthKind::ApiKey => 3,
        }
    }
}

/// Serialized request authentication configuration.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum SavedAuth {
    #[default]
    None,
    Bearer {
        #[serde(default)]
        token: String,
    },
    Basic {
        #[serde(default)]
        username: String,
        #[serde(default)]
        password: String,
    },
    ApiKey {
        #[serde(default)]
        header_name: String,
        #[serde(default)]
        value: String,
    },
}

impl SavedAuth {
    pub fn kind(&self) -> AuthKind {
        match self {
            SavedAuth::None => AuthKind::None,
            SavedAuth::Bearer { .. } => AuthKind::Bearer,
            SavedAuth::Basic { .. } => AuthKind::Basic,
            SavedAuth::ApiKey { .. } => AuthKind::ApiKey,
        }
    }

    /// Returns `true` when literal non-variable secret material is present.
    pub fn has_literal_secret(&self) -> bool {
        let is_literal = |s: &str| !s.trim().is_empty() && !s.contains("{{");
        match self {
            SavedAuth::None => false,
            SavedAuth::Bearer { token } => is_literal(token),
            SavedAuth::Basic { password, .. } => !password.is_empty() && !password.contains("{{"),
            SavedAuth::ApiKey { value, .. } => is_literal(value),
        }
    }
}

/// Retained key-value row with a stable domain ID for GPUI element identity.
#[derive(Clone)]
pub struct KeyValueRow {
    pub id: u64,
    pub key: Entity<InputState>,
    pub value: Entity<InputState>,
    pub enabled: bool,
}

fn default_true() -> bool {
    true
}

/// Serialized key-value entry used for saved request params and headers.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct SavedKeyValue {
    pub key: String,
    pub value: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum HeadersCompat {
    List(Vec<SavedKeyValue>),
    Map(BTreeMap<String, String>),
}

fn deserialize_headers<'de, D>(deserializer: D) -> Result<Vec<SavedKeyValue>, D::Error>
where
    D: Deserializer<'de>,
{
    let compat = Option::<HeadersCompat>::deserialize(deserializer)?;
    Ok(match compat {
        Some(HeadersCompat::List(items)) => items,
        Some(HeadersCompat::Map(map)) => map
            .into_iter()
            .map(|(key, value)| SavedKeyValue {
                key,
                value,
                enabled: true,
            })
            .collect(),
        None => Vec::new(),
    })
}

/// Saved request file format.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct SavedRequest {
    pub name: String,
    pub method: String,
    pub url: String,
    #[serde(default)]
    pub params: Vec<SavedKeyValue>,
    #[serde(default, deserialize_with = "deserialize_headers")]
    pub headers: Vec<SavedKeyValue>,
    #[serde(default)]
    pub auth: SavedAuth,
    #[serde(default)]
    pub body: String,
}

/// Sidebar file entry for a saved request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileEntry {
    pub name: String,
    pub path: PathBuf,
    pub method: Option<HttpMethod>,
    pub relative_dir: Option<String>,
}

/// Completed HTTP response metadata and bodies.
#[derive(Clone, Debug)]
pub struct ResponseData {
    pub status_code: u16,
    pub status_reason: String,
    pub elapsed_ms: u128,
    pub size_bytes: usize,
    pub headers: Vec<(String, String)>,
    pub content_type: Option<String>,
    pub raw_bytes: Vec<u8>,
    pub raw_body: Option<String>,
    pub formatted_body: Option<String>,
    pub is_json: bool,
    pub is_large: bool,
    pub truncated: bool,
}

impl ResponseData {
    /// Text representation for editor display or clipboard copy.
    pub fn display_body(&self, pretty: bool) -> &str {
        if pretty
            && self.is_json
            && let Some(formatted) = &self.formatted_body
        {
            return formatted.as_str();
        }
        self.raw_body.as_deref().unwrap_or("")
    }

    /// Exact byte payload to write when saving the response to disk.
    pub fn save_bytes(&self, pretty: bool) -> Vec<u8> {
        if !self.is_large
            && pretty
            && self.is_json
            && let Some(formatted) = &self.formatted_body
        {
            return formatted.as_bytes().to_vec();
        }
        self.raw_bytes.clone()
    }
    /// Human-readable content format label derived from status/body/headers.
    pub fn detected_format(&self) -> &'static str {
        if self.is_json {
            return "JSON";
        }
        let ct = self
            .content_type
            .as_deref()
            .unwrap_or("")
            .to_ascii_lowercase();
        if ct.contains("json") {
            "JSON"
        } else if ct.contains("html") {
            "HTML"
        } else if ct.contains("xml") {
            "XML"
        } else {
            "Text"
        }
    }

    /// Editor syntax language identifier matching the response format.
    pub fn editor_language(&self) -> &'static str {
        match self.detected_format() {
            "JSON" => "json",
            "HTML" => "html",
            "XML" => "xml",
            _ => "text",
        }
    }
}

/// Explicit async request lifecycle state.
#[derive(Clone, Debug)]
pub enum ResponseState {
    Idle,
    Loading,
    Loaded(ResponseData),
    Failed { message: String, elapsed_ms: u128 },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_request_deserializes_legacy_hashmap_headers() {
        let legacy_json = r#"{
            "name": "Legacy Request",
            "method": "post",
            "url": "https://httpbin.org/post",
            "headers": {
                "Content-Type": "application/json",
                "X-Test": "1"
            },
            "body": "{}"
        }"#;

        let req: SavedRequest = serde_json::from_str(legacy_json).expect("parse legacy");
        assert_eq!(req.name, "Legacy Request");
        assert_eq!(HttpMethod::from_str_lossy(&req.method), HttpMethod::Post);
        assert!(req.params.is_empty());
        assert_eq!(req.headers.len(), 2);
        assert_eq!(req.headers[0].key, "Content-Type");
        assert!(req.headers[0].enabled);
        assert_eq!(req.auth, SavedAuth::None);
    }

    #[test]
    fn saved_request_round_trips_new_format_with_auth() {
        let req = SavedRequest {
            name: "Create Item".to_string(),
            method: "PUT".to_string(),
            url: "https://example.com/items/1".to_string(),
            params: vec![SavedKeyValue {
                key: "verbose".to_string(),
                value: "true".to_string(),
                enabled: false,
            }],
            headers: vec![SavedKeyValue {
                key: "Accept".to_string(),
                value: "application/json".to_string(),
                enabled: true,
            }],
            auth: SavedAuth::Bearer {
                token: "secret-123".to_string(),
            },
            body: "{\"ok\":true}".to_string(),
        };

        let json = serde_json::to_string_pretty(&req).unwrap();
        let decoded: SavedRequest = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, req);
    }

    #[test]
    fn theme_preference_round_trips_and_resolves_appearance() {
        assert_eq!(ThemePreference::from_config(None), ThemePreference::System);
        assert_eq!(
            ThemePreference::from_config(Some("system")),
            ThemePreference::System
        );
        assert_eq!(
            ThemePreference::from_config(Some("light")),
            ThemePreference::Light
        );
        assert_eq!(
            ThemePreference::from_config(Some("dark")),
            ThemePreference::Dark
        );

        assert_eq!(ThemePreference::System.as_config(), "system");
        assert_eq!(ThemePreference::Light.as_config(), "light");
        assert_eq!(ThemePreference::Dark.as_config(), "dark");

        assert_eq!(ThemePreference::System.next(), ThemePreference::Light);
        assert_eq!(ThemePreference::Light.next(), ThemePreference::Dark);
        assert_eq!(ThemePreference::Dark.next(), ThemePreference::System);

        assert_eq!(
            ThemePreference::System.resolve(WindowAppearance::Light),
            ThemeMode::Light
        );
        assert_eq!(
            ThemePreference::System.resolve(WindowAppearance::Dark),
            ThemeMode::Dark
        );
        assert_eq!(
            ThemePreference::System.resolve(WindowAppearance::VibrantDark),
            ThemeMode::Dark
        );
        assert_eq!(
            ThemePreference::Light.resolve(WindowAppearance::Dark),
            ThemeMode::Light
        );
        assert_eq!(
            ThemePreference::Dark.resolve(WindowAppearance::Light),
            ThemeMode::Dark
        );
    }
}
