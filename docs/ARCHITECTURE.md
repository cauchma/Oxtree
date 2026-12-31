# Architecture — Oxtree

## Vue d'ensemble

Oxtree est un client Git desktop natif (Linux et Windows) écrit en Rust avec [iced](https://iced.rs) 0.14 et [git2](https://crates.io/crates/git2) 0.21.

Par défaut, l'ouverture et la navigation dans un dépôt sont strictement en lecture seule et sans aucune requête réseau. Toute opération d'écriture sur le dépôt ou d'accès réseau s'exécute uniquement sur action explicite de l'utilisateur (clic).

Au lancement, une tâche de fond ouvre le dépôt (`Repository::discover`), lit les commits, références et stashes, puis calcule le graphe de lanes. Les opérations potentiellement coûteuses (diffs, filtres par chemin, recherche, opérations distantes) tournent sur des threads dédiés qui rouvrent le dépôt par son chemin ; le thread UI ne détient jamais de `git2::Repository`.

## Modules et frontières

| Module | Rôle | Écritures / Réseau |
|---|---|---|
| `src/repo.rs` | Lecture pure via `git2` (commits, refs, stashes, diffs, branches récentes) ; `repo/preview.rs` : aperçus sans rien écrire (merge en mémoire, switch refusé d'avance) | Aucune (lecture seule) |
| `src/graph.rs` | Attribution des lanes et routage des courbes (indépendant de git, testé isolément) | Aucune |
| `src/changes.rs` | Statut de l'arbre de travail, diffs, staging (fichiers, dossiers, blocs, lignes), commit et amend (via `git commit` : hooks et signature GPG) | Écriture sur action explicite |
| `src/merge.rs` | Détection et résolution des conflits de fusion (blocs ou trois colonnes), commit / annulation | Écriture sur action explicite |
| `src/branch.rs` | Switch, création (`--no-track`), suppression et restauration de branches ; `branch/name.rs` valide les noms (règles de `git check-ref-format`) | Écriture sur action explicite |
| `src/stash.rs` | Stashes via `git stash` (push avec options et fichiers choisis, apply, pop, drop, store, clear, branch) et `git restore --source` pour un fichier ; lecture `git2` des fichiers d'un stash (non suivis : `stash^3`). Chaque action désigne le stash par son commit, l'index `stash@{n}` est relu juste avant | Écriture sur action explicite |
| `src/init.rs` | Création d'un dépôt (`git init`) dans un dossier sans git | Écriture (un dossier `.git`) sur action explicite |
| `src/worktree.rs` | Liste, création et suppression sécurisée des worktrees Git | Écriture sur action explicite |
| `src/commit_rules.rs` | Règles de message de commit du dépôt (`.oxtree/commit-rules`) : lecture, vérification, complétion | Aucune |
| `src/rules_draft.rs` | Éditeur des règles : enregistre `.oxtree/commit-rules` en gardant ses commentaires | Écriture sur action explicite |
| `src/editor.rs` | Détection des éditeurs de code et ouverture d'un fichier | Lance un processus sur action explicite |
| `src/i18n.rs` | Langue de l'interface (anglais par défaut, français en direct) | Aucune |
| `src/console.rs` | Console Git : complétion (`git2`), découpage de la ligne, exécution de `git` sans terminal (ni pager, ni éditeur, ni invite de mot de passe), détection des commandes qui écrivent | Écriture et réseau sur action explicite (Entrée) |
| `src/remote.rs` | `fetch --all --prune`, `pull --ff-only`, `push`, pull requests via `git` et `gh` | Réseau sur clic (avec les commandes tapées dans `console.rs`) |
| `src/cancel.rs` | Exécution d'un processus annulable (réseau, console) : arrêt de `git` et des processus qu'il a lancés, durée affichée | Aucun par lui-même |
| `src/settings.rs` | Persistance des préférences utilisateur hors du dépôt (`settings.ini`) | Config utilisateur uniquement |
| `src/picker.rs` | Sélecteur de dossier natif (COM `IFileOpenDialog` sous Windows, `zenity`/`kdialog` sous Linux) | Aucune |
| `src/theme.rs` | 19 palettes de thèmes (4 familles), polices embarquées, échelle visuelle et styles iced | Aucune |
| `src/sizes.rs` | Bornes et redimensionnement à la souris des volets et colonnes | Aucune |
| `src/format.rs` | Dates relatives, initiales, troncature de chemins et recherche insensible à la casse | Aucune |
| `src/logo.rs` | Rendu procédural du logo Oxtree (icône de fenêtre, `.ico` Windows) | Aucune |
| `src/app.rs`, `src/app/*` | État iced, messages, `update`, composants (dont `worktrees`), raccourcis clavier et orchestration des tâches de fond | Orchestration |
| `src/ui/*` | Vues pures par écran/panneau (`commit_list`, `detail`, `sidebar`, `search`, `changes`, `conflicts`, `projects`, `worktrees`, `stash`, `pr`, `console`, `settings`, `rules`, `merge_bar`, `branch_popup`, `minimap`, `graph_canvas`, `spinner`, `icons`) | Aucune |

## Décisions d'architecture (ADR)

### ADR-001 — Stack minimale (2 crates)
- **Contexte** : application desktop Linux et Windows rapide, légère et prévisible.
- **Décision** : dépendre uniquement d'`iced` 0.14 (`features = ["canvas", "advanced"]`) et de `git2` 0.21 (features par défaut, sans `https`/`ssh`), avec toolchain Rust épinglée dans `rust-toolchain.toml`.
- **Conséquences** : temps de compilation maîtrisé, empreinte mémoire réduite, absence de runtime web ; le formatage de dates, la persistance INI, le parsing CLI et le dessin du logo sont écrits en Rust standard.

### ADR-002 — Virtualisation de la liste de commits
- **Contexte** : rester fluide sur des historiques de 50 000 commits et plus.
- **Décision** : un `scrollable` contenant un espaceur haut, uniquement les lignes visibles (± 12 lignes de marge) et un espaceur bas ; la position est suivie par `on_scroll`. Le graphe est dessiné dans un `canvas` unique superposé à la fenêtre visible.
- **Conséquences** : le coût par frame est proportionnel à la hauteur de la fenêtre, jamais à la taille de l'historique (~0,7 s de chargement pour 50 000 commits en release).

### ADR-003 — Lane 0 réservée à la ligne de `HEAD`
- **Contexte** : garder la branche courante immédiatement repérable visuellement.
- **Décision** : la chaîne des premiers parents de `HEAD` occupe toujours la lane 0 (gauche, couleur primaire du thème). Les commits qui la prolongent au-dessus de `HEAD` (branche la plus récente en avance, upstream à puller) y restent aussi, dans leur propre couleur : rien ne diverge. Les autres branches prennent la première lane libre à partir de 1 (de 2 au-dessus de `HEAD` dans ce cas : la lane 1 y est gardée pour les modifications non commitées) et recyclent les lanes libérées.
- **Conséquences** : graphe compact, stable et lisible ; les courbes de fork et de fusion sont tracées depuis la ligne de l'enfant.
