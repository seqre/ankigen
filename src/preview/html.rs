//! The preview page: every card's front and back, styled with the models' own
//! CSS, with MathJax to typeset the math.

use std::fmt::Write as _;
use std::path::Path;

use crate::anki::models::CSS;
use crate::render::{escape_attr, escape_html};

use super::{Preview, mathjax};

/// How a page refers to the things around it.
pub struct PageOptions<'a> {
    /// The URL a media file (by its package basename) is loaded from, or
    /// `None` to leave the reference as it is.
    pub media_url: &'a dyn Fn(&str) -> Option<String>,
    /// Where a server serves the embedded MathJax; `None` inlines it.
    pub mathjax_at: Option<&'a str>,
    /// For a live page: the generation it shows, which it polls the server
    /// with to reload when that changes.
    pub live_generation: Option<u64>,
}

pub fn page(preview: &Preview, opts: &PageOptions) -> String {
    let mut body = String::new();
    let cards: usize = preview
        .decks
        .iter()
        .flat_map(|d| &d.notes)
        .map(|n| n.cards.len())
        .sum();
    let notes: usize = preview.decks.iter().map(|d| d.notes.len()).sum();

    let _ = write!(
        body,
        r#"<header class="tex2jax_ignore"><h1>ankigen preview</h1><span class="count">{notes} notes · {cards} cards</span><button id="toggle-hide" type="button">Hide answers</button><button id="toggle-night" type="button">Night mode</button></header><main>"#
    );

    if !preview.problems.is_empty() {
        body.push_str(r#"<ul class="problems tex2jax_ignore">"#);
        for p in &preview.problems {
            let class = if p.warning { "warning" } else { "error" };
            let _ = write!(body, r#"<li class="{class}">"#);
            if !p.file.as_os_str().is_empty() {
                let _ = write!(body, "<code>{}:{}</code> ", shown_path(&p.file), p.line);
            }
            let _ = write!(body, "{}</li>", escape_html(&p.message));
        }
        body.push_str("</ul>");
    }
    if preview.decks.is_empty() {
        body.push_str(r#"<p class="empty">No cards to show.</p>"#);
    }

    for deck in &preview.decks {
        let _ = write!(
            body,
            r#"<h2 class="deck tex2jax_ignore">{}</h2>"#,
            escape_html(&deck.name)
        );
        for note in &deck.notes {
            let _ = write!(
                body,
                r#"<article class="note" id="{}"><div class="meta tex2jax_ignore"><span>{}:{}</span><span>{}</span>"#,
                escape_attr(&note.anchor),
                shown_path(&note.file),
                note.line,
                note.model.as_str()
            );
            for tag in &note.tags {
                let _ = write!(body, r#"<span class="tag">#{}</span>"#, escape_html(tag));
            }
            if note.is_new {
                body.push_str(r#"<span class="new">new</span>"#);
            }
            body.push_str("</div>");
            if note.cards.is_empty() {
                body.push_str(r#"<p class="empty">This note makes no cards.</p>"#);
            }
            for card in &note.cards {
                let _ = write!(
                    body,
                    r#"<div class="pair"><div class="side card" data-label="{label} · front"><div class="content">{}</div></div><div class="side card back" data-label="{label} · back"><div class="content">{}</div></div></div>"#,
                    rewrite_media(&card.front, opts.media_url),
                    rewrite_media(&card.back, opts.media_url),
                    label = escape_attr(&card.label),
                );
            }
            body.push_str("</article>");
        }
    }
    body.push_str("</main>");

    let live = match opts.live_generation {
        Some(generation) => LIVE_JS.replace("GENERATION", &generation.to_string()),
        None => String::new(),
    };
    format!(
        "<!doctype html>\n<html lang=\"en\"><head><meta charset=\"utf-8\">\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\
         <title>ankigen preview</title>\n<style>\n{CSS}</style>\n<style>{PAGE_CSS}</style>\n{}\n\
         </head><body>{body}<script>{PAGE_JS}</script>{live}</body></html>\n",
        mathjax::script_tags(opts.mathjax_at),
    )
}

/// A path as the page shows it: relative to the working directory when under it.
fn shown_path(path: &Path) -> String {
    let cwd = std::env::current_dir().ok();
    let rel = cwd.as_deref().and_then(|cwd| path.strip_prefix(cwd).ok());
    escape_html(&rel.unwrap_or(path).display().to_string())
}

/// Point a field's media at URLs the page can load: `src="…"` attributes, and
/// `[sound:…]` tags, which become audio players (Anki shows a play button).
pub fn rewrite_media(html: &str, media_url: &dyn Fn(&str) -> Option<String>) -> String {
    const SRC: &str = "src=\"";
    const SOUND: &str = "[sound:";
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    loop {
        let src = rest.find(SRC);
        let sound = rest.find(SOUND);
        let (at, prefix, close) = match (src, sound) {
            (Some(s), Some(a)) if a < s => (a, SOUND, ']'),
            (Some(s), _) => (s, SRC, '"'),
            (None, Some(a)) => (a, SOUND, ']'),
            (None, None) => break,
        };
        let start = at + prefix.len();
        let Some(len) = rest[start..].find(close) else {
            break;
        };
        let name = &rest[start..start + len];
        out.push_str(&rest[..at]);
        if prefix == SRC {
            let url = media_url(name).map(|u| escape_attr(&u));
            let _ = write!(out, "{SRC}{}\"", url.as_deref().unwrap_or(name));
        } else {
            let remote = name.starts_with("http://") || name.starts_with("https://");
            match media_url(name).or_else(|| remote.then(|| name.to_string())) {
                Some(url) => {
                    let _ = write!(
                        out,
                        r#"<audio controls src="{}"></audio>"#,
                        escape_attr(&url)
                    );
                }
                None => out.push_str(&rest[at..start + len + 1]),
            }
        }
        rest = &rest[start + len + 1..];
    }
    out.push_str(rest);
    out
}

/// The page around the cards. The cards themselves are styled by the models'
/// CSS: each side is a `.card`, and night mode sets `.night_mode` on the body,
/// just as Anki does.
const PAGE_CSS: &str = r#"
body { margin: 0; font-family: system-ui, sans-serif; background: #eef0f2; color: #222; }
body.night_mode { background: #1c1c1c; color: #ddd; color-scheme: dark; }
header { position: sticky; top: 0; z-index: 1; display: flex; gap: .8em; align-items: center;
  padding: .5em 1.2em; background: inherit; border-bottom: 1px solid #8884; }
header h1 { font-size: 1em; margin: 0; }
header .count { flex: 1; font-size: .85em; opacity: .7; }
header button { font: inherit; font-size: .85em; padding: .3em .8em; cursor: pointer; }
main { max-width: 1200px; margin: 0 auto; padding: .5em 1.2em 3em; }
.problems { list-style: none; margin: 1em 0; padding: .6em 1em; border-left: 4px solid #c62828;
  background: #c628281a; text-align: left; }
.problems li { margin: .2em 0; }
.problems .warning { color: #9a5b00; }
body.night_mode .problems .warning { color: #ffb74d; }
.empty { opacity: .6; }
h2.deck { font-size: .95em; font-weight: 600; margin: 2em 0 .6em; opacity: .75; }
.note { margin: 0 0 1.2em; border: 1px solid #8885; border-radius: 8px; overflow: hidden; }
.note:target { outline: 3px solid #1565c0; outline-offset: 2px; }
.meta { display: flex; flex-wrap: wrap; gap: .9em; padding: .35em .8em; font: .78em ui-monospace, monospace;
  background: #8881; border-bottom: 1px solid #8884; }
.meta .new { color: #2e7d32; font-weight: 600; }
.pair { display: grid; grid-template-columns: 1fr 1fr; }
.pair + .pair { border-top: 1px dashed #8886; }
.side { position: relative; min-width: 0; padding: 1.7em 1em 1em; }
.side + .side { border-left: 1px solid #8884; }
.side::before { content: attr(data-label); position: absolute; top: .45em; left: .8em;
  font: .62rem system-ui, sans-serif; letter-spacing: .06em; text-transform: uppercase; opacity: .55; }
body.hide-answers .pair:not(.revealed) .back > .content { visibility: hidden; }
body.hide-answers .pair:not(.revealed) { cursor: pointer; }
input.typeans { font: inherit; width: 80%; margin-top: .4em; }
#typeans { font-size: 1em; }
@media (max-width: 720px) {
  .pair { grid-template-columns: 1fr; }
  .side + .side { border-left: 0; border-top: 1px solid #8884; }
}
"#;

/// Night mode and hidden answers, remembered across reloads. With answers
/// hidden, clicking a card reveals its back.
const PAGE_JS: &str = r#"
(() => {
  const body = document.body, store = localStorage;
  const toggles = { night: "night_mode", hide: "hide-answers" };
  for (const [key, cls] of Object.entries(toggles)) {
    const saved = store.getItem("ankigen." + key);
    const on = saved === null
      ? key === "night" && matchMedia("(prefers-color-scheme: dark)").matches
      : saved === "1";
    body.classList.toggle(cls, on);
    document.getElementById("toggle-" + key).addEventListener("click", () => {
      store.setItem("ankigen." + key, body.classList.toggle(cls) ? "1" : "0");
    });
  }
  document.addEventListener("click", (e) => {
    const pair = e.target.closest(".pair");
    if (pair && body.classList.contains("hide-answers")) pair.classList.toggle("revealed");
  });
})();
"#;

/// Live reload: wait on the server for a newer generation, then reload,
/// keeping the scroll position (restored once MathJax has typeset).
const LIVE_JS: &str = r#"<script>
(() => {
  const generation = GENERATION;
  const y = sessionStorage.getItem("ankigen.scroll");
  sessionStorage.removeItem("ankigen.scroll");
  if (y !== null) {
    addEventListener("load", () => {
      const ready = window.MathJax?.startup?.promise ?? Promise.resolve();
      ready.then(() => scrollTo(0, Number(y)));
    });
  }
  (async () => {
    for (;;) {
      try {
        const r = await fetch("/_/wait?gen=" + generation, { cache: "no-store" });
        if (r.ok && Number(await r.text()) !== generation) {
          sessionStorage.setItem("ankigen.scroll", String(scrollY));
          location.reload();
          return;
        }
      } catch {
        await new Promise((resolve) => setTimeout(resolve, 1000));
      }
    }
  })();
})();
</script>"#;

#[cfg(test)]
mod tests {
    use super::*;

    fn media(name: &str) -> Option<String> {
        (name == "ab12cd34-cat.png" || name == "ab12cd34-hi.mp3").then(|| format!("/media/{name}"))
    }

    #[test]
    fn rewrites_known_media_only() {
        let html =
            r#"<img src="ab12cd34-cat.png"> <a href="x">x</a> <img src="https://e.com/a.png">"#;
        assert_eq!(
            rewrite_media(html, &media),
            r#"<img src="/media/ab12cd34-cat.png"> <a href="x">x</a> <img src="https://e.com/a.png">"#
        );
    }

    #[test]
    fn sound_tags_become_players() {
        assert_eq!(
            rewrite_media("say [sound:ab12cd34-hi.mp3] [sound:gone.mp3]", &media),
            r#"say <audio controls src="/media/ab12cd34-hi.mp3"></audio> [sound:gone.mp3]"#
        );
        assert_eq!(
            rewrite_media("[sound:https://e.com/a.mp3]", &media),
            r#"<audio controls src="https://e.com/a.mp3"></audio>"#
        );
    }

    #[test]
    fn leaves_unterminated_references() {
        assert_eq!(rewrite_media("a [sound:b", &media), "a [sound:b");
    }
}
