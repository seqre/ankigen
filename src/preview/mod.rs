//! `ankigen preview`: see cards as Anki will show them, without importing.
//!
//! [`collect`] renders card sources read-only (nothing is minted or written
//! back), [`template`] fills each model's card templates the way Anki does,
//! and [`html`] lays the cards out on one page that loads [`mathjax`].

pub mod collect;
pub mod html;
pub mod mathjax;
pub mod template;

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::error::{AnkigenError, Result};
use crate::model::ModelKey;
use crate::pipeline::discover;
use crate::util::atomic_write;

pub use collect::{Source, anchor, collect};

/// Everything a preview shows.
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

/// Write a static preview page of the cards under `paths`.
pub fn run(paths: &[PathBuf], opts: &PreviewOptions) -> Result<()> {
    let preview = collect(&read_sources(paths)?, opts.deck_root.as_deref());
    let page = static_page(&preview);
    atomic_write(&opts.output, &page)
        .map_err(|e| AnkigenError::Io(format!("{}: {e}", opts.output.display())))?;
    let errors = preview.problems.iter().filter(|p| !p.warning).count();
    if errors > 0 {
        eprintln!("{errors} card(s) could not be rendered; they are listed on the page");
    }
    eprintln!("wrote {}", opts.output.display());
    Ok(())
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
