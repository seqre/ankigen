//! `ankigen` — compile simple text flashcards into an Anki `.apkg`, with stable
//! per-card identity so edits update existing cards instead of duplicating them.
//!
//! This is primarily a library; the `ankigen` binary is a thin wrapper over
//! [`run`].

// `AnkigenError` carries source text + spans for rich diagnostics, which makes
// it larger than clippy likes. The `Err` path is cold in a batch CLI, so the
// size is irrelevant; boxing it everywhere would only add noise.
#![allow(clippy::result_large_err)]

pub mod anki;
pub mod check;
pub mod cli;
pub mod deck;
pub mod error;
pub mod format;
pub mod id;
pub mod lsp;
pub mod media;
pub mod model;
pub mod pipeline;
pub mod preview;
pub mod render;
pub mod report;
pub mod source;
pub mod util;

pub use error::{AnkigenError, Result};
pub use model::{CardKindSpec, CardSpec, ModelKey, ParsedCard, ParsedFile};
pub use source::{CardSource, CardsSource};

/// Run the CLI: dispatch the chosen subcommand.
pub fn run(cli: cli::Cli) -> Result<()> {
    match cli.command {
        cli::Command::Build(args) => {
            let opts = pipeline::BuildOptions {
                output: args.output,
                deck_root: args.deck,
                check: args.check,
                write_back: !args.no_write_back,
                upgrade_source: args.upgrade_source,
                ignore_missing_media: args.ignore_missing_media,
                verbose: args.verbose,
            };
            pipeline::build(&args.paths, &opts)
        }
        cli::Command::Preview(args) => {
            let opts = preview::PreviewOptions {
                output: args.output,
                deck_root: args.deck,
                serve: args.serve.then_some(args.port),
            };
            preview::run(&args.paths, &opts)
        }
        cli::Command::Lsp => lsp::run(),
        cli::Command::Format => {
            print!("{}", format::REFERENCE);
            Ok(())
        }
    }
}
