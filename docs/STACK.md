# Stack — Oxtree

Oxtree limite volontairement ses dépendances à deux crates principales afin de rester rapide à compiler, léger en mémoire et simple à auditer.

| Composant | Version | Détails | Emplacement |
|---|---|---|---|
| **Rust** | `1.99.1` (édition 2024) | Toolchain épinglée via `rustup` | [rust-toolchain.toml](../rust-toolchain.toml) |
| **iced** | `0.14` | Interface graphique native (`features = ["canvas", "advanced"]`, rendu GPU `wgpu` ou logiciel `tiny-skia`) | [Cargo.toml](../Cargo.toml) |
| **git2** | `0.21` | Accès Git local via `libgit2` embarquée (`libgit2-sys`), features par défaut (sans `https` ni `ssh`) | [Cargo.toml](../Cargo.toml) |
| **Polices** | Inter 4.1, JetBrains Mono 2.304 | Embarquées dans le binaire, licence SIL OFL 1.1 | `assets/fonts/` |
| **Licence** | GNU GPLv3 (`GPL-3.0-only`) | Licence du projet | [LICENSE](../LICENSE) |

## Packaging & distribution
- **Windows** : installeur Inno Setup 6 (`installer/oxtree.iss`) + archive portable `.zip` + icône Win32 embarquée via `build.rs`.
- **Linux** : paquet `.deb` (Debian / Ubuntu / Mint), `AppImage` universelle (avec métadonnées de mise à jour `.zsync`) et archive binaire `.tar.gz`.
- **Site vitrine** : HTML5 / CSS3 / JavaScript ES Modules statiques dans `site/` (zéro framework, zéro bundler), déployé via GitHub Pages.
