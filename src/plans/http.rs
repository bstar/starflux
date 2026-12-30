//! Small same-origin HTTP/1.1 surface. One bounded request per connection.
//! No directory serving, redirects, cross-origin requests or automation relay.
use super::access::{Server, Session};
use super::*;
use std::{collections::BTreeMap, net::TcpStream};

const API: &str = "/plans-api/v1/";
const MAX_HEADER: usize = 16_384;
const MAX_BODY: usize = 65_536;
const HTML: &str = include_str!("../../design/plans/index.html");
const JS: &str = concat!(
    "(()=>{'use strict';\n",
    include_str!("../../design/plans/base.js"),
    "\n",
    include_str!("../../design/plans/session.js"),
    "\n",
    include_str!("../../design/plans/shell.js"),
    "\n",
    include_str!("../../design/plans/agents.js"),
    "\n",
    include_str!("../../design/plans/tasks.js"),
    "\n",
    include_str!("../../design/plans/analysis.js"),
    "\n",
    include_str!("../../design/plans/actions.js"),
    "\n",
    include_str!("../../design/plans/board-model.js"),
    "\n",
    include_str!("../../design/plans/board.js"),
    "\n",
    include_str!("../../design/plans/ticket.js"),
    "\n",
    include_str!("../../design/plans/events.js"),
    "\n})();"
);
const CSS: &str = concat!(
    include_str!("../../design/plans/style.css"),
    "\n",
    include_str!("../../design/plans/kaleidoscope.css"),
    "\n",
    include_str!("../../design/plans/live.css"),
    "\n",
    include_str!("../../design/plans/board.css")
);
macro_rules! asset {
    ($name:literal,$kind:literal) => {
        (
            $name,
            $kind,
            include_bytes!(concat!("../../design/plans/", $name)),
        )
    };
}
const ASSETS: &[(&str, &str, &[u8])] = &[
    ("plans.js", "text/javascript; charset=utf-8", JS.as_bytes()),
    ("plans.css", "text/css; charset=utf-8", CSS.as_bytes()),
    asset!("IBMPlexSans-Regular.ttf", "font/ttf"),
    asset!("IBMPlexSans-Medium.ttf", "font/ttf"),
    asset!("IBMPlexMono-Regular.ttf", "font/ttf"),
    asset!("IBMPlexMono-Medium.ttf", "font/ttf"),
    (
        "IBMPlex-OFL.txt",
        "text/plain; charset=utf-8",
        include_bytes!("../../LICENSES/OFL-IBMPlex.txt"),
    ),
];
pub(super) fn build() -> String {
    let mut hash = Sha256::new();
    hash.update(HTML);
    for (name, _, body) in ASSETS {
        hash.update(name);
        hash.update(body);
    }
    format!("{:x}", hash.finalize())[..20].to_string()
}
struct Request {
    method: String,
    path: String,
    headers: BTreeMap<String, String>,
    body: Vec<u8>,
}
impl Request {
    fn header(&self, key: &str) -> &str {
        self.headers.get(key).map_or("", String::as_str)
    }
    fn allowed(&self, host: &str) -> bool {
        let origin = self.header("origin");
        self.header("host") == host
            && (origin == format!("http://{host}") || origin.is_empty() && self.method == "GET")
            && (self.method == "GET"
                || self.method == "POST"
                    && self.path.starts_with(API)
                    && self.header("content-type") == "application/json")
            && matches!(self.header("sec-fetch-site"), "" | "none" | "same-origin")
            && (!self.path.starts_with(API) || self.header("x-starflux-plans") == "1")
    }
}

fn parse(mut stream: impl Read) -> Result<Request> {
    let started = Instant::now();
    let mut input = [0; MAX_HEADER];
    let mut used = 0;
    let (consumed, method, path, headers) = loop {
        ensure!(
            started.elapsed() < Duration::from_secs(8),
            "Request timed out"
        );
        ensure!(used < input.len(), "Oversized headers");
        let n = stream.read(&mut input[used..])?;
        ensure!(n != 0, "Incomplete request");
        used += n;
        let mut storage = [httparse::EMPTY_HEADER; 64];
        let mut req = httparse::Request::new(&mut storage);
        if let httparse::Status::Complete(offset) = req.parse(&input[..used])? {
            ensure!(
                req.version == Some(1) && input[..offset].ends_with(b"\r\n\r\n"),
                "Expected HTTP/1.1"
            );
            let mut headers = BTreeMap::new();
            for h in req.headers.iter() {
                let key = h.name.to_ascii_lowercase();
                ensure!(
                    !matches!(key.as_str(), "transfer-encoding" | "expect" | "upgrade"),
                    "Unsupported framing"
                );
                let value = std::str::from_utf8(h.value)?.to_owned();
                ensure!(headers.insert(key, value).is_none(), "Duplicate header");
            }
            break (
                offset,
                req.method.context("Missing method")?.to_owned(),
                req.path.context("Missing path")?.to_owned(),
                headers,
            );
        }
    };
    ensure!(
        path.starts_with('/')
            && path.len() <= 1024
            && !path.contains(['#', '?', '\\', '%'])
            && !path.contains(".."),
        "Invalid route"
    );
    let len = headers
        .get("content-length")
        .map(|v| v.parse::<usize>())
        .transpose()?
        .unwrap_or(0);
    ensure!(
        len <= MAX_BODY && (method == "POST" || len == 0) && used - consumed <= len,
        "Invalid content length"
    );
    let mut body = vec![0; len];
    body[..used - consumed].copy_from_slice(&input[consumed..used]);
    let mut position = used - consumed;
    while position < len {
        ensure!(
            started.elapsed() < Duration::from_secs(8),
            "Request timed out"
        );
        let n = stream.read(&mut body[position..])?;
        ensure!(n > 0, "Incomplete request body");
        position += n;
    }
    Ok(Request {
        method,
        path,
        headers,
        body,
    })
}
fn headers(
    stream: &mut TcpStream,
    code: u16,
    kind: &str,
    length: Option<usize>,
    cache: bool,
) -> Result<()> {
    let reason = match code {
        200 => "OK",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        409 => "Conflict",
        410 => "Gone",
        422 => "Unprocessable Content",
        429 => "Too Many Requests",
        _ => "Service Unavailable",
    };
    write!(
        stream,
        "HTTP/1.1 {code} {reason}\r\nContent-Type: {kind}\r\nConnection: close\r\n"
    )?;
    if let Some(n) = length {
        write!(stream, "Content-Length: {n}\r\n")?;
    }
    let cache = if cache {
        "private, max-age=31536000, immutable"
    } else {
        "no-store"
    };
    write!(
        stream,
        "Cache-Control: {cache}\r\nX-Content-Type-Options: nosniff\r\nX-Frame-Options: DENY\r\nReferrer-Policy: no-referrer\r\nCross-Origin-Resource-Policy: same-origin\r\nCross-Origin-Opener-Policy: same-origin\r\nPermissions-Policy: camera=(), microphone=(), geolocation=()\r\nContent-Security-Policy: default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; font-src 'self'; connect-src 'self'; frame-ancestors 'none'; object-src 'none'; base-uri 'none'; form-action 'none'\r\n\r\n"
    )?;
    Ok(())
}
fn reply(s: &mut TcpStream, code: u16, v: Value) -> Result<()> {
    let bytes = serde_json::to_vec(&v)?;
    headers(
        s,
        code,
        "application/json; charset=utf-8",
        Some(bytes.len()),
        false,
    )?;
    s.write_all(&bytes)?;
    Ok(())
}
fn fail(s: &mut TcpStream, code: u16, message: &str) -> Result<()> {
    reply(s, code, json!({"error":message,"code":code}))
}
fn result(s: &mut TcpStream, code: u16, value: Result<Value>) -> Result<()> {
    match value {
        Ok(v) => reply(s, 200, v),
        Err(e) => fail(
            s,
            code,
            &e.to_string().chars().take(400).collect::<String>(),
        ),
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Begin {
    folder: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Redeem {
    ticket: String,
}
fn read<T: serde::de::DeserializeOwned>(req: &Request) -> Result<T> {
    serde_json::from_slice(&req.body).context("Invalid request fields")
}
pub(super) fn handle(server: &Server, mut socket: TcpStream) -> Result<()> {
    socket.set_read_timeout(Some(Duration::from_secs(4)))?;
    socket.set_write_timeout(Some(Duration::from_secs(8)))?;
    let s = &mut socket;
    let Ok(req) = parse(&mut *s) else {
        return fail(s, 400, "Invalid request");
    };
    if !req.allowed(&server.host) {
        return fail(s, 403, "Use the local Plans origin");
    }
    if req.method == "GET" {
        if let Some(file) = req.path.strip_prefix(&format!("/assets/{}/", server.build))
            && let Some((_, kind, bytes)) = ASSETS.iter().find(|e| e.0 == file)
        {
            headers(s, 200, kind, Some(bytes.len()), true)?;
            s.write_all(bytes)?;
            return Ok(());
        }
        let parts: Vec<_> = req.path.split('/').collect();
        if matches!(req.path.as_str(), "/" | "/plans" | "/plans/")
            || matches!(parts.as_slice(),["","plans",folder,id] if folder.starts_with("dir_") && folder.len()==28 && folder[4..].bytes().all(|b|b.is_ascii_hexdigit()) && id.parse::<Id>().is_ok())
        {
            let body = HTML.replace("__BUILD__", &server.build);
            headers(s, 200, "text/html; charset=utf-8", Some(body.len()), false)?;
            s.write_all(body.as_bytes())?;
            return Ok(());
        }
    }
    let Some(route) = req.path.strip_prefix(API) else {
        return fail(s, 404, "Unknown route");
    };
    let write = req.method == "POST";
    if write {
        match route {
            "pair/begin" => {
                return result(
                    s,
                    429,
                    read::<Begin>(&req).and_then(|b| server.begin(b.folder)),
                );
            }
            "pair/redeem" => {
                return result(
                    s,
                    410,
                    read::<Redeem>(&req).and_then(|r| server.redeem(&r.ticket)),
                );
            }
            _ => {}
        }
    }
    let Some(session) = server.authorize(
        req.header("x-plans-session"),
        write.then(|| req.header("x-plans-csrf")),
    ) else {
        return fail(s, 401, "Pair this tab with STAR/FLUX");
    };
    let parts: Vec<_> = route.split('/').collect();
    match (req.method.as_str(), parts.as_slice()) {
        ("GET", ["session"]) => reply(
            s,
            200,
            json!({"version":1,"owner":session.owner,"build":server.build}),
        ),
        ("POST", ["active"]) => {
            session.touch();
            reply(s, 200, json!({"ok":true}))
        }
        ("GET", ["folders"]) => result(s, 409, model::catalogue(&session)),
        ("GET", ["folders", key, "events"]) => {
            let Ok(folder) = session.folder(key) else {
                return fail(s, 403, "Folder unavailable");
            };
            stream(server, s, &session, folder, req.header("x-plans-cursor"))
        }
        ("GET", ["folders", key, "plans", plan, "snapshot"]) => {
            let Ok(folder) = session.folder(key) else {
                return fail(s, 403, "Folder unavailable");
            };
            let Ok(id) = plan.parse() else {
                return fail(s, 404, "Plan unavailable");
            };
            result(s, 409, model::snapshot(folder, id, session.owner))
        }
        ("GET", ["folders", key, "plans", plan, "source", digest, offset]) => {
            let Ok(folder) = session.folder(key) else {
                return fail(s, 403, "Folder unavailable");
            };
            let (Ok(id), Ok(at)) = (plan.parse(), offset.parse()) else {
                return fail(s, 404, "Source unavailable");
            };
            result(s, 409, model::source(folder, id, digest, at))
        }
        ("GET", ["folders", key, "plans", plan, "receipts"]) if session.owner => {
            let Ok(id) = plan.parse() else {
                return fail(s, 404, "Plan unavailable");
            };
            result(s, 403, actions::recent(&session, key, id))
        }
        ("GET", ["operations", id]) if session.owner => {
            result(s, 404, actions::receipt(&session, id))
        }
        ("POST", _) if !session.owner => fail(s, 403, "This browser is paired for reading"),
        ("POST", ["intents", "preview"]) => result(
            s,
            422,
            read(&req).and_then(|a| actions::preview(&session, a)),
        ),
        ("POST", ["operations"]) => result(
            s,
            409,
            read(&req).and_then(|a| actions::commit(&session, a)),
        ),
        _ => fail(s, 404, "Unknown operation"),
    }
}
fn stream(
    server: &Server,
    s: &mut TcpStream,
    session: &Session,
    folder: &Folder,
    cursor: &str,
) -> Result<()> {
    struct Guard<'a>(&'a Server);
    impl Drop for Guard<'_> {
        fn drop(&mut self) {
            self.0.streams.fetch_sub(1, Ordering::Relaxed);
        }
    }
    let _slot = Guard(server);
    if server.streams.fetch_add(1, Ordering::Relaxed) >= 24 {
        return fail(s, 429, "Too many subscriptions");
    }
    let Ok(config) = folder.config() else {
        return fail(s, 409, "Folder changed");
    };
    headers(s, 200, "text/event-stream; charset=utf-8", None, false)?;
    let mut last = cursor.to_owned();
    let mut beat = Instant::now();
    let mut initial = true;
    while !server.stopping.load(Ordering::Acquire) && session.valid() {
        let stamp = model::cursor(folder, &config)?;
        if stamp != last || initial || beat.elapsed() >= Duration::from_secs(8) {
            folder.config()?;
            let payload = json!({"cursor":stamp,"changed":last!=stamp,"time":now()});
            write!(s, "data: {payload}\n\n")?;
            s.flush()?;
            last = stamp;
            beat = Instant::now();
            initial = false;
        }
        std::thread::sleep(Duration::from_millis(450));
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_same_origin_json_can_address_the_plans_api() {
        let wire = b"POST /plans-api/v1/pair/begin HTTP/1.1\r\nHost: 127.0.0.1:4004\r\nOrigin: http://127.0.0.1:4004\r\nContent-Type: application/json\r\nX-Starflux-Plans: 1\r\nContent-Length: 2\r\n\r\n{}";
        for split in [0, 1, 17, wire.len() - 2, wire.len() - 1, wire.len()] {
            let (first, last) = wire.split_at(split);
            let mut request = parse(first.chain(last)).unwrap();
            assert_eq!(request.body, b"{}");
            let host = "127.0.0.1:4004";
            assert!(request.allowed(host));
            assert!(!request.allowed("localhost:4004"));
            for (key, value) in [
                ("origin", "null"),
                ("origin", "http://127.0.0.1:4005"),
                ("sec-fetch-site", "cross-site"),
                ("content-type", "text/plain"),
                ("x-starflux-plans", ""),
            ] {
                let original = request.headers.insert(key.to_owned(), value.to_owned());
                assert!(!request.allowed(host));
                if let Some(old) = original {
                    request.headers.insert(key.to_owned(), old);
                } else {
                    request.headers.remove(key);
                }
            }
        }
    }
    #[test]
    fn reject_ambiguous_framing_and_unbounded_requests() {
        for headers in [
            "Content-Length: 2\r\ncontent-length: 2",
            "Content-Length: 65537",
            "Content-Length: 5",
            "Transfer-Encoding: chunked",
            "Upgrade: websocket",
            "Host: 1\r\nHOST: 1",
        ] {
            let wire = format!("POST / HTTP/1.1\r\n{headers}\r\n\r\n{{}}");
            assert!(parse(wire.as_bytes()).is_err());
        }
        for path in [
            "/../projects",
            "/%2e",
            "/assets?key=x",
            "/x\\y",
            "http://example.com/",
        ] {
            assert!(parse(format!("GET {path} HTTP/1.1\r\n\r\n").as_bytes()).is_err());
        }
        assert!(parse(b"GET / HTTP/1.1\r\nContent-Length: 2\r\n\r\n{}".as_slice()).is_err());
    }
}
