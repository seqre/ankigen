//! `ankigen lsp`: a language server for card files, over stdio.
//!
//! It runs the same parser and checks as `ankigen build`, so an editor shows
//! exactly what a build would report. The server only reads: minting ids and
//! writing them back stays with `build`.
//!
//! Layout: [`analysis`] derives everything from one document's text (no
//! protocol types), [`text`] converts byte offsets to LSP positions, and this
//! module is the protocol loop plus the cross-file part (duplicate `@id`s).

pub mod analysis;
pub mod preview;
pub mod text;
pub mod tokens;

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use lsp_server::{Connection, Message, Notification, Request, RequestId, Response};
use lsp_types::notification::{
    DidChangeTextDocument, DidCloseTextDocument, DidOpenTextDocument, DidSaveTextDocument,
    Notification as _, PublishDiagnostics,
};
use lsp_types::request::{
    CodeActionRequest, Completion, ExecuteCommand, HoverRequest, Request as _,
    SemanticTokensFullRequest, ShowDocument,
};
use lsp_types::{
    Diagnostic, DiagnosticSeverity, InitializeParams, InitializeResult, PositionEncodingKind,
    PublishDiagnosticsParams, ServerCapabilities, ServerInfo, TextDocumentSyncCapability,
    TextDocumentSyncKind, TextDocumentSyncOptions, TextDocumentSyncSaveOptions, Url,
};
use walkdir::WalkDir;

use crate::error::{AnkigenError, Result};
use crate::model::Diag;
use crate::pipeline::has_card_ext;
use crate::source::cards::parse_lenient;

use analysis::{Analysis, analyze, duplicate_id_diags};
use text::{Encoding, LineIndex};
use tokens::{TokenKind, semantic_tokens};

type ServerResult<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

/// Serve LSP on stdin/stdout until the client shuts the server down.
pub fn run() -> Result<()> {
    let (connection, io_threads) = Connection::stdio();
    let fail = |e: String| AnkigenError::Io(format!("language server: {e}"));
    serve(&connection).map_err(|e| fail(e.to_string()))?;
    drop(connection);
    io_threads.join().map_err(|e| fail(e.to_string()))
}

/// Run the protocol over `connection` (stdio in production, an in-memory pair
/// in tests) until shutdown.
pub fn serve(connection: &Connection) -> ServerResult<()> {
    let (id, params) = connection.initialize_start()?;
    let params: InitializeParams = serde_json::from_value(params)?;

    // UTF-8 columns are free for us (the parser works in bytes); fall back to
    // the protocol's mandatory UTF-16 when the client does not offer them.
    let offers_utf8 = params
        .capabilities
        .general
        .and_then(|g| g.position_encodings)
        .is_some_and(|encs| encs.contains(&PositionEncodingKind::UTF8));
    let (encoding, encoding_kind) = if offers_utf8 {
        (Encoding::Utf8, PositionEncodingKind::UTF8)
    } else {
        (Encoding::Utf16, PositionEncodingKind::UTF16)
    };
    // Without `window/showDocument`, the preview's address is shown as a
    // message for the user to open.
    let shows_documents = params
        .capabilities
        .window
        .and_then(|w| w.show_document)
        .is_some_and(|s| s.support);

    let result = InitializeResult {
        capabilities: ServerCapabilities {
            position_encoding: Some(encoding_kind),
            hover_provider: Some(lsp_types::HoverProviderCapability::Simple(true)),
            code_action_provider: Some(lsp_types::CodeActionProviderCapability::Simple(true)),
            execute_command_provider: Some(lsp_types::ExecuteCommandOptions {
                commands: vec![PREVIEW_COMMAND.into()],
                ..Default::default()
            }),
            completion_provider: Some(lsp_types::CompletionOptions {
                // `[image:`, `model=`, and each directory of a media path.
                trigger_characters: Some(vec![":".into(), "=".into(), "/".into()]),
                ..Default::default()
            }),
            semantic_tokens_provider: Some(
                lsp_types::SemanticTokensServerCapabilities::SemanticTokensOptions(
                    lsp_types::SemanticTokensOptions {
                        legend: lsp_types::SemanticTokensLegend {
                            token_types: TokenKind::ALL
                                .iter()
                                .map(|k| lsp_types::SemanticTokenType::new(k.name()))
                                .collect(),
                            token_modifiers: Vec::new(),
                        },
                        full: Some(lsp_types::SemanticTokensFullOptions::Bool(true)),
                        ..Default::default()
                    },
                ),
            ),
            text_document_sync: Some(TextDocumentSyncCapability::Options(
                TextDocumentSyncOptions {
                    open_close: Some(true),
                    change: Some(TextDocumentSyncKind::FULL),
                    save: Some(TextDocumentSyncSaveOptions::Supported(true)),
                    ..Default::default()
                },
            )),
            ..Default::default()
        },
        server_info: Some(ServerInfo {
            name: "ankigen".into(),
            version: Some(env!("CARGO_PKG_VERSION").into()),
        }),
    };
    connection.initialize_finish(id, serde_json::to_value(result)?)?;

    let mut server = Server {
        connection,
        encoding,
        docs: HashMap::new(),
        disk_ids: HashMap::new(),
        shows_documents,
        preview: None,
        requests_sent: 0,
        showing: HashMap::new(),
    };
    for msg in &connection.receiver {
        match msg {
            Message::Request(req) => {
                if connection.handle_shutdown(&req)? {
                    return Ok(());
                }
                server.on_request(req)?;
            }
            Message::Notification(n) => server.on_notification(n)?,
            Message::Response(resp) => server.on_response(resp)?,
        }
    }
    Ok(())
}

/// An open document, as last sent by the client.
struct Doc {
    path: PathBuf,
    /// The directory tree whose card files share this document's id space.
    scope: PathBuf,
    version: i32,
    text: String,
    index: LineIndex,
    analysis: Analysis,
}

impl Doc {
    fn new(path: PathBuf, version: i32, text: String) -> Doc {
        Doc {
            scope: id_scope(&path),
            index: LineIndex::new(&text),
            analysis: analyze(&text, &path),
            path,
            version,
            text,
        }
    }
}

struct Server<'a> {
    connection: &'a Connection,
    encoding: Encoding,
    docs: HashMap<Url, Doc>,
    /// The `@id`s of every card file on disk under an open document's scope.
    /// Refreshed on open/save/close; open documents override their entry.
    disk_ids: HashMap<PathBuf, Vec<String>>,
    /// The client opens URLs for us (`window/showDocument`).
    shows_documents: bool,
    /// The live preview, once `ankigen.preview` has run, and the deck tree it
    /// shows.
    preview: Option<(preview::LivePreview, PathBuf)>,
    /// Requests we sent the client, for their ids.
    requests_sent: u32,
    /// Our `window/showDocument` requests awaiting an answer, with the URL
    /// each asked to open.
    showing: HashMap<RequestId, String>,
}

/// The command that opens the live preview. Arguments: the document's URI,
/// and optionally the page anchor of a card to show.
const PREVIEW_COMMAND: &str = "ankigen.preview";

impl Server<'_> {
    fn on_request(&mut self, req: Request) -> ServerResult<()> {
        let result = match req.method.as_str() {
            CodeActionRequest::METHOD => {
                let p: lsp_types::CodeActionParams = serde_json::from_value(req.params)?;
                serde_json::to_value(self.code_actions(&p.text_document.uri, p.range.start))?
            }
            ExecuteCommand::METHOD => {
                let p: lsp_types::ExecuteCommandParams = serde_json::from_value(req.params)?;
                match self.execute(p) {
                    Ok(()) => serde_json::Value::Null,
                    Err(message) => {
                        let resp = Response::new_err(
                            req.id,
                            lsp_server::ErrorCode::InvalidParams as i32,
                            message,
                        );
                        self.connection.sender.send(Message::Response(resp))?;
                        return Ok(());
                    }
                }
            }
            SemanticTokensFullRequest::METHOD => {
                let p: lsp_types::SemanticTokensParams = serde_json::from_value(req.params)?;
                serde_json::to_value(self.semantic_tokens(&p.text_document.uri))?
            }
            HoverRequest::METHOD => {
                let p: lsp_types::HoverParams = serde_json::from_value(req.params)?;
                serde_json::to_value(self.hover(p.text_document_position_params))?
            }
            Completion::METHOD => {
                let p: lsp_types::CompletionParams = serde_json::from_value(req.params)?;
                serde_json::to_value(self.completion(p.text_document_position))?
            }
            // Say so rather than leave the client waiting.
            _ => {
                let resp = Response::new_err(
                    req.id,
                    lsp_server::ErrorCode::MethodNotFound as i32,
                    format!("unsupported request: {}", req.method),
                );
                self.connection.sender.send(Message::Response(resp))?;
                return Ok(());
            }
        };
        let resp = Response::new_ok(req.id, result);
        self.connection.sender.send(Message::Response(resp))?;
        Ok(())
    }

    fn hover(&self, at: lsp_types::TextDocumentPositionParams) -> Option<lsp_types::Hover> {
        let doc = self.docs.get(&at.text_document.uri)?;
        let offset = doc.index.offset(&doc.text, at.position, self.encoding);
        let (value, span) = analysis::hover(&doc.analysis, offset)?;
        let span = span.byte_start..span.byte_start + span.byte_len;
        Some(lsp_types::Hover {
            contents: lsp_types::HoverContents::Markup(lsp_types::MarkupContent {
                kind: lsp_types::MarkupKind::Markdown,
                value,
            }),
            range: Some(doc.index.range(&doc.text, span, self.encoding)),
        })
    }

    fn completion(
        &self,
        at: lsp_types::TextDocumentPositionParams,
    ) -> Option<Vec<lsp_types::CompletionItem>> {
        use analysis::CompletionKind;
        use lsp_types::CompletionItemKind;

        let doc = self.docs.get(&at.text_document.uri)?;
        let offset = doc.index.offset(&doc.text, at.position, self.encoding);
        let items = analysis::complete(&doc.text, &doc.path, offset)
            .into_iter()
            .map(|c| lsp_types::CompletionItem {
                label: c.label,
                detail: c.detail.map(str::to_string),
                kind: Some(match c.kind {
                    CompletionKind::Marker => CompletionItemKind::KEYWORD,
                    CompletionKind::Model => CompletionItemKind::ENUM_MEMBER,
                    CompletionKind::File => CompletionItemKind::FILE,
                    CompletionKind::Dir => CompletionItemKind::FOLDER,
                }),
                text_edit: Some(lsp_types::CompletionTextEdit::Edit(lsp_types::TextEdit {
                    range: doc.index.range(&doc.text, c.replace, self.encoding),
                    new_text: c.insert,
                })),
                ..Default::default()
            })
            .collect();
        Some(items)
    }

    /// "Preview card" on a card, "Preview cards" elsewhere in a card file.
    fn code_actions(
        &self,
        uri: &Url,
        at: lsp_types::Position,
    ) -> Option<Vec<lsp_types::CodeActionOrCommand>> {
        let doc = self.docs.get(uri)?;
        let offset = doc.index.offset(&doc.text, at, self.encoding);
        let cards = &doc.analysis.file.cards;
        let card = cards.iter().enumerate().find(|(_, c)| {
            let s = c.block_span;
            (s.byte_start..=s.byte_start + s.byte_len).contains(&offset)
        });
        let mut arguments = vec![serde_json::to_value(uri).ok()?];
        let title = match card {
            Some((ordinal, card)) => {
                arguments.push(crate::preview::anchor(&doc.path, ordinal, card).into());
                "Preview card"
            }
            None => "Preview cards",
        };
        let command = lsp_types::Command {
            title: title.into(),
            command: PREVIEW_COMMAND.into(),
            arguments: Some(arguments),
        };
        Some(vec![lsp_types::CodeActionOrCommand::CodeAction(
            lsp_types::CodeAction {
                title: title.into(),
                command: Some(command),
                ..Default::default()
            },
        )])
    }

    /// Run `ankigen.preview`: start the live preview if it isn't running,
    /// point it at the document's deck tree, and open it at the card.
    fn execute(&mut self, p: lsp_types::ExecuteCommandParams) -> std::result::Result<(), String> {
        if p.command != PREVIEW_COMMAND {
            return Err(format!("unknown command: {}", p.command));
        }
        let mut args = p.arguments.into_iter();
        let uri: Url = args
            .next()
            .and_then(|v| serde_json::from_value(v).ok())
            .ok_or("expected the document's URI as the first argument")?;
        let anchor = args.next().and_then(|v| v.as_str().map(str::to_string));

        let scope = match self.docs.get(&uri) {
            Some(doc) => doc.scope.clone(),
            None => id_scope(&uri_path(&uri)),
        };
        let mut url = match &mut self.preview {
            Some((live, shown)) => {
                *shown = scope;
                live.url().to_string()
            }
            None => {
                let live = preview::LivePreview::start().map_err(|e| e.to_string())?;
                let url = live.url().to_string();
                self.preview = Some((live, scope));
                url
            }
        };
        self.refresh_preview();
        if let Some(anchor) = anchor {
            url.push('#');
            url.push_str(&anchor);
        }
        self.show(&url).map_err(|e| e.to_string())
    }

    /// Re-render the live preview, if one is running, from the open buffers.
    fn refresh_preview(&self) {
        let Some((live, scope)) = &self.preview else {
            return;
        };
        let open = (self.docs.values())
            .filter(|d| d.path.starts_with(scope))
            .map(|d| (d.path.clone(), d.text.clone()))
            .collect();
        live.update(preview::Snapshot {
            scope: scope.clone(),
            open,
        });
    }

    /// Have the client open `url` in a browser, or tell the user where it is.
    fn show(&mut self, url: &str) -> ServerResult<()> {
        if !self.shows_documents {
            return self.message(
                lsp_types::MessageType::INFO,
                format!("ankigen: the preview is at {url}"),
            );
        }
        self.requests_sent += 1;
        let params = lsp_types::ShowDocumentParams {
            uri: Url::parse(url)?,
            external: Some(true),
            take_focus: Some(true),
            selection: None,
        };
        let id = RequestId::from(format!("ankigen/{}", self.requests_sent));
        self.showing.insert(id.clone(), url.to_string());
        let req = Request::new(id, ShowDocument::METHOD.into(), params);
        self.connection.sender.send(Message::Request(req))?;
        Ok(())
    }

    /// The client's answer to a request we sent: whether it opened a
    /// preview. Either way the user hears where the preview is, since a
    /// browser opening elsewhere is easy to miss.
    fn on_response(&mut self, resp: Response) -> ServerResult<()> {
        let Some(url) = self.showing.remove(&resp.id) else {
            return Ok(());
        };
        let opened = resp
            .response_result
            .ok()
            .and_then(|r| serde_json::from_value::<lsp_types::ShowDocumentResult>(r).ok())
            .is_some_and(|r| r.success);
        if opened {
            self.message(
                lsp_types::MessageType::INFO,
                format!("ankigen: opened the preview in your browser: {url}"),
            )
        } else {
            self.message(
                lsp_types::MessageType::WARNING,
                format!("ankigen: could not open a browser; the preview is at {url}"),
            )
        }
    }

    fn message(&self, typ: lsp_types::MessageType, message: String) -> ServerResult<()> {
        let params = lsp_types::ShowMessageParams { typ, message };
        let n = Notification::new(lsp_types::notification::ShowMessage::METHOD.into(), params);
        self.connection.sender.send(Message::Notification(n))?;
        Ok(())
    }

    /// Encode the document's tokens the LSP way: each as five integers,
    /// positioned relative to the one before.
    fn semantic_tokens(&self, uri: &Url) -> Option<lsp_types::SemanticTokens> {
        let doc = self.docs.get(uri)?;
        let mut data = Vec::new();
        let mut prev = lsp_types::Position::new(0, 0);
        for token in semantic_tokens(&doc.text, &doc.analysis.file) {
            let range = doc.index.range(&doc.text, token.range, self.encoding);
            let same_line = range.start.line == prev.line;
            data.push(lsp_types::SemanticToken {
                delta_line: range.start.line - prev.line,
                delta_start: range.start.character - if same_line { prev.character } else { 0 },
                length: range.end.character - range.start.character,
                token_type: token.kind.index(),
                token_modifiers_bitset: 0,
            });
            prev = range.start;
        }
        Some(lsp_types::SemanticTokens {
            result_id: None,
            data,
        })
    }

    fn on_notification(&mut self, n: Notification) -> ServerResult<()> {
        match n.method.as_str() {
            DidOpenTextDocument::METHOD => {
                let p: lsp_types::DidOpenTextDocumentParams = serde_json::from_value(n.params)?;
                let doc = p.text_document;
                let opened = Doc::new(uri_path(&doc.uri), doc.version, doc.text);
                self.scan_disk(&opened.scope.clone());
                self.docs.insert(doc.uri, opened);
                self.publish_all()?;
            }
            DidChangeTextDocument::METHOD => {
                let p: lsp_types::DidChangeTextDocumentParams = serde_json::from_value(n.params)?;
                // Sync is FULL, so the last change carries the whole text.
                if let Some(change) = p.content_changes.into_iter().next_back()
                    && let Some(doc) = self.docs.get_mut(&p.text_document.uri)
                {
                    *doc = Doc::new(doc.path.clone(), p.text_document.version, change.text);
                    self.publish_all()?;
                }
            }
            DidSaveTextDocument::METHOD => {
                let p: lsp_types::DidSaveTextDocumentParams = serde_json::from_value(n.params)?;
                if let Some(scope) = self.docs.get(&p.text_document.uri).map(|d| d.scope.clone()) {
                    self.scan_disk(&scope);
                    self.publish_all()?;
                }
            }
            DidCloseTextDocument::METHOD => {
                let p: lsp_types::DidCloseTextDocumentParams = serde_json::from_value(n.params)?;
                if let Some(doc) = self.docs.remove(&p.text_document.uri) {
                    self.publish(p.text_document.uri, None, Vec::new())?;
                    // The file counts from disk again.
                    self.scan_disk(&doc.scope);
                    self.publish_all()?;
                }
            }
            _ => return Ok(()),
        }
        // A document changed: the live preview shows it, unsaved edits included.
        self.refresh_preview();
        Ok(())
    }

    /// Re-read the ids of every card file under `scope`.
    fn scan_disk(&mut self, scope: &Path) {
        self.disk_ids.retain(|path, _| !path.starts_with(scope));
        for entry in WalkDir::new(scope).into_iter().flatten() {
            let path = entry.path();
            if !entry.file_type().is_file() || !has_card_ext(path) {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(path) else {
                continue;
            };
            let ids = parse_lenient(&text, path)
                .file
                .cards
                .into_iter()
                .filter_map(|c| c.spec.id)
                .collect();
            self.disk_ids.insert(path.to_path_buf(), ids);
        }
    }

    /// The ids used by every other card file in `doc`'s scope, taking open
    /// documents from memory and the rest from disk.
    fn other_ids(&self, doc: &Doc) -> HashMap<String, PathBuf> {
        let mut ids = HashMap::new();
        let open: Vec<&Doc> = self.docs.values().collect();
        for (path, file_ids) in &self.disk_ids {
            if path.starts_with(&doc.scope) && !open.iter().any(|d| &d.path == path) {
                ids.extend(file_ids.iter().map(|id| (id.clone(), path.clone())));
            }
        }
        for other in open {
            if other.path != doc.path && other.path.starts_with(&doc.scope) {
                let cards = &other.analysis.file.cards;
                ids.extend(
                    cards
                        .iter()
                        .filter_map(|c| c.spec.id.clone())
                        .map(|id| (id, other.path.clone())),
                );
            }
        }
        ids
    }

    /// Publish diagnostics for every open document: an edit to one can add or
    /// clear a duplicate-id error in another.
    fn publish_all(&self) -> ServerResult<()> {
        for (uri, doc) in &self.docs {
            let duplicates = duplicate_id_diags(&doc.analysis.file, &self.other_ids(doc));
            let errors = doc.analysis.diags.iter().chain(&duplicates);
            let diagnostics = errors
                .map(|d| self.diagnostic(doc, d, DiagnosticSeverity::ERROR))
                .chain(
                    (doc.analysis.warnings.iter())
                        .map(|d| self.diagnostic(doc, d, DiagnosticSeverity::WARNING)),
                )
                .collect();
            self.publish(uri.clone(), Some(doc.version), diagnostics)?;
        }
        Ok(())
    }

    fn diagnostic(&self, doc: &Doc, d: &Diag, severity: DiagnosticSeverity) -> Diagnostic {
        let span = d.span.byte_start..d.span.byte_start + d.span.byte_len;
        let message = match &d.help {
            Some(help) => format!("{}\n{help}", d.message),
            None => d.message.clone(),
        };
        Diagnostic {
            range: doc.index.range(&doc.text, span, self.encoding),
            severity: Some(severity),
            source: Some("ankigen".into()),
            message,
            ..Default::default()
        }
    }

    fn publish(
        &self,
        uri: Url,
        version: Option<i32>,
        diagnostics: Vec<Diagnostic>,
    ) -> ServerResult<()> {
        let params = PublishDiagnosticsParams {
            uri,
            diagnostics,
            version,
        };
        let n = Notification::new(PublishDiagnostics::METHOD.into(), params);
        self.connection.sender.send(Message::Notification(n))?;
        Ok(())
    }
}

/// The filesystem path of a document (its URI path verbatim for the rare
/// non-`file:` scheme, where nothing on disk will match anyway).
fn uri_path(uri: &Url) -> PathBuf {
    uri.to_file_path()
        .unwrap_or_else(|_| PathBuf::from(uri.path()))
}

/// The directory tree searched for duplicate ids: the document's directory,
/// widened to the topmost ancestor of an unbroken chain of directories that
/// each hold a `deck-id.txt` (i.e. the deck tree a build has already seen).
fn id_scope(path: &Path) -> PathBuf {
    let mut scope = path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .to_path_buf();
    if scope.join("deck-id.txt").is_file() {
        while let Some(parent) = scope.parent()
            && parent.join("deck-id.txt").is_file()
        {
            scope = parent.to_path_buf();
        }
    }
    scope
}
