# clipboard: sensitive copies (passwords, IP addresses, keys)

Read this when you change what counts as sensitive (`src/detect.rs`) or how sensitive items are shown, stored and expired.

## Detection (`detect::detect(text, Wanted) -> Option<Secret>`)

Checked in this order; the first that matches wins, then it is dropped if that kind is off in `Wanted` (`Settings::wanted`: `hide_passwords`, `hide_ips`, `hide_keys`, all on by default).

`Secret` (serde lowercase): `Password`, `Ip`, `Key`.

### `is_key`
- A text containing `-----BEGIN` and `PRIVATE KEY-----` (any length, spaces allowed).
- Else one token (no whitespace, 1..=4096 bytes):
  - JWT: 3 dot-separated parts, starts with `eyJ`, each part 4+ chars of `[A-Za-z0-9_-]`, total 30+.
  - Known prefixes with a minimum rest of token chars (`[A-Za-z0-9-_.=+/]`): `sk-` 20, `sk_live_` 16, `sk_test_` 16, `rk_live_` 16, `rk_test_` 16, `ghp_` `gho_` `ghu_` `ghs_` `ghr_` 30, `github_pat_` 30, `glpat-` 18, `xoxb-` `xoxp-` `xoxa-` `xoxs-` `xapp-` 16, `AIza` 30, `ya29.` 20, `hf_` 30, `npm_` 30, `SG.` 30.
  - AWS: `AKIA` or `ASIA` + 16 capitals/digits (20 chars total).

### `is_ip`
One token up to 64 bytes that parses as a `SocketAddr` (IP with port, IPv6 in brackets) or an `IpAddr`; unspecified addresses (`0.0.0.0`, `::`) are not sensitive; IPv6 needs at least one hex digit.

### `is_password`
- 8..=64 chars, no whitespace or control chars.
- Not a link, nothing with `://`, not `path_like` (backslash, leading `/`, `~/`, `./`, drive letter), not `email_like`, not `code_like` (brackets, quotes, `;`, `,`, backtick, or `==`, `+=`, `-=`, `=>`, `->`, `::`, `&&`, `||`, `!=`), not an IP.
- At least 3 of 4 classes: lowercase, uppercase, ASCII digit, non-alphanumeric.
- Then sensitive if it holds a `STRONG` symbol (`!@#$%^&*?~+=|`); else only if it has lower, upper and digit and is not `identifier_like` (camelCase/snake_case words with trailing digits, file names like `Report2026.pdf`).

## Life of a sensitive item

| Aspect | Behaviour | Where |
|---|---|---|
| formatting | HTML/RTF dropped at capture and on reclassify | `Model::add_text`, `Store::reclassify` |
| not kept at all | `never_keep_secrets` (off by default); turning it on removes kept unpinned ones | `Model::add_text`, `App::settings_changed` |
| shown | `MASK` = `••••••••••` (fixed length) with its kind label "Password", "IP address", "Key"; the line under says "hidden, removed in {n} min" | `Item::preview`, `paint::meta` |
| reveal | eye button: shown while held; a click shorter than 0.35 s (`REVEAL_CLICK`) shows it 5 s (`REVEAL_SECS`); main and panel have their own `Reveal` | `ui::Reveal` |
| search | never searched by its text: matched by fixed words ("password mot de passe", "ip address adresse", "key token clé") or the app name | `Item::label`, `Item::matches` |
| on disk | always sealed: text DPAPI-encrypted to hex in `sealed`, text/HTML/RTF cleared, `hash` 0, whether or not the history is encrypted | `Store::for_disk` |
| loading | `sealed` unsealed back into `text` and `hash` recomputed; an item that cannot be unsealed (other account) is dropped; a secret item with neither sealed nor text is dropped | `Store::load_from` |
| expiry | removed when `at` is older than `secret_minutes` (`SECRET_MINUTES` = 5, 15, 60, 480, 1440; default 60; `secret_secs` uses at least 1 min), unless pinned; checked by the 60 s `PRUNE` timer and after each add | `Store::prune` |
| pin | asks first in the main window ("Pin this sensitive item?"); the panel refuses with "Sensitive items are pinned from the main window." | `Hit::RowPin`, `Panel::toggle_pin` |
| paste | the real value, written with history/cloud exclusion | `Model::put_item` |
| clear all | "Clear sensitive items" (settings and tray menu) removes every sensitive item, pinned or not | `Store::clear_secrets` |
| test log | never the value: mask plus `fnv` fingerprint | `Model::put_item` |

Changing which kinds are hidden re-runs `Store::reclassify` on every text and link item. An old item found sensitive then lives its `secret_minutes` from that moment, not from when it was copied: turning a kind on never deletes the past at once.
