//! End-to-end: drive the language server over an in-memory connection, the
//! way an editor would over stdio.

use std::path::Path;
use std::time::Duration;

use lsp_server::{Connection, Message, Notification, Request, RequestId, Response};
use lsp_types::Url;
use serde_json::{Value, json};

struct Client {
    conn: Connection,
    server: Option<std::thread::JoinHandle<()>>,
    next_id: i32,
}

impl Client {
    /// Start a server and complete the initialize handshake.
    fn start() -> Client {
        let (server_conn, conn) = Connection::memory();
        let server = std::thread::spawn(move || ankigen::lsp::serve(&server_conn).unwrap());
        let mut client = Client {
            conn,
            server: Some(server),
            next_id: 0,
        };
        let init = client.request(
            "initialize",
            json!({ "capabilities": {
                "general": { "positionEncodings": ["utf-8", "utf-16"] },
                "window": { "showDocument": { "support": true } },
            } }),
        );
        assert_eq!(init["capabilities"]["positionEncoding"], "utf-8");
        client.notify("initialized", json!({}));
        client
    }

    fn notify(&self, method: &str, params: Value) {
        let n = Notification::new(method.into(), params);
        self.conn.sender.send(Message::Notification(n)).unwrap();
    }

    /// Send a request and return its result, skipping notifications.
    fn request(&mut self, method: &str, params: Value) -> Value {
        self.next_id += 1;
        let id = RequestId::from(self.next_id);
        let req = Request::new(id.clone(), method.into(), params);
        self.conn.sender.send(Message::Request(req)).unwrap();
        loop {
            if let Message::Response(Response {
                id: got,
                response_result,
            }) = self.recv()
                && got == id
            {
                return response_result.unwrap_or_else(|e| panic!("{method} failed: {e:?}"));
            }
        }
    }

    fn recv(&self) -> Message {
        self.conn
            .receiver
            .recv_timeout(Duration::from_secs(10))
            .expect("server went quiet")
    }

    /// The next `publishDiagnostics` for `uri`, as `(line, message)` pairs.
    fn diagnostics(&self, uri: &Url) -> Vec<(u64, String)> {
        loop {
            if let Message::Notification(n) = self.recv()
                && n.method == "textDocument/publishDiagnostics"
                && n.params["uri"] == uri.as_str()
            {
                return n.params["diagnostics"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|d| {
                        (
                            d["range"]["start"]["line"].as_u64().unwrap(),
                            d["message"].as_str().unwrap().to_string(),
                        )
                    })
                    .collect();
            }
        }
    }

    /// The next `n` `publishDiagnostics`, as `(uri, diagnostic count)` sorted
    /// by uri: the server publishes open documents in no fixed order.
    fn diagnostic_counts(&self, n: usize) -> Vec<(Url, usize)> {
        let mut counts = Vec::new();
        while counts.len() < n {
            if let Message::Notification(n) = self.recv()
                && n.method == "textDocument/publishDiagnostics"
            {
                let uri = Url::parse(n.params["uri"].as_str().unwrap()).unwrap();
                counts.push((uri, n.params["diagnostics"].as_array().unwrap().len()));
            }
        }
        counts.sort();
        counts
    }

    fn open(&self, path: &Path, text: &str) -> Url {
        let uri = Url::from_file_path(path).unwrap();
        self.notify(
            "textDocument/didOpen",
            json!({ "textDocument": { "uri": uri, "languageId": "ankigen", "version": 1, "text": text } }),
        );
        uri
    }

    fn change(&self, uri: &Url, version: i32, text: &str) {
        self.notify(
            "textDocument/didChange",
            json!({
                "textDocument": { "uri": uri, "version": version },
                "contentChanges": [{ "text": text }],
            }),
        );
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        if std::thread::panicking() {
            return;
        }
        self.request("shutdown", Value::Null);
        self.notify("exit", Value::Null);
        self.server.take().unwrap().join().unwrap();
    }
}

#[test]
fn diagnostics_follow_edits() {
    let tmp = tempfile::tempdir().unwrap();
    let client = Client::start();
    let uri = client.open(&tmp.path().join("a.cards"), "q: Q\n\nq: Q2\na: A\nt: T\n");

    let diags = client.diagnostics(&uri);
    assert_eq!(diags.len(), 2);
    assert_eq!(diags[0].0, 0);
    assert!(
        diags[0]
            .1
            .starts_with("card has `q:` but no answer\nadd `a:`"),
        "message carries the help: {:?}",
        diags[0].1
    );
    assert_eq!(
        diags[1],
        (4, "use either `a:` or `t:`, not both".to_string())
    );

    client.change(&uri, 2, "q: Q\na: A\n");
    assert!(client.diagnostics(&uri).is_empty());
}

#[test]
fn duplicate_ids_are_found_across_the_deck_tree() {
    let tmp = tempfile::tempdir().unwrap();
    let id = "01ARZ3NDEKTSV4RRFFQ69G5FAV";
    let card = format!("// @id {id} model=type-in\nq: Q\nt: 1\n");
    // A built deck tree: `deck-id.txt` in the file's directory and its parent.
    let sub = tmp.path().join("deck/sub");
    std::fs::create_dir_all(&sub).unwrap();
    std::fs::write(tmp.path().join("deck/deck-id.txt"), "").unwrap();
    std::fs::write(sub.join("deck-id.txt"), "").unwrap();
    std::fs::write(tmp.path().join("deck/other.cards"), &card).unwrap();

    let client = Client::start();
    let a = client.open(&sub.join("a.cards"), &card);
    let diags = client.diagnostics(&a);
    assert_eq!(diags.len(), 1);
    assert_eq!(diags[0].0, 0);
    assert!(diags[0].1.contains("duplicate @id") && diags[0].1.contains("other.cards"));

    // Opening the other file republishes both: each now blames the other.
    let other = client.open(&tmp.path().join("deck/other.cards"), &card);
    assert_eq!(
        client.diagnostic_counts(2),
        [(other.clone(), 1), (a.clone(), 1)]
    );

    // An unsaved edit to the other file clears the error in both.
    client.change(&other, 2, "q: Q\nt: 1\n");
    assert_eq!(client.diagnostic_counts(2), [(other, 0), (a, 0)]);
}

#[test]
fn semantic_tokens_are_delta_encoded() {
    let tmp = tempfile::tempdir().unwrap();
    let mut client = Client::start();
    let uri = client.open(&tmp.path().join("a.cards"), "q: é **b**\nt: 200\n");
    client.diagnostics(&uri);

    let tokens = client.request(
        "textDocument/semanticTokens/full",
        json!({ "textDocument": { "uri": uri } }),
    );
    // (Δline, Δstart, length, type, modifiers); columns are UTF-8 bytes here.
    // Types index the legend: 1 keyword, 9 string, 12 strong.
    assert_eq!(
        tokens["data"],
        json!([0, 0, 2, 1, 0, 0, 6, 5, 12, 0, 1, 0, 2, 1, 0, 0, 3, 3, 9, 0])
    );
}

#[test]
fn hover_and_completion() {
    let tmp = tempfile::tempdir().unwrap();
    let mut client = Client::start();
    let uri = client.open(&tmp.path().join("a.cards"), "q: hello\nr: hola\n\nto");
    client.diagnostics(&uri);

    let at = |line: u32, character: u32| json!({ "textDocument": { "uri": uri }, "position": { "line": line, "character": character } });
    let hover = client.request("textDocument/hover", at(1, 4));
    assert!(
        hover["contents"]["value"]
            .as_str()
            .unwrap()
            .starts_with("**Basic + Reversed**")
    );
    assert_eq!(hover["range"]["end"], json!({ "line": 1, "character": 7 }));
    assert_eq!(client.request("textDocument/hover", at(3, 1)), Value::Null);

    let items = client.request("textDocument/completion", at(3, 2));
    assert_eq!(items.as_array().unwrap().len(), 1);
    assert_eq!(items[0]["label"], "topic:");
    assert_eq!(
        items[0]["textEdit"],
        json!({
            "range": { "start": { "line": 3, "character": 0 }, "end": { "line": 3, "character": 2 } },
            "newText": "topic: ",
        })
    );
}

#[test]
fn missing_media_is_a_warning() {
    let tmp = tempfile::tempdir().unwrap();
    let client = Client::start();
    let uri = client.open(
        &tmp.path().join("a.cards"),
        "q: no answer\n\nq: Q\na: [image:gone.png]\n",
    );
    let severities: Vec<u64> = loop {
        if let Message::Notification(n) = client.recv()
            && n.method == "textDocument/publishDiagnostics"
            && n.params["uri"] == uri.as_str()
        {
            let diags = n.params["diagnostics"].as_array().unwrap();
            break diags
                .iter()
                .map(|d| d["severity"].as_u64().unwrap())
                .collect();
        }
    };
    // LSP severities: 1 = error, 2 = warning.
    assert_eq!(severities, [1, 2]);
}

/// The body of a page from the preview server (a bare HTTP/1.0 GET).
fn fetch(url: &str) -> String {
    use std::io::{Read, Write};
    let rest = url.trim_start_matches("http://");
    let (addr, path) = rest.split_at(rest.find('/').unwrap());
    let path = path.split('#').next().unwrap();
    let mut stream = std::net::TcpStream::connect(addr).unwrap();
    write!(stream, "GET {path} HTTP/1.0\r\nHost: {addr}\r\n\r\n").unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    response.split_once("\r\n\r\n").unwrap().1.to_string()
}

/// The next `window/showMessage`: its type and text.
fn shown_message(client: &Client) -> (u64, String) {
    loop {
        if let Message::Notification(n) = client.recv()
            && n.method == "window/showMessage"
        {
            return (
                n.params["type"].as_u64().unwrap(),
                n.params["message"].as_str().unwrap().to_string(),
            );
        }
    }
}

/// Fetch `url` until the page contains `text` (it renders in the background).
fn wait_for_page(url: &str, text: &str) -> String {
    for _ in 0..100 {
        let page = fetch(url);
        if page.contains(text) {
            return page;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    panic!("the preview never showed {text:?}");
}

#[test]
fn preview_action_opens_a_live_page_of_the_buffers() {
    let tmp = tempfile::tempdir().unwrap();
    std::fs::write(tmp.path().join("other.md"), "q: from disk\na: D\n").unwrap();
    let mut client = Client::start();
    let path = tmp.path().join("a.md");
    let text = "tags: t\n\nq: first\na: A\n\nq: second $x^2$\na: B\n";
    let uri = client.open(&path, text);
    client.diagnostics(&uri);

    let at = |line: u32| {
        json!({
            "textDocument": { "uri": uri },
            "range": { "start": { "line": line, "character": 0 }, "end": { "line": line, "character": 0 } },
            "context": { "diagnostics": [] },
        })
    };
    let actions = client.request("textDocument/codeAction", at(5));
    assert_eq!(actions[0]["title"], "Preview card");
    let command = &actions[0]["command"];
    assert_eq!(command["command"], "ankigen.preview");
    let anchor = command["arguments"][1].as_str().unwrap().to_string();
    assert!(anchor.starts_with("card-new-") && anchor.ends_with("-1"));
    let elsewhere = client.request("textDocument/codeAction", at(0));
    assert_eq!(elsewhere[0]["title"], "Preview cards");
    assert_eq!(
        elsewhere[0]["command"]["arguments"]
            .as_array()
            .unwrap()
            .len(),
        1
    );

    // Running it asks the client to open the page at the card.
    let id = RequestId::from(99);
    let run = Request::new(
        id.clone(),
        "workspace/executeCommand".into(),
        json!({ "command": "ankigen.preview", "arguments": command["arguments"] }),
    );
    client.conn.sender.send(Message::Request(run)).unwrap();
    let (mut shown, mut done) = (None, false);
    while shown.is_none() || !done {
        match client.recv() {
            Message::Request(r) if r.method == "window/showDocument" => {
                assert_eq!(r.params["external"], true);
                shown = Some(r.params["uri"].as_str().unwrap().to_string());
                let ok = Response::new_ok(r.id, json!({ "success": true }));
                client.conn.sender.send(Message::Response(ok)).unwrap();
            }
            Message::Response(r) if r.id == id => {
                assert_eq!(r.response_result.unwrap(), Value::Null);
                done = true;
            }
            _ => {}
        }
    }
    let url = shown.unwrap();
    assert!(url.starts_with("http://127.0.0.1:"));
    assert!(url.ends_with(&format!("#{anchor}")));
    // The user is told where it opened.
    let (typ, message) = shown_message(&client);
    assert_eq!(typ, 3);
    assert_eq!(
        message,
        format!("ankigen: opened the preview in your browser: {url}")
    );

    // The page shows the deck tree: this buffer and the file beside it.
    let page = wait_for_page(&url, "second \\(x^2\\)");
    assert!(page.contains(&format!("id=\"{anchor}\"")));
    assert!(page.contains("from disk"));

    // An unsaved edit shows up without a save, and nothing was written.
    client.change(&uri, 2, "q: edited\na: A\n");
    wait_for_page(&url, "edited");
    assert_eq!(std::fs::read_dir(tmp.path()).unwrap().count(), 1);
}

#[test]
fn preview_falls_back_to_telling_the_address() {
    let tmp = tempfile::tempdir().unwrap();
    let client = Client::start();
    let uri = client.open(&tmp.path().join("a.md"), "q: Q\na: A\n");
    client.diagnostics(&uri);

    let id = RequestId::from(99);
    let run = Request::new(
        id.clone(),
        "workspace/executeCommand".into(),
        json!({ "command": "ankigen.preview", "arguments": [uri] }),
    );
    client.conn.sender.send(Message::Request(run)).unwrap();
    // The client fails to open a browser.
    let url = loop {
        if let Message::Request(r) = client.recv()
            && r.method == "window/showDocument"
        {
            let failed = Response::new_ok(r.id, json!({ "success": false }));
            client.conn.sender.send(Message::Response(failed)).unwrap();
            break r.params["uri"].as_str().unwrap().to_string();
        }
    };
    let (typ, message) = shown_message(&client);
    assert_eq!(typ, 2);
    assert_eq!(
        message,
        format!("ankigen: could not open a browser; the preview is at {url}")
    );
    assert!(fetch(&url).contains("<title>ankigen preview</title>"));
}
