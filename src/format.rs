//! `ankigen format`: the card-format reference, for agents and humans.
//!
//! The text lives in `format.md` next to this file and is compiled into the
//! binary, so the reference always matches the `ankigen` that prints it.

/// The card-format reference printed by `ankigen format` (Markdown).
pub const REFERENCE: &str = include_str!("format.md");

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;
    use std::path::Path;

    use super::REFERENCE;
    use crate::check::resolve_model;
    use crate::source::cards::parse;

    /// The `## Example` code block of the reference.
    fn example() -> &'static str {
        let after = REFERENCE
            .split_once("## Example")
            .expect("reference has an Example section")
            .1;
        let body = after.split_once("```\n").expect("example opens a fence").1;
        body.split_once("\n```")
            .expect("example closes its fence")
            .0
    }

    /// The example must stay a valid card file covering every current note
    /// type, so the reference can't drift from what the parser accepts.
    #[test]
    fn example_parses_and_covers_every_note_type() {
        let file = parse(example(), Path::new("example.cards")).expect("example parses");
        let models: BTreeSet<&str> = file
            .cards
            .iter()
            .map(|c| resolve_model(c).expect("example card resolves").as_str())
            .collect();
        assert_eq!(
            models,
            BTreeSet::from(["basic-example", "cloze", "reversed", "type-in"])
        );
    }
}
