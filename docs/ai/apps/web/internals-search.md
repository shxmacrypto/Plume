# web: internals of the address bar, search engines and site search

Read this when you change how typed text becomes an address, the search engines and their templates, the custom engine checks, the "Plume" engine, the right-click search, or site search keywords.

## Typed text → address (`to_url` in `src/main.rs`)

1. Trimmed; empty → nothing.
2. Contains `://`, or starts with `about:` or `file:` → as is.
3. No space and a local or private host (`is_local`: `localhost`, `*.localhost`, `*.local`, `::1`, `0.0.0.0`, `127.*`, `10.*`, `192.168.*`, `172.16–31.*`), or `host:port` without a dot → `http://…`.
4. No space and a dot → `https://…`.
5. Else `search::fill(template, text)`.

A `https://localhost…` navigation that fails (not cancelled) is retried once in `http://` (`add_NavigationCompleted` in `hook_tab`). The interface's `go()` handles `plume://<page>` itself and shows Google-style suggestions (calculation, then the typed address or search, then bookmarks and history matches, ≤ 8) and inline host completion.

## Engines (`src/search.rs`)

`ENGINES`: `google` `https://www.google.com/search?q=%s`, `bing`, `ddg`, `brave`, `ecosia`, `qwant`, `startpage` (`/sp/search?query=%s`), `mojeek`. `template(cfg, dark, accent)`: `plume` → `plume_ddg`, `custom` → `searchUrl` if `check_custom` passes, unknown or invalid → Google. Compatibility: a 1.9.0 profile with `search` = one of the six old keys keeps it; a 1.9.0 build reading a new value falls back to Google.

- `plume_ddg(dark, accent)`: DuckDuckGo with documented URL parameters only: `kae` (theme `d` or `-1`), `k7` background, `k8` text, `k9` links (accent, `hex6` or `0a84ff`), `kaa` visited, `kj` header, `kx` URLs, `kt=e` (Segoe UI). Ads (`k1`) and header (`ko`, `kr`) are left alone. Accent = the setting, or Plume Suite's accent while the setting is the default `#0a84ff` (`App::search_template`).
- `check_custom(url)` → `Bad`: `Empty`, `Long` (> `MAX_LEN` 2048), `Space` (whitespace or control), `Scheme` (not http/https), `Credentials` (`@` or `\` in the authority), `NoPlaceholder`, `Twice` (more than one `%s`), `InHost` (`%s` in the authority, empty authority, or starting with `:`). The interface has the same function (`searchCheck` in `ui/search_pure.js`, codes `empty` `long` `space` `scheme` `cred` `none` `twice` `host`, tested by `tests/search.test.js`).
- `encode(q, in_query)`: unreserved `A-Z a-z 0-9 - _ . ~` kept, space → `+` in the query part, `%20` in a path or fragment, everything else `%XX` of UTF-8. `fill` replaces the first `%s` only (a typed `%s` becomes `%25s`); no `%s` → appended.
- `search_for(q)` ("Search" from the palette and suggestions): always the engine, even for text that looks like a domain.

## Right-click search (`search::hook_menu`)

`add_ContextMenuRequested` on each tab: when there is a selection, inserts "Search for “…”" (`menu_query`: whitespace collapsed, ≤ 400 chars searched, 32 shown + `…`) and a separator at the top of WebView2's menu. Selecting it → `search_new_tab(from, q)`: new foreground tab, private if the source tab or window is.

## "Add this site's search" (`site-search`)

`SITE_SEARCH_JS` runs in the page (no request): finds a GET form with a search field (`type=search`, or a text input named `q`, `query`, `search`, `s`, `k`, `keyword(s)`, `term`, `text`, `p`, `search_query`, `searchterm`), builds `origin + path + ?name={searchTerms}&hidden=values`. The result goes to `siteSearchFound(found, pageUrl)`; the interface re-checks it (same site as the page, `searchFromSite` in `search_pure.js`) and offers it in Settings › General, where the person saves it.

## Site keywords in the address bar (`ui/feat_nav.js`, `siteSearch`)

Typing a known site name then Tab enters a site search mode (YouTube, GitHub, Reddit, X, Twitch, TikTok, Spotify, Netflix, Facebook, Stack Overflow, DuckDuckGo, Bing, Google Maps, IMDb, LinkedIn and others listed there); Enter builds that site's search URL, Backspace on an empty field or Escape leaves.

## First start

The onboarding has an engine step (`onbSearchHtml`, `ui/feat_search.js`) between the mode and the import.
