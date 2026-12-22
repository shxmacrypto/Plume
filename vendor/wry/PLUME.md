# wry 0.53.5 (copie locale pour Plume)

Copie de [wry](https://github.com/tauri-apps/wry) 0.53.5 (MIT / Apache-2.0), avec cinq modifications :

- `WebViewBuilderExtWindows::with_profile_name()` règle `ICoreWebView2ControllerOptions::ProfileName`,
  ce qui permet les conteneurs de Plume (cookies et stockage séparés dans le même processus WebView2).
- Messages IPC des pages (`src/webview2/mod.rs`, `attach_ipc_handler`) : `http::Uri` refuse les adresses
  `file:///` (hôte vide), `about:` ou `data:`, et l'`unwrap()` d'origine faisait planter Plume dès qu'une page
  locale envoyait un message. L'adresse devient `file://localhost/…` ou `<schéma>://unparsed/`.
- `NewWindowFeatures::user_initiated` (Windows) : `IsUserInitiated` de l'événement NewWindowRequested. Le bloqueur
  de popups d'Edge est coupé dans WebView2 ; Plume s'en sert pour bloquer les fenêtres ouvertes sans clic.
- `attach_handlers` : le répartiteur du fil principal (`attach_main_thread_dispatcher`) est aussi posé quand un
  gestionnaire de nouvelles fenêtres existe. `NewWindowResponse::Create` passe par lui ; il n'était posé qu'avec
  les protocoles personnalisés, et la page restait bloquée dans `window.open`.
- `src/webview2/wait.rs` (`wry::wait_for_answer`) : toute attente d'une réponse de WebView2 a une fin (la réponse ou son
  erreur, un gestionnaire libéré sans être appelé, une limite de temps). L'original attendait sans fin quand la création
  de l'environnement ou du contrôleur échouait.

Branchée par `[patch.crates-io]` dans le Cargo.toml de Plume. Pour mettre wry à jour : recopier la
nouvelle version ici et réappliquer les blocs commentés « Plume » dans `src/lib.rs` et `src/webview2/mod.rs`.
