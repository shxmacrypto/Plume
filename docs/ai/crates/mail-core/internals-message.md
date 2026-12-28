# mail-core: reading and writing messages, HTML to text

Read this when you change `src/message.rs` (parsing, building, addresses, threads, mailto, attachment names) or `src/html.rs` (HTML bodies rendered as text).

## Reading

Parsing uses the `mail-parser` crate built with `default-features = false` (no East Asian charset tables). `parser()` limits it: `max_depth(16)`, `max_parts(1000)`, `max_encoded_nesting(1)`.

| Function | Input | Output |
|---|---|---|
| `summary(header)` | header bytes from `BODY.PEEK[HEADER.FIELDS ...]` | `Summary` (list row) |
| `parse(raw)` | whole message | `Parsed` |
| `attachment(raw, index)` | whole message | decoded bytes of attachment `index` |
| `parse_internal_date(text)` | `10-Nov-2026 12:00:05 +0000` | Unix seconds; years 1970..=9999 only |

`Summary` fields: `uid`, `size`, `flags`, `date` (Unix seconds, 0 unknown), `subject`, `from_name`, `from`, `to` (display string), `message_id`, `references` (oldest first), `attachments` (guess: `multipart/mixed` or `has_attachments`).

`Parsed`: `summary`, `cc`, `bcc` (only present in kept copies), `reply_to`, `text`, `from_html`, `cut`, `attachments: Vec<Attachment { name, kind, size, index }>`.

Rules:
- Text (`readable`): each part is read in its own way. A `text/html` part goes through `html::to_text` and is set apart by a blank line; plain text parts are joined by `\n`. The text version of a message (the parts that are only in `text_body`) is used when it says something; when it is empty or invisible, the HTML version is. `from_html` is true when at least one HTML part is shown.
- `body_text`: CR and CRLF become `\n`; tabs kept; bidi overrides `U+202A..U+202E` and other control chars removed; more than `TEXT_MAX` (1 MiB) is cut with `\n…` and `cut = true`.
- Header strings go through `one_line(text, most)`: whitespace/control runs become one space, "deceiving" chars dropped, cut with `…`. Limits: subject 500, name 200, address 320; 20,000 (`UNFINISHED_MAX`) for what has no address, which in a draft is what was typed. A people field stops at 300,000 bytes (`FIELD_MAX`).
- `deceiving` chars: `U+200B`, `U+200E`, `U+200F`, `U+202A..U+202E`, `U+2060..U+2069`, `U+FEFF`, `U+00AD`, `U+061C`, `U+180E`. `visible(text)` drops them and control chars.
- People fields: at most `PEOPLE_MAX` (500) mailboxes, written by `person(name, address)` as `Name <addr>`; `"<>` are taken out of a name, and one with `,;@` is quoted (`quoted_name`) so reply-all cannot read it as another person. The app uses `person` too, for the sender it answers and for a suggestion: any name written by it reads back as one person.
- `message_id`: ASCII graphic chars except `<>`; longer than 400 chars gives empty.
- References: `References` plus the last `In-Reply-To` if not already there; only the last `REFERENCES_MAX` (60) kept.
- Attachments (`files`): in the order of the message, the parts marked as attachments, plus every picture, sound or video put among the text (inline photos of a phone, pictures of a page), since the text does not show them. Not the parts inside an attached message. `Attachment::index` is a place in this list, for `attachment(raw, index)`: both must walk the same list.
- At most `FILES_MAX` (200) are listed; missing name gives `attachment` (with `.jpg`, `.png`, `.gif`, `.webp` or `.heic` for these pictures), or `message.eml` for an attached message; `kind` lower-case `type/subtype`; `size` is the decoded length.

## Attachment names (`file_name`, `can_run`)

`file_name(name)` keeps only the last path segment, applies `one_line`, replaces `<>:"|?*` with `_`, trims dots, spaces and `…`, prefixes `_` to device names (`CON`, `PRN`, `AUX`, `NUL`, `CONIN$`, `CONOUT$`, `COM0-9`, `LPT0-9`, also `¹²³`), gives `attachment` when empty, and above 120 chars shortens the stem to 95 chars and the extension to 20 (the real extension is always the last one kept).

`can_run(name)` is true when the extension is in `RUNS` (57 entries: `exe`, `msi`, `ps1`, `js`, `hta`, `lnk`, `url`, `msc`, `jnlp`, `rdp`, `iso`, `vhdx`, `one`, `docm`, `xlsm`, `settingcontent-ms`, `search-ms`, `appref-ms`, ...). The app warns before saving or opening such a file.

## Writing (`Draft`, `build`, `build_kept`)

`Draft { from_name, from, to, cc, bcc, subject, text, in_reply_to, references, files: Vec<(String, Vec<u8>)> }`. Address fields are free text separated by `,` or `;` (not inside quotes).

`build(draft, now, unique)` is what is sent; `build_kept` is for Drafts and Sent: the same, plus a `Bcc:` header, and with `Cc:` and `Bcc:` as they were typed, unfinished addresses included. Same `now` and `unique` give the same `Message-ID`.

Header order: `From`, `To`, `Cc` (sent: if it has valid addresses; kept copy: if something was typed), `Bcc` (kept copy only, if something was typed), `Subject`, `Date`, `Message-ID`, `In-Reply-To` and `References` (when replying), `MIME-Version: 1.0`, `User-Agent: Plume Mail`.

- `Message-ID: <{now:x}.{unique:016x}@{domain of from}>` (`localhost` if no `@`).
- `Date`: `rfc5322_date`, always `+0000`.
- From name: `,;<>"` replaced by spaces, then quoted, through `address_header`.
- `encoded(text)`: ASCII without `=?` stays as is; otherwise `=?UTF-8?B?...?=` words of at most 36 bytes, folded with `\r\n `.
- `address_header`: ASCII names quoted (with `"` and `\` removed), non-ASCII names encoded; entries joined by `,\r\n `. What is not one person with an address yet stays as typed, inside an encoded word when it has characters that mean something in a header; an empty entry is left out.
- References: the draft's references plus `in_reply_to`, each `<id>`, folded.
- Body (`plain_part`): line ends normalised to CRLF, NUL removed. ASCII with all lines ≤ 78 chars: `7bit`; otherwise base64 in 76-char lines. Always `text/plain; charset=utf-8`.
- With files: `multipart/mixed; boundary="plume-{unique:016x}-{now:x}"`; each file `application/octet-stream`, `Content-Disposition: attachment`, base64; a non-ASCII name is written as an encoded word inside quotes.

Every header value passes `one_line`, so nothing received (a name, a subject) can inject a new header line.

## Addresses

- `addresses(field)`: the envelope addresses. Each piece is `Name <addr>` or `addr`; `addr` must have a non-empty local part, a host with a dot not at either end, and no whitespace, control or `<>,;"()`. **One bad piece makes the whole result empty** (used to refuse a send). A piece is bad too when it would leave somebody out (`one_person`): two people without a comma between them, an unclosed quotation mark, something after the `>`. A name that is the same address, between apostrophes too, is not a second person.
- `addresses_lenient(field)` / `people_in(field)`: only the well-formed ones, as `(name, address)`; for autocomplete and a reply to all.
- `last_person(field)`: where the person being typed begins (after the last `,` or `;` outside quotation marks); for autocomplete.

## Threads (`threads(messages)`)

Union-find over Message-IDs: each message is a node; its own ID joins any earlier node with that ID; each reference joins it to that reference's node (created on first sight). Returns, per message, a conversation number assigned in list order (first message is 0). A message without ID or references is alone.

## Other helpers

- `mailto(link)`: case-insensitive `mailto:`; at most 20,000 chars; `%XX` decoded; keeps only `to` (path and `to=` merged), `cc`, `subject` (one line, 500), `body` (through `body_text`). `bcc` and `attach` are ignored on purpose: a link cannot add a hidden recipient or a file.
- `fold(s)`: lower case and the common Latin accents removed (search and autocomplete).
- `subject_with(prefix, subject)`: adds `Re:`/`Fwd:` only if not already there (case-insensitive).
- `quote(who, when, text)`: `\n\n{who}, {when}:\n` then each line prefixed `> ` (empty lines `>`).

## HTML to text (`html::to_text`)

A small scanner, not a DOM. Nothing is fetched or run.

- Hidden content (`HIDDEN`): `script`, `style`, `head`, `title`, `template`, `noscript`. For `RAW` tags (`script`, `style`, `title`) it jumps straight to the closing tag (case-insensitive) so `<` inside is not parsed. An unclosed `head` ends at `<body`.
- Comments `<!-- ... -->` skipped. `<` not followed by a letter or `/!?` is text.
- `tag_end` finds the first `>` outside attribute quotes, but searches at most 1024 bytes past the first `>` so an unclosed quote cannot swallow the message.
- Line breaks: `br` and other `BLOCKS` start a line; `p`, `h1..h6`, `table`, `ul`, `ol`, `blockquote`, `pre` start a paragraph (one blank line at most); `li` gives `• `; `hr` gives `────────`; closing `td`/`th` adds a space. Inside `pre` whitespace is kept.
- Links: on `</a>`, a web `href` is shown as `(url)` after the text unless the text already shows it (compared without scheme and trailing `/`); with no text the URL itself. `mailto:` shows the address without its query. `link_address` decodes the entities of the address once (the same as in the text), then strips spaces and deceiving chars, max 2000 chars.
- `img`: only `[alt]` when alt is non-empty.
- Entities: numeric (decimal and hex; Windows-1252 codes `0x80`, `0x85`, `0x91..0x94`, `0x96`, `0x97` mapped to the real characters) and a fixed list of named ones (`nbsp`, French accents, quotes, dashes, `euro`, arrows...). Unknown entities stay as text. `zwnj`, `zwj`, `shy`, `U+200B`, `U+FEFF` are dropped.
- Output capped at `MOST` (2 MiB) with `…`; trailing spaces trimmed; at most one blank line in a row.
