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

## Branches
- **Suppression au survol** : ✕ en bout de ligne de branche dans la barre latérale (au survol ou sur la ligne surlignée) et touche `Suppr` sur la branche surlignée, qui ouvre seulement la confirmation. Pas de menu contextuel : iced 0.14 n'en fournit pas ; à revoir à partir de 3 actions par branche. Rien sur les étiquettes du graphe ; tags et stashes hors périmètre.
- **Local et distant = deux actions séparées** : ✕ sur une ligne LOCAL supprime la branche locale (`git2`, `src/branch.rs`, annulable) ; ✕ sur une ligne distante lance `git push <remote> --delete` (`src/remote.rs`, non annulable) avec `--force-with-lease=refs/heads/<branche>:<oid vu à la confirmation>` : si la branche a changé sur le serveur, le push est refusé (« faites un Fetch puis recommencez »). Le remote d'une branche distante est résolu au chargement (`branch_remote_name`), jamais déduit du premier segment du nom ; non résolu, le ✕ est désactivé. Pas de case « aussi sur origin ».
- **« Non fusionnée » = commits atteignables depuis aucune autre ref** (branches locales, distantes, tags, HEAD ; stashes exclus comme dans le graphe), comptés sur le graphe chargé (`graph::unique_commits`). Une seule confirmation en ligne, qui annonce ce nombre et le hash de la pointe (« Supprimer quand même » s'il est non nul). `branch::delete` revérifie à l'écriture (pointe inchangée, aucun commit perdu sans accord) et refuse sinon.
- **Restauration depuis la notice** : après une suppression locale, la notice propose « Restaurer » (branche sur la même pointe + réglages `branch.<nom>.remote` / `.merge` d'origine) ; elle n'expire pas et disparaît par ✕, Échap ou l'opération suivante.
- **Branche par défaut non bloquée** : `main` / `master` se suppriment en local comme les autres (la branche extraite reste refusée) ; côté distant, le refus du serveur est expliqué (`remote::explain`).

## Interface, thèmes et réglages
- **15 thèmes en 4 familles** : Classiques (Classique, Clair, Minimal), Haut contraste (Haut contraste, Monokai contrasté, One Dark contrasté, Ayu contrasté), Doux (Sable, Lavande, Ardoise, Nord) et Originaux (Forêt, Gruvbox, Monokai, Créatif), vérifiés sur les contrastes WCAG.
- **Pastille Modifications** : chemins distincts (indexés ∪ non indexés), ambre (`tag`), rouge (`del`) si conflits, masquée à 0, « 99+ » au-delà ; relue au retour du focus (quel que soit l'écran) et après chaque action, une lecture à la fois (les demandes reçues pendant une lecture n'en font qu'une), sans minuterie ni réseau. Texte `primary_text` à 4,5:1 minimum (WCAG AA, testé sur les 15 thèmes) : seul le rouge de Monokai (4,38:1) est éclairci pour la pastille, juste assez (`theme::badge_colors`), sa palette reste intacte. En cas de conflit, le chiffre est précédé d'un « ! » (« !3 », « !99+ ») pour ne pas reposer sur la couleur seule ; la largeur de « !99+ » est réservée. Une lecture en erreur garde le dernier compte lu pour ce dépôt (erreur passagère) ; sans aucune lecture réussie (dépôt bare), pas de pastille ; l'erreur ne s'affiche que dans l'écran Modifications. Raccourci Ctrl+Maj+G (convention VS Code), actif seulement là où le bouton est cliquable (pas sur l'écran Conflits ni derrière une confirmation).
- **Typographie FR** : espace insécable (U+00A0) avant « : », « ; », « ? », « ! » et à l'intérieur de « » ; les anciennes chaînes migrent au fil des tâches.
- **Polices** : `Inter` sous Linux et `Segoe UI` (police système) sous Windows pour la netteté des contrôles 12–13 px ; `JetBrains Mono` partout pour le code, les chemins et les hashs.
- **Préférences persistées** (`src/settings.rs`) : fichier `settings.ini` léger hors du dépôt (`%APPDATA%\Oxtree\settings.ini` sous Windows, `~/.config/oxtree/settings.ini` sous Linux), écrit atomiquement (fichier temporaire + renommage).
- **Réglages** : écran plein dans la fenêtre (comme Projets / PR), ouvert par l'engrenage en haut à droite ou Ctrl+, ; application et enregistrement immédiats, pas de bouton Enregistrer ; multi-fenêtre d'iced écartée (coût `daemon`). Les interrupteurs de l'écran envoient les mêmes messages que leurs équivalents en contexte (une seule valeur). Un échec d'enregistrement s'affiche en bas de l'écran (réglages appliqués pour la session).
- **Réglages par-dessus l'écran courant** : l'ouverture ne ferme pas Modifications, PR ni Projets ; la fermeture (bouton, Échap, engrenage, Ctrl+,) y revient, le bouton de retour porte le nom de la destination (« Retour » sans dépôt) et le graphe retrouve son défilement.
- **Contrôles des Réglages** : choix à deux valeurs (Liste | Arbre, Unifié | Côte à côte, Blocs | Trois colonnes, langue) en contrôle segmenté avec les libellés de l'écran d'origine ; cases à cocher, ligne entière cliquable, seulement pour les vrais oui / non (branche courante, volet des branches, sur origin).
- **Ctrl+, et champs texte** : le raccourci n'agit que si aucun champ n'a pris la touche. Le `text_input` d'iced 0.14 insère tout caractère reçu sans tester Ctrl ; sous Linux (xkb), Ctrl+, donne le texte « , » : dans un champ focalisé, la virgule est saisie et Réglages ne s'ouvre pas (le rendre inconditionnel ouvrirait Réglages ET taperait la virgule). Sous Windows, Ctrl+, ne produit pas de caractère : Réglages s'ouvre aussi depuis un champ.
- **Accès rapides conservés** : thème dans la barre d'état ; la langue quitte la barre d'état (Réglages et écran d'accueil).
- **Barre du haut étroite** : l'engrenage n'est jamais masqué ; à 1060 px en français, les noms du dépôt et de la branche sont raccourcis (8 caractères minimum chacun) plutôt que rognés.
- **Sélecteur de dossier natif** (`src/picker.rs`) : appel COM direct à `IFileOpenDialog` sous Windows et `zenity` / `kdialog` sous Linux, sans crate supplémentaire.

## Plateformes et packaging
- **Windows** : `windows_subsystem = "windows"` en release (pas de console), icône `oxtree.ico` embarquée dans les ressources Win32 de `oxtree.exe` via `build.rs`, installeur Inno Setup 6 (`installer/oxtree.iss`) avec `AppId` fixe pour les mises à jour sur place sans droits administrateur.
- **Linux** : support X11 et Wayland (`platform_specific.application_id = "oxtree"`), rendu GPU (`wgpu`) ou logiciel de secours (`ICED_BACKEND=tiny-skia`). Releases construites sur `ubuntu-22.04` (paquet `.deb`, `AppImage` avec `.DirIcon` et `.zsync`, archive `.tar.gz`).
