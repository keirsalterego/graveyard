//! Live monitoring: `graveyard watch` serves a page on 127.0.0.1 that follows the newest trace
//! as it is written, and a stop button that sets the kill latch.
//!
//! # The trace is the only state
//!
//! The page has no database and no API of its own. The server tails the newest
//! `traces/run-*.jsonl` and streams each line to the browser as a Server-Sent Event; the browser
//! (`dashboard/app.js`) folds those events into what you see: the current step, the phase, each
//! read and send, every policy decision, the cost so far, human inputs and elapsed time. The
//! same events are the audit trail, so the page can't show something the run didn't record.
//!
//! ```text
//! engine ── append ──▶ traces/run-*.jsonl ── tail every 250 ms ──▶ GET /events ──▶ app.js
//!
//! app.js stop button ── POST /kill ──▶ kill::set(latch) ── seen on the next poll ──▶ event: latch
//! ```
//!
//! # Four routes
//!
//! | Route | Does |
//! |---|---|
//! | `GET /`, `/app.js`, `/app.css` | the page, compiled into the binary with `include_str!` |
//! | `GET /events` | the stream: an `event: run` when a newer trace appears, each trace line as `data:`, an `event: latch` when the latch changes, a ping every 15 s |
//! | `POST /kill` | sets the kill latch; there is no route that clears it |
//! | anything else | 404 |
//!
//! # Why it is safe to leave running
//!
//! - It binds 127.0.0.1 unless `GRAVEYARD_WATCH_BIND` says otherwise (`main.rs`), so by default nothing off the machine can reach it.
//! - Every request with a Host other than `127.0.0.1:<port>` or `localhost:<port>` gets 403. A
//!   web page elsewhere can point its own name at 127.0.0.1 (DNS rebinding), but its requests
//!   then carry that name, so they are refused.
//! - Every response sends CSP `default-src 'self'; frame-ancestors 'none'; form-action 'none'`
//!   and `nosniff`, so no outside script, frame or form can load.
//! - Sender text reaches the page only as JSON values inside events, and `app.js` writes every
//!   value with `textContent`, never as HTML.
//!
//! # How it fails
//!
//! A half-written last line waits for the next poll, so the browser never gets a broken event. A
//! line the browser can't parse shows as a row saying so. If the latch can't be written, the
//! button says so and tells the owner to run `graveyard kill` in a terminal. A dropped connection
//! retries on its own (`EventSource`).
//!
//! # Tests
//!
//! `the_page_is_local_only_and_never_writes_html_from_data` (CSP, and no HTML-writing call in
//! `app.js`), `a_foreign_host_gets_403`, and
//! `events_stream_the_newest_trace_and_the_button_sets_the_latch`. Screenshots are in
//! `evidence/watch/`.

use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::kill;

const INDEX: &str = include_str!("../dashboard/index.html");
const APP_JS: &str = include_str!("../dashboard/app.js");
const APP_CSS: &str = include_str!("../dashboard/app.css");
const CSP: &str = "default-src 'self'; frame-ancestors 'none'; form-action 'none'";
const POLL: Duration = Duration::from_millis(250);

/// What the server needs: where traces are written, where the latch lives, and its own port
/// (for the Host check).
#[derive(Debug, Clone)]
pub struct Watch {
    pub traces: PathBuf,
    pub latch: PathBuf,
    pub port: u16,
}

/// Serve until the process ends. One thread per connection; it is a local page for one owner.
///
/// # Errors
///
/// When the listener fails.
pub fn serve(listener: &TcpListener, w: &Watch) -> std::io::Result<()> {
    for stream in listener.incoming() {
        let (stream, w) = (stream?, w.clone());
        std::thread::spawn(move || {
            let _ = handle(stream, &w);
        });
    }
    Ok(())
}

fn handle(mut s: TcpStream, w: &Watch) -> std::io::Result<()> {
    s.set_read_timeout(Some(Duration::from_secs(5)))?;
    let mut r = BufReader::new(s.try_clone()?);
    let mut line = String::new();
    r.read_line(&mut line)?;
    let mut parts = line.split_whitespace();
    let (method, path) = (parts.next().unwrap_or_default().to_owned(), parts.next().unwrap_or_default().to_owned());
    let mut host = String::new();
    loop {
        let mut h = String::new();
        if r.read_line(&mut h)? == 0 || h.trim().is_empty() {
            break;
        }
        if let Some((k, v)) = h.split_once(':')
            && k.eq_ignore_ascii_case("host")
        {
            host = v.trim().to_owned();
        }
    }
    // SAFETY: a page on another site can resolve its own name to 127.0.0.1 (DNS rebinding);
    // its requests then carry that name as Host. Only our own names are served.
    // Test: watch::tests::a_foreign_host_gets_403.
    if host != format!("127.0.0.1:{}", w.port) && host != format!("localhost:{}", w.port) {
        return respond(&mut s, "403 Forbidden", "text/plain", "wrong Host\n");
    }
    match (method.as_str(), path.as_str()) {
        ("GET", "/") => respond(&mut s, "200 OK", "text/html; charset=utf-8", INDEX),
        ("GET", "/app.js") => respond(&mut s, "200 OK", "text/javascript; charset=utf-8", APP_JS),
        ("GET", "/app.css") => respond(&mut s, "200 OK", "text/css; charset=utf-8", APP_CSS),
        ("GET", "/events") => events(&mut s, w),
        // Anyone at the console can stop the agent; only `graveyard kill --clear` restarts it.
        ("POST", "/kill") => match kill::set(&w.latch, "dashboard stop button") {
            Ok(()) => respond(&mut s, "200 OK", "application/json", "{\"latched\":true}\n"),
            Err(e) => respond(&mut s, "500 Internal Server Error", "text/plain", &format!("latch not set: {e}\n")),
        },
        _ => respond(&mut s, "404 Not Found", "text/plain", "not found\n"),
    }
}

fn respond(s: &mut TcpStream, status: &str, kind: &str, body: &str) -> std::io::Result<()> {
    write!(
        s,
        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nContent-Security-Policy: {CSP}\r\n\
         X-Content-Type-Options: nosniff\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

/// The newest `run-*.jsonl` in `dir`. Run ids sort by their start time.
pub fn newest(dir: &Path) -> Option<PathBuf> {
    let names = std::fs::read_dir(dir).ok()?.filter_map(|e| e.ok()?.file_name().into_string().ok());
    names.filter(|n| n.starts_with("run-") && n.ends_with(".jsonl")).max().map(|n| dir.join(n))
}

/// Server-Sent Events: every line of the newest trace, then each new line as it lands. A newer
/// trace starts over with an `run` event. The latch state goes out whenever it changes.
fn events(s: &mut TcpStream, w: &Watch) -> std::io::Result<()> {
    write!(s, "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-store\r\nContent-Security-Policy: {CSP}\r\n\r\n")?;
    let (mut file, mut pos, mut latched, mut beat) = (None::<PathBuf>, 0u64, None, Instant::now());
    loop {
        let now_latched = kill::latched(&w.latch);
        if latched != Some(now_latched) {
            latched = Some(now_latched);
            write!(s, "event: latch\ndata: {now_latched}\n\n")?;
        }
        if let Some(n) = newest(&w.traces)
            && file.as_ref() != Some(&n)
        {
            write!(s, "event: run\ndata: {}\n\n", serde_json::json!(n.file_name().and_then(|f| f.to_str())))?;
            (file, pos) = (Some(n), 0);
        }
        if let Some(f) = &file {
            pos += send_new_lines(s, f, pos)?;
        }
        if beat.elapsed() > Duration::from_secs(15) {
            write!(s, ": ping\n\n")?;
            beat = Instant::now();
        }
        s.flush()?;
        std::thread::sleep(POLL);
    }
}

/// Send each complete line after `pos`; return how many bytes were sent. A half-written last
/// line waits for the next poll.
fn send_new_lines(s: &mut TcpStream, f: &Path, pos: u64) -> std::io::Result<u64> {
    let mut file = std::fs::File::open(f)?;
    file.seek(SeekFrom::Start(pos))?;
    let mut buf = Vec::new();
    file.read_to_end(&mut buf)?;
    let Some(end) = buf.iter().rposition(|&b| b == b'\n') else { return Ok(0) };
    for line in buf[..end].split(|&b| b == b'\n').filter(|l| !l.is_empty()) {
        s.write_all(b"data: ")?;
        s.write_all(line)?;
        s.write_all(b"\n\n")?;
    }
    Ok(end as u64 + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn start(dir: &Path) -> (u16, Watch) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let w = Watch { traces: dir.to_owned(), latch: dir.join("KILL"), port };
        let ws = w.clone();
        std::thread::spawn(move || serve(&listener, &ws));
        (port, w)
    }

    fn request(port: u16, head: &str, read_for: Duration) -> String {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.write_all(head.as_bytes()).unwrap();
        s.set_read_timeout(Some(read_for)).unwrap();
        let mut out = Vec::new();
        let _ = s.read_to_end(&mut out);
        String::from_utf8_lossy(&out).into_owned()
    }

    #[test]
    fn the_page_is_local_only_and_never_writes_html_from_data() {
        let dir = tempfile::tempdir().unwrap();
        let (port, _) = start(dir.path());
        let page = request(port, &format!("GET / HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n"), Duration::from_secs(2));
        assert!(page.starts_with("HTTP/1.1 200") && page.contains("Content-Security-Policy: default-src 'self'"), "{page}");
        for f in [INDEX, APP_JS, APP_CSS] {
            assert!(!f.contains("http://") && !f.contains("https://") && !f.contains("//cdn"), "a remote resource");
            assert!(!f.contains("innerHTML") && !f.contains("insertAdjacentHTML") && !f.contains("document.write"));
        }
    }

    #[test]
    fn a_foreign_host_gets_403() {
        let dir = tempfile::tempdir().unwrap();
        let (port, w) = start(dir.path());
        let r = request(port, "POST /kill HTTP/1.1\r\nHost: evil.example:7777\r\n\r\n", Duration::from_secs(2));
        assert!(r.starts_with("HTTP/1.1 403"), "{r}");
        assert!(!kill::latched(&w.latch));
    }

    #[test]
    fn events_stream_the_newest_trace_and_the_button_sets_the_latch() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("run-20261129T200000.000Z.jsonl"), "{\"seq\":0,\"kind\":\"old\"}\n").unwrap();
        std::fs::write(dir.path().join("run-20261129T210000.000Z.jsonl"), "{\"seq\":0,\"kind\":\"run_started\"}\n{\"seq\":1,\"kind\":\"half").unwrap();
        let (port, w) = start(dir.path());
        let ev = request(port, &format!("GET /events HTTP/1.1\r\nHost: localhost:{port}\r\n\r\n"), Duration::from_millis(600));
        assert!(ev.contains("event: run\ndata: \"run-20261129T210000.000Z.jsonl\""), "{ev}");
        assert!(ev.contains("data: {\"seq\":0,\"kind\":\"run_started\"}\n\n") && !ev.contains("half") && !ev.contains("old"), "{ev}");
        assert!(ev.contains("event: latch\ndata: false"), "{ev}");
        let r = request(port, &format!("POST /kill HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Length: 0\r\n\r\n"), Duration::from_secs(2));
        assert!(r.starts_with("HTTP/1.1 200"), "{r}");
        assert!(kill::latched(&w.latch));
    }
}
