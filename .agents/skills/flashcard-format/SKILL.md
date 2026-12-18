---
name: flashcard-format
description: The ankigen plain-text flashcard format (q:/a:/e:/r:/t: markers, cloze, topic/tags, field formatting, @id lines). Use when writing, editing or reviewing `.cards`/`.md` card files, or code that parses them.
---

# ankigen flashcard format

Run `ankigen format` (or `cargo run -q -- format` inside the ankigen repo) and
read its output before writing or editing cards. It prints the full format
reference for the installed version: markers and note types, `topic:`/`tags:`,
field formatting, cloze, comments, and the `// @id` rules.

The one rule to keep in mind even without it: **never invent, copy, or edit a
`// @id` line**; new cards are written without one and the build adds it.

Validate without writing anything: `ankigen build <dir> --check`.
