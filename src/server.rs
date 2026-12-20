//! The local server the page on routeto60.com talks to: only from that site, only on this computer.

use crate::link::{self, L};
use std::io::Read;
use std::time::{Duration, Instant};
use tiny_http::{Header, Method, Request, Response, Server};

pub const PORTS: [u16; 4] = [47160, 47161, 47162, 47163];
const ORIGINS: [&str; 5] = ["https://routeto60.com", "https://www.routeto60.com", "http://localhost:3100", "http://localhost:3000", "http://127.0.0.1:3100"];

pub fn start(l: L) -> Result<u16, String> {
    let mut last = String::new();
    for port in PORTS {
        match Server::http(("127.0.0.1", port)) {
            Ok(srv) => {
                let srv = std::sync::Arc::new(srv);
                l.s.lock().unwrap().port = port;
                std::thread::spawn(move || {
                    for rq in srv.incoming_requests() {
                        let l = l.clone();
                        std::thread::spawn(move || handle(&l, rq, port));
                    }
                });
                return Ok(port);
            }
            Err(e) => last = e.to_string(),
        }
    }
    Err(format!("no free port for the link with the site ({last})"))
}

fn header(rq: &Request, name: &'static str) -> Option<String> {
    rq.headers().iter().find(|h| h.field.equiv(name)).map(|h| h.value.as_str().to_string())
}

fn h(k: &str, v: &str) -> Header {
    Header::from_bytes(k.as_bytes(), v.as_bytes()).unwrap()
}

fn handle(l: &L, mut rq: Request, port: u16) {
    // a page that renames itself as this computer (DNS rebinding) is turned away
    let host = header(&rq, "Host").unwrap_or_default();
    if host != format!("127.0.0.1:{port}") && host != format!("localhost:{port}") {
        let _ = rq.respond(Response::from_string("wrong host").with_status_code(421));
        return;
    }
    let origin = header(&rq, "Origin");
    if let Some(o) = &origin {
        if !ORIGINS.contains(&o.as_str()) {
            let _ = rq.respond(Response::from_string("this app only talks to routeto60.com").with_status_code(403));
            return;
        }
    }
    let cors = |r: Response<std::io::Cursor<Vec<u8>>>| {
        let mut r = r.with_header(h("Cache-Control", "no-store"));
        if let Some(o) = &origin {
            r = r
                .with_header(h("Access-Control-Allow-Origin", o))
                .with_header(h("Vary", "Origin"))
                .with_header(h("Access-Control-Allow-Methods", "GET, PUT, OPTIONS"))
                .with_header(h("Access-Control-Allow-Headers", "content-type"))
                .with_header(h("Access-Control-Allow-Private-Network", "true"))
                .with_header(h("Access-Control-Max-Age", "600"));
        }
        r
    };
    let json = |v: serde_json::Value, code: u16| cors(Response::from_string(v.to_string()).with_status_code(code).with_header(h("Content-Type", "application/json")));
    let url = rq.url().to_string();
    let (path, query) = url.split_once('?').unwrap_or((&url, ""));
    if origin.is_some() {
        let mut s = l.s.lock().unwrap();
        let first = s.site_seen.map_or(true, |t| t.elapsed() > Duration::from_secs(60));
        s.site_seen = Some(Instant::now());
        if first {
            l.repaint();
        }
    }
    let resp = match (rq.method(), path) {
        (Method::Options, _) => cors(Response::from_string("").with_status_code(204)),
        // a second copy of the app, started again: this one shows its window (unless started with the computer), the other
        // one quits. Only from this computer: a web page always sends an Origin
        (Method::Post, "/v1/show") if origin.is_none() => {
            let mut body = String::new();
            let _ = rq.as_reader().take(64).read_to_string(&mut body);
            if body != "quiet" {
                if let Some(c) = l.ctx.get() {
                    crate::tray::show(c);
                }
            }
            json(serde_json::json!({ "app": "routeto60-link" }), 200)
        }
        (Method::Get, "/v1/status") => {
            let s = l.s.lock().unwrap();
            json(serde_json::json!({"app": "routeto60-link", "version": env!("CARGO_PKG_VERSION"), "stamp": s.stamp, "game": s.game.is_some(), "addon": s.addon_installed}), 200)
        }
        // waits up to 25 s for something new after `since`: the page sees changes at once without asking all the time
        (Method::Get, "/v1/state") => {
            let since: Option<u64> = query.split('&').find_map(|kv| kv.strip_prefix("since=")).and_then(|v| v.parse().ok());
            let mut s = l.s.lock().unwrap();
            if let Some(n) = since {
                let until = Instant::now() + Duration::from_secs(25);
                while s.stamp <= n {
                    let left = until.saturating_duration_since(Instant::now());
                    if left.is_zero() {
                        break;
                    }
                    s = l.cv.wait_timeout(s, left).unwrap().0;
                }
            }
            json(link::state(&s), 200)
        }
        (Method::Put, "/v1/plan") => {
            let mut body = Vec::new();
            let ok = rq.as_reader().take(512 * 1024).read_to_end(&mut body).is_ok();
            #[derive(serde::Deserialize)]
            struct Put {
                char: String,
                items: Vec<crate::lua::Item>,
            }
            match serde_json::from_slice::<Put>(&body) {
                Ok(p) if ok && p.items.len() <= 1000 && p.char.len() <= 80 && !p.char.is_empty() => match link::set_plan(l, p.char, p.items) {
                    Ok(rev) => json(serde_json::json!({"rev": rev}), 200),
                    Err(e) => json(serde_json::json!({"error": e}), 409),
                },
                Ok(_) => json(serde_json::json!({"error": "plan too big"}), 413),
                Err(e) => json(serde_json::json!({"error": e.to_string()}), 400),
            }
        }
        _ => json(serde_json::json!({"error": "not found"}), 404),
    };
    let _ = rq.respond(resp);
}
