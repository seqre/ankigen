//! MathJax for the preview page. Anki typesets `\(…\)` / `\[…\]` with MathJax
//! 3 when it shows a card, so the preview loads MathJax 3 configured like
//! Anki's: the same delimiters (`$` is not one), escapes left alone, and the
//! `noerrors` and `mhchem` extensions.
//!
//! It loads the SVG build, which is one self-contained file (no font
//! directory). By default the page pulls it from a pinned CDN URL; with the
//! `embed-mathjax` feature `build.rs` fetches the same file at build time and
//! it is compiled in, so the preview works offline.

/// The pinned MathJax release. `build.rs` pins the same file by hash.
pub const CDN_URL: &str = "https://cdn.jsdelivr.net/npm/mathjax@3.2.2/es5/tex-svg-full.js";

/// Subresource integrity of [`CDN_URL`], so a tampered CDN copy won't run.
const CDN_INTEGRITY: &str =
    "sha384-4kE/rQ11E8xT9QgrCBTyvenkuPfQo8rXYQvJZuMgxyPOoUfpatjQPlgdv6V5yhUK";

/// The MathJax source compiled into the binary, if any.
#[cfg(feature = "embed-mathjax")]
pub const EMBEDDED: Option<&str> = Some(include_str!(concat!(env!("OUT_DIR"), "/tex-svg-full.js")));
#[cfg(not(feature = "embed-mathjax"))]
pub const EMBEDDED: Option<&str> = None;

/// Anki's MathJax settings (from its `ts/mathjax` config).
const CONFIG: &str = r#"<script>
window.MathJax = {
  tex: {
    inlineMath: [["\\(", "\\)"]],
    displayMath: [["\\[", "\\]"]],
    processEscapes: false,
    processEnvironments: false,
    processRefs: false,
    packages: { "[+]": ["noerrors", "mhchem"] },
  },
  svg: { fontCache: "global" },
  options: { ignoreHtmlClass: "tex2jax_ignore", processHtmlClass: "tex2jax_process" },
};
</script>"#;

/// The `<script>` tags that configure and load MathJax. An embedded copy is
/// loaded from `served_at` when the page has a server to fetch it from, and
/// inlined otherwise; without one, the page loads the pinned CDN copy.
pub fn script_tags(served_at: Option<&str>) -> String {
    let load = match (EMBEDDED, served_at) {
        (Some(_), Some(url)) => format!(r#"<script defer src="{url}"></script>"#),
        // Inside `<script>`, only `</script` can end the element early.
        (Some(js), None) => format!("<script>{}</script>", js.replace("</script", "<\\/script")),
        (None, _) => format!(
            r#"<script defer src="{CDN_URL}" integrity="{CDN_INTEGRITY}" crossorigin="anonymous"></script>"#
        ),
    };
    format!("{CONFIG}\n{load}")
}
