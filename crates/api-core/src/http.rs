use crate::types::{HttpMethod, ParsedCookie, SavedMultipartField, SentRequestSnapshot};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

/// Maximum response payload kept in memory per request (16 MiB).
pub const MAX_RESPONSE_BYTES: usize = 16 * 1024 * 1024;

/// HTTP client execution policy configured in application settings.
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RequestOptions {
    pub timeout_secs: u64,
    pub follow_redirects: bool,
    pub allow_insecure_tls: bool,
    pub use_cookies: bool,
    pub proxy_url: Option<String>,
}

impl Default for RequestOptions {
    fn default() -> Self {
        Self {
            timeout_secs: 30,
            follow_redirects: true,
            allow_insecure_tls: false,
            use_cookies: true,
            proxy_url: None,
        }
    }
}

impl RequestOptions {
    pub fn new(
        timeout_secs: u64,
        follow_redirects: bool,
        allow_insecure_tls: bool,
        use_cookies: bool,
        proxy_url: Option<String>,
    ) -> Self {
        Self {
            timeout_secs: timeout_secs.clamp(1, 300),
            follow_redirects,
            allow_insecure_tls,
            use_cookies,
            proxy_url: proxy_url.filter(|s| !s.trim().is_empty()),
        }
    }
}

/// Payload variants supported when dispatching an HTTP request.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum RequestPayload {
    #[default]
    Empty,
    Raw(String),
    FormUrlEncoded(Vec<(String, String)>),
    Multipart(Vec<SavedMultipartField>),
    BinaryFile(PathBuf),
}

impl RequestPayload {
    pub fn preview(&self) -> Option<String> {
        match self {
            Self::Empty => None,
            Self::Raw(s) => {
                if s.is_empty() {
                    None
                } else {
                    Some(s.clone())
                }
            }
            Self::FormUrlEncoded(fields) => {
                if fields.is_empty() {
                    None
                } else {
                    Some(
                        fields
                            .iter()
                            .map(|(k, v)| format!("{k}={v}"))
                            .collect::<Vec<_>>()
                            .join("&"),
                    )
                }
            }
            Self::Multipart(fields) => {
                let summary = fields
                    .iter()
                    .filter(|f| f.enabled && !f.key.trim().is_empty())
                    .map(|f| {
                        if f.is_file {
                            format!("{}=@{}", f.key, f.value)
                        } else {
                            format!("{}={}", f.key, f.value)
                        }
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
                if summary.is_empty() {
                    None
                } else {
                    Some(summary)
                }
            }
            Self::BinaryFile(path) => Some(format!("<binary file: {}>", path.display())),
        }
    }
}

/// Structured HTTP response returned by [`execute_request`].
#[non_exhaustive]
#[derive(Clone, Debug)]
pub struct HttpResponse {
    pub status_code: u16,
    pub status_reason: String,
    pub headers: Vec<(String, String)>,
    pub cookies: Vec<ParsedCookie>,
    pub raw_bytes: Vec<u8>,
    pub size_bytes: usize,
    pub truncated: bool,
    pub sent: SentRequestSnapshot,
}

impl HttpResponse {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        status_code: u16,
        status_reason: impl Into<String>,
        headers: Vec<(String, String)>,
        cookies: Vec<ParsedCookie>,
        raw_bytes: Vec<u8>,
        size_bytes: usize,
        truncated: bool,
        sent: SentRequestSnapshot,
    ) -> Self {
        Self {
            status_code,
            status_reason: status_reason.into(),
            headers,
            cookies,
            raw_bytes,
            size_bytes,
            truncated,
            sent,
        }
    }
}

struct AbortOnDrop<T>(tokio::task::JoinHandle<T>);

impl<T> Drop for AbortOnDrop<T> {
    fn drop(&mut self) {
        self.0.abort();
    }
}

fn tokio_runtime() -> &'static tokio::runtime::Runtime {
    static RUNTIME: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
    RUNTIME.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("Failed to initialize Tokio runtime")
    })
}

#[derive(Hash, PartialEq, Eq)]
struct ClientCacheKey {
    follow_redirects: bool,
    allow_insecure_tls: bool,
    use_cookies: bool,
    proxy_url: Option<String>,
}

fn http_client(options: &RequestOptions) -> Result<reqwest::Client, String> {
    static CLIENTS: OnceLock<Mutex<HashMap<ClientCacheKey, reqwest::Client>>> = OnceLock::new();
    let cache = CLIENTS.get_or_init(|| Mutex::new(HashMap::new()));
    let key = ClientCacheKey {
        follow_redirects: options.follow_redirects,
        allow_insecure_tls: options.allow_insecure_tls,
        use_cookies: options.use_cookies,
        proxy_url: options.proxy_url.clone(),
    };

    {
        let guard = cache
            .lock()
            .map_err(|e| format!("HTTP client cache lock poisoned: {e}"))?;
        if let Some(client) = guard.get(&key) {
            return Ok(client.clone());
        }
    }

    let mut builder = reqwest::Client::builder();
    if !options.follow_redirects {
        builder = builder.redirect(reqwest::redirect::Policy::none());
    }
    if options.allow_insecure_tls {
        builder = builder.danger_accept_invalid_certs(true);
    }
    if options.use_cookies {
        builder = builder.cookie_store(true);
    }
    if let Some(proxy_str) = options.proxy_url.as_deref()
        && !proxy_str.trim().is_empty()
    {
        let proxy = reqwest::Proxy::all(proxy_str.trim())
            .map_err(|e| format!("Invalid proxy URL \"{proxy_str}\": {e}"))?;
        builder = builder.proxy(proxy);
    }

    let client = builder
        .build()
        .map_err(|e| format!("Failed to initialize HTTP client: {e}"))?;

    let mut guard = cache
        .lock()
        .map_err(|e| format!("HTTP client cache lock poisoned: {e}"))?;
    guard.insert(key, client.clone());
    Ok(client)
}

/// Execute an HTTP request on the shared Tokio runtime.
/// Dropping the returned future aborts the underlying Tokio task immediately.
pub async fn execute_request(
    url: String,
    method: HttpMethod,
    payload: RequestPayload,
    headers: Vec<(String, String)>,
    options: RequestOptions,
) -> Result<HttpResponse, String> {
    let sent = SentRequestSnapshot::new(method, url.clone(), headers.clone(), payload.preview());

    let handle = tokio_runtime().spawn(async move {
        let client = http_client(&options)?;
        let timeout = Duration::from_secs(options.timeout_secs.clamp(1, 300));

        let mut builder = match method {
            HttpMethod::Get => client.get(&url),
            HttpMethod::Post => client.post(&url),
            HttpMethod::Put => client.put(&url),
            HttpMethod::Delete => client.delete(&url),
            HttpMethod::Patch => client.patch(&url),
            HttpMethod::Head => client.head(&url),
            HttpMethod::Options => client.request(reqwest::Method::OPTIONS, &url),
        }
        .timeout(timeout);

        for (key, value) in &headers {
            if !key.trim().is_empty() {
                builder = builder.header(key.as_str(), value.as_str());
            }
        }

        if method.supports_body() {
            match payload {
                RequestPayload::Empty => {}
                RequestPayload::Raw(body) => {
                    if !body.is_empty() {
                        builder = builder.body(body);
                    }
                }
                RequestPayload::FormUrlEncoded(fields) => {
                    let active: Vec<(String, String)> = fields
                        .into_iter()
                        .filter(|(k, _)| !k.trim().is_empty())
                        .collect();
                    builder = builder.form(&active);
                }
                RequestPayload::Multipart(fields) => {
                    let mut form = reqwest::multipart::Form::new();
                    for field in fields {
                        if !field.enabled || field.key.trim().is_empty() {
                            continue;
                        }
                        if field.is_file {
                            let bytes = std::fs::read(&field.value).map_err(|e| {
                                format!("Failed to read multipart file \"{}\": {e}", field.value)
                            })?;
                            let file_name = std::path::Path::new(&field.value)
                                .file_name()
                                .and_then(|n| n.to_str())
                                .unwrap_or("file")
                                .to_string();
                            let part = reqwest::multipart::Part::bytes(bytes).file_name(file_name);
                            form = form.part(field.key, part);
                        } else {
                            form = form.text(field.key, field.value);
                        }
                    }
                    builder = builder.multipart(form);
                }
                RequestPayload::BinaryFile(path) => {
                    let bytes = std::fs::read(&path).map_err(|e| {
                        format!("Failed to read binary body \"{}\": {e}", path.display())
                    })?;
                    builder = builder.body(bytes);
                }
            }
        }

        let mut response = builder.send().await.map_err(|e| e.to_string())?;
        let status = response.status();
        let status_code = status.as_u16();
        let status_reason = status.canonical_reason().unwrap_or("Response").to_string();

        let mut response_headers = Vec::new();
        let mut cookies = Vec::new();
        for (name, value) in response.headers() {
            let val_str = value.to_str().unwrap_or("<binary>").to_string();
            if name.as_str().eq_ignore_ascii_case("set-cookie")
                && let Some(cookie) = ParsedCookie::parse_set_cookie(&val_str)
            {
                cookies.push(cookie);
            }
            response_headers.push((name.as_str().to_string(), val_str));
        }

        let mut raw_bytes = Vec::new();
        let mut size_bytes = 0usize;
        let mut truncated = false;
        while let Some(chunk) = response.chunk().await.map_err(|e| e.to_string())? {
            size_bytes = size_bytes.saturating_add(chunk.len());
            let remaining = MAX_RESPONSE_BYTES.saturating_sub(raw_bytes.len());
            if remaining == 0 {
                truncated = true;
                break;
            }
            if chunk.len() > remaining {
                raw_bytes.extend_from_slice(&chunk[..remaining]);
                truncated = true;
                break;
            }
            raw_bytes.extend_from_slice(&chunk);
        }

        Ok(HttpResponse {
            status_code,
            status_reason,
            headers: response_headers,
            cookies,
            raw_bytes,
            size_bytes,
            truncated,
            sent,
        })
    });

    let mut guard = AbortOnDrop(handle);
    (&mut guard.0)
        .await
        .map_err(|e| format!("Request task failed: {e}"))?
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    #[test]
    fn execute_request_decompresses_gzip_json_and_parses_cookies() {
        // Minimal valid gzip stream for `{"ok":true}` generated deterministically via flate2/zlib-compatible bytes,
        // or we can compress with brotli crate which is in workspace! Wait: let's check if we don't have flate2 directly;
        // let's construct a valid RFC 1952 gzip frame using stored DEFLATE block (no compression needed, valid gzip!).
        let plain = br#"{"ok":true}"#;
        let mut gz = vec![
            0x1f, 0x8b, 0x08, 0x00, 0, 0, 0, 0, 0x00, 0x03, // gzip header
            0x01, // BFINAL=1, BTYPE=00 (stored block)
        ];
        let len = plain.len() as u16;
        gz.extend_from_slice(&len.to_le_bytes());
        gz.extend_from_slice(&(!len).to_le_bytes());
        gz.extend_from_slice(plain);
        // CRC32 of `{"ok":true}` = 0x5c37215b? Let's compute CRC32 in 10 lines!
        fn crc32(bytes: &[u8]) -> u32 {
            let mut crc = 0xFFFF_FFFFu32;
            for &b in bytes {
                crc ^= b as u32;
                for _ in 0..8 {
                    let mask = (crc & 1).wrapping_neg();
                    crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
                }
            }
            !crc
        }
        gz.extend_from_slice(&crc32(plain).to_le_bytes());
        gz.extend_from_slice(&(plain.len() as u32).to_le_bytes());

        let gz_copy = gz.clone();
        let addr = tokio_runtime().block_on(async move {
            let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
            let addr = listener.local_addr().expect("local_addr");
            tokio::spawn(async move {
                if let Ok((mut stream, _)) = listener.accept().await {
                    let mut buf = [0u8; 4096];
                    let _ = stream.read(&mut buf).await;
                    let header = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Encoding: gzip\r\nSet-Cookie: sid=xyz; Path=/; HttpOnly\r\nContent-Length: {}\r\n\r\n",
                        gz_copy.len()
                    );
                    let _ = stream.write_all(header.as_bytes()).await;
                    let _ = stream.write_all(&gz_copy).await;
                    let _ = stream.flush().await;
                }
            });
            addr
        });

        let result = tokio_runtime()
            .block_on(execute_request(
                format!("http://{addr}/gz"),
                HttpMethod::Get,
                RequestPayload::Empty,
                Vec::new(),
                RequestOptions::default(),
            ))
            .expect("gzip request succeeds");

        assert_eq!(result.status_code, 200);
        assert_eq!(result.raw_bytes, plain);
        assert_eq!(result.cookies.len(), 1);
        assert_eq!(result.cookies[0].name, "sid");
        assert_eq!(result.cookies[0].value, "xyz");
    }

    #[test]
    fn execute_request_sends_form_urlencoded_and_multipart() {
        let addr = tokio_runtime().block_on(async {
            let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
            let addr = listener.local_addr().expect("local_addr");
            tokio::spawn(async move {
                for _ in 0..2 {
                    if let Ok((mut stream, _)) = listener.accept().await {
                        let mut buf = Vec::new();
                        let mut chunk = [0u8; 4096];
                        let n = stream.read(&mut chunk).await.unwrap_or(0);
                        buf.extend_from_slice(&chunk[..n]);
                        let req = String::from_utf8_lossy(&buf);
                        let ok = req.contains("a=1&b=two")
                            || (req.contains("multipart/form-data") && req.contains("hello-mp"));
                        let body = if ok { "ok" } else { "bad" };
                        let resp = format!(
                            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{}",
                            body.len(),
                            body
                        );
                        let _ = stream.write_all(resp.as_bytes()).await;
                    }
                }
            });
            addr
        });

        let form_res = tokio_runtime()
            .block_on(execute_request(
                format!("http://{addr}/form"),
                HttpMethod::Post,
                RequestPayload::FormUrlEncoded(vec![
                    ("a".into(), "1".into()),
                    ("b".into(), "two".into()),
                ]),
                Vec::new(),
                RequestOptions::default(),
            ))
            .expect("form request succeeds");
        assert_eq!(form_res.raw_bytes, b"ok");

        let mut tmp = tempfile::NamedTempFile::new().expect("tmp");
        write!(tmp, "hello-mp").unwrap();
        let mp_res = tokio_runtime()
            .block_on(execute_request(
                format!("http://{addr}/mp"),
                HttpMethod::Post,
                RequestPayload::Multipart(vec![SavedMultipartField::new(
                    "upload",
                    tmp.path().to_string_lossy().to_string(),
                    true,
                    true,
                )]),
                Vec::new(),
                RequestOptions::default(),
            ))
            .expect("multipart request succeeds");
        assert_eq!(mp_res.raw_bytes, b"ok");
    }

    #[test]
    fn execute_request_preserves_binary_bytes_losslessly() {
        let payload: Vec<u8> = vec![0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0xFF, 0x00];
        let payload_copy = payload.clone();

        let addr = tokio_runtime().block_on(async move {
            let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
            let addr = listener.local_addr().expect("local_addr");
            tokio::spawn(async move {
                if let Ok((mut stream, _)) = listener.accept().await {
                    let mut buf = [0u8; 1024];
                    let _ = stream.read(&mut buf).await;
                    let header = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {}\r\n\r\n",
                        payload_copy.len()
                    );
                    let _ = stream.write_all(header.as_bytes()).await;
                    let _ = stream.write_all(&payload_copy).await;
                }
            });
            addr
        });

        let result = tokio_runtime()
            .block_on(execute_request(
                format!("http://{addr}/bin"),
                HttpMethod::Get,
                RequestPayload::Empty,
                Vec::new(),
                RequestOptions::default(),
            ))
            .expect("binary request succeeds");

        assert_eq!(result.raw_bytes, payload);
        assert_eq!(result.size_bytes, payload.len());
    }

    #[test]
    fn dropping_execute_request_aborts_inflight_tokio_task() {
        let (tx_connected, rx_connected) = tokio::sync::oneshot::channel::<()>();
        let (tx_closed, rx_closed) = tokio::sync::oneshot::channel::<()>();

        let addr = tokio_runtime().block_on(async move {
            let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
            let addr = listener.local_addr().expect("local_addr");
            tokio::spawn(async move {
                if let Ok((mut stream, _)) = listener.accept().await {
                    let _ = tx_connected.send(());
                    let mut buf = [0u8; 256];
                    loop {
                        match stream.read(&mut buf).await {
                            Ok(0) | Err(_) => {
                                let _ = tx_closed.send(());
                                break;
                            }
                            Ok(_) => {}
                        }
                    }
                }
            });
            addr
        });

        tokio_runtime().block_on(async move {
            use std::future::Future as _;

            let mut fut = Box::pin(execute_request(
                format!("http://{addr}/slow"),
                HttpMethod::Get,
                RequestPayload::Empty,
                Vec::new(),
                RequestOptions::default(),
            ));
            let mut rx_connected = Box::pin(rx_connected);

            std::future::poll_fn(|cx| {
                if fut.as_mut().poll(cx).is_ready() {
                    panic!("slow request should not complete");
                }
                rx_connected.as_mut().poll(cx)
            })
            .await
            .expect("connected");

            drop(fut);

            tokio::time::timeout(Duration::from_secs(2), rx_closed)
                .await
                .expect("server observed closed socket")
                .expect("closed signal received");
        });
    }
}
