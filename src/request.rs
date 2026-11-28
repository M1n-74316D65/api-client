use crate::types::HttpMethod;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

/// Maximum response payload kept in memory per request (16 MiB).
pub const MAX_RESPONSE_BYTES: usize = 16 * 1024 * 1024;

/// HTTP client execution policy configured in application settings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RequestOptions {
    pub timeout_secs: u64,
    pub follow_redirects: bool,
    pub allow_insecure_tls: bool,
}

impl Default for RequestOptions {
    fn default() -> Self {
        Self {
            timeout_secs: 30,
            follow_redirects: true,
            allow_insecure_tls: false,
        }
    }
}

/// Structured HTTP response returned by `execute_request`.
#[derive(Clone, Debug)]
pub struct HttpResponse {
    pub status_code: u16,
    pub status_reason: String,
    pub headers: Vec<(String, String)>,
    pub raw_bytes: Vec<u8>,
    pub size_bytes: usize,
    pub truncated: bool,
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

fn http_client(
    follow_redirects: bool,
    allow_insecure_tls: bool,
) -> Result<reqwest::Client, String> {
    static CLIENTS: OnceLock<Mutex<HashMap<(bool, bool), reqwest::Client>>> = OnceLock::new();
    let cache = CLIENTS.get_or_init(|| Mutex::new(HashMap::new()));
    let mut guard = cache
        .lock()
        .map_err(|e| format!("HTTP client cache lock poisoned: {e}"))?;

    if let Some(client) = guard.get(&(follow_redirects, allow_insecure_tls)) {
        return Ok(client.clone());
    }

    let mut builder = reqwest::Client::builder();
    if !follow_redirects {
        builder = builder.redirect(reqwest::redirect::Policy::none());
    }
    if allow_insecure_tls {
        builder = builder.danger_accept_invalid_certs(true);
    }

    let client = builder
        .build()
        .map_err(|e| format!("Failed to initialize HTTP client: {e}"))?;
    guard.insert((follow_redirects, allow_insecure_tls), client.clone());
    Ok(client)
}

/// Execute an HTTP request on the shared Tokio runtime.
/// Dropping the returned future aborts the underlying Tokio task immediately.
pub async fn execute_request(
    url: String,
    method: HttpMethod,
    body: String,
    headers: Vec<(String, String)>,
    options: RequestOptions,
) -> Result<HttpResponse, String> {
    let handle = tokio_runtime().spawn(async move {
        let client = http_client(options.follow_redirects, options.allow_insecure_tls)?;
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
            builder = builder.header(key.as_str(), value.as_str());
        }

        if !body.is_empty() && method.supports_body() {
            builder = builder.body(body);
        }

        let mut response = builder.send().await.map_err(|e| e.to_string())?;
        let status = response.status();
        let status_code = status.as_u16();
        let status_reason = status.canonical_reason().unwrap_or("Response").to_string();

        let mut response_headers = Vec::new();
        for (name, value) in response.headers() {
            let val_str = value.to_str().unwrap_or("<binary>").to_string();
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
            raw_bytes,
            size_bytes,
            truncated,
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
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    #[test]
    fn execute_request_sends_method_headers_and_body() {
        let addr = tokio_runtime().block_on(async {
            let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
            let addr = listener.local_addr().expect("local_addr");
            tokio::spawn(async move {
                if let Ok((mut stream, _)) = listener.accept().await {
                    let mut buf = [0u8; 4096];
                    let n = stream.read(&mut buf).await.unwrap_or(0);
                    let req = String::from_utf8_lossy(&buf[..n]);
                    assert!(req.starts_with("POST /items HTTP/1.1"));
                    assert!(req.to_ascii_lowercase().contains("x-test: ok"));
                    assert!(req.ends_with("{\"a\":1}"));

                    let resp = "HTTP/1.1 201 Created\r\nContent-Type: application/json\r\nContent-Length: 10\r\n\r\n{\"id\":123}";
                    let _ = stream.write_all(resp.as_bytes()).await;
                }
            });
            addr
        });

        let result = tokio_runtime()
            .block_on(execute_request(
                format!("http://{addr}/items"),
                HttpMethod::Post,
                "{\"a\":1}".to_string(),
                vec![("X-Test".to_string(), "ok".to_string())],
                RequestOptions::default(),
            ))
            .expect("request succeeds");

        assert_eq!(result.status_code, 201);
        assert_eq!(result.raw_bytes, b"{\"id\":123}");
        assert!(!result.truncated);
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
                        "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\n\r\n",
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
                String::new(),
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
                    // Blocks until client aborts/closes connection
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
                String::new(),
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

            // Dropping the future should abort the spawned Tokio task and close the socket promptly.
            drop(fut);

            tokio::time::timeout(Duration::from_secs(2), rx_closed)
                .await
                .expect("server observed closed socket")
                .expect("closed signal received");
        });
    }
}
