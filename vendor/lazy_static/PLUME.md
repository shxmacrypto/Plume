# lazy_static (quelques lignes de Plume, plus une copie)

Symphonia (décodeur de Plume Music, 0.5 comme 0.6) demande la macro `lazy_static!`. La bibliothèque d'origine n'est plus
mise à jour : la bibliothèque standard fait la même chose avec `std::sync::LazyLock`. Ce dossier n'en est donc plus une
copie. C'est la même macro, écrite par Plume sur `LazyLock` (`src/lib.rs`, licence MIT de Plume), sans code `unsafe`.

- Elle accepte ce que Symphonia écrit : `[pub] static ref NOM: TYPE = VALEUR;`, avec commentaires et attributs. La
  version 1.5.1 de `Cargo.toml` est celle que Symphonia accepte (`^1.4`), pas celle d'une copie.
- La valeur est rangée sur le tas et la statique ne garde qu'un pointeur. Dans la statique elle-même, les tables
  MP3/AAC/FFT de Symphonia iraient dans la section `.data` de l'exe : 594 Ko de zéros en plus (mesuré le 2026-12-30 :
  597 504 octets avec la bibliothèque d'origine, 3 584 avec celle-ci).
- Même comportement que l'original : la valeur est faite au premier accès, une seule fois, et jamais libérée.
- Vérifié sur 13 fichiers (MP3 fixe, variable et joint, AAC en m4a et adts, ALAC, FLAC, Vorbis, WAV 16 bits, flottant et
  ADPCM, AIFF 24 bits) : échantillons identiques au bit près, même vitesse.

Branchée par `[patch.crates-io]` dans le Cargo.toml de Plume. À retirer quand Symphonia n'en voudra plus :
`cargo tree -i lazy_static` dit qui la demande. Essais : `cargo test -p lazy_static`.
