use serde::{Deserialize, Deserializer, Serialize};
use std::collections::BTreeMap;

/// HTTP methods supported by the client.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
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
}

/// Request body encoding modes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BodyKind {
    #[default]
    None,
    Json,
    Xml,
    Text,
    FormUrlEncoded,
    Multipart,
    GraphQl,
    Binary,
}

impl BodyKind {
    pub const ALL: &'static [BodyKind] = &[
        BodyKind::None,
        BodyKind::Json,
        BodyKind::Xml,
        BodyKind::Text,
        BodyKind::FormUrlEncoded,
        BodyKind::Multipart,
        BodyKind::GraphQl,
        BodyKind::Binary,
    ];

    pub fn label(&self) -> &'static str {
        match self {
            BodyKind::None => "None",
            BodyKind::Json => "JSON",
            BodyKind::Xml => "XML",
            BodyKind::Text => "Text",
            BodyKind::FormUrlEncoded => "Form URL-Encoded",
            BodyKind::Multipart => "Multipart",
            BodyKind::GraphQl => "GraphQL",
            BodyKind::Binary => "Binary",
        }
    }

    pub fn index(&self) -> usize {
        Self::ALL.iter().position(|k| k == self).unwrap_or(0)
    }

    pub fn from_index(ix: usize) -> Self {
        Self::ALL.get(ix).copied().unwrap_or(BodyKind::None)
    }

    pub fn editor_language(&self) -> &'static str {
        match self {
            BodyKind::Json => "json",
            BodyKind::Xml => "xml",
            BodyKind::GraphQl => "graphql",
            _ => "text",
        }
    }

    pub fn is_foldable(&self) -> bool {
        matches!(self, BodyKind::Json | BodyKind::Xml | BodyKind::GraphQl)
    }

    pub fn default_content_type(&self) -> Option<&'static str> {
        match self {
            BodyKind::Json | BodyKind::GraphQl => Some("application/json"),
            BodyKind::Xml => Some("application/xml"),
            BodyKind::Text => Some("text/plain"),
            BodyKind::FormUrlEncoded => Some("application/x-www-form-urlencoded"),
            BodyKind::Binary => Some("application/octet-stream"),
            BodyKind::None | BodyKind::Multipart => None,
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
    Cookies,
    Sent,
    Diff,
}

/// Sidebar navigation tabs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SidebarTab {
    Files,
    History,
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

    pub fn is_dark(&self, system_is_dark: bool) -> bool {
        match self {
            ThemePreference::Light => false,
            ThemePreference::Dark => true,
            ThemePreference::System => system_is_dark,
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

fn default_true() -> bool {
    true
}

/// Serialized key-value entry used for saved request params, headers, and form fields.
#[non_exhaustive]
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct SavedKeyValue {
    pub key: String,
    pub value: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

impl SavedKeyValue {
    pub fn new(key: impl Into<String>, value: impl Into<String>, enabled: bool) -> Self {
        Self {
            key: key.into(),
            value: value.into(),
            enabled,
        }
    }
}

/// Serialized multipart form-data field (text value or file path).
#[non_exhaustive]
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct SavedMultipartField {
    pub key: String,
    pub value: String,
    #[serde(default)]
    pub is_file: bool,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

impl SavedMultipartField {
    pub fn new(
        key: impl Into<String>,
        value: impl Into<String>,
        is_file: bool,
        enabled: bool,
    ) -> Self {
        Self {
            key: key.into(),
            value: value.into(),
            is_file,
            enabled,
        }
    }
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
            .map(|(key, value)| SavedKeyValue::new(key, value, true))
            .collect(),
        None => Vec::new(),
    })
}

/// Saved request file format (backwards compatible with v0.4 and legacy header maps).
#[non_exhaustive]
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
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
    pub body_kind: Option<BodyKind>,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub form_fields: Vec<SavedKeyValue>,
    #[serde(default)]
    pub multipart_fields: Vec<SavedMultipartField>,
    #[serde(default)]
    pub graphql_variables: String,
}

impl SavedRequest {
    pub fn new(name: impl Into<String>, method: impl Into<String>, url: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            method: method.into(),
            url: url.into(),
            ..Default::default()
        }
    }

    pub fn effective_body_kind(&self) -> BodyKind {
        if let Some(kind) = self.body_kind {
            return kind;
        }
        if !self.multipart_fields.is_empty() {
            return BodyKind::Multipart;
        }
        if !self.form_fields.is_empty() {
            return BodyKind::FormUrlEncoded;
        }
        if !self.body.trim().is_empty() {
            return BodyKind::Json;
        }
        BodyKind::None
    }
}

/// Parsed HTTP `Set-Cookie` header entry.
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedCookie {
    pub name: String,
    pub value: String,
    pub attributes: String,
}

impl ParsedCookie {
    pub fn new(
        name: impl Into<String>,
        value: impl Into<String>,
        attributes: impl Into<String>,
    ) -> Self {
        Self {
            name: name.into(),
            value: value.into(),
            attributes: attributes.into(),
        }
    }

    /// Parse a single `Set-Cookie` header value into name, value, and attributes.
    pub fn parse_set_cookie(header_val: &str) -> Option<Self> {
        let mut parts = header_val.split(';');
        let first = parts.next()?.trim();
        let (name, value) = first.split_once('=')?;
        let name = name.trim();
        if name.is_empty() {
            return None;
        }
        let attrs = parts
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .collect::<Vec<_>>()
            .join("; ");
        Some(Self::new(name, value.trim(), attrs))
    }
}

/// Exact HTTP request snapshot recorded right before dispatch (post-interpolation).
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SentRequestSnapshot {
    pub method: HttpMethod,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body_preview: Option<String>,
}

impl SentRequestSnapshot {
    pub fn new(
        method: HttpMethod,
        url: impl Into<String>,
        headers: Vec<(String, String)>,
        body_preview: Option<String>,
    ) -> Self {
        Self {
            method,
            url: url.into(),
            headers,
            body_preview,
        }
    }
}

/// Completed HTTP response metadata and bodies.
#[non_exhaustive]
#[derive(Clone, Debug)]
pub struct ResponseData {
    pub status_code: u16,
    pub status_reason: String,
    pub elapsed_ms: u128,
    pub size_bytes: usize,
    pub headers: Vec<(String, String)>,
    pub cookies: Vec<ParsedCookie>,
    pub content_type: Option<String>,
    pub raw_bytes: Vec<u8>,
    pub raw_body: Option<String>,
    pub formatted_body: Option<String>,
    pub is_json: bool,
    pub is_image: bool,
    pub is_large: bool,
    pub truncated: bool,
    pub sent_request: SentRequestSnapshot,
}

impl ResponseData {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        status_code: u16,
        status_reason: impl Into<String>,
        elapsed_ms: u128,
        size_bytes: usize,
        headers: Vec<(String, String)>,
        cookies: Vec<ParsedCookie>,
        content_type: Option<String>,
        raw_bytes: Vec<u8>,
        raw_body: Option<String>,
        formatted_body: Option<String>,
        is_json: bool,
        is_image: bool,
        is_large: bool,
        truncated: bool,
        sent_request: SentRequestSnapshot,
    ) -> Self {
        Self {
            status_code,
            status_reason: status_reason.into(),
            elapsed_ms,
            size_bytes,
            headers,
            cookies,
            content_type,
            raw_bytes,
            raw_body,
            formatted_body,
            is_json,
            is_image,
            is_large,
            truncated,
            sent_request,
        }
    }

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
        if self.is_image {
            return "Image";
        }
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

    pub fn is_foldable(&self) -> bool {
        matches!(self.detected_format(), "JSON" | "HTML" | "XML")
    }
}

/// Explicit async request lifecycle state.
#[derive(Clone, Debug)]
pub enum ResponseState {
    Idle,
    Loading,
    Loaded(Box<ResponseData>),
    Failed { message: String, elapsed_ms: u128 },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_request_deserializes_v04_and_legacy_hashmap_formats() {
        let legacy_json = r#"{
            "name": "Legacy Request",
            "method": "post",
            "url": "https://httpbin.org/post",
            "headers": {
                "Content-Type": "application/json",
                "X-Test": "1"
            },
            "body": "{\"a\":1}"
        }"#;

        let req: SavedRequest = serde_json::from_str(legacy_json).expect("parse legacy");
        assert_eq!(req.name, "Legacy Request");
        assert_eq!(HttpMethod::from_str_lossy(&req.method), HttpMethod::Post);
        assert_eq!(req.headers.len(), 2);
        assert!(req.headers[0].enabled);
        assert_eq!(req.auth, SavedAuth::None);
        assert_eq!(req.effective_body_kind(), BodyKind::Json);

        let v04_empty_body = r#"{
            "name": "Get Users",
            "method": "GET",
            "url": "https://httpbin.org/get",
            "params": [{"key": "limit", "value": "10", "enabled": true}],
            "headers": [],
            "auth": {"type": "bearer", "token": "tok"},
            "body": ""
        }"#;
        let v04: SavedRequest = serde_json::from_str(v04_empty_body).expect("parse v04");
        assert_eq!(v04.effective_body_kind(), BodyKind::None);
        assert_eq!(
            v04.auth,
            SavedAuth::Bearer {
                token: "tok".to_string()
            }
        );
    }

    #[test]
    fn saved_request_round_trips_multipart_and_graphql() {
        let mut req = SavedRequest::new("Upload", "POST", "https://example.com/upload");
        req.body_kind = Some(BodyKind::Multipart);
        req.multipart_fields = vec![
            SavedMultipartField::new("title", "hello", false, true),
            SavedMultipartField::new("file", "/tmp/a.png", true, true),
        ];
        req.graphql_variables = "{\"id\":1}".to_string();

        let json = serde_json::to_string_pretty(&req).unwrap();
        let decoded: SavedRequest = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, req);
        assert_eq!(decoded.effective_body_kind(), BodyKind::Multipart);
    }

    #[test]
    fn parse_set_cookie_headers_extracts_name_value_and_attributes() {
        let cookie = ParsedCookie::parse_set_cookie(
            "session_id=abc123; Path=/; HttpOnly; Secure; SameSite=Lax",
        )
        .expect("valid cookie");
        assert_eq!(cookie.name, "session_id");
        assert_eq!(cookie.value, "abc123");
        assert_eq!(cookie.attributes, "Path=/; HttpOnly; Secure; SameSite=Lax");
        assert!(ParsedCookie::parse_set_cookie("=missing_name").is_none());
    }
}
