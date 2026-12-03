# rubato 0.16.2 (copie locale pour Plume)

Copie de [rubato](https://github.com/HEnquist/rubato) 0.16.2 (MIT), avec une modification, dans `Cargo.toml` :

- `realfft` sans ses fonctions par défaut (`default-features = false`). Celles-ci allument dans rustfft les variantes
  AVX, SSE et NEON de chaque taille de FFT ; elles pèsent 0,5 Mo dans l'exe de Plume Music. Il ne reste que la
  version scalaire : mêmes calculs, même rééchantillonneur (`FftFixedIn`), même qualité. Plume Music demande aussi
  `realfft` sans fonctions par défaut (apps/music/Cargo.toml) ; sans cette copie, rubato les rallumait.
  Coût CPU mesuré en release (2026-12-03, tests ignorés `speed_of_resampling` et `speed_of_alignment` de
  plume-music) : 60 s de stéréo 44,1 → 48 kHz en ~45 ms avec SIMD, ~99 ms sans (0,08 % → 0,17 % du temps réel) ;
  calage d'un clip (align.rs, 240 s dans 285 s) ~90-105 ms → ~125-130 ms. Sortie du rééchantillonneur : écart
  maximal 4·10⁻⁷ (arrondis du calcul en flottants, ~130 dB sous le signal).

Branchée par `[patch.crates-io]` dans le Cargo.toml de Plume. Pour mettre rubato à jour : recopier la nouvelle
version ici et remettre `default-features = false` sous `[dependencies.realfft]`.
