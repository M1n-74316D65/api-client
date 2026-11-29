use crate::types::{
    BodyKind, HttpMethod, SavedAuth, SavedKeyValue, SavedMultipartField, SavedRequest,
};
use crate::url_params::split_url_query;
use anyhow::{Result, bail};
use base64::Engine as _;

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
                let encoded = base64::engine::general_purpose::STANDARD.encode(creds.as_bytes());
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

/// Tokenize a POSIX shell command string supporting single quotes, double quotes,
/// backslash escapes, and `\` line continuations.
fn tokenize_shell(input: &str) -> Result<Vec<String>> {
    // Collapse backslash-newline continuations first (outside single quotes this is standard POSIX,
    // and we handle inside-loop too so `'...\n...'` isn't broken).
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut has_token = false;
    let mut chars = input.chars().peekable();

    enum Quote {
        None,
        Single,
        Double,
    }
    let mut quote = Quote::None;

    while let Some(ch) = chars.next() {
        match quote {
            Quote::None => match ch {
                c if c.is_whitespace() => {
                    if has_token {
                        tokens.push(std::mem::take(&mut current));
                        has_token = false;
                    }
                }
                '\'' => {
                    quote = Quote::Single;
                    has_token = true;
                }
                '"' => {
                    quote = Quote::Double;
                    has_token = true;
                }
                '\\' => {
                    if let Some(&next) = chars.peek() {
                        if next == '\n' {
                            chars.next();
                        } else if next == '\r' {
                            chars.next();
                            if chars.peek() == Some(&'\n') {
                                chars.next();
                            }
                        } else {
                            current.push(chars.next().unwrap());
                            has_token = true;
                        }
                    }
                }
                other => {
                    current.push(other);
                    has_token = true;
                }
            },
            Quote::Single => {
                if ch == '\'' {
                    quote = Quote::None;
                } else {
                    current.push(ch);
                }
            }
            Quote::Double => match ch {
                '"' => quote = Quote::None,
                '\\' => {
                    if let Some(&next) = chars.peek() {
                        if next == '\n' {
                            chars.next();
                        } else if matches!(next, '"' | '\\' | '$' | '`') {
                            current.push(chars.next().unwrap());
                        } else {
                            current.push('\\');
                        }
                    } else {
                        current.push('\\');
                    }
                }
                other => current.push(other),
            },
        }
    }

    match quote {
        Quote::Single => bail!("Unterminated single quote in cURL command"),
        Quote::Double => bail!("Unterminated double quote in cURL command"),
        Quote::None => {}
    }

    if has_token {
        tokens.push(current);
    }
    Ok(tokens)
}

/// Parse a POSIX `curl` command into a [`SavedRequest`].
pub fn parse_curl_command(input: &str) -> Result<SavedRequest> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        bail!("Paste a cURL command to import");
    }

    let tokens = tokenize_shell(trimmed)?;
    if tokens.is_empty() {
        bail!("Empty cURL command");
    }

    let mut idx = if tokens[0] == "curl" { 1 } else { 0 };
    if idx == 0
        && !tokens
            .iter()
            .any(|t| t.starts_with("http://") || t.starts_with("https://"))
    {
        bail!("Command does not start with `curl`");
    }

    let mut method: Option<HttpMethod> = None;
    let mut url: Option<String> = None;
    let mut headers: Vec<SavedKeyValue> = Vec::new();
    let mut auth = SavedAuth::None;
    let mut data_parts: Vec<String> = Vec::new();
    let mut form_fields: Vec<SavedMultipartField> = Vec::new();
    let mut force_get = false;

    while idx < tokens.len() {
        let tok = &tokens[idx];
        match tok.as_str() {
            "-X" | "--request" => {
                idx += 1;
                let m = tokens
                    .get(idx)
                    .ok_or_else(|| anyhow::anyhow!("Missing value after {tok}"))?;
                method = Some(HttpMethod::from_str_lossy(m));
            }
            "-I" | "--head" => {
                method = Some(HttpMethod::Head);
            }
            "-G" | "--get" => {
                force_get = true;
            }
            "-H" | "--header" => {
                idx += 1;
                let h = tokens
                    .get(idx)
                    .ok_or_else(|| anyhow::anyhow!("Missing header after {tok}"))?;
                if let Some((k, v)) = h.split_once(':') {
                    let key = k.trim();
                    let val = v.trim();
                    if key.eq_ignore_ascii_case("authorization")
                        && let Some(bearer) = val
                            .strip_prefix("Bearer ")
                            .or_else(|| val.strip_prefix("bearer "))
                    {
                        auth = SavedAuth::Bearer {
                            token: bearer.trim().to_string(),
                        };
                    } else {
                        headers.push(SavedKeyValue::new(key, val, true));
                    }
                }
            }
            "-u" | "--user" => {
                idx += 1;
                let creds = tokens
                    .get(idx)
                    .ok_or_else(|| anyhow::anyhow!("Missing credentials after {tok}"))?;
                let (user, pass) = creds.split_once(':').unwrap_or((creds.as_str(), ""));
                auth = SavedAuth::Basic {
                    username: user.to_string(),
                    password: pass.to_string(),
                };
            }
            "-d" | "--data" | "--data-raw" | "--data-ascii" | "--data-binary"
            | "--data-urlencode" => {
                idx += 1;
                let d = tokens
                    .get(idx)
                    .ok_or_else(|| anyhow::anyhow!("Missing body after {tok}"))?;
                data_parts.push(d.clone());
            }
            "-F" | "--form" => {
                idx += 1;
                let f = tokens
                    .get(idx)
                    .ok_or_else(|| anyhow::anyhow!("Missing form field after {tok}"))?;
                if let Some((k, v)) = f.split_once('=') {
                    if let Some(path) = v.strip_prefix('@') {
                        form_fields.push(SavedMultipartField::new(
                            k.trim(),
                            path.trim(),
                            true,
                            true,
                        ));
                    } else {
                        form_fields.push(SavedMultipartField::new(k.trim(), v, false, true));
                    }
                }
            }
            "--url" => {
                idx += 1;
                let u = tokens
                    .get(idx)
                    .ok_or_else(|| anyhow::anyhow!("Missing URL after --url"))?;
                url = Some(u.clone());
            }
            "--compressed" | "-s" | "--silent" | "-S" | "--show-error" | "-L" | "--location"
            | "-k" | "--insecure" | "-v" | "--verbose" | "-i" | "--include" => {}
            other if other.starts_with("-X") && other.len() > 2 => {
                method = Some(HttpMethod::from_str_lossy(&other[2..]));
            }
            other if other.starts_with('-') => {
                // Skip unknown flag; if next token is not another flag and URL is already known or looks like a non-URL arg, skip conservatively.
            }
            positional => {
                if url.is_none() {
                    url = Some(positional.to_string());
                }
            }
        }
        idx += 1;
    }

    let raw_url = url.ok_or_else(|| anyhow::anyhow!("No URL found in cURL command"))?;
    let (base_url, query_pairs) = split_url_query(&raw_url);

    let has_body_data = !data_parts.is_empty() || !form_fields.is_empty();
    let final_method = if force_get {
        HttpMethod::Get
    } else if let Some(m) = method {
        m
    } else if has_body_data {
        HttpMethod::Post
    } else {
        HttpMethod::Get
    };

    let mut params: Vec<SavedKeyValue> = query_pairs
        .into_iter()
        .map(|(k, v)| SavedKeyValue::new(k, v, true))
        .collect();

    let combined_data = data_parts.join("&");
    if force_get && !combined_data.is_empty() {
        for pair in combined_data.split('&') {
            if let Some((k, v)) = pair.split_once('=') {
                params.push(SavedKeyValue::new(k, v, true));
            }
        }
    }

    let (body_kind, body, saved_form, saved_multipart) = if !form_fields.is_empty() {
        (
            Some(BodyKind::Multipart),
            String::new(),
            Vec::new(),
            form_fields,
        )
    } else if force_get || combined_data.is_empty() {
        (Some(BodyKind::None), String::new(), Vec::new(), Vec::new())
    } else {
        let content_type = headers
            .iter()
            .find(|h| h.key.eq_ignore_ascii_case("content-type"))
            .map(|h| h.value.to_ascii_lowercase())
            .unwrap_or_default();

        if content_type.contains("application/x-www-form-urlencoded") {
            let fields = url::form_urlencoded::parse(combined_data.as_bytes())
                .map(|(k, v)| SavedKeyValue::new(k.into_owned(), v.into_owned(), true))
                .collect();
            (
                Some(BodyKind::FormUrlEncoded),
                String::new(),
                fields,
                Vec::new(),
            )
        } else if content_type.contains("xml") {
            (Some(BodyKind::Xml), combined_data, Vec::new(), Vec::new())
        } else if content_type.contains("json")
            || serde_json::from_str::<serde_json::Value>(&combined_data).is_ok()
        {
            (Some(BodyKind::Json), combined_data, Vec::new(), Vec::new())
        } else {
            (Some(BodyKind::Text), combined_data, Vec::new(), Vec::new())
        }
    };

    let name = base_url
        .split("://")
        .nth(1)
        .unwrap_or(&base_url)
        .split('/')
        .rfind(|s| !s.is_empty())
        .unwrap_or("Imported Request")
        .to_string();

    let mut req = SavedRequest::new(name, final_method.as_str(), base_url);
    req.params = params;
    req.headers = headers;
    req.auth = auth;
    req.body_kind = body_kind;
    req.body = body;
    req.form_fields = saved_form;
    req.multipart_fields = saved_multipart;
    Ok(req)
}

#[cfg(test)]
mod tests {
    use super::*;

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
    }

    #[test]
    fn build_and_parse_curl_handles_quotes_multiline_auth_and_at_prefix() {
        let cmd = build_curl_command(
            HttpMethod::Post,
            "https://api.example.com/items?a=1",
            &[
                ("Authorization".to_string(), "Bearer tok".to_string()),
                ("Content-Type".to_string(), "application/json".to_string()),
            ],
            "@payload 'test'",
        );
        assert!(cmd.contains("curl -X POST"));
        assert!(cmd.contains("--data-raw '@payload '\"'\"'test'\"'\"''"));

        let req = parse_curl_command(&cmd).expect("parse curl");
        assert_eq!(req.method, "POST");
        assert_eq!(req.url, "https://api.example.com/items");
        assert_eq!(req.params.len(), 1);
        assert_eq!(req.params[0].key, "a");
        assert_eq!(req.params[0].value, "1");
        assert_eq!(
            req.auth,
            SavedAuth::Bearer {
                token: "tok".to_string()
            }
        );
        assert_eq!(req.body, "@payload 'test'");
    }

    #[test]
    fn parse_curl_handles_head_get_flag_multipart_and_errors() {
        let head = parse_curl_command("curl -I https://example.com/health").unwrap();
        assert_eq!(head.method, "HEAD");

        let get_query =
            parse_curl_command("curl -G -d 'q=rust' https://example.com/search").unwrap();
        assert_eq!(get_query.method, "GET");
        assert_eq!(get_query.params[0].key, "q");
        assert_eq!(get_query.params[0].value, "rust");

        let mp =
            parse_curl_command("curl -F 'file=@/tmp/a.png' -F 'title=hi' https://example.com/up")
                .unwrap();
        assert_eq!(mp.method, "POST");
        assert_eq!(mp.effective_body_kind(), BodyKind::Multipart);
        assert_eq!(mp.multipart_fields.len(), 2);
        assert!(mp.multipart_fields[0].is_file);
        assert!(!mp.multipart_fields[1].is_file);

        assert!(parse_curl_command("curl 'unterminated").is_err());
        assert!(parse_curl_command("echo hello").is_err());
    }
}
