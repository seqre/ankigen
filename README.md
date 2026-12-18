# ankigen

Compile simple text flashcards into an Anki `.apkg` — and keep a **stable
identity** for every card, so when you fix a typo and rebuild, Anki *updates*
the existing card instead of duplicating it or wiping its review history.

```
ankigen build cards/ -o deck.apkg
```

## Why

Editing decks by hand in Anki is tedious, and re-importing hand-built `.apkg`s
usually duplicates cards. `ankigen` writes a small `// @id …` marker next
to each card the first time it builds; the Anki note GUID is derived from that
id (not from the content), so edits are matched to the existing note and your
scheduling is preserved.

## Install

```sh
cargo install --path .      # or: cargo build --release  → target/release/ankigen
```

## Authoring format

Cards are **blocks separated by a blank line**. Markers start at column 0; a
field continues onto following lines until the next marker or a blank line.
**Every card uses `q:`**, and the type is inferred:

| You write… | Card type |
|---|---|
| `q:` + `a:` | Basic + Example (empty example) |
| `q:` + `a:` + `e:` | Basic + Example |
| `q:` + `r:` (optional `e:`) | Basic + Reversed — two cards, `q` → `r` and `r` → `q` |
| `q:` + `t:` | Type-in (`{{type:Answer}}`) |
| `q:` with `==…==` or `{{c1::…}}` | Cloze (optional `e:` → *Back Extra*) |

`q:`+`a:` and `q:`+`a:`+`e:` share one note type, so adding or removing an
example never duplicates the card. Any other change of card type on a card
that already has an `@id` (say `a:` → `t:`) stops the build: Anki won't change
a note's type, so remove the `@id` line to start a new card. (Cards built by older ankigen versions stay
on the legacy *Basic* note type — see below.)

`r:` replaces `a:` to make a card that works **both ways**: one note, reviewed
as `q` → `r` and as `r` → `q` (an `e:` example shows on the back of both). It
suits term pairs (`q: hello` / `r: hola`) rather than full questions.

```
topic: Networking
tags: networking exam

q: What does **HTTP** stand for?
a: HyperText Transfer Protocol — a *stateless* protocol.

q: OSI layers, top to bottom
a:
1. Application
2. **Transport** (TCP/UDP)
3. Network

q: The TCP handshake is ==SYN== then ==SYN-ACK== then ==ACK==.
e: Establishes a connection before data flows.

q: Type the HTTP "OK" status code
t: 200

q: DNS
r: Domain Name System

q: Star topology
a: [image:A star network:img/star.png]
```

### Comments

A line starting with `//` (at column 0) is a comment and is ignored anywhere —
before a card, between its fields, or in a block of its own. Inside a fenced
```` ``` ```` code block, `//` lines are kept as code. The `// @id …` line is a
comment too, and may sit among other comments as long as it precedes `q:`.

```
// TODO: reword
// @id 01KXER6WW489V21WS294KYJTY1 model=basic-example
q: How are spacecraft anomalies handled?
a: Flight controllers act as first responders.
```

### Directives

- `topic: Name` — a **file-level** key (declared once). It adds one subdeck
  segment under the file's directory (see *Decks*).
- `tags: a b c` — space-separated. A standalone block sets file-level tags; a
  `tags:` line inside a card adds card-level tags. `::` makes hierarchical tags.

### Field formatting

A small, predictable subset (not full Markdown): `**bold**`, `*italic*`,
`` `code` ``, `$…$`/`$$…$$` math, `[text](url)` links, fenced ```` ``` ````
code blocks, `- `/`* ` and `1.` lists, a single newline → line break, and `\`
to escape a special character. Anything else can be written as raw HTML and is
passed through. *(Note: `*italic*` cannot itself contain `**bold**`.)*

### Cloze

`==word==` becomes `{{c1::word}}`, auto-numbered left to right. `==word::hint==`
adds a hint. You can also write native `{{c1::word}}` directly — but don't mix
the two styles in one card. `==` inside `` `code` `` is left literal.

### Math

Write math with `$…$` (inline) or `$$…$$` (display). The body is
[LaTeX](https://en.wikipedia.org/wiki/LaTeX) — the input language Anki's
built-in MathJax understands — and renders on Anki Desktop, AnkiDroid, and
AnkiMobile with no extra setup:

- `Energy is $E = mc^2$.` — inline
- `$$\sum_{i=1}^{n} i = \frac{n(n+1)}{2}$$` — a centered display equation

`\$` is a literal dollar sign. The body passes through untouched (so `<`, `>`,
`&` work inside it); a display equation must not contain a blank line.

### Media

Relative to the source file:

- `[image:dog.png]` — an image
- `[image:A caption:dog.png]` — image with a visible caption
- `[sound:clip.mp3]` — audio

## Decks

The deck path comes **only from directory structure** — file names are ignored,
so you can split a topic across many files and they merge:

```
cards/CS/lesson1.md   (no topic)            → deck  cards::CS
cards/CS/lesson2.md   (no topic)            → deck  cards::CS   (merged)
cards/CS/networking.md  (topic: Networking) → deck  cards::CS::Networking
```

The directory you build is the top deck: `ankigen build cards` puts the decks
above under `cards::` (`cards::CS`, `cards::CS::Networking`), and cards directly
in `cards/` go in `cards` itself. A file passed on its own is built as part of
its directory. `--deck NAME` replaces that top name, for when the directory is
not called what the deck should be: `ankigen build cards --deck "My cards"`
gives `My cards::CS`.

Building a subdirectory makes *it* the top deck (`ankigen build cards/CS` →
`CS`), so build from the same directory each time to keep deck names stable.

## Identity — commit these files

`ankigen` writes two kinds of id back into your source tree. **Commit them to
version control** so your decks stay stable across machines and rebuilds:

- `// @id ULID model=<key>` — one per card, at the top of its block. The
  `model=<key>` suffix (`basic-example`, `reversed`, `type-in`, `cloze`, or
  the legacy `basic`) pins the card's note type so it can never silently
  change. Cards with a bare `// @id ULID` from earlier versions gain the
  suffix once, on the next build. The older
  `<!-- @id … -->` spelling is still read; `--upgrade-source` rewrites it to
  `// @id …` (same id, so the GUID and review history are unchanged).
- `deck-id.txt` — one per directory, holding a stable deck id for that
  directory's deck (a line with just `<id>`) and for each `topic:` subdeck in it
  (`<id>::Topic`). The
  id belongs to the directory, not the deck name, so building a subfolder or
  passing `--deck` never mints a second one. Files from earlier versions, keyed
  by full deck name, are converted on the next build.

Deleting an id starts that card/deck fresh (the old one is orphaned in Anki).
The note GUID is simply `ankigen::<model>::<ulid>`.

> **Note types are frozen.** The five models (Basic, Basic+Example, Basic+Reversed,
> Type-in, Cloze) have fixed ids and field lists. Anki refuses to update notes whose note
> type changed, so these never change. New `q:`/`a:` cards use *Basic+Example*;
> the *Basic* model is retained only so decks built by earlier versions keep
> updating in place. On the first rebuild after upgrading, each legacy `q:`/`a:`
> card's bare `@id` line is upgraded once to `model=basic` to pin it.

## CLI

```
ankigen build <paths...> [options]

  -o, --output <FILE>   output .apkg (default: deck.apkg)
      --deck <NAME>     top deck name (default: the built directory's name)
      --check           parse + validate only; write nothing
      --no-write-back   build + emit, but don't persist ids into sources
      --ignore-missing-media
                        build even if media files can't be found; each such
                        reference shows as `<missing media>` on the card
      --upgrade-source  also rewrite legacy syntax to its canonical form
                        (`<!-- @id … -->` → `// @id …`)
  -v, --verbose         report to stderr: -v a summary (decks, cards, new
                        cards, media, orphaned media), -vv per-item lines
```

A `-v` summary and `-vv` per-item lines go to **stderr**, so stdout stays
clean. Missing media (a card references a file that isn't there) is collected
across the whole build and reported all at once before failing; orphaned media
(files on disk no card references) is reported under `-v`/`-vv`.

Exit codes: `0` ok, non-zero on a parse/validation/IO error (with a
line-pointed diagnostic). Every parse error in every file is reported in one
run, each at the line it concerns.

```
ankigen lsp
```

runs the language server described under *Editor support*.

```
ankigen format
```

prints the authoring-format reference as Markdown; point an AI agent at it
before it writes cards (the repo also ships it as an agent skill in
`.agents/skills/flashcard-format/`).

## Preview

See your cards as Anki will show them, without importing anything:

```
ankigen preview <paths...> [options]

  -o, --output <FILE>   output page (default: preview.html)
      --deck <NAME>     top deck name, as for build
      --serve           serve a live page on localhost instead of writing one
      --port <PORT>     port for --serve (default: any free port)
```

With `--serve`, open the printed `http://127.0.0.1:…` address: the page
reloads whenever a card or media file under the given paths changes, and
keeps its scroll position. The server listens on localhost only and serves
nothing but the page and the media files the cards reference.

The page shows every card the notes produce, front and back side by side and
grouped by deck: both directions of a `r:` card, one card per cloze deletion,
the type-in box. It uses the note types' own templates and CSS, so it renders
what Anki renders. Toggles switch to night mode or hide the answers (click a
card to reveal it). Cards that would fail to build are listed at the top, and
the rest still show.

Math is typeset with MathJax 3 configured as Anki configures it, so a formula
that renders in the preview renders in Anki. By default the page loads MathJax
from a CDN (pinned, with an integrity hash). To work offline, build with the
`embed-mathjax` feature, which compiles MathJax into the binary:

```sh
cargo install --path . --features embed-mathjax
```

The build downloads the pinned MathJax file once and checks its hash. Where the
build has no network access (e.g. a Nix sandbox), download
[`tex-svg-full.js`](https://cdn.jsdelivr.net/npm/mathjax@3.2.2/es5/tex-svg-full.js)
yourself and set `ANKIGEN_MATHJAX_JS=/path/to/tex-svg-full.js`.
[MathJax](https://www.mathjax.org/) is licensed under Apache-2.0.

Previewing is read-only: it writes no `@id` lines and no `deck-id.txt`, only
the page.

## Editor support

`ankigen lsp` is a language server (LSP over stdio) for card files. It
runs the same parser and checks as `ankigen build`, so the editor shows what a
build would report, as you type:

- **Diagnostics** — parse errors, a card whose markers no longer match its
  `model=` pin, mixed cloze styles, missing media files, and duplicate `@id`s
  (checked across the deck tree, unsaved buffers included).
- **Highlighting** (semantic tokens) — markers, comments, the `@id` line,
  tags and topics, cloze deletions and hints, bold, italic, code, math, links
  and media references.
- **Hover** on a card — its note type, the Anki cards it produces, its tags
  and id.
- **Completion** — markers at the start of a line, `model=` values, and media
  paths inside `[image:` / `[sound:`.
- **Preview** — the code action *Preview card* (on a card; *Preview cards*
  elsewhere) opens the live preview described under *Preview* in your browser,
  scrolled to that card. It shows the card's deck tree with your open buffers
  in place of their files, so it updates as you type, before you save. A
  message gives the page's address, also when no browser could be opened.

The server never edits your files: ids are still minted by `ankigen build`.

### Neovim (0.11+)

```lua
vim.filetype.add({ extension = { cards = 'ankigen' } })

vim.lsp.config('ankigen', {
  cmd = { 'ankigen', 'lsp' },
  filetypes = { 'ankigen' },
  root_dir = function(bufnr, on_dir)
    on_dir(vim.fs.root(bufnr, 'deck-id.txt') or vim.fs.dirname(vim.api.nvim_buf_get_name(bufnr)))
  end,
})
vim.lsp.enable('ankigen')

vim.api.nvim_create_autocmd('FileType', {
  pattern = 'ankigen',
  callback = function() vim.bo.commentstring = '// %s' end,
})

-- Token types with no standard highlight of their own.
vim.api.nvim_set_hl(0, '@lsp.type.strong.ankigen', { bold = true })
vim.api.nvim_set_hl(0, '@lsp.type.emphasis.ankigen', { italic = true })
vim.api.nvim_set_hl(0, '@lsp.type.cloze.ankigen', { link = 'Special' })

-- Open the live preview at the card under the cursor.
vim.keymap.set('n', '<leader>ap', function()
  vim.lsp.buf.code_action({
    filter = function(action) return action.title:match('^Preview') ~= nil end,
    apply = true,
  })
end, { desc = 'ankigen: preview card' })
```

The server attaches to every `.cards` file, anywhere — including a new deck
that has never been built. Card files named `.md` build fine but stay plain
Markdown in the editor.

The other token types are standard (`keyword`, `comment`, `string`, …) and
take your colour scheme's colours. If your scheme clears highlights when it
loads, put the three `nvim_set_hl` lines after it.

## Status / limitations

v1 supports five card types; multiple-choice and LaTeX are out of scope (Anki's
native `\(…\)` MathJax passes through if hand-written). Built on the
[`genanki-rs`](https://github.com/bwkimmel/genanki-rs) fork.
