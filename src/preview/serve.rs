//! A local server for a live preview: it serves the latest page and the media
//! it shows, and lets the page wait for a newer version so it can reload.
//!
//! Where the cards come from is up to the caller, who [`publish`]es each new
//! [`Preview`]: `ankigen preview --serve` re-reads files when they change, and
//! the language server renders its open buffers.
//!
//! [`publish`]: PreviewServer::publish

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::Duration;

use tiny_http::{Header, Method, Request, Response, ResponseBox, Server};

use crate::error::{AnkigenError, Result};

use super::{Preview, html, mathjax};

/// How long a page's wait for a newer version is held open before the server
/// answers with the current one (and the page asks again).
const WAIT: Duration = Duration::from_secs(25);

/// Where the server serves an embedded MathJax.
const MATHJAX_PATH: &str = "/_/mathjax.js";

pub struct PreviewServer {
    shared: Arc<Shared>,
    port: u16,
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    changed: Condvar,
}

#[derive(Default)]
struct State {
    generation: u64,
    page: String,
    media: HashMap<String, PathBuf>,
}

impl PreviewServer {
    /// Serve on `127.0.0.1:port` (0 picks a free port) from a background
    /// thread, showing an empty page until the next [`publish`](Self::publish).
    pub fn start(port: u16) -> Result<PreviewServer> {
        let server = Server::http(("127.0.0.1", port))
            .map_err(|e| AnkigenError::Io(format!("preview server on port {port}: {e}")))?;
        let port = server
            .server_addr()
            .to_ip()
            .map(|a| a.port())
            .ok_or_else(|| AnkigenError::Io("preview server: no TCP address".into()))?;
        let shared = Arc::new(Shared::default());
        let serving = Arc::clone(&shared);
        thread::spawn(move || {
            for request in server.incoming_requests() {
                let shared = Arc::clone(&serving);
                // One thread per request, so a page's long wait blocks no one.
                thread::spawn(move || respond(request, &shared));
            }
        });
        let server = PreviewServer { shared, port };
        // A live page from the start, so one opened before the first publish
        // still reloads to it.
        server.publish(&Preview::default());
        Ok(server)
    }

    /// The page's address.
    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}/", self.port)
    }

    /// Show `preview` from now on; open pages reload to it.
    pub fn publish(&self, preview: &Preview) {
        let mut state = self.shared.state.lock().unwrap_or_else(|e| e.into_inner());
        state.generation += 1;
        let media_url = |name: &str| {
            preview
                .media
                .contains_key(name)
                .then(|| format!("/media/{}", percent_encode(name)))
        };
        state.page = html::page(
            preview,
            &html::PageOptions {
                media_url: &media_url,
                mathjax_at: Some(MATHJAX_PATH),
                live_generation: Some(state.generation),
            },
        );
        state.media = preview.media.clone();
        drop(state);
        self.shared.changed.notify_all();
    }
}

fn respond(request: Request, shared: &Shared) {
    let response = if *request.method() != Method::Get {
        Response::from_string("method not allowed")
            .with_status_code(405)
            .boxed()
    } else {
        route(request.url(), shared)
    };
    // The page may have gone away; there is no one to tell.
    let _ = request.respond(response);
}

fn route(url: &str, shared: &Shared) -> ResponseBox {
    let (path, query) = url.split_once('?').unwrap_or((url, ""));
    let state = || shared.state.lock().unwrap_or_else(|e| e.into_inner());
    match path {
        "/" | "/index.html" => {
            let page = state().page.clone();
            ok(page.into_bytes(), "text/html; charset=utf-8")
        }
        "/_/wait" => {
            let seen: u64 = query
                .split('&')
                .find_map(|kv| kv.strip_prefix("gen="))
                .and_then(|v| v.parse().ok())
                .unwrap_or(0);
            let (state, _) = shared
                .changed
                .wait_timeout_while(state(), WAIT, |s| s.generation == seen)
                .unwrap_or_else(|e| e.into_inner());
            ok(state.generation.to_string().into_bytes(), "text/plain")
        }
        MATHJAX_PATH => match mathjax::EMBEDDED {
            Some(js) => ok(js.as_bytes().to_vec(), "text/javascript; charset=utf-8"),
            None => not_found(),
        },
        _ => {
            // Only files the cards reference, by the name they use: nothing
            // else on disk is reachable.
            let file = path
                .strip_prefix("/media/")
                .and_then(percent_decode)
                .and_then(|name| state().media.get(&name).cloned());
            match file.and_then(|p| std::fs::File::open(&p).ok().map(|f| (p, f))) {
                Some((path, f)) => {
                    let response = Response::from_file(f)
                        .with_header(header("Content-Type", content_type(&path)));
                    response.boxed()
                }
                None => not_found(),
            }
        }
    }
}

fn ok(body: Vec<u8>, content_type: &str) -> ResponseBox {
    Response::from_data(body)
        .with_header(header("Content-Type", content_type))
        .with_header(header("Cache-Control", "no-store"))
        .boxed()
}

fn not_found() -> ResponseBox {
    Response::from_string("not found")
        .with_status_code(404)
        .boxed()
}

fn header(name: &str, value: &str) -> Header {
    Header::from_bytes(name, value).expect("static header is valid")
}

fn content_type(path: &Path) -> &'static str {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    match ext.as_deref() {
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("svg") => "image/svg+xml",
        Some("webp") => "image/webp",
        Some("bmp") => "image/bmp",
        Some("tif" | "tiff") => "image/tiff",
        Some("mp3") => "audio/mpeg",
        Some("ogg" | "opus") => "audio/ogg",
        Some("wav") => "audio/wav",
        Some("m4a") => "audio/mp4",
        Some("flac") => "audio/flac",
        Some("mp4") => "video/mp4",
        Some("webm") => "video/webm",
        Some("mov") => "video/quicktime",
        _ => "application/octet-stream",
    }
}

/// Percent-encode everything but unreserved URL characters.
fn percent_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn percent_decode(s: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(s.len());
    let mut it = s.bytes();
    while let Some(b) = it.next() {
        if b == b'%' {
            let hex = [it.next()?, it.next()?];
            bytes.push(u8::from_str_radix(std::str::from_utf8(&hex).ok()?, 16).ok()?);
        } else {
            bytes.push(b);
        }
    }
    String::from_utf8(bytes).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_encoding_round_trips() {
        let name = "ab12cd34-my cat (1)/é.png";
        let enc = percent_encode(name);
        assert_eq!(enc, "ab12cd34-my%20cat%20%281%29%2F%C3%A9.png");
        assert_eq!(percent_decode(&enc).as_deref(), Some(name));
        assert_eq!(percent_decode("%zz"), None);
        assert_eq!(percent_decode("%4"), None);
    }
}
