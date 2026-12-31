# Oxtree

Application desktop **Linux et Windows** en Rust qui affiche l'historique d'un dépôt Git sous forme de graphe, avec **commit, staging partiel, stashes, branches (switch, création, suppression, merge), résolution de conflits, worktrees, console Git, fetch, pull, push et pull request** — sans aucune écriture ni requête réseau en arrière-plan (tout s'exécute uniquement sur clic).

Interface : [iced](https://iced.rs) 0.14 · Lecture Git : [git2](https://crates.io/crates/git2) 0.21 · Licence : **GNU GPLv3** ([LICENSE](LICENSE)) · Site : [oxtree.org](https://oxtree.org)

![Graphe des commits](site/assets/screenshots/graph-main.png)

| Détail du commit | Branches & tags | Staging partiel | Recherche & filtres |
|---|---|---|---|
| ![](site/assets/screenshots/commit-detail.png) | ![](site/assets/screenshots/branches-sidebar.png) | ![](site/assets/screenshots/changes-staging.png) | ![](site/assets/screenshots/search-filters.png) |

## Téléchargement

Les binaires précompilés sont disponibles sur [GitHub Releases](https://github.com/cauchma/Oxtree/releases/latest) :
- **Windows** : installeur `oxtree-x64-setup.exe` (sans droits administrateur par défaut) ou archive portable `oxtree-x64-windows.zip`.
- **Linux** : paquet Debian / Ubuntu `oxtree-amd64.deb`, `Oxtree-x86_64.AppImage` (avec support `.zsync`) ou archive `oxtree-x86_64-linux.tar.gz`.

> L'installeur Windows n'est pas signé : au premier lancement, Windows SmartScreen affiche « éditeur inconnu » (*« Informations complémentaires » → « Exécuter quand même »*).

## Compiler depuis les sources

### Prérequis
- Rust **1.99.1** (épinglé dans `rust-toolchain.toml` ; `rustup` l'installe automatiquement). Détails : [docs/STACK.md](docs/STACK.md).
- `libgit2` est compilée et embarquée par `libgit2-sys` : un compilateur C est requis.

#### Linux (Debian / Ubuntu)
```bash
sudo apt install build-essential pkg-config libxkbcommon-dev libxkbcommon-x11-0 \
                 libwayland-dev mesa-vulkan-drivers   # ou le pilote Vulkan de votre carte
```
Fedora :
```bash
sudo dnf install gcc pkgconf-pkg-config libxkbcommon-devel libxkbcommon-x11 \
                 wayland-devel mesa-vulkan-drivers
```
X11 et Wayland sont pris en charge (`libxkbcommon-x11` est chargée à l'exécution sous X11).

#### Windows
1. Installer **Visual Studio Build Tools** (charge « Développement Desktop en C++ » : compilateur MSVC + SDK Windows).
2. Installer Rust avec [rustup](https://rustup.rs) (toolchain `x86_64-pc-windows-msvc`).

### Build et lancement
```bash
cargo build --release
./target/release/oxtree                # dépôt du dossier courant
./target/release/oxtree ~/code/projet  # ou un chemin (un sous-dossier suffit)
```
Windows (PowerShell) : `cargo build --release` puis `.\target\release\oxtree.exe C:\chemin\du\depot`.

Sans chemin, Oxtree ouvre le dépôt du dossier courant, sinon le dernier projet ouvert, sinon l'écran **Projets**.

### Installeur Windows
Prérequis : [Inno Setup 6](https://jrsoftware.org/isinfo.php) (`winget install JRSoftware.InnoSetup`). Fermer Oxtree, puis dans Git Bash :
```bash
./scripts/installer.sh   # → target/installer/oxtree-<version>-x64-setup.exe
```

## Fonctionnalités & raccourcis

- **Graphe & détail** : clic sur un commit pour ouvrir le panneau de détail (fichiers modifiés, parents cliquables, copie du hash, aperçu du diff). **Double-clic** ou **Entrée** : diff plein écran (**unifié** ou **côte à côte**, avec minimap). **↑ / ↓**, Page préc./suiv., Début/Fin pour naviguer ; **Échap** pour revenir. La ligne « Modifications non commitées » en tête du graphe montre les fichiers en cours : un clic sur l'un affiche son diff, un double-clic ou **Entrée** l'ouvre dans Modifications.
- **↑ / ↓ dans la liste cliquée** : après un clic sur une branche, un fichier d'un commit, un fichier de Modifications ou un thème de Réglages, les flèches parcourent cette liste (un clic sur un commit les rend au graphe).
- **Branches & tags (`Ctrl+B`)** : barre latérale filtrable, avance/retard sur l'upstream, **stashes** (stash avec choix des fichiers `Ctrl+Maj+S`, pop, apply, branche depuis un stash, suppression restaurable, « stasher et switcher »), case « Sur origin seulement », mise en avant d'une lane au clic. **Switch** par double-clic, **sélecteur de branche** au clavier (`Ctrl+Maj+B` : filtrer, switcher, créer), **création** depuis HEAD, une branche ou un commit (`Ctrl+Maj+N`), **suppression** locale ou distante avec restauration, **merge** avec aperçu du résultat avant de lancer.
- **Recherche & filtres (`Ctrl+F`)** : message, hash, auteur, filtres chemin et période, case « Masquer les non-correspondants », **F3 / Maj+F3** pour parcourir les résultats.
- **Branche courante seule (`Ctrl+H`)** : isole l'historique de la branche courante et de son upstream dans un sous-graphe dédié.
- **Modifications & staging partiel (`Ctrl+Maj+G`)** : pastille du nombre de fichiers modifiés sur le bouton (rouge en cas de conflit), liste ou arbre de dossiers, staging par fichier, dossier, bloc (`Stager la section`) ou lignes cochées sans jamais toucher au fichier sur disque, commit (`Ctrl+Entrée`) et amend, ou stash des modifications à la place (bouton à côté de Commit).
- **Règles de message de commit** : un fichier `.oxtree/commit-rules` versionné dans le dépôt normalise les messages de l'équipe (Conventional Commits, longueurs, ligne de ticket `Refs PROJ-42` pré-remplie depuis la branche, motifs). Les problèmes s'affichent sous le sujet, **Tab** complète le type ; selon le réglage, ils bloquent le commit ou avertissent. Le lien « Règles du dépôt › » ouvre l'éditeur des règles (aussi dans Réglages › Projet) : désactivation sur son ordinateur, modification du fichier en gardant ses commentaires. Exemple : [`.oxtree/commit-rules`](.oxtree/commit-rules).
- **Conflits de fusion** : résolution par **blocs** ou en **trois colonnes**, avec vérification des marqueurs restants.
- **Projets & worktrees (`Ctrl+O`)** : dépôts récents, liste/ouverture/création/suppression sécurisée des worktrees. Un dossier qui n'est pas un dépôt peut être initialisé (`git init`) d'un clic depuis le message d'erreur.
- **Console Git (``Ctrl+` ``, `Ctrl+²` en AZERTY)** : panneau en bas ou en plein écran pour taper des commandes `git …` dans le projet ouvert, avec complétion **Tab** (sous-commandes, branches locales et distantes, tags, remotes, fichiers modifiés ou suivis, options) et historique **↑ / ↓** ; fermée au lancement par défaut ; dans les Réglages, on peut l'ouvrir au lancement et désactiver les suggestions pendant la frappe (Tab reste). Uniquement git, pas un shell système ; le graphe, les branches et les modifications se rafraîchissent après chaque commande qui écrit.
- **Synchronisation** : Fetch (`--all --prune`), Pull (`--ff-only`), Push (publie aussi une branche sans upstream) et Pull Request (via le CLI `gh`), toujours sur clic uniquement. Une opération qui dure s'annule depuis la barre sous le menu.
- **19 thèmes intégrés** : 4 familles (Classiques, Haut contraste, Doux, Originaux), choisis dans Réglages ou dans le menu de la barre d'état (↑ / ↓ pour les essayer en direct, Entrée pour garder, Échap pour annuler) ; préférences, tailles de volets et géométrie de fenêtre conservées entre sessions (`%APPDATA%\Oxtree\settings.ini` / `~/.config/oxtree/settings.ini`).

## Développement

```bash
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt --check
```

Ces trois vérifications tournent aussi sur GitHub Actions, à chaque pull request et à chaque push sur `main` (format sous Linux, clippy et tests sous Linux et Windows) ; une release n'est publiée que si elles passent.

Architecture et choix techniques : [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) · [docs/DECISIONS.md](docs/DECISIONS.md) · [docs/STACK.md](docs/STACK.md).

## Dépannage

- Fenêtre vide ou graphe absent sur une machine sans GPU / en VM : forcer le rendu logiciel avec `ICED_BACKEND=tiny-skia oxtree`, ou Vulkan avec `WGPU_BACKEND=vulkan`.
- `OXTREE_TIMING=1 oxtree` affiche les temps de chargement (~0,7 s pour 50 000 commits en release).

## Licences

- **Oxtree** : [GNU General Public License v3.0](LICENSE) (`GPL-3.0-only`).
- **Polices embarquées** : JetBrains Mono et Inter, licence SIL OFL 1.1 (`assets/fonts/`).
