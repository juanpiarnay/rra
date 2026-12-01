//! The Rust twin of `app/server.js`: same routes, same JSON, backed by the port.
use serde_json::{Value, json};

/// `URLSearchParams` decoding: `+` is a space, valid `%XX` escapes are decoded, anything else
/// is kept as is, and the bytes are read as UTF-8 with replacement characters.
fn decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < b.len() && b[i + 1].is_ascii_hexdigit() && b[i + 2].is_ascii_hexdigit() => {
                let hex = std::str::from_utf8(&b[i + 1..i + 3]).unwrap_or("00");
                out.push(u8::from_str_radix(hex, 16).unwrap_or(0));
                i += 2;
            }
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn query(url: &str, key: &str) -> Value {
    let q = url.split_once('?').map_or("", |(_, q)| q);
    let q = q.split_once('#').map_or(q, |(q, _)| q);
    for pair in q.split('&') {
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        if decode(k) == key {
            return Value::String(decode(v));
        }
    }
    Value::Null
}

fn reply(status: u16, body: &Value) -> tiny_http::Response<std::io::Cursor<Vec<u8>>> {
    let mut r = tiny_http::Response::from_data(body.to_string().into_bytes()).with_status_code(status);
    if let Ok(h) = tiny_http::Header::from_bytes(&b"content-type"[..], &b"application/json"[..]) {
        r = r.with_header(h);
    }
    r
}

fn handle(method: &str, url: &str, body: &str) -> (u16, Value) {
    let path = url.split(['?', '#']).next().unwrap_or("");
    let loose = query(url, "loose") == Value::String("1".into());
    let call = |f: &str, args: &[Value]| semver_port::call(f, args);
    let result = match (method, path) {
        ("GET", "/valid") => call("valid", &[query(url, "v"), Value::Bool(loose)]),
        ("GET", "/coerce") => call("coerce", &[query(url, "v")]),
        ("GET", "/satisfies") => call("satisfies", &[query(url, "v"), query(url, "r"), Value::Bool(loose)]),
        ("POST", "/resolve") => {
            let Ok(input) = serde_json::from_str::<Value>(body) else {
                return (400, json!({ "error": "invalid JSON" }));
            };
            if !input["versions"].is_array() || !input["range"].is_string() {
                return (422, json!({ "error": "expected {versions: string[], range: string}" }));
            }
            call("maxSatisfying", &[input["versions"].clone(), input["range"].clone()])
        }
        _ => return (404, json!({ "error": "not found" })),
    };
    match result {
        Ok(v) => (200, json!({ "result": v })),
        Err(e) => (400, json!({ "error": e.to_string() })),
    }
}

fn main() {
    let port = std::env::var("PORT").unwrap_or_else(|_| "3001".into());
    let Ok(server) = tiny_http::Server::http(format!("127.0.0.1:{port}")) else {
        eprintln!("cannot listen on {port}");
        std::process::exit(1);
    };
    for mut req in server.incoming_requests() {
        let mut body = String::new();
        let _ = req.as_reader().read_to_string(&mut body);
        let (status, v) = handle(req.method().as_str(), req.url(), &body);
        let _ = req.respond(reply(status, &v));
    }
}
