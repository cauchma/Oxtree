# Décisions techniques — Oxtree

Ce document recense les principaux choix d'implémentation, compromis UX et limites connues d'Oxtree.

## Dépendances et réseau
- **`git2` sans réseau** : les features par défaut de `git2` 0.21 n'incluent ni `https` ni `ssh` ; `libgit2-sys` compile et embarque `libgit2`.
- **Opérations distantes via `git` et `gh`** : `fetch --all --prune`, `pull --ff-only`, `push` et la création de pull requests appellent directement les exécutables `git` et `gh` présents dans le `PATH` (avec `GIT_TERMINAL_PROMPT=0`). Cela réutilise les clés SSH, agents et gestionnaires d'identifiants existants sans stocker de secrets dans l'application.
- **Aucun réseau en arrière-plan** : aucune télémétrie, aucun `auto-fetch` silencieux et aucune vérification automatique au démarrage.
- **Tâches de fond sans `tokio`** : les opérations longues utilisent `std::thread` + `iced::futures::channel::oneshot` avec `Task::perform`.

## Graphe et historique
- **Parcours** : `revwalk` depuis `HEAD`, toutes les branches locales/distantes (hors `*/HEAD`) et les tags. Les stashes sont listés dans la barre latérale sans polluer le graphe principal.
- **Largeur adaptative du graphe** : la colonne graphe s'ajuste dynamiquement aux lanes visibles à l'écran (entre 80 px et 420 px), tout en restant redimensionnable à la souris (double-clic pour réinitialiser).
- **Mode « Branche courante seule » (`Ctrl+H`)** : recalcule un sous-graphe propre (`graph::subgraph`) contenant uniquement les commits qui impactent la branche courante et son upstream, afin de conserver des tracés exacts.
- **Diffs et performances** : détection des renommages activée ; diff texte plafonné pour préserver la fluidité sur les très gros fichiers ; minimap interactive (14 px) affichée dès que le diff dépasse la hauteur du volet.

## Staging partiel et conflits
- **Indexation par bloc ou par ligne** : `changes::apply_lines` reconstruit le blob d'index à partir des lignes sélectionnées sans jamais modifier le fichier sur le disque. Les fichiers binaires, liens symboliques, sous-modules et fichiers en conflit sont protégés contre l'indexation partielle.
- **Limitation connue (`libgit2`)** : les commits créés via `git2` n'exécutent pas les hooks Git (`pre-commit`, `commit-msg`) et n'appliquent pas `commit.gpgsign`. Pour les dépôts qui en dépendent, utiliser `git commit` en ligne de commande.
- **Conflits de fusion** : deux vues partageant le même état (`MergeState`), **Blocs** ou **Trois colonnes**, avec détection des marqueurs `<<<<<<<` / `>>>>>>>` restants avant marquage comme résolu.

## Interface, thèmes et réglages
- **15 thèmes en 4 familles** : Classiques (Classique, Clair, Minimal), Haut contraste (Haut contraste, Monokai contrasté, One Dark contrasté, Ayu contrasté), Doux (Sable, Lavande, Ardoise, Nord) et Originaux (Forêt, Gruvbox, Monokai, Créatif), vérifiés sur les contrastes WCAG.
- **Polices** : `Inter` sous Linux et `Segoe UI` (police système) sous Windows pour la netteté des contrôles 12–13 px ; `JetBrains Mono` partout pour le code, les chemins et les hashs.
- **Préférences persistées** (`src/settings.rs`) : fichier `settings.ini` léger hors du dépôt (`%APPDATA%\Oxtree\settings.ini` sous Windows, `~/.config/oxtree/settings.ini` sous Linux), écrit atomiquement (fichier temporaire + renommage).
- **Sélecteur de dossier natif** (`src/picker.rs`) : appel COM direct à `IFileOpenDialog` sous Windows et `zenity` / `kdialog` sous Linux, sans crate supplémentaire.

## Plateformes et packaging
- **Windows** : `windows_subsystem = "windows"` en release (pas de console), icône `oxtree.ico` embarquée dans les ressources Win32 de `oxtree.exe` via `build.rs`, installeur Inno Setup 6 (`installer/oxtree.iss`) avec `AppId` fixe pour les mises à jour sur place sans droits administrateur.
- **Linux** : support X11 et Wayland (`platform_specific.application_id = "oxtree"`), rendu GPU (`wgpu`) ou logiciel de secours (`ICED_BACKEND=tiny-skia`). Releases construites sur `ubuntu-22.04` (paquet `.deb`, `AppImage` avec `.DirIcon` et `.zsync`, archive `.tar.gz`).
