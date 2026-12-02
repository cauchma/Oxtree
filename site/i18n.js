// Complete EN (default) and FR translations for the Oxtree website.

export const TRANSLATIONS = {
  en: {
    'meta.title': 'Oxtree — Native Rust Git Client with History Graph',
    'meta.description':
      'Native Linux & Windows Git desktop client built in Rust with iced and git2. Loads 50k commits in ~0.7s, zero Electron, read-only by default, hunk/line staging, and 15 built-in themes.',
    'skip.main': 'Skip to main content',

    'nav.aria': 'Primary navigation',
    'nav.features': 'Features',
    'nav.views': 'Interface',
    'nav.themes': 'Themes',
    'nav.install': 'Install',
    'nav.shortcuts': 'Shortcuts',
    'nav.github': 'GitHub',
    'nav.github_aria': 'Oxtree on GitHub',
    'nav.lang_aria': 'Language selection',
    'nav.menu_open': 'Open navigation menu',
    'nav.menu_close': 'Close navigation menu',

    'hero.eyebrow': 'Free & Open Source (GPLv3) · Native Rust · Zero Electron',
    'hero.title': 'Your Git history, at native speed.',
    'hero.subtitle':
      'Oxtree is a lightweight desktop Git client built in Rust with iced and git2. Opens 50,000 commits in ~0.7s, stays read-only until you click, and gives you surgical staging and clear diffs.',
    'hero.cta.download': 'Download Oxtree',
    'hero.cta.download_windows': 'Download for Windows (.exe)',
    'hero.cta.download_linux': 'Download for Linux (.AppImage)',
    'hero.cta.all_downloads': 'All formats: Windows .exe / .zip · Linux .deb / .AppImage / .tar.gz',
    'hero.cta.github': 'View on GitHub',
    'hero.meta.perf': '~0.7s for 50k commits',
    'hero.meta.stack': 'Rust · iced 0.14 · git2 0.21',
    'hero.meta.safe': 'No background writes or network',
    'hero.screenshot_alt':
      'Oxtree main commit graph showing colored branch lanes, merge commits, and release tags',
    'hero.zoom_aria': 'Inspect main Oxtree screenshot full size',

    'features.eyebrow': 'Built for daily Git workflows',
    'features.title': 'Fast by architecture. Safe by design.',
    'features.subtitle':
      'Two crates, zero web runtime, and clear boundaries between reading your repository and writing to it.',

    'features.perf.title': 'Native Rust performance',
    'features.perf.desc':
      'Powered by iced 0.14 and embedded libgit2 (git2 0.21) with virtualized rows and GPU-accelerated canvas rendering. Loads 50,000 commits in ~0.7s with zero Electron overhead.',

    'features.safe.title': 'Safe & read-only by default',
    'features.safe.desc':
      'Reading history never touches your working tree or network. Fetch, pull (--ff-only), push, commit, and pull requests run strictly on explicit click using your existing Git credentials and SSH keys.',

    'features.staging.title': 'Surgical partial staging',
    'features.staging.desc':
      'Browse changed files as a flat list or folder tree. Stage or unstage whole files, folders, individual hunks, or cherry-picked lines without ever modifying files on disk. Amend included.',

    'features.diffs.title': 'Unified, side-by-side & 3-way conflicts',
    'features.diffs.desc':
      'Switch instantly between unified and side-by-side diffs with a live minimap. Resolve merge conflicts in focused blocks or a dedicated three-column view with leftover-marker checks.',

    'features.worktrees.title': 'Worktrees & multi-project switcher',
    'features.worktrees.desc':
      'Switch between recent repositories with Ctrl+O. List, open, create, and safely delete linked Git worktrees (with automatic dirty-tree protection) right from the Projects screen.',

    'features.themes.title': '15 built-in themes',
    'features.themes.desc':
      'Four curated groups — Classics, High contrast, Soft, and Originals — with live menu previews. Window geometry, panel widths, and view preferences persist automatically across sessions.',

    'views.eyebrow': 'Real interface, zero mockups',
    'views.title': 'Explore every screen of Oxtree',
    'views.subtitle':
      'Captured natively at 1440×900 directly from Oxtree on Linux using its embedded Inter and JetBrains Mono fonts.',
    'views.tablist_aria': 'Oxtree interface views',
    'views.enlarge': 'Enlarge view',

    'views.tab.graph': 'Commit Graph',
    'views.tab.detail': 'Commit Detail & Diff',
    'views.tab.branches': 'Branches & Tags',
    'views.tab.changes': 'Partial Staging',
    'views.tab.search': 'Search & Filters',

    'views.caption.graph':
      'Clear multi-lane DAG graph with cubic bezier routing, current branch badge, ahead/behind status, tags, and instant virtualized scrolling.',
    'views.alt.graph':
      'Oxtree commit graph view showing colored lanes, branch pills, merge commits, and v0.2.0 and v0.3.0 tags',

    'views.caption.detail':
      'Select any commit to inspect metadata, clickable parents, changed files, one-click hash copy, and an inline diff preview resizable by dragging.',
    'views.alt.detail':
      'Oxtree commit detail side panel showing changed files and an inline syntax diff preview',

    'views.caption.branches':
      'Toggle the Branches & Tags sidebar (Ctrl+B) to filter refs, inspect upstream ahead/behind counts, browse stashes, and highlight any branch lane.',
    'views.alt.branches':
      'Oxtree Branches and Tags sidebar open on the left highlighting a feature branch lane in the graph',

    'views.caption.changes':
      'Stage by file, folder, hunk, or individual checked lines in the Modifications screen — plus commit message editor and amend support.',
    'views.alt.changes':
      'Oxtree Modifications screen showing the folder tree of staged and unstaged files alongside line-level diff staging',

    'views.caption.search':
      'Search instantly across commit messages, authors, and hashes (Ctrl+F), combine path and period filters, or hide non-matching commits.',
    'views.alt.search':
      'Oxtree search and filter bar open above the commit graph with matching commits highlighted',

    'lightbox.close': 'Close preview',
    'lightbox.prev': 'Previous view',
    'lightbox.next': 'Next view',
    'lightbox.hint': 'Use ← / → to switch views · Esc to close',
    'lightbox.counter': '{current} / {total}',

    'themes.eyebrow': 'Live palette switcher',
    'themes.title': '15 handcrafted themes, 4 families',
    'themes.subtitle':
      'Every colour below comes directly from src/theme.rs. Click any theme to preview Oxtree’s graph, pills, and diff surface live.',
    'themes.selector_aria': 'Oxtree theme selector',
    'themes.preview_aria': 'Live Oxtree interface theme preview',
    'themes.active_badge': 'Active theme',
    'themes.announced': 'Theme preview updated to {name}',
    'themes.mock.changes': 'Changes (3)',
    'themes.mock.search': 'Search',
    'themes.mock.col_graph': 'GRAPH',
    'themes.mock.col_desc': 'DESCRIPTION',
    'themes.mock.col_author': 'AUTHOR',
    'themes.mock.col_commit': 'COMMIT',
    'themes.mock.status_only': 'Current branch only',
    'themes.mock.diff_title': 'Inline diff preview · src/engine/parser.rs',

    'install.eyebrow': 'Get started in seconds',
    'install.title': 'Installation & prerequisites',
    'install.subtitle':
      'Download a prebuilt release from GitHub or build natively from source with Rust 1.99.1 (pinned via rust-toolchain.toml).',
    'install.tablist_aria': 'Operating system installation guides',
    'install.tab.windows': 'Windows',
    'install.tab.linux': 'Linux',

    'install.win.installer_title': 'Windows x64 Installer (Inno Setup 6)',
    'install.win.installer_desc':
      'Download the latest oxtree-x.y.z-x64-setup.exe from GitHub Releases (a portable .zip archive is also available). Installs per-user by default without administrator privileges (system-wide install is also offered).',
    'install.win.feature_1': 'Start Menu entry and clean uninstaller',
    'install.win.feature_2': 'Optional “Open in Oxtree” folder right-click menu',
    'install.win.feature_3': 'Optional oxtree CLI command added to your PATH',
    'install.win.download_btn': 'Installer',
    'install.win.portable_btn': 'Portable archive',
    'install.checksums_link': 'Verify downloads with SHA256SUMS.txt on GitHub Releases',
    'install.win.smartscreen_title': 'About Windows SmartScreen',
    'install.win.smartscreen_body':
      'The installer is currently unsigned, so Windows SmartScreen displays “Unknown publisher” on first launch. Click “More info” → “Run anyway” to proceed safely — or verify the build directly from this open-source repository.',
    'install.win.source_title': 'Build from source on Windows',
    'install.win.source_desc':
      'Requires Visual Studio Build Tools (“Desktop development with C++” workload for MSVC + Windows SDK) and rustup (x86_64-pc-windows-msvc).',

    'install.linux.prebuilt_title': 'Prebuilt packages (.deb, AppImage & tar.gz)',
    'install.linux.prebuilt_desc':
      'Install natively on Debian / Ubuntu / Mint with the .deb package (menu icon & CLI included), use the universal AppImage (.zsync updates supported), or grab the standalone .tar.gz binary.',
    'install.linux.deb_btn': 'Debian / Ubuntu',
    'install.linux.download_btn': 'AppImage',
    'install.linux.targz_btn': 'CLI binary',
    'install.linux.debpkg_label': 'Install the .deb (Debian / Ubuntu / Mint)',
    'install.linux.appimage_label': 'Or run the AppImage',
    'install.linux.fuse_tip':
      'AppImage includes .zsync update info (Gear Lever / AppImageUpdate). Without libfuse2 on Ubuntu 22.04+, pass --appimage-extract-and-run, or use the .tar.gz binary.',
    'install.linux.deps_title': 'Build from source on Linux',
    'install.linux.deps_note':
      'Both X11 and Wayland are supported. rustup automatically installs Rust 1.99.1 from rust-toolchain.toml and libgit2 is statically linked.',
    'install.linux.debian_label': 'Debian / Ubuntu',
    'install.linux.fedora_label': 'Fedora',
    'install.linux.build_title': 'Build & run with Cargo',
    'install.linux.build_desc':
      'rustup automatically installs Rust 1.99.1 from rust-toolchain.toml. libgit2 is compiled and statically linked via libgit2-sys.',
    'install.linux.vm_tip':
      'Running on a VM or without a GPU? Force software rendering with ICED_BACKEND=tiny-skia oxtree.',

    'copy.label': 'Copy',
    'copy.copied': 'Copied',
    'copy.aria_debpkg': 'Copy .deb install command',
    'copy.aria_appimage': 'Copy AppImage launch command',
    'copy.aria_debian': 'Copy Debian and Ubuntu install command',
    'copy.aria_fedora': 'Copy Fedora install command',
    'copy.aria_cargo': 'Copy Cargo build and run commands',
    'copy.aria_win_source': 'Copy Windows PowerShell build commands',
    'copy.announced': 'Command copied to clipboard',

    'shortcuts.eyebrow': 'Keyboard-first navigation',
    'shortcuts.title': 'Essential keyboard shortcuts',
    'shortcuts.subtitle':
      'Move through history, diffs, search matches, and projects without leaving the keyboard.',
    'shortcuts.caption': 'Oxtree keyboard shortcuts',
    'shortcuts.col.keys': 'Shortcut',
    'shortcuts.col.action': 'Action',
    'shortcuts.col.context': 'Context',
    'shortcuts.ctx.global': 'Global',
    'shortcuts.ctx.graph': 'Graph',
    'shortcuts.ctx.search': 'Search',
    'shortcuts.ctx.diff': 'Full-screen diff',
    'shortcuts.ctx.changes': 'Changes',

    'shortcuts.row.projects': 'Open Projects & Worktrees switcher',
    'shortcuts.row.sidebar': 'Toggle Branches & Tags sidebar',
    'shortcuts.row.search': 'Open or close Search & Filters bar',
    'shortcuts.row.only_current': 'Toggle “Current branch only” view',
    'shortcuts.row.reload': 'Reload repository and working tree',
    'shortcuts.row.open_diff': 'Open full-screen diff for selected commit',
    'shortcuts.row.nav': 'Move commit selection or switch files in diff',
    'shortcuts.row.page': 'Scroll by page or jump to start / end',
    'shortcuts.row.next_match': 'Jump to next / previous search match',
    'shortcuts.row.commit': 'Submit commit from the Changes screen',
    'shortcuts.row.escape': 'Clear search, close panel, or return to graph',

    'footer.tagline': 'Free & open-source native Rust Git client for Linux and Windows.',
    'footer.repo': 'Repository',
    'footer.releases': 'Releases',
    'footer.issues': 'Issues',
    'footer.license_link': 'GPLv3 License',
    'footer.license_note': 'Free & Open Source under',
    'footer.fonts_prefix': 'Bundled fonts:',
    'footer.fonts_license': 'licensed under SIL OFL 1.1',
  },

  fr: {
    'meta.title': 'Oxtree — Client Git natif en Rust avec historique en graphe',
    'meta.description':
      'Client Git desktop natif Linux & Windows écrit en Rust avec iced et git2. Charge 50 000 commits en ~0,7 s, zéro Electron, lecture seule par défaut, staging par bloc/ligne et 15 thèmes intégrés.',
    'skip.main': 'Aller au contenu principal',

    'nav.aria': 'Navigation principale',
    'nav.features': 'Points forts',
    'nav.views': 'Interface',
    'nav.themes': 'Thèmes',
    'nav.install': 'Installation',
    'nav.shortcuts': 'Raccourcis',
    'nav.github': 'GitHub',
    'nav.github_aria': 'Oxtree sur GitHub',
    'nav.lang_aria': 'Sélection de la langue',
    'nav.menu_open': 'Ouvrir le menu de navigation',
    'nav.menu_close': 'Fermer le menu de navigation',

    'hero.eyebrow': 'Gratuit & open source (GPLv3) · Rust natif · Zéro Electron',
    'hero.title': 'Votre historique Git, à vitesse native.',
    'hero.subtitle':
      'Oxtree est un client Git desktop léger écrit en Rust avec iced et git2. Ouvre 50 000 commits en ~0,7 s, reste en lecture seule tant que vous ne cliquez pas, et offre un staging chirurgical et des diffs limpides.',
    'hero.cta.download': 'Télécharger Oxtree',
    'hero.cta.download_windows': 'Télécharger pour Windows (.exe)',
    'hero.cta.download_linux': 'Télécharger pour Linux (.AppImage)',
    'hero.cta.all_downloads': 'Tous les formats : Windows .exe / .zip · Linux .deb / .AppImage / .tar.gz',
    'hero.cta.github': 'Voir sur GitHub',
    'hero.meta.perf': '~0,7 s pour 50 000 commits',
    'hero.meta.stack': 'Rust · iced 0.14 · git2 0.21',
    'hero.meta.safe': 'Aucune écriture ni réseau en arrière-plan',
    'hero.screenshot_alt':
      'Graphe principal d’Oxtree affichant les pistes colorées, les merges et les tags de version',
    'hero.zoom_aria': 'Agrandir la capture principale d’Oxtree',

    'features.eyebrow': 'Conçu pour le quotidien Git',
    'features.title': 'Rapide par architecture. Sûr par défaut.',
    'features.subtitle':
      'Deux crates, zéro runtime web, et une séparation stricte entre la lecture de votre dépôt et les actions d’écriture.',

    'features.perf.title': 'Performance native Rust',
    'features.perf.desc':
      'Propulsé par iced 0.14 et libgit2 embarqué (git2 0.21) avec liste virtualisée et rendu canvas GPU. Charge 50 000 commits en ~0,7 s sans la lourdeur d’Electron.',

    'features.safe.title': 'Sûr & lecture seule par défaut',
    'features.safe.desc':
      'Explorer l’historique n’écrit jamais sur le disque et ne contacte jamais le réseau. Fetch, pull (--ff-only), push, commit et pull requests s’exécutent uniquement au clic avec vos clés SSH et identifiants Git.',

    'features.staging.title': 'Staging chirurgical',
    'features.staging.desc':
      'Parcourez vos modifications en liste ou en arbre de dossiers. Indexez ou désindexez un fichier, un dossier, un bloc ou quelques lignes cochées sans jamais modifier le fichier sur le disque. Amend inclus.',

    'features.diffs.title': 'Diffs unifiés, côte à côte & conflits 3 colonnes',
    'features.diffs.desc':
      'Basculez instantanément entre diff unifié et côte à côte avec minimap temps réel. Résolvez les conflits de fusion par blocs ou en vue trois colonnes avec détection des marqueurs restants.',

    'features.worktrees.title': 'Worktrees & multi-projets',
    'features.worktrees.desc':
      'Passez d’un dépôt récent à l’autre avec Ctrl+O. Listez, ouvrez, créez et supprimez vos worktrees Git en sécurité (refus automatique si des modifications non commitées subsistent).',

    'features.themes.title': '15 thèmes intégrés',
    'features.themes.desc':
      'Quatre familles soignées — Classiques, Haut contraste, Doux et Originaux — avec aperçu direct dans le menu. Taille de fenêtre, volets et préférences de vue sont conservés entre sessions.',

    'views.eyebrow': 'Vraie interface, zéro maquette truquée',
    'views.title': 'Explorez chaque écran d’Oxtree',
    'views.subtitle':
      'Capturés nativement en 1440×900 directement depuis Oxtree sous Linux avec ses polices embarquées Inter et JetBrains Mono.',
    'views.tablist_aria': 'Vues de l’interface Oxtree',
    'views.enlarge': 'Agrandir la vue',

    'views.tab.graph': 'Graphe principal',
    'views.tab.detail': 'Détail & diff',
    'views.tab.branches': 'Branches & tags',
    'views.tab.changes': 'Staging partiel',
    'views.tab.search': 'Recherche & filtres',

    'views.caption.graph':
      'Graphe DAG multi-pistes lisible avec courbes de Bézier, badge de branche courante, avance/retard sur origin, tags et défilement virtualisé instantané.',
    'views.alt.graph':
      'Vue principale du graphe Oxtree montrant les pistes colorées, badges de branches, merges et tags v0.2.0 et v0.3.0',

    'views.caption.detail':
      'Sélectionnez un commit pour consulter ses métadonnées, parents cliquables, fichiers modifiés, copie du hash en un clic et aperçu diff redimensionnable.',
    'views.alt.detail':
      'Panneau latéral de détail d’un commit Oxtree avec la liste des fichiers modifiés et un aperçu diff intégré',

    'views.caption.branches':
      'Ouvrez la barre latérale Branches & tags (Ctrl+B) pour filtrer vos refs, voir l’avance/retard upstream, parcourir vos stashes et mettre en avant la piste d’une branche.',
    'views.alt.branches':
      'Barre latérale Branches et tags d’Oxtree ouverte à gauche avec mise en avant d’une branche dans le graphe',

    'views.caption.changes':
      'Indexez par fichier, dossier, bloc ou lignes sélectionnées dans l’écran Modifications, avec éditeur de message de commit et option Modifier le dernier commit.',
    'views.alt.changes':
      'Écran Modifications d’Oxtree affichant l’arbre des fichiers indexés et modifiés avec sélection ligne par ligne dans le diff',

    'views.caption.search':
      'Recherchez instantanément par message, auteur ou hash (Ctrl+F), combinez les filtres chemin et période, ou masquez les commits non correspondants.',
    'views.alt.search':
      'Barre de recherche et filtres d’Oxtree ouverte au-dessus du graphe avec les résultats correspondants surlignés',

    'lightbox.close': 'Fermer l’aperçu',
    'lightbox.prev': 'Vue précédente',
    'lightbox.next': 'Vue suivante',
    'lightbox.hint': 'Flèches ← / → pour naviguer · Échap pour fermer',
    'lightbox.counter': '{current} / {total}',

    'themes.eyebrow': 'Prévisualisation en direct',
    'themes.title': '15 thèmes soignés, 4 familles',
    'themes.subtitle':
      'Chaque couleur ci-dessous est extraite directement de src/theme.rs. Cliquez sur un thème pour voir le graphe, les badges et les diffs d’Oxtree changer instantanément.',
    'themes.selector_aria': 'Sélecteur de thème Oxtree',
    'themes.preview_aria': 'Aperçu en direct du thème de l’interface Oxtree',
    'themes.active_badge': 'Thème actif',
    'themes.announced': 'Aperçu mis à jour avec le thème {name}',
    'themes.mock.changes': 'Modifications (3)',
    'themes.mock.search': 'Rechercher',
    'themes.mock.col_graph': 'GRAPHE',
    'themes.mock.col_desc': 'DESCRIPTION',
    'themes.mock.col_author': 'AUTEUR',
    'themes.mock.col_commit': 'COMMIT',
    'themes.mock.status_only': 'Branche courante seule',
    'themes.mock.diff_title': 'Aperçu diff · src/engine/parser.rs',

    'install.eyebrow': 'Prêt en quelques secondes',
    'install.title': 'Installation & prérequis',
    'install.subtitle':
      'Téléchargez une release précompilée sur GitHub ou compilez nativement depuis les sources avec Rust 1.99.1 (épinglé dans rust-toolchain.toml).',
    'install.tablist_aria': 'Guides d’installation par système',
    'install.tab.windows': 'Windows',
    'install.tab.linux': 'Linux',

    'install.win.installer_title': 'Installeur Windows x64 (Inno Setup 6)',
    'install.win.installer_desc':
      'Téléchargez le dernier oxtree-x.y.z-x64-setup.exe depuis GitHub Releases (une archive .zip portable est aussi proposée). S’installe par défaut pour l’utilisateur courant, sans droits administrateur (« pour tous » reste proposé).',
    'install.win.feature_1': 'Entrée dans le menu Démarrer et désinstalleur propre',
    'install.win.feature_2': 'Option « Ouvrir dans Oxtree » au clic droit sur un dossier',
    'install.win.feature_3': 'Option commande oxtree ajoutée au PATH',
    'install.win.download_btn': 'Installeur',
    'install.win.portable_btn': 'Archive portable',
    'install.checksums_link': 'Vérifier les fichiers via SHA256SUMS.txt sur GitHub Releases',
    'install.win.smartscreen_title': 'À propos de Windows SmartScreen',
    'install.win.smartscreen_body':
      'L’installeur n’est pas encore signé : au premier lancement, Windows SmartScreen affiche « éditeur inconnu ». Cliquez sur « Informations complémentaires » → « Exécuter quand même » pour poursuivre sereinement — ou compilez directement depuis ce dépôt open-source.',
    'install.win.source_title': 'Compiler depuis les sources sous Windows',
    'install.win.source_desc':
      'Requiert Visual Studio Build Tools (charge « Développement Desktop en C++ » : MSVC + SDK Windows) et rustup (x86_64-pc-windows-msvc).',

    'install.linux.prebuilt_title': 'Paquets précompilés (.deb, AppImage & tar.gz)',
    'install.linux.prebuilt_desc':
      'Installez nativement sur Debian / Ubuntu / Mint via le paquet .deb (icône menu & commande oxtree incluses), utilisez l’AppImage universelle (MAJ .zsync prises en charge) ou récupérez le binaire .tar.gz.',
    'install.linux.deb_btn': 'Debian / Ubuntu',
    'install.linux.download_btn': 'AppImage',
    'install.linux.targz_btn': 'Binaire CLI',
    'install.linux.debpkg_label': 'Installer le .deb (Debian / Ubuntu / Mint)',
    'install.linux.appimage_label': 'Ou lancer l’AppImage',
    'install.linux.fuse_tip':
      'L’AppImage inclut les infos de mise à jour .zsync (Gear Lever / AppImageUpdate). Sans libfuse2 sur Ubuntu 22.04+, ajoutez --appimage-extract-and-run, ou utilisez le binaire .tar.gz.',
    'install.linux.deps_title': 'Compiler depuis les sources sous Linux',
    'install.linux.deps_note':
      'X11 et Wayland sont pris en charge. rustup installe automatiquement Rust 1.99.1 via rust-toolchain.toml et libgit2 est embarquée.',
    'install.linux.debian_label': 'Debian / Ubuntu',
    'install.linux.fedora_label': 'Fedora',
    'install.linux.build_title': 'Compiler et lancer avec Cargo',
    'install.linux.build_desc':
      'rustup installe automatiquement Rust 1.99.1 via rust-toolchain.toml. libgit2 est compilée et embarquée par libgit2-sys.',
    'install.linux.vm_tip':
      'Machine sans GPU ou en VM ? Forcez le rendu logiciel avec ICED_BACKEND=tiny-skia oxtree.',

    'copy.label': 'Copier',
    'copy.copied': 'Copié',
    'copy.aria_debpkg': 'Copier la commande d’installation du .deb',
    'copy.aria_appimage': 'Copier la commande de lancement de l’AppImage',
    'copy.aria_debian': 'Copier la commande d’installation Debian et Ubuntu',
    'copy.aria_fedora': 'Copier la commande d’installation Fedora',
    'copy.aria_cargo': 'Copier les commandes de compilation et lancement Cargo',
    'copy.aria_win_source': 'Copier les commandes PowerShell de compilation Windows',
    'copy.announced': 'Commande copiée dans le presse-papiers',

    'shortcuts.eyebrow': 'Navigation pensée pour le clavier',
    'shortcuts.title': 'Raccourcis clavier essentiels',
    'shortcuts.subtitle':
      'Naviguez dans l’historique, les diffs, les résultats de recherche et vos projets sans quitter le clavier.',
    'shortcuts.caption': 'Raccourcis clavier d’Oxtree',
    'shortcuts.col.keys': 'Raccourci',
    'shortcuts.col.action': 'Action',
    'shortcuts.col.context': 'Contexte',
    'shortcuts.ctx.global': 'Global',
    'shortcuts.ctx.graph': 'Graphe',
    'shortcuts.ctx.search': 'Recherche',
    'shortcuts.ctx.diff': 'Diff plein écran',
    'shortcuts.ctx.changes': 'Modifications',

    'shortcuts.row.projects': 'Ouvrir l’écran Projets & Worktrees',
    'shortcuts.row.sidebar': 'Afficher / masquer la barre latérale Branches & tags',
    'shortcuts.row.search': 'Ouvrir ou fermer la barre Recherche & filtres',
    'shortcuts.row.only_current': 'Basculer le mode « Branche courante seule »',
    'shortcuts.row.reload': 'Recharger le dépôt et l’état des fichiers',
    'shortcuts.row.open_diff': 'Ouvrir le diff plein écran du commit sélectionné',
    'shortcuts.row.nav': 'Déplacer la sélection ou changer de fichier dans le diff',
    'shortcuts.row.page': 'Défiler d’une page ou sauter au début / à la fin',
    'shortcuts.row.next_match': 'Aller au résultat de recherche suivant / précédent',
    'shortcuts.row.commit': 'Valider le commit depuis l’écran Modifications',
    'shortcuts.row.escape': 'Effacer la recherche, fermer le panneau ou revenir au graphe',

    'footer.tagline': 'Client Git natif en Rust, gratuit et open source pour Linux et Windows.',
    'footer.repo': 'Dépôt',
    'footer.releases': 'Releases',
    'footer.issues': 'Issues',
    'footer.license_link': 'Licence GPLv3',
    'footer.license_note': 'Gratuit & open source sous',
    'footer.fonts_prefix': 'Polices embarquées :',
    'footer.fonts_license': 'sous licence SIL OFL 1.1',
  },
};
