//! The read-only render pass behind every preview: card sources in, rendered
//! cards out. Unlike `build` it never mints or writes ids, never touches
//! `deck-id.txt`, and recovers from bad blocks, listing them as [`Problem`]s
//! so the rest of the deck still shows.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use crate::anki::models::field_names;
use crate::check;
use crate::deck;
use crate::error::AnkigenError;
use crate::media::MediaResolver;
use crate::model::{Diag, ParsedCard};
use crate::pipeline::render_card;
use crate::source::cards::{Parsed, parse_lenient};

use super::template;
use super::{DeckGroup, NotePreview, Preview, Problem};

/// One card file to preview: where it lives, the root it was found under
/// (which names its deck), and its text (from disk, or an editor's buffer).
pub struct Source {
    pub path: PathBuf,
    pub root: PathBuf,
    pub text: String,
}

/// Render every card of `sources`. `deck_root` renames the top deck, like
/// `build --deck`.
pub fn collect(sources: &[Source], deck_root: Option<&str>) -> Preview {
    let mut resolver = MediaResolver::new();
    let mut decks: BTreeMap<String, Vec<NotePreview>> = BTreeMap::new();
    let mut problems = Vec::new();

    for src in sources {
        let Parsed { mut file, diags } = parse_lenient(&src.text, &src.path);
        let problem = |d: &Diag, warning| Problem {
            file: src.path.clone(),
            line: d.span.line_start,
            message: d.message.clone(),
            warning,
        };
        problems.extend(diags.iter().map(|d| problem(d, false)));

        let top = match deck_root {
            Some(name) => Some(name.to_string()),
            None => deck::root_name(&src.root),
        };
        let comps =
            deck::deck_components(&src.path, &src.root, file.topic.as_deref(), top.as_deref());
        let notes = decks.entry(deck::deck_name(&comps)).or_default();

        for card in &mut file.cards {
            match check::resolve_model(card) {
                Ok(model) => card.resolved_model = Some(model),
                Err(d) => problems.push(problem(&d, false)),
            }
        }

        for (ordinal, card) in file.cards.iter().enumerate() {
            let Some(model) = card.resolved_model else {
                continue;
            };
            let line = card.block_span.line_start;
            let mut missing = Vec::new();
            let fields = match render_card(card, &src.path, &file.text, &mut resolver, &mut missing)
            {
                Ok((_, fields)) => fields,
                Err(e) => {
                    problems.push(Problem::at(&src.path, line, &e, false));
                    continue;
                }
            };
            problems.extend(
                missing
                    .iter()
                    .map(|e| Problem::at(&src.path, line, e, true)),
            );
            let named: HashMap<&str, &str> = field_names(model)
                .iter()
                .copied()
                .zip(fields.iter().map(String::as_str))
                .collect();
            let mut tags = file.file_tags.clone();
            tags.extend(card.spec.tags.iter().cloned());
            notes.push(NotePreview {
                anchor: anchor(&src.path, ordinal, card),
                file: src.path.clone(),
                line,
                model,
                tags,
                is_new: card.spec.id.is_none(),
                cards: template::cards(model, &named),
            });
        }
    }

    let media = resolver
        .media_entries()
        .map(|(path, basename)| (basename.to_string(), path.to_path_buf()))
        .collect();
    Preview {
        decks: decks
            .into_iter()
            .filter(|(_, notes)| !notes.is_empty())
            .map(|(name, notes)| DeckGroup { name, notes })
            .collect(),
        problems,
        media,
    }
}

/// The page anchor of a card: its `@id` when it has one, otherwise its file
/// and position there (new cards have no id until `build` mints one).
pub fn anchor(path: &Path, ordinal: usize, card: &ParsedCard) -> String {
    match &card.spec.id {
        Some(id) => format!("card-{id}"),
        None => {
            let hash = blake3::hash(path.to_string_lossy().as_bytes());
            format!("card-new-{}-{ordinal}", &hash.to_hex()[..8])
        }
    }
}

impl Problem {
    fn at(file: &Path, line: u32, e: &AnkigenError, warning: bool) -> Problem {
        Problem {
            file: file.to_path_buf(),
            line,
            message: e.to_string(),
            warning,
        }
    }
}
