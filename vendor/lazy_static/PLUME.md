# lazy_static 1.5.1 (copie locale pour Plume)

Copie de [lazy_static](https://github.com/rust-lang-nursery/lazy-static.rs) 1.5.1 (MIT / Apache-2.0), avec une
modification, dans `src/inline_lazy.rs` (bloc commenté « Plume ») :

- La valeur d'un `lazy_static!` est rangée sur le tas (une `Box` jamais libérée, comme toute valeur statique) et la
  statique ne garde qu'un pointeur. L'original la garde dans la statique elle-même (`Cell<MaybeUninit<T>>` à côté du
  `Once`) ; comme le `Once` ne démarre pas à zéro, toute la statique part dans la section `.data` de l'exe, à sa
  taille pleine. Symphonia (décodeur de Plume Music) y met ses tables MP3/AAC/FFT : 0,6 Mo de zéros dans l'exe.
  Mesuré sur plume-music (release) : `.data` 599 Ko → 5 Ko, exe −0,57 Mo. Même comportement (initialisation au
  premier accès, une seule fois, panique propagée), même contrainte `T: Sync`. Le retour de `Lazy::get` est écrit
  `&'static T` (il l'était déjà, implicitement) : sinon clippy avertit, une copie locale n'ayant pas ses avertissements
  coupés comme une dépendance de crates.io.

Branchée par `[patch.crates-io]` dans le Cargo.toml de Plume. Pour mettre lazy_static à jour : recopier la nouvelle
version ici et réappliquer le bloc « Plume ».
