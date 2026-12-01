//! HTTP is just another driver.
//!
//! - [`serve_driver`] speaks the JSONL driver protocol on stdin/stdout and replays each request
//!   against a base URL, so `rra capture`, `verify`, `fuzz` and `gate` work on any HTTP server,
//!   in any language, unchanged: `{"fn": "GET", "args": ["/satisfies?v=1.2.3&r=^1"]}` →
//!   `{"ok": {"status": 200, "type": "application/json", "body": true}}`.
//! - [`proxy`] sits in front of the original server: `record` real traffic as requests,
//!   `shadow` it to the Rust server and log every difference (ready for `rra promote`), or
//!   `route` chosen endpoints to Rust with fallback to the original if Rust is unreachable.
//!
//! Responses are compared on status, media type (without parameters) and body (parsed when
//! JSON, so key order and whitespace don't matter). Headers like `Date` are ignored.

use serde_json::{Value, json};
use std::fmt::Write as _;
use std::io::{BufRead, BufReader, Read, Write};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .proxy(None)
        .timeout_global(Some(std::time::Duration::from_secs(30)))
        .build()
        .into()
}

/// A response reduced to what we compare.
#[derive(Debug, Clone, PartialEq)]
pub struct Reply {
    /// Status code.
    pub status: u16,
    /// `Content-Type`, as sent.
    pub content_type: String,
    /// Raw body.
    pub body: Vec<u8>,
}

impl Reply {
    /// Normalised JSON form used in recordings and comparisons.
    #[must_use]
    pub fn to_json(&self) -> Value {
        let media = self
            .content_type
            .split(';')
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        let text = String::from_utf8_lossy(&self.body).into_owned();
        let body = if media.contains("json") {
            serde_json::from_str(&text).unwrap_or(Value::String(text))
        } else {
            Value::String(text)
        };
        json!({ "status": self.status, "type": media, "body": body })
    }
}

/// Send one request to `base`. `path` includes the query string.
pub fn send(
    agent: &ureq::Agent,
    base: &str,
    method: &str,
    path: &str,
    body: Option<&[u8]>,
    content_type: Option<&str>,
) -> Result<Reply, String> {
    let url = format!("{}{}", base.trim_end_matches('/'), path);
    let mut b = ureq::http::Request::builder().method(method).uri(&url);
    if let Some(ct) = content_type {
        b = b.header("content-type", ct);
    }
    let req = b
        .body(body.map(<[u8]>::to_vec).unwrap_or_default())
        .map_err(|e| format!("bad request: {e}"))?;
    let mut resp = agent.run(req).map_err(|e| e.to_string())?;
    let status = resp.status().as_u16();
    let content_type = resp
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    let mut body = Vec::new();
    resp.body_mut()
        .as_reader()
        .read_to_end(&mut body)
        .map_err(|e| e.to_string())?;
    Ok(Reply {
        status,
        content_type,
        body,
    })
}

/// Percent-encode what a standards-compliant client (browser `fetch`, WHATWG URL) would
/// encode before sending: controls, space, `"` `<` `>` `` ` `` `{` `}` and every non-ASCII byte.
/// Existing `%XX` escapes and delimiters are left alone. Fuzzed paths are therefore sent the way
/// real clients would send them, not as raw bytes no client produces.
#[must_use]
pub fn client_encode(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    for &b in path.as_bytes() {
        if b <= 0x20 || b >= 0x7F || matches!(b, b'"' | b'<' | b'>' | b'`' | b'{' | b'}') {
            let _ = write!(out, "%{b:02X}");
        } else {
            out.push(char::from(b));
        }
    }
    out
}

/// Turn a request's `args` into a body and content type:
/// `[path]`, `[path, json]` (sent as `application/json`), `[path, "text"]` (`text/plain`), or
/// `[path, "raw body", "content/type"]` to send any bytes with any (or, with `null`, no)
/// content type: invalid JSON, forms, charsets.
fn body_of(args: &[Value]) -> (Option<Vec<u8>>, Option<String>) {
    let raw = |v: &Value| match v {
        Value::String(s) => s.clone().into_bytes(),
        other => other.to_string().into_bytes(),
    };
    match (args.get(1), args.get(2)) {
        (None | Some(Value::Null), None) | (None, Some(_)) => (None, None),
        (Some(b), Some(Value::String(ct))) => (Some(raw(b)), Some(ct.clone())),
        (Some(b), Some(Value::Null)) => (Some(raw(b)), None),
        (Some(Value::String(s)), _) => (Some(s.clone().into_bytes()), Some("text/plain".into())),
        (Some(v), _) => (Some(v.to_string().into_bytes()), Some("application/json".into())),
    }
}

/// Run the HTTP driver: JSONL requests on stdin, replayed against `base`, JSONL out.
pub fn serve_driver(base: &str) -> std::io::Result<()> {
    let agent = agent();
    let mut input = BufReader::new(std::io::stdin().lock());
    let mut out = std::io::BufWriter::new(std::io::stdout().lock());
    let mut line = String::new();
    loop {
        line.clear();
        if input.read_line(&mut line)? == 0 {
            break;
        }
        let Ok(r) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let id = r["id"].clone();
        let method = r["fn"].as_str().unwrap_or("GET");
        let empty = Vec::new();
        let args = r["args"].as_array().unwrap_or(&empty);
        let path = client_encode(args.first().and_then(Value::as_str).unwrap_or("/"));
        let (body, ct) = body_of(args);
        let resp = match send(&agent, base, method, &path, body.as_deref(), ct.as_deref()) {
            Ok(rep) => json!({ "id": id, "ok": rep.to_json() }),
            Err(e) => json!({ "id": id, "error": format!("rra: http: {e}") }),
        };
        serde_json::to_writer(&mut out, &resp)?;
        out.write_all(b"\n")?;
        if input.buffer().is_empty() {
            out.flush()?;
        }
    }
    out.flush()
}

/// Proxy mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Forward to the original and log each request.
    Record,
    /// Forward to the original, compare with the candidate, log differences.
    Shadow,
    /// Send matching routes to the candidate (fallback to the original), the rest to the original.
    Route,
}

/// Proxy configuration.
#[derive(Debug, Clone)]
pub struct ProxyConfig {
    /// Address to listen on, e.g. `127.0.0.1:8080`.
    pub listen: String,
    /// Original server base URL.
    pub original: String,
    /// Candidate (Rust) server base URL.
    pub candidate: Option<String>,
    /// Mode.
    pub mode: Mode,
    /// For `Route`: `METHOD /prefix` rules (e.g. `GET /satisfies`); `*` matches any method.
    pub routes: Vec<(String, String)>,
    /// Where to append recordings / shadow logs.
    pub log: std::path::PathBuf,
    /// Stop after this many requests (for scripts and tests); 0 = run forever.
    pub max_requests: u64,
}

fn append(path: &std::path::Path, v: &Value, lock: &Mutex<()>) {
    let _g = lock.lock();
    if let Some(d) = path.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(f, "{v}");
    }
}

fn respond(req: tiny_http::Request, reply: &Reply) {
    let mut out = tiny_http::Response::from_data(reply.body.clone()).with_status_code(reply.status);
    if !reply.content_type.is_empty() {
        if let Ok(h) = tiny_http::Header::from_bytes(&b"Content-Type"[..], reply.content_type.as_bytes()) {
            out = out.with_header(h);
        }
    }
    let _ = req.respond(out);
}

fn routed(cfg: &ProxyConfig, method: &str, path: &str) -> bool {
    cfg.routes
        .iter()
        .any(|(m, p)| (m == "*" || m.eq_ignore_ascii_case(method)) && path.starts_with(p.as_str()))
}

/// Run the proxy until `max_requests` (or forever). Returns how many requests were handled.
pub fn proxy(cfg: &ProxyConfig) -> Result<u64, String> {
    let server = tiny_http::Server::http(&cfg.listen).map_err(|e| e.to_string())?;
    let agent = agent();
    let seq = Arc::new(AtomicU64::new(0));
    let lock = Arc::new(Mutex::new(()));
    let mut handled = 0u64;
    for mut req in server.incoming_requests() {
        let method = req.method().as_str().to_string();
        let path = req.url().to_string();
        let ct = req
            .headers()
            .iter()
            .find(|h| h.field.equiv("Content-Type"))
            .map(|h| h.value.as_str().to_string());
        let mut body = Vec::new();
        let _ = req.as_reader().read_to_end(&mut body);
        let id = seq.fetch_add(1, Ordering::SeqCst) + 1;
        let body_arg = if body.is_empty() {
            Value::Null
        } else if ct.as_deref().is_some_and(|c| c.contains("json")) {
            serde_json::from_slice(&body)
                .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&body).into_owned()))
        } else {
            Value::String(String::from_utf8_lossy(&body).into_owned())
        };
        let args = json!([path, body_arg]);
        let b = (!body.is_empty()).then_some(body.as_slice());

        let to_candidate = cfg.mode == Mode::Route && routed(cfg, &method, &path);
        let primary = if to_candidate {
            let cand = cfg.candidate.as_deref().unwrap_or(&cfg.original);
            match send(&agent, cand, &method, &path, b, ct.as_deref()) {
                Ok(r) => Ok(r),
                Err(e) => {
                    append(
                        &cfg.log,
                        &json!({ "id": id, "fn": method, "args": args, "fallback": e }),
                        &lock,
                    );
                    send(&agent, &cfg.original, &method, &path, b, ct.as_deref())
                }
            }
        } else {
            send(&agent, &cfg.original, &method, &path, b, ct.as_deref())
        };
        match &primary {
            Ok(rep) => respond(req, rep),
            Err(e) => {
                let _ = req.respond(
                    tiny_http::Response::from_string(format!("rra proxy: {e}")).with_status_code(502),
                );
            }
        }
        match cfg.mode {
            Mode::Record => append(&cfg.log, &json!({ "id": id, "fn": method, "args": args }), &lock),
            Mode::Shadow => {
                if let (Ok(orig), Some(cand)) = (&primary, cfg.candidate.as_deref()) {
                    let expect = json!({ "ok": orig.to_json() });
                    let actual = match send(&agent, cand, &method, &path, b, ct.as_deref()) {
                        Ok(r) => json!({ "ok": r.to_json() }),
                        Err(e) => json!({ "error": format!("rra: http: {e}") }),
                    };
                    if actual != expect {
                        append(
                            &cfg.log,
                            &json!({ "id": id, "fn": method, "args": args, "expect": expect, "actual": actual }),
                            &lock,
                        );
                    }
                }
            }
            Mode::Route => {}
        }
        handled += 1;
        if cfg.max_requests > 0 && handled >= cfg.max_requests {
            break;
        }
    }
    Ok(handled)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn json_bodies_compare_structurally_and_media_type_drops_parameters() {
        let a = Reply {
            status: 200,
            content_type: "application/json; charset=utf-8".into(),
            body: br#"{"a":1,"b":[true]}"#.to_vec(),
        };
        let b = Reply {
            status: 200,
            content_type: "Application/JSON".into(),
            body: b"{ \"b\": [true], \"a\": 1 }".to_vec(),
        };
        assert_eq!(a.to_json(), b.to_json());
        assert_eq!(a.to_json()["type"], "application/json");
    }

    #[test]
    fn invalid_json_body_is_kept_as_text() {
        let r = Reply {
            status: 400,
            content_type: "application/json".into(),
            body: b"{oops".to_vec(),
        };
        assert_eq!(r.to_json()["body"], "{oops");
    }

    #[test]
    fn client_encode_matches_what_fetch_sends() {
        assert_eq!(client_encode("/v?x=1 2&y=é"), "/v?x=1%202&y=%C3%A9");
        assert_eq!(client_encode("/a%20b?<{`}>\""), "/a%20b?%3C%7B%60%7D%3E%22");
        assert_eq!(client_encode("/ok?a=b&c=d#f"), "/ok?a=b&c=d#f");
    }

    #[test]
    fn route_rules_match_method_and_prefix() {
        let cfg = ProxyConfig {
            listen: String::new(),
            original: String::new(),
            candidate: None,
            mode: Mode::Route,
            routes: vec![("GET".into(), "/satisfies".into()), ("*".into(), "/v2/".into())],
            log: std::path::PathBuf::new(),
            max_requests: 0,
        };
        assert!(routed(&cfg, "get", "/satisfies?v=1"));
        assert!(!routed(&cfg, "POST", "/satisfies"));
        assert!(routed(&cfg, "DELETE", "/v2/x"));
        assert!(!routed(&cfg, "GET", "/valid"));
    }

    /// A server answering one request per body, in order.
    fn serve(bodies: &[&'static str]) -> String {
        let server = tiny_http::Server::http("127.0.0.1:0").unwrap();
        let addr = format!("http://{}", server.server_addr().to_ip().unwrap());
        let bodies = bodies.to_vec();
        std::thread::spawn(move || {
            for (req, body) in server.incoming_requests().zip(bodies) {
                let h =
                    tiny_http::Header::from_bytes(&b"Content-Type"[..], &b"application/json"[..]).unwrap();
                let _ = req.respond(tiny_http::Response::from_string(body).with_header(h));
            }
        });
        addr
    }

    fn free_port() -> String {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        l.local_addr().unwrap().to_string()
    }

    #[test]
    fn shadow_logs_only_differences_and_route_falls_back() {
        let dir = std::env::temp_dir().join(format!("rra-http-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let original = serve(&[r#"{"v":1}"#; 3]);
        // Same JSON with different spacing (not a difference), then a real difference.
        let candidate = serve(&[r#"{ "v" : 1 }"#, r#"{"v":2}"#]);
        let listen = free_port();
        let cfg = ProxyConfig {
            listen: listen.clone(),
            original: original.clone(),
            candidate: Some(candidate.clone()),
            mode: Mode::Shadow,
            routes: vec![],
            log: dir.join("shadow.jsonl"),
            max_requests: 2,
        };
        let t = std::thread::spawn(move || proxy(&cfg));
        std::thread::sleep(std::time::Duration::from_millis(200));
        let a = agent();
        for _ in 0..2 {
            let r = send(&a, &format!("http://{listen}"), "GET", "/x", None, None).unwrap();
            assert_eq!(r.to_json()["body"]["v"], 1);
        }
        assert_eq!(t.join().unwrap().unwrap(), 2);
        let log = std::fs::read_to_string(dir.join("shadow.jsonl")).unwrap();
        assert_eq!(
            log.lines().count(),
            1,
            "only the request the candidate failed: {log}"
        );

        // Route: candidate unreachable -> the original answers, the fallback is logged.
        let listen = free_port();
        let cfg = ProxyConfig {
            listen: listen.clone(),
            original,
            candidate: Some(format!("http://{}", free_port())),
            mode: Mode::Route,
            routes: vec![("GET".into(), "/x".into())],
            log: dir.join("route.jsonl"),
            max_requests: 1,
        };
        let t = std::thread::spawn(move || proxy(&cfg));
        std::thread::sleep(std::time::Duration::from_millis(200));
        let r = send(&a, &format!("http://{listen}"), "GET", "/x", None, None).unwrap();
        assert_eq!(r.status, 200);
        t.join().unwrap().unwrap();
        let log = std::fs::read_to_string(dir.join("route.jsonl")).unwrap();
        assert!(log.contains("\"fallback\""), "{log}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod body_tests {
    use super::*;

    #[test]
    fn bodies_and_content_types() {
        assert_eq!(body_of(&[json!("/x")]), (None, None));
        assert_eq!(
            body_of(&[json!("/x"), json!({"a": 1})]).1.as_deref(),
            Some("application/json")
        );
        assert_eq!(
            body_of(&[json!("/x"), json!("hi")]).1.as_deref(),
            Some("text/plain")
        );
        let (b, ct) = body_of(&[json!("/x"), json!("{\"e\": Infinity}"), json!("application/json")]);
        assert_eq!(
            (b.unwrap(), ct.as_deref()),
            (b"{\"e\": Infinity}".to_vec(), Some("application/json"))
        );
        assert_eq!(body_of(&[json!("/x"), json!("a=1"), Value::Null]).1, None);
    }
}
