//! Command-line interface.

use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};

#[derive(Parser)]
#[command(
    name = "ankigen",
    version,
    about = "Compile text flashcards into an Anki .apkg"
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Subcommand)]
pub enum Command {
    /// Parse sources, assign ids, write them back, and emit a .apkg.
    Build(BuildArgs),
    /// Render cards to an HTML page, to see them without importing into Anki.
    /// Read-only: writes no `@id`, no `deck-id.txt`.
    Preview(PreviewArgs),
    /// Run the language server (LSP over stdio) for editors.
    Lsp,
    /// Print the card file format reference (Markdown), e.g. for an AI
    /// agent to read before writing or editing cards.
    Format,
}

#[derive(Args)]
pub struct PreviewArgs {
    /// Card files and/or directories (directories are recursed for .md/.cards).
    #[arg(required = true)]
    pub paths: Vec<PathBuf>,

    /// Output .html path.
    #[arg(short, long, default_value = "preview.html")]
    pub output: PathBuf,

    /// Name of the top deck, in place of the previewed directory's own name.
    #[arg(long, value_name = "NAME")]
    pub deck: Option<String>,

    /// Serve a live preview on localhost instead of writing a page; it
    /// reloads whenever a card or media file changes.
    #[arg(long, conflicts_with = "output")]
    pub serve: bool,

    /// Port for --serve (default: any free port).
    #[arg(long, requires = "serve", default_value_t = 0)]
    pub port: u16,
}

#[derive(Args)]
pub struct BuildArgs {
    /// Card files and/or directories (directories are recursed for .md/.cards).
    #[arg(required = true)]
    pub paths: Vec<PathBuf>,

    /// Output .apkg path.
    #[arg(short, long, default_value = "deck.apkg")]
    pub output: PathBuf,

    /// Name of the top deck, in place of the built directory's own name.
    #[arg(long, value_name = "NAME")]
    pub deck: Option<String>,

    /// Parse + validate only: write nothing (no @id, no deck-id.txt, no .apkg).
    #[arg(long)]
    pub check: bool,

    /// Build + emit but do not persist ids back into sources.
    #[arg(long = "no-write-back")]
    pub no_write_back: bool,

    /// Rewrite legacy source syntax to its canonical form during write-back
    /// (e.g. `<!-- @id … -->` → `// @id …`).
    #[arg(long = "upgrade-source", conflicts_with_all = ["check", "no_write_back"])]
    pub upgrade_source: bool,

    /// Build even if media files cannot be found: each such reference becomes
    /// a visible `<missing media>` marker on the card and a warning.
    #[arg(long = "ignore-missing-media")]
    pub ignore_missing_media: bool,

    /// Increase output detail (to stderr): -v a summary, -vv per-item lines.
    #[arg(short, long, action = clap::ArgAction::Count)]
    pub verbose: u8,
}
