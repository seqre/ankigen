//! The live preview the language server hosts (`ankigen.preview`): the
//! `ankigen preview --serve` server, fed from the editor's buffers so it shows
//! unsaved edits as you type.
//!
//! Rendering reads the deck tree and hashes its media, so it runs on a worker
//! thread, which skips to the latest edit when several queue up. The protocol
//! loop never waits on it.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc;
use std::thread;

use crate::error::Result;
use crate::pipeline::discover;
use crate::preview::serve::PreviewServer;
use crate::preview::{Source, collect};

/// What to render: the card files under `scope`, with each open buffer in
/// place of its file on disk.
pub struct Snapshot {
    pub scope: PathBuf,
    pub open: HashMap<PathBuf, String>,
}

pub struct LivePreview {
    url: String,
    jobs: mpsc::Sender<Snapshot>,
}

impl LivePreview {
    pub fn start() -> Result<LivePreview> {
        let server = PreviewServer::start(0)?;
        let url = server.url();
        let (jobs, queue) = mpsc::channel::<Snapshot>();
        thread::spawn(move || {
            while let Ok(mut snapshot) = queue.recv() {
                // Only the latest edit matters.
                while let Ok(newer) = queue.try_recv() {
                    snapshot = newer;
                }
                server.publish(&collect(&sources(snapshot), None));
            }
        });
        Ok(LivePreview { url, jobs })
    }

    /// The page's address.
    pub fn url(&self) -> &str {
        &self.url
    }

    /// Render `snapshot` and show it on the page.
    pub fn update(&self, snapshot: Snapshot) {
        // The worker only stops with the server, which outlives this.
        let _ = self.jobs.send(snapshot);
    }
}

fn sources(Snapshot { scope, mut open }: Snapshot) -> Vec<Source> {
    // A scope that vanished from disk leaves just the open buffers.
    let on_disk = discover(std::slice::from_ref(&scope)).unwrap_or_default();
    let mut sources: Vec<Source> = on_disk
        .into_iter()
        .filter_map(|(path, root)| {
            let text = match open.remove(&path) {
                Some(text) => text,
                None => std::fs::read_to_string(&path).ok()?,
            };
            Some(Source { path, root, text })
        })
        .collect();
    // Buffers not saved to disk yet.
    let mut unsaved: Vec<_> = open.into_iter().collect();
    unsaved.sort();
    sources.extend(unsaved.into_iter().map(|(path, text)| Source {
        path,
        root: scope.clone(),
        text,
    }));
    sources
}
