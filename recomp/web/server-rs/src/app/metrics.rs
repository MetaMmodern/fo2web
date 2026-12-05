//! Fixed, first-party Umami collection routes. No inbound cookies, credentials, arbitrary paths or redirects.
use std::time::{Duration, Instant};

use bytes::Bytes;
use nfsu2_headers::Cache;
use nfsu2_http::{Request, Response};
use nfsu2_util::Rate;
use reqwest::{Client, Url};
use serde_json::Value;
use tokio::sync::{Mutex, Semaphore};

use super::{App, Res, finish, send};

const BODY_LIMIT: usize = 16 << 10;
const SCRIPT_LIMIT: usize = 512 << 10;

#[derive(Clone)]
pub(crate) struct Config {
    base: Url,
    pub website: String,
}

impl Config {
    pub fn parse(base: Option<String>, website: Option<String>) -> Option<Self> {
        let base = Url::parse(base?.trim()).ok()?;
        let website = website?.trim().to_string();
        if !matches!(base.scheme(), "http" | "https")
            || base.host_str().is_none()
            || !base.username().is_empty()
            || base.password().is_some()
            || base.query().is_some()
            || base.fragment().is_some()
            || base.path() != "/"
            || !valid_id(&website)
        {
            return None;
        }
        Some(Self { base, website })
    }
}

fn valid_id(id: &str) -> bool {
    id.len() == 36 && id.bytes().enumerate().all(|(i, b)| if [8, 13, 18, 23].contains(&i) { b == b'-' } else { b.is_ascii_hexdigit() })
}

#[derive(Clone)]
struct Reply {
    status: u16,
    headers: Vec<(String, String)>,
    body: Bytes,
}

pub(crate) struct Metrics {
    config: Config,
    client: Client,
    script: Mutex<Option<(Instant, Reply)>>,
    slots: Semaphore,
    rate: Rate,
}

impl Metrics {
    pub fn new(config: Config) -> Option<Self> {
        let client = Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .connect_timeout(Duration::from_secs(1))
            .timeout(Duration::from_secs(3))
            .pool_max_idle_per_host(4)
            .build()
            .ok()?;
        Some(Self { config, client, script: Mutex::new(None), slots: Semaphore::new(16), rate: Rate::new(30.0, 1.0) })
    }

    async fn script(&self, q: &Request) -> Result<Reply, u16> {
        let mut cached = self.script.lock().await;
        if let Some((at, reply)) = cached.as_ref()
            && at.elapsed() < Duration::from_secs(60)
        {
            return Ok(conditional(reply.clone(), q));
        }
        let mut req = self.client.get(self.config.base.join("script.js").map_err(|_| 502u16)?);
        if let Some((_, reply)) = cached.as_ref() {
            for (name, value) in &reply.headers {
                if name == "etag" {
                    req = req.header("if-none-match", value);
                }
                if name == "last-modified" {
                    req = req.header("if-modified-since", value);
                }
            }
        } else {
            for name in ["if-none-match", "if-modified-since"] {
                if let Some(value) = q.headers.get(name) {
                    req = req.header(name, value);
                }
            }
        }
        let upstream = req.send().await.map_err(upstream_error)?;
        let status = upstream.status().as_u16();
        if status == 304
            && let Some((at, reply)) = cached.as_mut()
        {
            *at = Instant::now();
            return Ok(conditional(reply.clone(), q));
        }
        if status != 200 && status != 304 {
            return Err(502);
        }
        let headers = response_headers(&upstream, true);
        if status == 200 && !headers.iter().any(|(k, v)| k == "content-type" && (v.contains("javascript") || v.contains("ecmascript"))) {
            return Err(502);
        }
        let body = bounded(upstream, SCRIPT_LIMIT).await?;
        let reply = Reply { status, headers, body };
        if status == 200 && !reply.headers.iter().any(|(k, v)| k == "cache-control" && (v.contains("no-store") || v.contains("no-cache"))) {
            *cached = Some((Instant::now(), reply.clone()));
        }
        Ok(conditional(reply, q))
    }
}

fn conditional(mut reply: Reply, q: &Request) -> Reply {
    let etag = reply.headers.iter().find(|(k, _)| k == "etag").map(|(_, v)| v.as_str());
    let modified = reply.headers.iter().find(|(k, _)| k == "last-modified").map(|(_, v)| v.as_str());
    if etag.is_some_and(|tag| nfsu2_headers::etag_matches(q.headers.get("if-none-match"), tag))
        || (q.headers.get("if-none-match").is_none() && modified.is_some() && modified == q.headers.get("if-modified-since"))
    {
        reply.status = 304;
        reply.body = Bytes::new();
    }
    reply
}

fn upstream_error(e: reqwest::Error) -> u16 {
    if e.is_timeout() { 504 } else { 502 }
}

async fn bounded(mut res: reqwest::Response, limit: usize) -> Result<Bytes, u16> {
    let mut body = Vec::new();
    while let Some(chunk) = res.chunk().await.map_err(upstream_error)? {
        if chunk.len() > limit.saturating_sub(body.len()) {
            return Err(502);
        }
        body.extend_from_slice(&chunk);
    }
    Ok(Bytes::from(body))
}

fn response_headers(res: &reqwest::Response, script: bool) -> Vec<(String, String)> {
    let names: &[&str] = if script { &["content-type", "cache-control", "etag", "last-modified", "expires"] } else { &["content-type"] };
    names.iter().filter_map(|name| res.headers().get(*name)?.to_str().ok().map(|v| (name.to_string(), v.to_string()))).collect()
}

// Validate without rewriting the official tracker body. Reject server-side API overrides and identification.
fn valid_event(body: &[u8], website: &str) -> bool {
    let Ok(v) = serde_json::from_slice::<Value>(body) else { return false };
    let Some(p) = v.get("payload").and_then(Value::as_object) else { return false };
    v.get("type").and_then(Value::as_str) == Some("event")
        && p.get("website").and_then(Value::as_str) == Some(website)
        && p.get("url").is_some_and(Value::is_string)
        && !["ip", "userAgent", "id", "salt", "pixel", "link", "timestamp", "browser", "os", "device"].iter().any(|k| p.contains_key(*k))
}

impl App {
    pub(super) async fn metrics(&self, q: &mut Request, s: &mut Response, path: &str) -> Res {
        let collection = path == "/metrics/api/send";
        let method = if collection { "POST" } else { "GET" };
        if q.method != method {
            return self.plain(q, s, 405, "Method not allowed", &[("allow", method), ("connection", "close")], Cache::Store, true).await;
        }
        if !collection && (q.headers.get("content-length").is_some_and(|v| v != "0") || q.headers.get("transfer-encoding").is_some()) {
            return self.plain(q, s, 413, "Too large", &[("connection", "close")], Cache::Store, true).await;
        }
        if path == "/metrics/config.json" {
            let body = serde_json::json!({ "website_id": self.metrics.as_ref().map(|m| &m.config.website) }).to_string();
            return self.plain(q, s, 200, &body, &[("content-type", "application/json")], Cache::Store, true).await;
        }
        let Some(m) = &self.metrics else { return self.not_found(q, s).await };
        let result = tokio::time::timeout(Duration::from_secs(4), async {
            let _slot = m.slots.try_acquire().map_err(|_| 429u16)?;
            if !collection {
                return m.script(q).await;
            }
            if !self.own_page(q) {
                return Err(403);
            }
            let (ip, key, site) = self.client(q);
            if !m.rate.take(&key, &site) {
                return Err(429);
            }
            if q.headers.get("content-type").unwrap_or("").split(';').next().unwrap_or("").trim() != "application/json" {
                return Err(415);
            }
            let body = q.read_body(BODY_LIMIT).await.map_err(|e| match e {
                nfsu2_http::BodyError::TooLarge => 413u16,
                nfsu2_http::BodyError::Broken => 400u16,
            })?;
            if !valid_event(&body, &m.config.website) {
                return Err(400);
            }
            if q.headers.get("x-umami-website-id").is_some_and(|id| id != m.config.website) {
                return Err(400);
            }
            let mut req = m
                .client
                .post(m.config.base.join("api/send").map_err(|_| 502u16)?)
                .header("content-type", q.headers.get("content-type").unwrap_or("application/json"))
                .header("x-forwarded-for", ip)
                .header("x-umami-website-id", &m.config.website)
                .body(body);
            for name in ["user-agent", "x-umami-cache", "x-umami-hostname"] {
                if let Some(value) = q.headers.get(name) {
                    req = req.header(name, value);
                }
            }
            let upstream = req.send().await.map_err(upstream_error)?;
            let status = upstream.status().as_u16();
            // Redirects and upstream errors may contain internal URLs or diagnostic details.
            if (300..400).contains(&status) || status >= 500 {
                return Err(502);
            }
            let headers = response_headers(&upstream, false);
            let body = bounded(upstream, BODY_LIMIT).await?;
            Ok(Reply { status, headers, body })
        })
        .await
        .unwrap_or(Err(504));
        let reply = match result {
            Ok(reply) => reply,
            Err(code) => return self.plain(q, s, code, "Metrics unavailable", &[("connection", "close")], Cache::Store, true).await,
        };
        let mut h = self.headers(q, Cache::Store, true);
        if !collection {
            h.set("cache-control", "private, max-age=60");
        }
        for (k, v) in reply.headers {
            h.set(&k, v);
        }
        if collection {
            h.set("cache-control", "private, no-store");
        }
        h.set("content-length", reply.body.len().to_string());
        s.head(reply.status, h.0);
        send(s, &reply.body).await?;
        finish(s).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "12a59d79-c8fb-4cab-bcf7-49b0f9b8d01a";

    #[test]
    fn optional_config_is_fail_closed() {
        for base in [
            None,
            Some(""),
            Some("file:///etc/passwd"),
            Some("http://u:p@localhost"),
            Some("http://localhost/path"),
            Some("http://localhost/?url=x"),
        ] {
            assert!(Config::parse(base.map(str::to_string), Some(ID.into())).is_none());
        }
        assert!(Config::parse(Some("http://localhost:3100".into()), None).is_none());
        assert!(Config::parse(Some("http://localhost:3100".into()), Some("invalid".into())).is_none());
        assert!(Config::parse(Some("http://localhost:3100".into()), Some(ID.into())).is_some());
    }

    #[test]
    fn only_configured_tracker_events() {
        let body = |extra: &str| format!(r#"{{"type":"event","payload":{{"website":"{ID}","url":"/"{extra}}}}}"#);
        assert!(valid_event(body("").as_bytes(), ID));
        assert!(!valid_event(body("").as_bytes(), "other"));
        for extra in [r#","ip":"1.2.3.4""#, r#","id":"player""#, r#","pixel":"other""#] {
            assert!(!valid_event(body(extra).as_bytes(), ID));
        }
        assert!(!valid_event(b"not json", ID));
    }

    #[test]
    fn untrusted_socket_peers_cannot_supply_client_ip() {
        struct Peer;
        impl nfsu2_headers::Req for Peer {
            fn peer(&self) -> &str {
                "203.0.113.9"
            }
            fn header(&self, _: &str) -> Option<&str> {
                Some("198.51.100.66")
            }
            fn encrypted(&self) -> bool {
                false
            }
        }
        let trust = nfsu2_headers::ProxyTrust::parse("").unwrap();
        assert_eq!(nfsu2_headers::client_ip(&Peer, &trust, "x-forwarded-for"), "203.0.113.9");
    }

    // A bounded fake upstream, not a game session or a real analytics service.
    async fn upstream(response: &'static [u8], delay: Duration) -> (Config, tokio::task::JoinHandle<Vec<u8>>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let task = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut bytes = Vec::new();
            loop {
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).await.unwrap();
                if n == 0 {
                    break;
                }
                bytes.extend_from_slice(&buf[..n]);
                if let Some(end) = bytes.windows(4).position(|x| x == b"\r\n\r\n") {
                    let head = String::from_utf8_lossy(&bytes[..end]).to_lowercase();
                    let length =
                        head.lines().find_map(|l| l.strip_prefix("content-length: ")).and_then(|l| l.parse::<usize>().ok()).unwrap_or(0);
                    if bytes.len() >= end + 4 + length {
                        break;
                    }
                }
            }
            tokio::time::sleep(delay).await;
            let _ = stream.write_all(response).await;
            bytes
        });
        (Config::parse(Some(format!("http://{addr}")), Some(ID.into())).unwrap(), task)
    }

    #[tokio::test]
    async fn official_script_is_cached_and_conditional() {
        use super::super::testkit::Kit;
        let (config, received) = upstream(b"HTTP/1.1 200 OK\r\nContent-Type: application/javascript\r\nCache-Control: public, max-age=60\r\nETag: \"tracker\"\r\nLast-Modified: Wed, 01 Jan 2025 00:00:00 GMT\r\nX-Frame-Options: DENY\r\nContent-Length: 16\r\nConnection: close\r\n\r\nwindow.umami={};", Duration::ZERO).await;
        let kit = Kit::start_metrics(config).await;
        let reply = kit.get("/metrics.js?url=http://attacker.invalid", &[]).await;
        assert_eq!(reply.status, 200);
        assert_eq!(reply.body, b"window.umami={};");
        assert_eq!(reply.header("content-type"), Some("application/javascript"));
        assert_eq!(reply.header("etag"), Some("\"tracker\""));
        assert!(reply.header("content-security-policy").unwrap().contains("connect-src 'self'"));
        let req = String::from_utf8(received.await.unwrap()).unwrap();
        assert!(req.starts_with("GET /script.js HTTP/1.1"));
        assert!(!req.contains("attacker"));
        assert_eq!(kit.get("/metrics.js", &[("if-none-match", "\"tracker\"")]).await.status, 304);
        assert_eq!(kit.get("/metrics.js", &[("if-modified-since", "Wed, 01 Jan 2025 00:00:00 GMT")]).await.status, 304);
    }

    #[tokio::test]
    async fn collection_preserves_session_body_and_safe_headers() {
        use super::super::testkit::Kit;
        let (config, received) = upstream(b"HTTP/1.1 202 Accepted\r\nContent-Type: application/json\r\nSet-Cookie: secret=bad\r\nCache-Control: public\r\nContent-Length: 17\r\nConnection: close\r\n\r\n{\"cache\":\"token\"}", Duration::ZERO).await;
        let kit = Kit::start_metrics(config).await;
        let body = format!(r#"{{"type":"event","payload":{{"website":"{ID}","url":"/","name":"play_clicked"}}}}"#);
        let reply = kit
            .request(
                "POST",
                "/metrics/api/send",
                &[
                    ("content-type", "application/json"),
                    ("user-agent", "Test Browser"),
                    ("x-umami-cache", "previous"),
                    ("cookie", "private=secret"),
                    ("authorization", "Bearer secret"),
                    ("x-real-ip", "203.0.113.7"),
                    // Loopback is trusted; rightmost untrusted hop wins, not a spoofed leftmost entry.
                    ("x-forwarded-for", "198.51.100.66, 203.0.113.8"),
                ],
                body.as_bytes(),
            )
            .await;
        assert_eq!(reply.status, 202);
        assert_eq!(reply.body, b"{\"cache\":\"token\"}");
        assert_eq!(reply.header("cache-control"), Some("private, no-store"));
        assert_eq!(reply.header("set-cookie"), None);
        let req = String::from_utf8(received.await.unwrap()).unwrap().to_lowercase();
        assert!(req.starts_with("post /api/send http/1.1"));
        assert!(req.ends_with(&body.to_lowercase()));
        assert!(req.contains("user-agent: test browser\r\n"));
        assert!(req.contains("x-umami-cache: previous\r\n"));
        assert!(req.contains("x-forwarded-for: 203.0.113.8\r\n"));
        for forbidden in ["198.51.100.66", "x-real-ip", "private=secret", "bearer secret"] {
            assert!(!req.contains(forbidden));
        }
    }

    #[tokio::test]
    async fn invalid_and_disabled_requests_do_not_reach_upstream() {
        use super::super::testkit::Kit;
        let disabled = Kit::start(&[], |_| {}).await;
        assert_eq!(disabled.get("/metrics.js", &[]).await.status, 404);
        let config = disabled.get("/metrics/config.json", &[]).await;
        assert_eq!(serde_json::from_slice::<Value>(&config.body).unwrap()["website_id"], Value::Null);
        let kit = Kit::start_metrics(Config::parse(Some("http://127.0.0.1:1".into()), Some(ID.into())).unwrap()).await;
        assert_eq!(kit.get("/metrics/api/send", &[]).await.status, 405);
        assert_eq!(kit.request("POST", "/metrics/api/send", &[("content-type", "text/plain")], b"{}").await.status, 415);
        assert_eq!(kit.request("POST", "/metrics/api/send", &[("content-type", "application/json")], b"{}").await.status, 400);
        let wrong = br#"{"type":"event","payload":{"website":"other","url":"/"}}"#;
        assert_eq!(kit.request("POST", "/metrics/api/send", &[("content-type", "application/json")], wrong).await.status, 400);
        assert_eq!(
            kit.request(
                "POST",
                "/metrics/api/send",
                &[("content-type", "application/json"), ("origin", "https://attacker.invalid")],
                wrong
            )
            .await
            .status,
            403
        );
        assert_eq!(
            kit.request("POST", "/metrics/api/send", &[("content-type", "application/json")], &vec![b'x'; BODY_LIMIT + 1]).await.status,
            413
        );
        assert_eq!(kit.get("/metrics.js", &[]).await.status, 502);
        assert_eq!(kit.get("/", &[]).await.status, 200, "analytics is not an application dependency");
        assert_eq!(kit.get("/metrics/anything", &[]).await.status, 404);
    }

    #[tokio::test]
    async fn upstream_timeout_is_bounded() {
        use super::super::testkit::Kit;
        let (config, task) = upstream(b"", Duration::from_secs(4)).await;
        let kit = Kit::start_metrics(config).await;
        let start = Instant::now();
        assert_eq!(kit.get("/metrics.js", &[]).await.status, 504);
        assert!(start.elapsed() < Duration::from_secs(4));
        assert_eq!(kit.get("/", &[]).await.status, 200);
        task.abort();
    }
}
