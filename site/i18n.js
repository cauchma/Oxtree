// Complete EN (default) and FR translations for the Oxtree website.

export const TRANSLATIONS = {
  en: {
    'meta.title': 'Oxtree — Native Rust Git Client with History Graph',
    'meta.description':
      'Native Linux & Windows Git desktop client built in Rust with iced and git2. Loads 50k commits in ~0.7s, zero Electron, read-only by default, full branch, stash & merge workflow, partial staging, integrated Git console, commit rules, and 19 built-in themes.',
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

    'hero.eyebrow': 'v0.3.2 · Free & Open Source (GPLv3) · Native Rust · Zero Electron',
    'hero.title': 'Your Git history, at native speed.',
    'hero.subtitle':
      'Oxtree is a lightweight desktop Git client built in Rust with iced and git2. Opens 50,000 commits in ~0.7s, stays read-only until you click, and gives you branch & merge previews, full stash management, surgical staging, and an integrated Git console.',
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
      'Reading history never touches your working tree or network. Fetch, pull (--ff-only), push, commit (with native Git hooks & GPG signing), and pull requests run strictly on explicit click.',

    'features.branches.title': 'Branches & read-only merge preview',
    'features.branches.desc':
      'Switch, create, or delete local and remote branches (with confirmation and local restore). Jump fast with the keyboard branch selector (Ctrl+Shift+B) and preview merges in memory before writing (Ctrl+Shift+M).',

    'features.staging.title': 'Surgical staging & WIP row',
    'features.staging.desc':
      'Inspect uncommitted changes directly at the top of the graph with inline file diffs. Stage whole files, folders, hunks, or cherry-picked lines without touching disk — commit, amend, or stash right from the same screen.',

    'features.stash.title': 'Full stash management',
    'features.stash.desc':
      'Stash chosen files, untracked files, or staged changes (Ctrl+Shift+S) with the exact git command shown. Inspect stash diffs, Pop/Apply with --index, branch from a stash, Drop with instant restore, or use “Stash and switch”.',

    'features.console.title': 'Integrated Git console',
    'features.console.desc':
      'Run git commands directly inside Oxtree (Ctrl+`) docked or full-screen, with Tab completion for subcommands, branches, tags, remotes, files, and options, ↑ / ↓ history, and live graph refresh after writes. Git only — not a system shell.',

    'features.rules.title': 'Team commit message rules',
    'features.rules.desc':
      'Standardize messages with a versioned .oxtree/commit-rules file: Conventional Commits, Tab type completion, ticket refs pre-filled from branch names, and a built-in rules editor that preserves comments.',

    'features.diffs.title': 'Diffs, 3-way conflicts & editor',
    'features.diffs.desc':
      'Switch instantly between unified and side-by-side diffs with a live minimap. Resolve merge conflicts by blocks or in three columns, and open any file in your code editor directly at the target line or conflict marker.',

    'features.worktrees.title': 'Worktrees, projects & git init',
    'features.worktrees.desc':
      'Switch between recent repositories with Ctrl+O, list, create, and safely delete linked Git worktrees (with automatic dirty-tree protection), or initialize a non-Git folder with one-click git init.',

    'views.eyebrow': 'Real interface, zero mockups',
    'views.title': 'Explore every screen of Oxtree',
    'views.subtitle':
      'Captured natively at 1440×900 directly from Oxtree using its embedded Inter and JetBrains Mono fonts.',
    'views.tablist_aria': 'Oxtree interface views',
    'views.enlarge': 'Enlarge view',

    'views.tab.graph': 'Commit Graph',
    'views.tab.detail': 'Commit Detail & Diff',
    'views.tab.branches': 'Branches, Tags & Stashes',
    'views.tab.changes': 'Partial Staging',
    'views.tab.search': 'Search & Filters',
    'views.tab.console': 'Git Console',

    'views.caption.graph':
      'Multi-lane DAG graph with cubic bezier routing, an Uncommitted changes row at the top with live diff preview, branch selector, Merge… button, Changes count badge, Git console toggle, and instant virtualized scrolling.',
    'views.alt.graph':
      'Oxtree commit graph view showing the Uncommitted changes row, colored lanes, branch pills, merge commits, and v0.2.0 and v0.3.2 tags',

    'views.caption.detail':
      'Select any commit to inspect metadata, clickable parents, create a branch right from that commit, copy the hash, open files in your editor, and browse a resizable inline diff preview.',
    'views.alt.detail':
      'Oxtree commit detail side panel showing changed files, Create branch here action, and an inline diff preview',

    'views.caption.branches':
      'Toggle the Branches & Tags sidebar (Ctrl+B) to filter refs, manage stashes (create, inspect, Pop, Apply, Branch, Drop with restore, Clear), switch, merge, or delete branches, inspect ahead/behind counts, and highlight any lane.',
    'views.alt.branches':
      'Oxtree Branches, Tags, and Stashes sidebar open on the left with Switch, Merge, and Stash controls highlighting a feature branch lane',

    'views.caption.changes':
      'Commit or stash right from the top with repository commit-rules checks and Tab completion, flat list or folder tree, and surgical staging by file, folder, hunk, or individual checked lines.',
    'views.alt.changes':
      'Oxtree Changes screen showing the commit and stash controls above the folder tree and line-level diff staging',

    'views.caption.search':
      'Search instantly across commit messages, authors, and hashes (Ctrl+F), combine author, path, and period filters, or hide non-matching commits and jump with F3 / Shift+F3.',
    'views.alt.search':
      'Oxtree search and filter bar open above the commit graph with matching commits highlighted',

    'views.caption.console':
      'Open the Git console (Ctrl+`) docked or full-screen to run git commands with inline and popup Tab completion (subcommands, branches, tags, remotes, files, options), ↑ / ↓ history, and automatic refresh of the graph after write commands.',
    'views.alt.console':
      'Oxtree integrated Git console docked below the commit graph with live Tab completion suggestions for branches',

    'lightbox.close': 'Close preview',
    'lightbox.prev': 'Previous view',
    'lightbox.next': 'Next view',
    'lightbox.counter': '{current} / {total}',

    'themes.eyebrow': 'Live palette switcher',
    'themes.title': '19 handcrafted themes, 4 families',
    'themes.subtitle':
      'Every colour below comes directly from src/theme.rs. Click any theme to preview Oxtree’s graph, pills, and diff surface live.',
    'themes.selector_aria': 'Oxtree theme selector',
    'themes.preview_aria': 'Live Oxtree interface theme preview',
    'themes.active_badge': 'Active theme',
    'themes.announced': 'Theme preview updated to {name}',
    'themes.mock.changes': 'Changes',
    'themes.mock.merge': 'Merge…',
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
      'Download the latest oxtree-x64-setup.exe (v0.3.2) from GitHub Releases (a portable .zip archive is also available). Installs per-user by default without administrator privileges (system-wide install is also offered).',
    'install.win.feature_1': 'Start Menu entry and clean uninstaller',
    'install.win.feature_2': 'Optional “Open in Oxtree” folder right-click menu',
    'install.win.feature_3': 'Optional oxtree CLI command added to your PATH',
    'install.win.download_btn': 'Installer',
    'install.win.portable_btn': 'Portable archive',
    'install.checksums_link': 'Verify downloads with SHA256SUMS.txt',
    'install.release_notes': 'Release notes (v0.3.2)',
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
    'shortcuts.ctx.branches': 'Branches',
    'shortcuts.ctx.search': 'Search',
    'shortcuts.ctx.changes': 'Changes',
    'shortcuts.ctx.console': 'Console',

    'shortcuts.row.projects': 'Open Projects & Worktrees switcher',
    'shortcuts.row.sidebar': 'Toggle Branches & Tags sidebar',
    'shortcuts.row.branch_popup': 'Open keyboard branch selector (filter, switch, create)',
    'shortcuts.row.branch_new': 'Create a branch from the selected commit',
    'shortcuts.row.merge': 'Open or close the Merge bar with live preview',
    'shortcuts.row.changes': 'Open or close the Changes & Staging screen',
    'shortcuts.row.stash': 'Open the Stash changes form',
    'shortcuts.row.console': 'Toggle integrated Git console (Ctrl+² on AZERTY)',
    'shortcuts.row.search': 'Open or close Search & Filters bar',
    'shortcuts.row.only_current': 'Toggle “Current branch only” view',
    'shortcuts.row.settings': 'Open or close Settings',
    'shortcuts.row.reload': 'Reload repository and working tree',
    'shortcuts.row.open_diff': 'Open full-screen diff (or Changes from Uncommitted row)',
    'shortcuts.row.nav': 'Move through the last clicked list (commits, branches, files, themes)',
    'shortcuts.row.page': 'Scroll by page or jump to start / end',
    'shortcuts.row.delete_branch': 'Delete selected branch (with confirmation)',
    'shortcuts.row.next_match': 'Jump to next / previous search match',
    'shortcuts.row.tab_complete': 'Auto-complete Conventional Commit type',
    'shortcuts.row.commit': 'Submit commit from the Changes screen',
    'shortcuts.row.console_keys': 'Complete git commands/refs/files, browse history, or clear output',
    'shortcuts.row.escape': 'Clear search, revert theme preview, close panel, or return to graph',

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
      'Client Git desktop natif Linux & Windows écrit en Rust avec iced et git2. Charge 50 000 commits en ~0,7 s, zéro Electron, lecture seule par défaut, gestion complète des branches, stashes et merges, staging par bloc/ligne, console Git intégrée, règles de commit et 19 thèmes intégrés.',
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

    'hero.eyebrow': 'v0.3.2 · Gratuit & open source (GPLv3) · Rust natif · Zéro Electron',
    'hero.title': 'Votre historique Git, à vitesse native.',
    'hero.subtitle':
      'Oxtree est un client Git desktop léger écrit en Rust avec iced et git2. Ouvre 50 000 commits en ~0,7 s, reste en lecture seule tant que vous ne cliquez pas, et offre gestion des branches, stashes complets, aperçu de merge, staging chirurgical et console Git intégrée.',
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
      'Explorer l’historique n’écrit jamais sur le disque et ne contacte jamais le réseau. Fetch, pull (--ff-only), push, commit (via git commit : hooks & signature GPG pris en charge) et pull requests s’exécutent uniquement au clic.',

    'features.branches.title': 'Branches & aperçu de merge en mémoire',
    'features.branches.desc':
      'Switchez, créez ou supprimez vos branches locales et distantes (avec confirmation et restauration locale). Sélecteur clavier rapide (Ctrl+Maj+B) et aperçu du merge en lecture seule avant d’écrire (Ctrl+Maj+M).',

    'features.staging.title': 'Staging chirurgical & ligne WIP',
    'features.staging.desc':
      'Consultez les modifications non commitées en tête du graphe avec aperçu diff direct. Stagez par fichier, dossier, bloc ou lignes cochées sans jamais modifier le disque — commitez, amendez ou stashez depuis le même écran.',

    'features.stash.title': 'Gestion complète des stashes',
    'features.stash.desc':
      'Stashez les fichiers choisis, les fichiers non suivis ou l’index (Ctrl+Maj+S) avec la commande git exacte affichée. Inspectez le diff d’un stash, Pop/Apply avec --index, branche depuis un stash, suppression restaurable et « Stasher et switcher ».',

    'features.console.title': 'Console Git intégrée',
    'features.console.desc':
      'Exécutez vos commandes git dans Oxtree (Ctrl+`) en panneau ou plein écran, avec complétion Tab (sous-commandes, branches, tags, remotes, fichiers, options), historique ↑ / ↓ et rafraîchissement automatique du graphe. Uniquement git, pas un shell système.',

    'features.rules.title': 'Règles de message de commit',
    'features.rules.desc':
      'Normalisez les commits d’équipe via .oxtree/commit-rules : Conventional Commits, complétion du type avec Tab, référence de ticket pré-remplie depuis la branche et éditeur intégré qui préserve vos commentaires.',

    'features.diffs.title': 'Diffs, conflits 3 colonnes & éditeur',
    'features.diffs.desc':
      'Basculez entre diff unifié et côte à côte avec minimap temps réel. Résolvez les conflits par blocs ou sur trois colonnes, et ouvrez n’importe quel fichier dans votre éditeur directement à la ligne ou au marqueur.',

    'features.worktrees.title': 'Worktrees, projets & git init',
    'features.worktrees.desc':
      'Passez d’un dépôt récent à l’autre avec Ctrl+O, listez, créez et supprimez vos worktrees Git en sécurité (refus automatique si des modifications subsistent), ou initialisez un dossier via git init en un clic.',

    'views.eyebrow': 'Vraie interface, zéro maquette truquée',
    'views.title': 'Explorez chaque écran d’Oxtree',
    'views.subtitle':
      'Capturés nativement en 1440×900 directement depuis Oxtree avec ses polices embarquées Inter et JetBrains Mono.',
    'views.tablist_aria': 'Vues de l’interface Oxtree',
    'views.enlarge': 'Agrandir la vue',

    'views.tab.graph': 'Graphe principal',
    'views.tab.detail': 'Détail & diff',
    'views.tab.branches': 'Branches, tags & stashes',
    'views.tab.changes': 'Staging partiel',
    'views.tab.search': 'Recherche & filtres',
    'views.tab.console': 'Console Git',

    'views.caption.graph':
      'Graphe DAG multi-pistes avec courbes de Bézier, ligne « Modifications non commitées » en tête avec aperçu diff, sélecteur de branche, bouton Merge…, pastille de compteur, bouton Console Git et défilement virtualisé.',
    'views.alt.graph':
      'Vue principale du graphe Oxtree montrant la ligne des modifications non commitées, les pistes colorées, badges de branches, merges et tags v0.2.0 et v0.3.2',

    'views.caption.detail':
      'Sélectionnez un commit pour consulter ses métadonnées, parents cliquables, créer une branche sur ce commit, copier le hash, ouvrir un fichier dans votre éditeur et lire l’aperçu diff redimensionnable.',
    'views.alt.detail':
      'Panneau latéral de détail d’un commit Oxtree avec les fichiers modifiés, le bouton Créer une branche ici et l’aperçu diff intégré',

    'views.caption.branches':
      'Ouvrez la barre latérale Branches & tags (Ctrl+B) pour filtrer vos refs, gérer vos stashes (créer, inspecter, Pop, Apply, branche, suppression restaurable, vider), switcher, merger ou supprimer vos branches et mettre en avant une piste.',
    'views.alt.branches':
      'Barre latérale Branches, tags et stashes d’Oxtree ouverte à gauche avec les actions Switch, Merge et la liste des stashes sur une branche mise en avant',

    'views.caption.changes':
      'Commitez ou stashez directement en haut avec vérification des règles du dépôt et complétion Tab, vue liste ou arbre de dossiers, et staging chirurgical par fichier, dossier, bloc ou lignes sélectionnées.',
    'views.alt.changes':
      'Écran Modifications d’Oxtree affichant les boutons Stash et Commit avec les règles du dépôt au-dessus de l’arbre des fichiers et du staging ligne par ligne',

    'views.caption.search':
      'Recherchez instantanément par message, auteur ou hash (Ctrl+F), combinez les filtres auteur, chemin et période, ou masquez les commits non correspondants et naviguez avec F3 / Maj+F3.',
    'views.alt.search':
      'Barre de recherche et filtres d’Oxtree ouverte au-dessus du graphe avec les résultats correspondants surlignés',

    'views.caption.console':
      'Ouvrez la console Git (Ctrl+` ou Ctrl+²) en panneau ou plein écran pour taper vos commandes git avec complétion Tab en ligne et par liste (sous-commandes, branches, tags, remotes, fichiers, options), historique ↑ / ↓ et rafraîchissement automatique du graphe.',
    'views.alt.console':
      'Console Git intégrée d’Oxtree ancrée sous le graphe des commits avec suggestions de complétion Tab en direct sur les branches',

    'lightbox.close': 'Fermer l’aperçu',
    'lightbox.prev': 'Vue précédente',
    'lightbox.next': 'Vue suivante',
    'lightbox.counter': '{current} / {total}',

    'themes.eyebrow': 'Prévisualisation en direct',
    'themes.title': '19 thèmes soignés, 4 familles',
    'themes.subtitle':
      'Chaque couleur ci-dessous est extraite directement de src/theme.rs. Cliquez sur un thème pour voir le graphe, les badges et les diffs d’Oxtree changer instantanément.',
    'themes.selector_aria': 'Sélecteur de thème Oxtree',
    'themes.preview_aria': 'Aperçu en direct du thème de l’interface Oxtree',
    'themes.active_badge': 'Thème actif',
    'themes.announced': 'Aperçu mis à jour avec le thème {name}',
    'themes.mock.changes': 'Modifications',
    'themes.mock.merge': 'Merge…',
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
      'Téléchargez oxtree-x64-setup.exe (v0.3.2) depuis GitHub Releases (une archive .zip portable est aussi proposée). S’installe par défaut pour l’utilisateur courant, sans droits administrateur (« pour tous » reste proposé).',
    'install.win.feature_1': 'Entrée dans le menu Démarrer et désinstalleur propre',
    'install.win.feature_2': 'Option « Ouvrir dans Oxtree » au clic droit sur un dossier',
    'install.win.feature_3': 'Option commande oxtree ajoutée au PATH',
    'install.win.download_btn': 'Installeur',
    'install.win.portable_btn': 'Archive portable',
    'install.checksums_link': 'Vérifier les fichiers via SHA256SUMS.txt',
    'install.release_notes': 'Notes de version (v0.3.2)',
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
    'shortcuts.ctx.branches': 'Branches',
    'shortcuts.ctx.search': 'Recherche',
    'shortcuts.ctx.changes': 'Modifications',
    'shortcuts.ctx.console': 'Console',

    'shortcuts.row.projects': 'Ouvrir l’écran Projets & Worktrees',
    'shortcuts.row.sidebar': 'Afficher / masquer la barre latérale Branches & tags',
    'shortcuts.row.branch_popup': 'Ouvrir le sélecteur de branche au clavier (filtrer, switcher, créer)',
    'shortcuts.row.branch_new': 'Créer une branche depuis le commit sélectionné',
    'shortcuts.row.merge': 'Ouvrir ou fermer la barre de merge avec aperçu en direct',
    'shortcuts.row.changes': 'Ouvrir ou fermer l’écran Modifications & staging',
    'shortcuts.row.stash': 'Ouvrir le formulaire de stash des modifications',
    'shortcuts.row.console': 'Ouvrir ou fermer la console Git intégrée (Ctrl+² sur AZERTY)',
    'shortcuts.row.search': 'Ouvrir ou fermer la barre Recherche & filtres',
    'shortcuts.row.only_current': 'Basculer le mode « Branche courante seule »',
    'shortcuts.row.settings': 'Ouvrir ou fermer les Réglages',
    'shortcuts.row.reload': 'Recharger le dépôt et l’état des fichiers',
    'shortcuts.row.open_diff': 'Ouvrir le diff plein écran (ou Modifications depuis la ligne WIP)',
    'shortcuts.row.nav': 'Parcourir la dernière liste cliquée (commits, branches, fichiers, thèmes)',
    'shortcuts.row.page': 'Défiler d’une page ou sauter au début / à la fin',
    'shortcuts.row.delete_branch': 'Supprimer la branche sélectionnée (avec confirmation)',
    'shortcuts.row.next_match': 'Aller au résultat de recherche suivant / précédent',
    'shortcuts.row.tab_complete': 'Compléter le type Conventional Commits',
    'shortcuts.row.commit': 'Valider le commit depuis l’écran Modifications',
    'shortcuts.row.console_keys': 'Compléter les commandes/refs/fichiers git, parcourir l’historique ou vider la sortie',
    'shortcuts.row.escape': 'Effacer la recherche, annuler l’aperçu de thème, fermer le panneau ou revenir au graphe',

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
