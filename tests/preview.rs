//! `ankigen preview`: renders every card to one page, and writes nothing but
//! that page.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use ankigen::preview::{PreviewOptions, mathjax, run};

/// Every file under `dir`, with its bytes.
fn snapshot(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    walkdir::WalkDir::new(dir)
        .into_iter()
        .map(Result::unwrap)
        .filter(|e| e.file_type().is_file())
        .map(|e| (e.path().to_path_buf(), std::fs::read(e.path()).unwrap()))
        .collect()
}

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

#[test]
fn previews_every_card_and_writes_nothing_else() {
    let tmp = tempfile::tempdir().unwrap();
    let cards = tmp.path().join("Deck");
    write(
        &cards.join("Math/math.md"),
        "tags: math\n\n\
         q: Quadratic formula?\na: $$x = \\frac{-b \\pm \\sqrt{b^2-4ac}}{2a}$$\n\n\
         q: Euler: ==$e^{i\\pi} + 1 = 0$== and ==Euler::who==\n\n\
         q: thank you\nr: gracias\n\n\
         q: Status code for OK\nt: 200\n\n\
         q: no answer\n",
    );
    write(
        &cards.join("pic.md"),
        "q: A picture [image:cat.png]\na: [sound:gone.mp3]\n",
    );
    write(&cards.join("cat.png"), "not really a png");
    let before = snapshot(tmp.path());

    let out = tmp.path().join("out/preview.html");
    std::fs::create_dir_all(out.parent().unwrap()).unwrap();
    run(
        std::slice::from_ref(&cards),
        &PreviewOptions {
            output: out.clone(),
            deck_root: None,
            serve: None,
        },
    )
    .unwrap();

    // Read-only: no `@id` lines, no `deck-id.txt`, only the page is new.
    let mut after = snapshot(tmp.path());
    let page = String::from_utf8(after.remove(&out).unwrap()).unwrap();
    assert_eq!(after, before);

    // Decks, and each card of each note, both sides.
    assert!(page.contains(">Deck::Math</h2>"));
    assert!(page.contains(r#"<h2 class="deck tex2jax_ignore">Deck</h2>"#));
    assert!(page.contains("\\[x = \\frac{-b \\pm \\sqrt{b^2-4ac}}{2a}\\]"));
    assert!(page.contains(r#"<span class="cloze">\(e^{i\pi} + 1 = 0\)</span>"#));
    assert!(page.contains(r#"<span class="cloze">[who]</span>"#));
    assert!(page.contains(r#"data-label="Reverse · front""#));
    assert!(page.contains(r#"class="typeans""#));
    // The broken block is listed, and its neighbours still render.
    assert!(page.contains("card has `q:` but no answer"));
    // Media is linked where it lies; a missing file is a warning.
    let cat = std::fs::canonicalize(cards.join("cat.png")).unwrap();
    assert!(page.contains(&format!(r#"src="file://{}""#, cat.display())));
    assert!(page.contains(r#"<li class="warning">"#));
    assert!(page.contains("gone.mp3"));

    // MathJax: inlined when embedded, otherwise from the pinned CDN.
    assert!(page.contains("window.MathJax"));
    match mathjax::EMBEDDED {
        Some(_) => assert!(!page.contains(mathjax::CDN_URL)),
        None => assert!(page.contains(mathjax::CDN_URL)),
    }
}

/// A bare HTTP/1.0 GET: the status code and the body.
fn get(url: &str, path: &str) -> (u16, String) {
    use std::io::{Read, Write};
    let addr = url.trim_start_matches("http://").trim_end_matches('/');
    let mut stream = std::net::TcpStream::connect(addr).unwrap();
    write!(stream, "GET {path} HTTP/1.0\r\nHost: {addr}\r\n\r\n").unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    let status = response[9..12].parse().unwrap();
    let body = response.split_once("\r\n\r\n").unwrap().1.to_string();
    (status, body)
}

#[test]
fn server_serves_the_page_its_media_and_reloads() {
    use ankigen::preview::serve::PreviewServer;
    use ankigen::preview::{Source, collect};

    let tmp = tempfile::tempdir().unwrap();
    write(&tmp.path().join("cat.png"), "pixels");
    write(&tmp.path().join("secret.txt"), "secret");
    let source = |text: &str| Source {
        path: tmp.path().join("cards.md"),
        root: tmp.path().to_path_buf(),
        text: text.to_string(),
    };

    let server = PreviewServer::start(0).unwrap();
    let url = server.url();
    server.publish(&collect(
        &[source("q: first [image:cat.png]\na: A\n")],
        None,
    ));

    let (status, page) = get(&url, "/");
    assert_eq!(status, 200);
    assert!(page.contains("first"));
    assert!(page.contains("const generation = 2;"));
    let media = page.split("src=\"/media/").nth(1).unwrap();
    let media = &media[..media.find('"').unwrap()];
    assert_eq!(
        get(&url, &format!("/media/{media}")),
        (200, "pixels".into())
    );
    // Only referenced media is reachable.
    assert_eq!(get(&url, "/media/secret.txt").0, 404);
    assert_eq!(get(&url, "/media/..%2Fsecret.txt").0, 404);

    // A page waiting on the current generation hears about the next one.
    let waiting = std::thread::spawn({
        let url = url.clone();
        move || get(&url, "/_/wait?gen=2")
    });
    std::thread::sleep(std::time::Duration::from_millis(100));
    server.publish(&collect(&[source("q: second\na: B\n")], None));
    assert_eq!(waiting.join().unwrap(), (200, "3".into()));
    assert!(get(&url, "/").1.contains("second"));
    // One that is behind is told at once.
    assert_eq!(get(&url, "/_/wait?gen=2"), (200, "3".into()));
}
