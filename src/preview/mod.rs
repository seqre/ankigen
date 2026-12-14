//! `ankigen preview`: see cards as Anki will show them, without importing.
//!
//! [`collect`] renders card sources read-only (nothing is minted or written
//! back), [`template`] fills each model's card templates the way Anki does,
//! and [`html`] lays the cards out on one page that loads [`mathjax`].

pub mod collect;
pub mod html;
pub mod mathjax;
pub mod serve;
pub mod template;
pub mod watch;

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::error::{AnkigenError, Result};
use crate::model::ModelKey;
use crate::pipeline::discover;
use crate::util::atomic_write;

pub use collect::{Source, anchor, collect};

/// Everything a preview shows.
#[derive(Default)]
pub struct Preview {
    /// Decks in name order, each with its notes in source order.
    pub decks: Vec<DeckGroup>,
    /// Blocks that did not make a card, and media that could not be found.
    pub problems: Vec<Problem>,
    /// Each referenced media file, by the package basename the cards use.
    pub media: HashMap<String, PathBuf>,
}

pub struct DeckGroup {
    pub name: String,
    pub notes: Vec<NotePreview>,
}

pub struct NotePreview {
    /// The note's element id on the page (see [`anchor`]).
    pub anchor: String,
    pub file: PathBuf,
    pub line: u32,
    pub model: ModelKey,
    pub tags: Vec<String>,
    /// No `@id` yet: `build` will mint one.
    pub is_new: bool,
    /// The Anki cards the note makes.
    pub cards: Vec<CardSides>,
}

/// One Anki card: its two sides as HTML.
pub struct CardSides {
    pub label: String,
    pub front: String,
    pub back: String,
}

pub struct Problem {
    pub file: PathBuf,
    pub line: u32,
    pub message: String,
    /// A warning (missing media) rather than a card that failed to render.
    pub warning: bool,
}

pub struct PreviewOptions {
    pub output: PathBuf,
    /// Name of the top deck, as `build --deck`.
    pub deck_root: Option<String>,
    /// Serve a live page on this port (0 for any free one) instead of
    /// writing `output`.
    pub serve: Option<u16>,
}

/// Read the card files under `paths` (as `build` finds them) as preview
/// sources.
pub fn read_sources(paths: &[PathBuf]) -> Result<Vec<Source>> {
    discover(paths)?
        .into_iter()
        .map(|(path, root)| {
            let text = std::fs::read_to_string(&path)
                .map_err(|e| AnkigenError::Io(format!("{}: {e}", path.display())))?;
            Ok(Source { path, root, text })
        })
        .collect()
}

/// Preview the cards under `paths`: write a static page, or serve a live one.
pub fn run(paths: &[PathBuf], opts: &PreviewOptions) -> Result<()> {
    let preview = collect(&read_sources(paths)?, opts.deck_root.as_deref());
    let errors = preview.problems.iter().filter(|p| !p.warning).count();
    if errors > 0 {
        eprintln!("{errors} card(s) could not be rendered; they are listed on the page");
    }
    match opts.serve {
        Some(port) => serve_live(paths, opts, port, &preview),
        None => {
            atomic_write(&opts.output, &static_page(&preview))
                .map_err(|e| AnkigenError::Io(format!("{}: {e}", opts.output.display())))?;
            eprintln!("wrote {}", opts.output.display());
            Ok(())
        }
    }
}

/// Serve `first` live, re-reading `paths` whenever a card or media file
/// changes. Runs until interrupted.
fn serve_live(paths: &[PathBuf], opts: &PreviewOptions, port: u16, first: &Preview) -> Result<()> {
    let server = serve::PreviewServer::start(port)?;
    server.publish(first);
    eprintln!("previewing at {} (Ctrl-C to stop)", server.url());
    watch::watch(paths, || {
        let preview = match read_sources(paths) {
            Ok(sources) => collect(&sources, opts.deck_root.as_deref()),
            // E.g. a file deleted mid-read: show that, and retry on the next change.
            Err(e) => Preview::failed(&e),
        };
        server.publish(&preview);
    })
}

impl Preview {
    /// A preview of nothing but the reason the cards could not be read.
    fn failed(e: &AnkigenError) -> Preview {
        Preview {
            decks: Vec::new(),
            problems: vec![Problem {
                file: PathBuf::new(),
                line: 0,
                message: e.to_string(),
                warning: false,
            }],
            media: HashMap::new(),
        }
    }
}

/// A self-contained page: media is linked from where it lies on disk, and an
/// embedded MathJax is inlined.
pub fn static_page(preview: &Preview) -> String {
    let media_url = |name: &str| preview.media.get(name).and_then(|p| file_url(p));
    html::page(
        preview,
        &html::PageOptions {
            media_url: &media_url,
            mathjax_at: None,
            live_generation: None,
        },
    )
}

fn file_url(path: &Path) -> Option<String> {
    lsp_types::Url::from_file_path(path)
        .ok()
        .map(|u| u.to_string())
}
