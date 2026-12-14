//! Cloze expansion: turn the `==…==` shorthand into Anki's `{{cN::…}}`.
//!
//! Runs *before* the inline grammar, so the markdown inside a deletion
//! (`==**bold**==`) is still rendered. The scan is code-aware: `==` inside an
//! inline `` `code` `` span is left literal. Mixing `==` with native
//! `{{cN::…}}` in one field is rejected.

use std::ops::Range;

#[derive(Debug)]
pub struct MixedCloze;

/// Replace each `==inner==` with `{{cN::inner}}` (auto-incrementing `N`).
/// `inner` is copied verbatim, so `==a::hint==` becomes `{{c1::a::hint}}`.
pub fn expand(field: &str) -> Result<String, MixedCloze> {
    let spans = shorthand_spans(field);
    if !spans.is_empty() && has_native_cloze(field) {
        return Err(MixedCloze);
    }
    let mut out = String::with_capacity(field.len());
    let mut copied = 0;
    for (n, span) in spans.iter().enumerate() {
        out.push_str(&field[copied..span.start]);
        out.push_str("{{c");
        out.push_str(&(n + 1).to_string());
        out.push_str("::");
        out.push_str(&field[span.start + 2..span.end - 2]);
        out.push_str("}}");
        copied = span.end;
    }
    out.push_str(&field[copied..]);
    Ok(out)
}

/// The byte range of every `==inner==` deletion in `field`, delimiters
/// included, in order. `==` inside inline code or math is not a deletion.
pub fn shorthand_spans(field: &str) -> Vec<Range<usize>> {
    let mut spans = Vec::new();
    let mut pos = 0;
    let mut in_code = false;

    while let Some(ch) = field[pos..].chars().next() {
        let rest = &field[pos..];
        if ch == '`' {
            in_code = !in_code;
            pos += 1;
            continue;
        }
        // Skip `$…$` / `$$…$$` math so a body containing `==` (e.g.
        // `$a == b$`) is not mistaken for a cloze. Mirrors the `in_code` guard.
        if !in_code && ch == '$' {
            pos += math_len(rest);
            continue;
        }
        if !in_code
            && let Some(after_open) = rest.strip_prefix("==")
            && let Some(close) = after_open.find("==")
        {
            let end = pos + 2 + close + 2;
            spans.push(pos..end);
            pos = end;
            continue;
        }
        pos += ch.len_utf8();
    }
    spans
}

/// The length of the `$…$` / `$$…$$` math span at the start of `rest` (which
/// begins with `$`). If there is no matching closer, only the opening `$` is
/// counted so the scan can continue past it.
fn math_len(rest: &str) -> usize {
    let (delim, len) = if rest.starts_with("$$") {
        ("$$", 2)
    } else {
        ("$", 1)
    };
    match rest[len..].find(delim) {
        Some(close) => len + close + len,
        None => 1,
    }
}

/// Does the text already contain a native `{{cN::…}}` deletion?
pub fn has_native_cloze(s: &str) -> bool {
    let mut rest = s;
    while let Some(pos) = rest.find("{{c") {
        let tail = &rest[pos + 3..];
        let digits: String = tail.chars().take_while(|c| c.is_ascii_digit()).collect();
        if !digits.is_empty() && tail[digits.len()..].starts_with("::") {
            return true;
        }
        rest = &rest[pos + 3..];
    }
    false
}

/// The distinct `N`s of the native `{{cN::…}}` deletions in `s`, ascending.
pub fn native_numbers(s: &str) -> Vec<u32> {
    let mut numbers = Vec::new();
    let mut rest = s;
    while let Some(at) = rest.find("{{c") {
        rest = &rest[at + 3..];
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        if digits > 0
            && rest[digits..].starts_with("::")
            && let Ok(n) = rest[..digits].parse::<u32>()
        {
            numbers.push(n);
        }
    }
    numbers.sort_unstable();
    numbers.dedup();
    numbers
}

/// How many Anki cards a cloze source text yields: one per `==…==` (each gets
/// its own number), or one per distinct `N` among native `{{cN::…}}`.
pub fn card_count(text: &str) -> usize {
    match shorthand_spans(text).len() {
        0 => native_numbers(text).len(),
        n => n,
    }
}

/// Which side of a card a cloze text is shown on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Question,
    Answer,
}

/// Show a rendered cloze field as Anki does for card `ord`: on the question
/// side its deletions become `[...]` (or `[hint]`), on the answer side they are
/// revealed; every other deletion just shows its text. Deletions may nest.
pub fn show(html: &str, ord: u32, side: Side) -> String {
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    show_into(&mut rest, ord, side, &mut out, false);
    out
}

/// Copy `rest` into `out`, consuming it, until the `}}` that closes the
/// enclosing deletion (when `nested`) or the end of the text.
fn show_into(rest: &mut &str, ord: u32, side: Side, out: &mut String, nested: bool) {
    loop {
        let open = rest
            .find("{{c")
            .filter(|&at| open_len(&rest[at..]).is_some());
        let close = if nested { rest.find("}}") } else { None };
        match (open, close) {
            (Some(o), c) if c.is_none_or(|c| o < c) => {
                out.push_str(&rest[..o]);
                let (len, n) = open_len(&rest[o..]).expect("checked above");
                *rest = &rest[o + len..];
                let mut inner = String::new();
                show_into(rest, ord, side, &mut inner, true);
                // Like Anki, the hint follows the first `::` of the text.
                let (text, hint) = match inner.find("::") {
                    Some(at) => (&inner[..at], Some(&inner[at + 2..])),
                    None => (inner.as_str(), None),
                };
                if n != ord {
                    out.push_str(text);
                } else if side == Side::Question {
                    out.push_str("<span class=\"cloze\">[");
                    out.push_str(hint.unwrap_or("..."));
                    out.push_str("]</span>");
                } else {
                    out.push_str("<span class=\"cloze\">");
                    out.push_str(text);
                    out.push_str("</span>");
                }
            }
            (_, Some(c)) => {
                out.push_str(&rest[..c]);
                *rest = &rest[c + 2..];
                return;
            }
            (None, None) => {
                out.push_str(rest);
                *rest = "";
                return;
            }
            // Unreachable: an `open` after `close` takes the arm above.
            (Some(_), None) => unreachable!(),
        }
    }
}

/// If `s` starts with `{{cN::`, its length and `N`.
fn open_len(s: &str) -> Option<(usize, u32)> {
    let tail = s.strip_prefix("{{c")?;
    let digits = tail.bytes().take_while(u8::is_ascii_digit).count();
    let n = tail[..digits].parse().ok()?;
    tail[digits..]
        .starts_with("::")
        .then_some((3 + digits + 2, n))
}

/// Does the text contain the `==…==` shorthand (outside inline code)?
pub fn has_shorthand_cloze(s: &str) -> bool {
    let mut rest = s;
    let mut in_code = false;
    while let Some(ch) = rest.chars().next() {
        if ch == '`' {
            in_code = !in_code;
        } else if !in_code
            && let Some(after) = rest.strip_prefix("==")
            && after.contains("==")
        {
            return true;
        }
        rest = &rest[ch.len_utf8()..];
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_left_to_right() {
        assert_eq!(
            expand("a ==b== and ==c==").unwrap(),
            "a {{c1::b}} and {{c2::c}}"
        );
    }

    #[test]
    fn hint_passthrough() {
        assert_eq!(
            expand("==Paris::capital==").unwrap(),
            "{{c1::Paris::capital}}"
        );
    }

    #[test]
    fn keeps_markdown_inside() {
        assert_eq!(expand("==**SYN**==").unwrap(), "{{c1::**SYN**}}");
    }

    #[test]
    fn skips_code_spans() {
        assert_eq!(expand("`==x==` ==y==").unwrap(), "`==x==` {{c1::y}}");
    }

    #[test]
    fn native_passthrough() {
        assert_eq!(expand("{{c1::Paris}}").unwrap(), "{{c1::Paris}}");
    }

    #[test]
    fn mixed_is_error() {
        assert!(expand("{{c1::Paris}} and ==Rome==").is_err());
    }

    #[test]
    fn skips_math_spans() {
        // `==` inside math is not a cloze.
        assert_eq!(expand("$a == b$ ==y==").unwrap(), "$a == b$ {{c1::y}}");
        assert_eq!(expand("$$a == b$$ ==y==").unwrap(), "$$a == b$$ {{c1::y}}");
    }

    #[test]
    fn cloze_around_math() {
        // A deletion wrapping math keeps the math for the inline stage.
        assert_eq!(expand("==$x^2$==").unwrap(), "{{c1::$x^2$}}");
    }

    #[test]
    fn lists_distinct_native_numbers() {
        assert_eq!(
            native_numbers("{{c2::a}} {{c1::b}} {{c2::c}} {{cx::d}}"),
            [1, 2]
        );
        assert_eq!(card_count("==a== ==b=="), 2);
        assert_eq!(card_count("{{c1::a}} {{c1::b}}"), 1);
    }

    #[test]
    fn shows_the_active_deletion() {
        let s = "{{c1::Paris}} is in {{c2::France::country}}";
        assert_eq!(
            show(s, 1, Side::Question),
            "<span class=\"cloze\">[...]</span> is in France"
        );
        assert_eq!(
            show(s, 2, Side::Question),
            "Paris is in <span class=\"cloze\">[country]</span>"
        );
        assert_eq!(
            show(s, 2, Side::Answer),
            "Paris is in <span class=\"cloze\">France</span>"
        );
    }

    #[test]
    fn shows_nested_and_math_deletions() {
        let s = "{{c1::a {{c2::b}} c}} \\(x\\)";
        assert_eq!(
            show(s, 2, Side::Question),
            "a <span class=\"cloze\">[...]</span> c \\(x\\)"
        );
        assert_eq!(
            show(s, 1, Side::Answer),
            "<span class=\"cloze\">a b c</span> \\(x\\)"
        );
        assert_eq!(
            show("{{c1::\\(x^2\\)}}", 1, Side::Answer),
            "<span class=\"cloze\">\\(x^2\\)</span>"
        );
    }

    #[test]
    fn leaves_stray_braces_alone() {
        assert_eq!(show("a }} b {{c", 1, Side::Question), "a }} b {{c");
    }

    #[test]
    fn spans_cover_the_delimiters() {
        let s = "a ==b== `==c==` $x == y$ ==d::hint==";
        let got: Vec<&str> = shorthand_spans(s).into_iter().map(|r| &s[r]).collect();
        assert_eq!(got, ["==b==", "==d::hint=="]);
    }
}
