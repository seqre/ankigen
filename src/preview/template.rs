//! Fill a model's card templates the way Anki does, for exactly the syntax
//! our templates use (see `anki::models::templates`): `{{Field}}`,
//! `{{FrontSide}}`, `{{#Field}}…{{/Field}}`, `{{cloze:Field}}` and
//! `{{type:Field}}`.

use std::collections::HashMap;

use crate::anki::models::templates;
use crate::model::ModelKey;
use crate::render::cloze::{self, Side};

use super::CardSides;

/// Every Anki card a note yields, with both sides as HTML: one per template,
/// or for a cloze note one per deletion number.
pub fn cards(model: ModelKey, fields: &HashMap<&str, &str>) -> Vec<CardSides> {
    let mut out = Vec::new();
    for t in templates(model) {
        if model == ModelKey::Cloze {
            let text = fields.get("Text").copied().unwrap_or("");
            for n in cloze::native_numbers(text) {
                out.push(card(&format!("Cloze {n}"), t.qfmt, t.afmt, fields, n));
            }
        } else {
            out.push(card(t.name, t.qfmt, t.afmt, fields, 0));
        }
    }
    out
}

/// What a template is being filled for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Pass {
    Question,
    /// The question again, as `{{FrontSide}}` on the answer side. Anki leaves
    /// the type-in box out of it: the answer side shows the answer instead.
    FrontSide,
    Answer,
}

fn card(label: &str, qfmt: &str, afmt: &str, fields: &HashMap<&str, &str>, ord: u32) -> CardSides {
    let front_side = fill(qfmt, fields, ord, Pass::FrontSide, "");
    CardSides {
        label: label.to_string(),
        front: fill(qfmt, fields, ord, Pass::Question, ""),
        back: fill(afmt, fields, ord, Pass::Answer, &front_side),
    }
}

fn fill(fmt: &str, fields: &HashMap<&str, &str>, ord: u32, pass: Pass, front_side: &str) -> String {
    let mut out = String::with_capacity(fmt.len());
    let mut rest = fmt;
    while let Some(open) = rest.find("{{") {
        out.push_str(&rest[..open]);
        let Some(close) = rest[open..].find("}}") else {
            out.push_str(&rest[open..]);
            return out;
        };
        let tag = rest[open + 2..open + close].trim();
        rest = &rest[open + close + 2..];

        if let Some(name) = tag.strip_prefix('#') {
            // A conditional section: kept only when the field has content.
            let end_tag = format!("{{{{/{name}}}}}");
            let (inner, after) = match rest.find(&end_tag) {
                Some(at) => (&rest[..at], &rest[at + end_tag.len()..]),
                None => (rest, ""),
            };
            let present = fields.get(name).is_some_and(|v| !v.trim().is_empty());
            if present {
                out.push_str(&fill(inner, fields, ord, pass, front_side));
            }
            rest = after;
        } else if tag == "FrontSide" {
            out.push_str(front_side);
        } else if let Some(name) = tag.strip_prefix("cloze:") {
            let side = match pass {
                Pass::Answer => Side::Answer,
                Pass::Question | Pass::FrontSide => Side::Question,
            };
            out.push_str(&cloze::show(
                fields.get(name).copied().unwrap_or(""),
                ord,
                side,
            ));
        } else if let Some(name) = tag.strip_prefix("type:") {
            match pass {
                Pass::Question => out.push_str(TYPE_BOX),
                Pass::FrontSide => {}
                Pass::Answer => out.push_str(&type_answer(fields, name)),
            }
        } else {
            out.push_str(fields.get(tag).copied().unwrap_or(""));
        }
    }
    out.push_str(rest);
    out
}

/// What `{{type:…}}` shows on the question side: a box to type into.
const TYPE_BOX: &str =
    r#"<input class="typeans" type="text" placeholder="type the answer" disabled>"#;

/// What `{{type:…}}` shows on the answer side. Anki compares what was typed
/// with the answer; with nothing typed, that is the answer itself.
fn type_answer(fields: &HashMap<&str, &str>, name: &str) -> String {
    format!(
        r#"<code id="typeans">{}</code>"#,
        fields.get(name).copied().unwrap_or("")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sides(model: ModelKey, fields: &[(&str, &str)]) -> Vec<(String, String, String)> {
        let fields: HashMap<&str, &str> = fields.iter().copied().collect();
        cards(model, &fields)
            .into_iter()
            .map(|c| (c.label, c.front, c.back))
            .collect()
    }

    #[test]
    fn basic_example_hides_an_empty_example() {
        let with = sides(
            ModelKey::BasicExample,
            &[("Front", "Q"), ("Back", "A"), ("Example", "E")],
        );
        insta::assert_debug_snapshot!(with);
        let without = sides(
            ModelKey::BasicExample,
            &[("Front", "Q"), ("Back", "A"), ("Example", "")],
        );
        assert_eq!(without[0].2, r#"Q<hr id="answer">A"#);
    }

    #[test]
    fn legacy_basic() {
        insta::assert_debug_snapshot!(sides(ModelKey::Basic, &[("Front", "Q"), ("Back", "A")]));
    }

    #[test]
    fn reversed_yields_two_cards() {
        insta::assert_debug_snapshot!(sides(
            ModelKey::Reversed,
            &[("Front", "thank you"), ("Back", "gracias"), ("Example", "")],
        ));
    }

    #[test]
    fn type_in_shows_a_box_then_the_answer() {
        insta::assert_debug_snapshot!(sides(
            ModelKey::TypeIn,
            &[("Front", "Q"), ("Answer", "gracias")],
        ));
    }

    #[test]
    fn cloze_yields_one_card_per_number() {
        insta::assert_debug_snapshot!(sides(
            ModelKey::Cloze,
            &[
                ("Text", "{{c1::Paris::city}} is in {{c2::\\(x^2\\)}}"),
                ("Back Extra", "more"),
            ],
        ));
    }
}
