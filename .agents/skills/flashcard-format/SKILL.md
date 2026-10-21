---
name: flashcard-format
description: The ankigen plain-text flashcard format (q:/a:/e:/r:/t: markers, cloze, topic/tags, field formatting, @id lines). Use when writing, editing or reviewing `.cards`/`.md` card files, or code that parses them.
---

# ankigen flashcard format

Card files are `.cards` or `.md`. The deck comes from the **directory**, never
the file name: `cards/CS/x.cards` → deck `cards::CS`.

## Structure

- A card is a **block**; blocks are separated by a blank line.
- Markers (`q:`, `a:`, …) start at column 0. A field continues onto following
  lines until the next marker or a blank line, so a field can't contain a
  blank line.
- Every card has `q:`. The other markers decide the note type:

| Markers | Note type (`model=`) |
|---|---|
| `q:` + `a:` (optional `e:` example) | Basic+Example (`basic-example`) |
| `q:` + `r:` (optional `e:`) | Basic+Reversed (`reversed`) — reviewed both ways |
| `q:` + `t:` | Type-in (`type-in`) |
| `q:` containing `==…==` or `{{c1::…}}` (optional `e:` → Back Extra) | Cloze (`cloze`) |

`r:` suits term pairs (`q: hello` / `r: hola`), not full questions.

## File-level directives

- `topic: Name` — once per file; adds a subdeck (`cards::CS::Name`).
- `tags: a b c` — space-separated. As its own block: tags for the whole file.
  Inside a card: extra tags for that card. `::` nests tags (`lang::es`).

## Field formatting (not full Markdown)

`**bold**`, `*italic*` (can't contain bold), `` `code` ``, `[text](url)`,
fenced ```` ``` ```` code blocks, `- `/`* `/`1. ` lists, single newline → line
break, `\` escapes a special char. `$…$` inline / `$$…$$` display math is
LaTeX passed to MathJax (`\$` is a literal dollar). Anything else: raw HTML.

Media, relative to the card file: `[image:dog.png]`, `[image:Caption:dog.png]`,
`[sound:clip.mp3]`.

## Cloze

`==word==` → `{{c1::word}}`, numbered left to right; `==word::hint==` adds a
hint. Native `{{c1::…}}` also works, but **don't mix both styles in one card**.
`==` inside `` `code` `` stays literal.

## Comments and ids

- A column-0 `//` line is a comment (except inside a fenced code block).
- `ankigen build` writes `// @id <ULID> model=<key>` at the top of each block.
  This is the card's identity: **never invent, copy, or edit one**, and don't
  change a pinned card's note type (e.g. `a:` → `t:`) — the build rejects it.
  `a:` ↔ `a:`+`e:` is fine. To really change the type, delete the `@id` line
  (this starts a new card and orphans the old one's history).
- New cards are written with no `@id`; the build adds it.

## Example

```
topic: Networking
tags: networking

// @id 01KXER6WW489V21WS294KYJTY1 model=basic-example
q: What does **HTTP** stand for?
a: HyperText Transfer Protocol — a *stateless* protocol.

q: OSI layers, top to bottom
a:
1. Application
2. **Transport** (TCP/UDP)
3. Network
tags: osi

q: The TCP handshake is ==SYN== then ==SYN-ACK== then ==ACK==.
e: Establishes a connection before data flows.

q: Type the HTTP "OK" status code
t: 200

q: DNS
r: Domain Name System
```

Validate without writing anything: `ankigen build <dir> --check`.
