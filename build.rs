//! With the `embed-mathjax` feature, put the pinned MathJax build in `OUT_DIR`
//! for `src/preview/mathjax.rs` to compile in. Without it, this does nothing.

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    #[cfg(feature = "embed-mathjax")]
    mathjax::provide();
}

#[cfg(feature = "embed-mathjax")]
mod mathjax {
    use std::path::PathBuf;
    use std::{env, fs};

    /// Must match `CDN_URL` in `src/preview/mathjax.rs`.
    const URL: &str = "https://cdn.jsdelivr.net/npm/mathjax@3.2.2/es5/tex-svg-full.js";
    /// The blake3 hash of the file at [`URL`].
    const BLAKE3: &str = "8ec4830909e7ae155fabe6fff43b6a38ce4317256dfe81779698cd7f048376c2";
    /// Use this local copy instead of downloading (offline or sandboxed
    /// builds, such as Nix). It must be the same file: its hash is checked.
    const LOCAL: &str = "ANKIGEN_MATHJAX_JS";

    pub fn provide() {
        println!("cargo::rerun-if-env-changed={LOCAL}");
        let out = PathBuf::from(env::var_os("OUT_DIR").expect("cargo sets OUT_DIR"))
            .join("tex-svg-full.js");

        let bytes = match env::var_os(LOCAL) {
            Some(path) => {
                let path = PathBuf::from(path);
                println!("cargo::rerun-if-changed={}", path.display());
                fs::read(&path).unwrap_or_else(|e| {
                    panic!("embed-mathjax: cannot read {LOCAL}={}: {e}", path.display())
                })
            }
            // A previous build already fetched it.
            None if fs::read(&out).is_ok_and(|b| matches(&b)) => return,
            None => download(),
        };
        if !matches(&bytes) {
            panic!(
                "embed-mathjax: MathJax has blake3 {}, expected {BLAKE3}; it must be {URL}",
                blake3::hash(&bytes).to_hex()
            );
        }
        fs::write(&out, bytes)
            .unwrap_or_else(|e| panic!("embed-mathjax: writing {}: {e}", out.display()));
    }

    fn matches(bytes: &[u8]) -> bool {
        blake3::hash(bytes).to_hex().as_str() == BLAKE3
    }

    fn download() -> Vec<u8> {
        let fail = |e: ureq::Error| -> ! {
            panic!(
                "embed-mathjax: downloading {URL} failed: {e}\n\
                 Without network access, download it yourself and set {LOCAL} to its path."
            )
        };
        ureq::get(URL)
            .call()
            .unwrap_or_else(|e| fail(e))
            .body_mut()
            .read_to_vec()
            .unwrap_or_else(|e| fail(e))
    }
}
