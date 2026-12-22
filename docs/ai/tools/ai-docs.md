# tools: ai_docs.py (maps and checks of docs/ai)

Read this when you regenerate the maps of `docs/ai`, when `check` refuses a line of a document you wrote, or when you change the tool.

```
python tools/ai_docs.py maps            # MAP.md + SYMBOLS.md of every area, global/ENV.md, global/HOSTS.md, INDEX.md
python tools/ai_docs.py check [folder]  # size, title, links, file paths, names, forbidden words of the written files
python tools/ai_docs.py stale           # which generated maps no longer match the code (exit 1)
```

Python standard library only; nothing here is compiled or shipped. Files come from `git ls-files -co --exclude-standard` (tracked and untracked, not ignored).

## `maps`

- Areas (`areas()`): `apps/<name>` and `crates/<name>` for every folder with a `Cargo.toml`, plus `launcher` and `tools`.
- `MAP.md` per area: one row per source file with an extension in `CODE` (`.rs .js .mjs .css .html .py .ps1 .toml .json`) or `.md`/`.txt`: lines, tokens (bytes / 4), number of items, and the first sentence of its header comment (`note`, at most 170 chars). Translation files (`WORDS` regex: `i18n_more.rs|js`, `words_more.rs`, `i18n07.js`, `i18n_table(s).rs`) are marked "TRANSLATIONS, generated: never read it whole"; `tools/i18n/<language>/*.json` are summed per file name.
- `SYMBOLS.md` per area: `line: item — first sentence of its doc comment`. Rust (`rust()`): top-level `fn struct enum union trait type const static macro_rules!`, and `fn`/`const` at 4 spaces inside an `impl`/`trait` (named `Owner::item`); `mod tests` blocks skipped. Python: `def`/`class`; JS/PowerShell: functions, classes, arrow constants.
- `global/ENV.md`: every `PLUME_...` name found in code files of `apps/`, `crates/`, `launcher/`, `tools/`, `build.ps1`, `release.ps1` (not translations, not `package-lock.json`, not `ai_docs.py`), with up to 6 files each.
- `global/HOSTS.md`: every `https://` or `wss://` host outside tests and `mod tests`, excluding `example`, `test`, `invalid`, `localhost` names.
- `INDEX.md`: every `.md` under `docs/ai` with its token cost and title, grouped by folder, `README.md` first.

## `check [folder]`

For every `.md` under `docs/ai` (and `AGENTS.md`, `CLAUDE.md` when tracked), or only those whose path starts with `folder`:

| Check | Rule |
|---|---|
| forbidden text (also in generated files) | `FORBIDDEN` regexes: a Windows user-profile path with a real user name, the owner's account name, a Discord webhook path, a phrase that credits another product as the source of an idea, a messaging app's name |
| size | at most `LIMIT` = 24,000 bytes (not for generated files) |
| title | the file starts with `# ` |
| links | a Markdown link outside code fences must point to a file that exists relative to the document (URLs with a scheme are skipped) |
| file paths in backticks | anything shaped like `a/b.ext` with `.rs .js .mjs .css .html .py .ps1 .toml .md .svg .ico`, or starting with `apps/ crates/ tools/ docs/ launcher/ assets/ vendor/`: must be the tail of a real file or folder path (or exist relative to the file); a `:line` suffix is ignored |
| names in backticks | an identifier path (`a::b`, `a.b`, with `_`, `::`, camelCase, or ending in `()`) must have each part present as a word somewhere in the project's text files (excluding `docs/ai` and translations) |

It prints `file:line: problem` and `N problem(s)`; exit 1 if any. Plain words without `_`, `::` or an inner capital are not checked. Reword rather than edit the tool when a correct name is refused (for example a Win32 constant that the code never names).

## `stale`

Recomputes every generated file and lists those that differ from disk (or are missing); exit 1 if any. Run `maps` to fix.

## Traps

- The token figures are bytes / 4: a rough guide, not exact.
- `note` stops at the first non-comment line; a file without a header comment gets an empty description.
- Files in another repository (the website) cannot be named in backticks: the path check fails. Write them in bold.
