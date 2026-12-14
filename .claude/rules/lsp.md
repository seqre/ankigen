---
paths:
  - "src/lsp/**"
  - "tests/lsp.rs"
---

# Language server

- `lsp/analysis.rs` (diagnostics, hover, completion) and `lsp/tokens.rs`
  (semantic tokens) are protocol-free: byte ranges in, byte ranges out.
  `lsp/text.rs` converts byte offsets to and from LSP positions.
- Call the library's parser and grammar; never re-lex. The editor has to agree
  with `build`.
- The server is read-only: no write-back.
- `TokenKind::ALL` is the semantic-token legend, and its order is the wire
  encoding.
- `lsp/mod.rs` owns the protocol loop and cross-file duplicate-id detection.
- `lsp/preview.rs` hosts the live preview behind the `ankigen.preview` command
  (offered as a code action). It renders on a worker thread with
  `preview::collect`, so the protocol loop never waits on it. Every document
  notification re-renders it from the open buffers. The command's second
  argument is the card's `preview::anchor`; compute it from the card's ordinal
  in `analysis.file.cards`, as `collect` does.
- Block-level parsing details are in `.claude/rules/parsing.md` (loads with
  `src/source/**` and `src/render/**`).
