//! Git console: a panel where the user types `git …` commands, run in the
//! working tree of the open project, with Tab completion of subcommands,
//! branches, tags, remotes, files and flags.
//!
//! Only `git` runs here: it is not a system shell. A command runs on explicit
//! user action (Enter), through the `git` executable (like `remote.rs`), so
//! the user's credentials and config apply. No terminal is attached: git
//! never waits for input (no pager, no editor, no password prompt).

use std::path::Path;
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use git2::BranchType;
use iced::widget::text_editor;

use crate::cancel::{self, Cancel, Ended, Running};
use crate::changes::{self, ChangeKind, git_cmd};
use crate::i18n;
use crate::repo;

/// See `Console::run_shown`.
pub const RUN_SHOW_AFTER: Duration = Duration::from_millis(500);
/// Lines kept in the output (the oldest go first).
const MAX_LINES: usize = 5000;
/// Lines kept from one command's output.
const MAX_CMD_LINES: usize = 3000;

/// What completion knows of the repository, read in the background.
#[derive(Debug, Clone, Default)]
pub struct Context {
    /// Current branch (`None`: detached HEAD).
    pub current: Option<String>,
    pub branches: Vec<String>,
    /// Remote-tracking branches, `origin/main` (no `origin/HEAD`).
    pub remote_branches: Vec<String>,
    pub tags: Vec<String>,
    pub remotes: Vec<String>,
    /// Files of the index.
    pub tracked: Vec<String>,
    /// Changed files: (path, kind, staged?).
    pub changed: Vec<(String, ChangeKind, bool)>,
}

/// Reads branches, tags, remotes, tracked and changed files of `workdir`.
pub fn read_context(workdir: &Path) -> Result<Context, String> {
    let repo = repo::discover(workdir).map_err(|e| e.to_string())?;
    let err = |e: git2::Error| e.message().to_string();
    let mut ctx = Context {
        current: repo
            .head()
            .ok()
            .filter(|h| h.is_branch())
            .and_then(|h| h.shorthand().ok().map(str::to_string)),
        ..Context::default()
    };
    for (kind, out) in [
        (BranchType::Local, &mut ctx.branches),
        (BranchType::Remote, &mut ctx.remote_branches),
    ] {
        for b in repo.branches(Some(kind)).map_err(err)?.flatten() {
            if let Ok(Some(name)) = b.0.name()
                && !name.ends_with("/HEAD")
            {
                out.push(name.to_string());
            }
        }
    }
    ctx.tags = repo
        .tag_names(None)
        .map_err(err)?
        .iter()
        .filter_map(|n| n.ok().flatten().map(str::to_string))
        .collect();
    ctx.remotes = repo
        .remotes()
        .map_err(err)?
        .iter()
        .filter_map(|n| n.ok().flatten().map(str::to_string))
        .collect();
    if let Ok(index) = repo.index() {
        ctx.tracked = index.iter().map(|e| repo::lossy(&e.path)).collect();
    }
    // Bare repository: no working tree, no changes.
    if let Some(wd) = repo.workdir()
        && let Ok(c) = changes::status(wd)
    {
        ctx.changed
            .extend(c.staged.into_iter().map(|c| (c.path, c.kind, true)));
        ctx.changed
            .extend(c.unstaged.into_iter().map(|c| (c.path, c.kind, false)));
    }
    Ok(ctx)
}

// ---------------------------------------------------------------- completion

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A git subcommand (or `git` itself).
    Command,
    /// A command of the console (`clear`, `help`, `exit`).
    Console,
    Branch,
    RemoteBranch,
    Tag,
    Remote,
    /// A file, with its change if it has one.
    File(Option<ChangeKind>),
    Dir,
    Flag,
    /// A revision such as `HEAD~1`.
    Rev,
}

impl Kind {
    /// Short label of the badge in the completion list.
    pub fn label(self) -> &'static str {
        match self {
            Kind::Command => "cmd",
            Kind::Console => "console",
            Kind::Branch => "branch",
            Kind::RemoteBranch => "remote",
            Kind::Tag => "tag",
            Kind::Remote => "remote",
            Kind::File(Some(k)) => k.letter(),
            Kind::File(None) => "file",
            Kind::Dir => "dir",
            Kind::Flag => "flag",
            Kind::Rev => "rev",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    pub value: String,
    pub kind: Kind,
    pub desc: String,
}

impl Candidate {
    fn new(value: impl Into<String>, kind: Kind, desc: impl Into<String>) -> Self {
        Candidate {
            value: value.into(),
            kind,
            desc: desc.into(),
        }
    }

    /// Inserting it ends the word (a space follows), except a folder or an
    /// option waiting for its value (`--author=`).
    fn ends_word(&self) -> bool {
        self.kind != Kind::Dir && !self.value.ends_with('=')
    }
}

/// Candidates for the word under the cursor (the end of the line).
#[derive(Debug, Clone, PartialEq)]
pub struct Completion {
    /// Byte index where that word starts.
    pub start: usize,
    /// The word as typed.
    pub word: String,
    pub items: Vec<Candidate>,
}

/// Git subcommands offered, with a short description.
const SUBCOMMANDS: [(&str, &str, &str); 24] = [
    ("add", "Stage file contents", "Indexer des fichiers"),
    (
        "blame",
        "Show who changed each line",
        "Auteur de chaque ligne",
    ),
    (
        "branch",
        "List, create or delete branches",
        "Lister, créer ou supprimer des branches",
    ),
    (
        "checkout",
        "Switch branches or restore files",
        "Changer de branche ou restaurer des fichiers",
    ),
    (
        "cherry-pick",
        "Apply existing commits",
        "Appliquer des commits existants",
    ),
    (
        "clean",
        "Remove untracked files",
        "Supprimer les fichiers non suivis",
    ),
    ("commit", "Record changes", "Enregistrer les modifications"),
    (
        "config",
        "Get and set options",
        "Lire et écrire la configuration",
    ),
    ("diff", "Show changes", "Afficher les modifications"),
    (
        "fetch",
        "Download objects and refs",
        "Récupérer objets et références",
    ),
    ("log", "Show commit logs", "Historique des commits"),
    ("merge", "Join histories", "Fusionner des historiques"),
    (
        "mv",
        "Move or rename a file",
        "Déplacer ou renommer un fichier",
    ),
    ("pull", "Fetch and integrate", "Récupérer et intégrer"),
    ("push", "Update remote refs", "Mettre à jour le remote"),
    (
        "rebase",
        "Reapply commits on top of another base",
        "Rejouer des commits sur une autre base",
    ),
    ("remote", "Manage remotes", "Gérer les remotes"),
    ("reset", "Reset HEAD", "Réinitialiser HEAD"),
    (
        "restore",
        "Restore working tree files",
        "Restaurer des fichiers",
    ),
    ("rm", "Remove files", "Supprimer des fichiers"),
    ("show", "Show objects", "Afficher un objet"),
    ("stash", "Stash changes", "Mettre de côté des modifications"),
    (
        "status",
        "Working tree status",
        "État de l'arbre de travail",
    ),
    ("switch", "Switch branches", "Changer de branche"),
];

/// Also known (completed after their full name is typed, not listed).
const MORE_SUBCOMMANDS: [&str; 6] = ["tag", "worktree", "reflog", "describe", "grep", "shortlog"];

fn flags(sub: &str) -> &'static [(&'static str, &'static str, &'static str)] {
    match sub {
        "log" => &[
            ("--oneline", "One line per commit", "Une ligne par commit"),
            ("--graph", "Draw the history graph", "Dessiner le graphe"),
            ("--all", "All refs", "Toutes les références"),
            ("--author=", "Filter by author", "Filtrer par auteur"),
            ("--stat", "Diffstat", "Statistiques"),
            ("-n", "Limit the count", "Limiter le nombre"),
            ("-p", "Show patches", "Afficher les patchs"),
        ],
        "commit" => &[
            ("-m", "Message", "Message"),
            (
                "--amend",
                "Amend the last commit",
                "Modifier le dernier commit",
            ),
            ("--no-edit", "Keep the message", "Garder le message"),
            ("-a", "Stage tracked changes", "Indexer les fichiers suivis"),
        ],
        "branch" => &[
            (
                "-a",
                "Include remote branches",
                "Inclure les branches distantes",
            ),
            (
                "-d",
                "Delete a merged branch",
                "Supprimer une branche fusionnée",
            ),
            ("-D", "Force delete", "Forcer la suppression"),
            ("-m", "Rename", "Renommer"),
            ("-v", "Verbose", "Détaillé"),
        ],
        "checkout" => &[
            ("-b", "Create and switch", "Créer et basculer"),
            (
                "--track",
                "Track the upstream",
                "Suivre la branche distante",
            ),
            ("--", "Paths follow", "Chemins à suivre"),
        ],
        "switch" => &[
            ("-c", "Create and switch", "Créer et basculer"),
            ("--detach", "Detach HEAD", "Détacher HEAD"),
        ],
        "push" => &[
            ("--force-with-lease", "Force, safely", "Forcer, prudemment"),
            ("-u", "Set the upstream", "Définir l'upstream"),
            ("--tags", "Push tags", "Pousser les tags"),
            (
                "--delete",
                "Delete a remote branch",
                "Supprimer une branche distante",
            ),
        ],
        "pull" => &[
            ("--ff-only", "Fast-forward only", "Avance rapide seulement"),
            (
                "--rebase",
                "Rebase instead of merge",
                "Rebase au lieu de fusionner",
            ),
        ],
        "fetch" => &[
            ("--all", "All remotes", "Tous les remotes"),
            (
                "--prune",
                "Remove stale refs",
                "Retirer les références obsolètes",
            ),
            ("--tags", "Fetch tags", "Récupérer les tags"),
        ],
        "merge" => &[
            (
                "--no-ff",
                "Always create a merge commit",
                "Toujours créer un commit de fusion",
            ),
            ("--ff-only", "Fast-forward only", "Avance rapide seulement"),
            ("--squash", "Squash", "Écraser"),
            ("--abort", "Abort the merge", "Annuler la fusion"),
        ],
        "rebase" => &[
            ("--continue", "Continue", "Continuer"),
            ("--abort", "Abort", "Annuler"),
            ("--skip", "Skip this commit", "Sauter ce commit"),
        ],
        "diff" => &[
            ("--staged", "Staged changes", "Modifications indexées"),
            ("--stat", "Diffstat", "Statistiques"),
            (
                "--name-only",
                "File names only",
                "Noms de fichiers seulement",
            ),
        ],
        "reset" => &[
            (
                "--soft",
                "Keep the index and the files",
                "Garder l'index et les fichiers",
            ),
            ("--mixed", "Keep the files", "Garder les fichiers"),
            ("--hard", "Discard everything", "Tout abandonner"),
        ],
        "restore" => &[
            ("--staged", "Unstage", "Désindexer"),
            ("--source=", "From this commit", "Depuis ce commit"),
        ],
        "status" => &[
            ("-s", "Short format", "Format court"),
            ("-b", "Show the branch", "Afficher la branche"),
        ],
        "stash" => &[("-u", "Include untracked files", "Inclure les non suivis")],
        "tag" => &[
            ("-a", "Annotated tag", "Tag annoté"),
            ("-d", "Delete a tag", "Supprimer un tag"),
            ("-l", "List", "Lister"),
        ],
        "clean" => &[
            ("-n", "Dry run", "Simulation"),
            ("-f", "Force", "Forcer"),
            ("-d", "Directories too", "Dossiers aussi"),
        ],
        _ => &[],
    }
}

/// Completes the last word of `line`.
pub fn complete(line: &str, ctx: &Context) -> Completion {
    let start = line.rfind(' ').map_or(0, |i| i + 1);
    let word = &line[start..];
    let prev: Vec<&str> = line[..start].split_whitespace().collect();
    let items = candidates(&prev, word, ctx)
        .into_iter()
        .filter(|c| c.value.starts_with(word))
        .collect();
    Completion {
        start,
        word: word.to_string(),
        items,
    }
}

fn candidates(prev: &[&str], word: &str, ctx: &Context) -> Vec<Candidate> {
    let tr = i18n::tr;
    match prev {
        [] => vec![
            Candidate::new(
                "git",
                Kind::Command,
                tr("run a git command", "lancer une commande git"),
            ),
            Candidate::new(
                "clear",
                Kind::Console,
                tr("clear the output", "effacer la sortie"),
            ),
            Candidate::new("help", Kind::Console, tr("examples", "exemples")),
            Candidate::new(
                "exit",
                Kind::Console,
                tr("close the console", "fermer la console"),
            ),
        ],
        [first, ..] if *first != "git" => Vec::new(),
        [_] => SUBCOMMANDS
            .iter()
            .map(|(v, en, fr)| Candidate::new(*v, Kind::Command, tr(en, fr)))
            .chain(
                MORE_SUBCOMMANDS
                    .iter()
                    .filter(|v| !word.is_empty() && v.starts_with(word))
                    .map(|v| Candidate::new(*v, Kind::Command, "")),
            )
            .collect(),
        [_, sub, args @ ..] => arguments(sub, args, word, ctx),
    }
}

fn arguments(sub: &str, args: &[&str], word: &str, ctx: &Context) -> Vec<Candidate> {
    let tr = i18n::tr;
    if word.starts_with('-') {
        return flags(sub)
            .iter()
            .map(|(v, en, fr)| Candidate::new(*v, Kind::Flag, tr(en, fr)))
            .collect();
    }
    let positional: Vec<&str> = args
        .iter()
        .copied()
        .filter(|a| !a.starts_with('-'))
        .collect();
    let has = |f: &str| args.contains(&f);
    let current = ctx.current.as_deref();
    let local = |skip_current: bool| -> Vec<Candidate> {
        ctx.branches
            .iter()
            .filter(|b| !(skip_current && Some(b.as_str()) == current))
            .map(|b| {
                let desc = if Some(b.as_str()) == current {
                    tr("current branch", "branche courante")
                } else {
                    tr("local branch", "branche locale")
                };
                Candidate::new(b, Kind::Branch, desc)
            })
            .collect()
    };
    let remote = || -> Vec<Candidate> {
        ctx.remote_branches
            .iter()
            .map(|b| {
                Candidate::new(
                    b,
                    Kind::RemoteBranch,
                    tr("remote branch", "branche distante"),
                )
            })
            .collect()
    };
    let tags = || -> Vec<Candidate> {
        ctx.tags
            .iter()
            .map(|t| Candidate::new(t, Kind::Tag, "tag"))
            .collect()
    };
    let remotes = || -> Vec<Candidate> {
        ctx.remotes
            .iter()
            .map(|r| Candidate::new(r, Kind::Remote, "remote"))
            .collect()
    };
    let changed = |staged: Option<bool>| -> Vec<(String, Option<ChangeKind>)> {
        let mut seen = std::collections::HashSet::new();
        ctx.changed
            .iter()
            .filter(|(_, _, s)| staged.is_none_or(|want| *s == want))
            .filter(|(p, _, _)| seen.insert(p.clone()))
            .map(|(p, k, _)| (p.clone(), Some(*k)))
            .collect()
    };
    let tracked = || -> Vec<(String, Option<ChangeKind>)> {
        let kinds: std::collections::HashMap<&str, ChangeKind> = ctx
            .changed
            .iter()
            .map(|(p, k, _)| (p.as_str(), *k))
            .collect();
        ctx.tracked
            .iter()
            .map(|p| (p.clone(), kinds.get(p.as_str()).copied()))
            .collect()
    };
    let refs = |skip_current: bool| -> Vec<Candidate> {
        let mut v = local(skip_current);
        v.extend(remote());
        v.extend(tags());
        v
    };
    if has("--") {
        return paths(word, &tracked());
    }
    match sub {
        "checkout" if has("-b") || has("-B") => Vec::new(),
        "checkout" => refs(false),
        "switch" if has("-c") || has("-C") => Vec::new(),
        "switch" => {
            let mut v = local(true);
            v.extend(remote());
            v
        }
        "branch"
            if args
                .iter()
                .any(|a| matches!(*a, "-d" | "-D" | "-m" | "-M" | "--delete")) =>
        {
            local(true)
        }
        "branch" => Vec::new(),
        "merge" | "rebase" | "cherry-pick" => refs(true),
        "log" | "show" | "shortlog" => refs(false),
        "reset" => {
            let mut v = vec![Candidate::new(
                "HEAD~1",
                Kind::Rev,
                tr("previous commit", "commit précédent"),
            )];
            v.extend(refs(false));
            v
        }
        "diff" => {
            let mut v = refs(false);
            v.extend(paths(word, &changed(None)));
            v
        }
        "add" => paths(word, &changed(Some(false))),
        "restore" if has("--staged") || has("-S") => paths(word, &changed(Some(true))),
        "restore" => paths(word, &changed(Some(false))),
        "rm" | "mv" | "blame" => paths(word, &tracked()),
        "push" | "pull" | "fetch" => match positional.len() {
            0 => remotes(),
            1 => local(false),
            _ => Vec::new(),
        },
        "stash" if positional.is_empty() => [
            ("push", "Stash changes", "Mettre de côté"),
            ("pop", "Apply and drop", "Réappliquer et retirer"),
            ("list", "List stashes", "Lister"),
            ("apply", "Apply", "Réappliquer"),
            ("drop", "Drop", "Supprimer"),
            ("show", "Show", "Afficher"),
        ]
        .iter()
        .map(|(v, en, fr)| Candidate::new(*v, Kind::Command, tr(en, fr)))
        .collect(),
        "tag" if has("-d") => tags(),
        "remote" if positional.is_empty() => {
            ["add", "remove", "rename", "show", "prune", "get-url"]
                .iter()
                .map(|v| Candidate::new(*v, Kind::Command, ""))
                .collect()
        }
        "remote" => remotes(),
        "worktree" if positional.is_empty() => ["list", "add", "remove", "prune"]
            .iter()
            .map(|v| Candidate::new(*v, Kind::Command, ""))
            .collect(),
        _ => Vec::new(),
    }
}

/// Files matching `word`, completed one folder at a time: `src/u` gives
/// `src/ui/`, not every file below it.
fn paths(word: &str, files: &[(String, Option<ChangeKind>)]) -> Vec<Candidate> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for (path, kind) in files {
        let Some(rest) = path.strip_prefix(word) else {
            continue;
        };
        let cand = match rest.find('/') {
            Some(i) => Candidate::new(format!("{word}{}", &rest[..=i]), Kind::Dir, ""),
            None => {
                let desc = match kind {
                    Some(ChangeKind::Modified) => i18n::tr("modified", "modifié"),
                    Some(ChangeKind::Untracked) => i18n::tr("untracked", "non suivi"),
                    Some(ChangeKind::Added) => i18n::tr("added", "ajouté"),
                    Some(ChangeKind::Deleted) => i18n::tr("deleted", "supprimé"),
                    Some(ChangeKind::Renamed) => i18n::tr("renamed", "renommé"),
                    Some(ChangeKind::Conflicted) => i18n::tr("conflict", "conflit"),
                    None => "",
                };
                Candidate::new(path.clone(), Kind::File(*kind), desc)
            }
        };
        if seen.insert(cand.value.clone()) {
            out.push(cand);
        }
    }
    // Folders after the files of the same level, each group sorted.
    out.sort_by(|a, b| {
        (a.kind == Kind::Dir)
            .cmp(&(b.kind == Kind::Dir))
            .then_with(|| a.value.cmp(&b.value))
    });
    out
}

/// Longest prefix shared by every candidate.
pub fn common_prefix(items: &[Candidate]) -> String {
    let Some(first) = items.first() else {
        return String::new();
    };
    let mut len = first.value.len();
    for c in &items[1..] {
        len = first
            .value
            .char_indices()
            .zip(c.value.chars())
            .take_while(|((i, a), b)| *i < len && a == b)
            .last()
            .map_or(0, |((i, a), _)| i + a.len_utf8());
    }
    first.value[..len].to_string()
}

// ------------------------------------------------------------------ commands

/// What a submitted line asks for.
#[derive(Debug, Clone, PartialEq)]
pub enum Parsed {
    Empty,
    Clear,
    Help,
    Exit,
    /// Arguments after `git`.
    Git(Vec<String>),
    /// `git` alone.
    GitAlone,
    /// Not a git command: the first word, and the git command it may have
    /// meant (`status` → `git status`).
    NotGit(String, Option<String>),
    /// Unbalanced quotes.
    Invalid,
}

pub fn parse(line: &str) -> Parsed {
    let Some(words) = split_args(line) else {
        return Parsed::Invalid;
    };
    let Some(first) = words.first() else {
        return Parsed::Empty;
    };
    match first.as_str() {
        "git" if words.len() == 1 => Parsed::GitAlone,
        "git" => Parsed::Git(words[1..].to_vec()),
        "clear" | "cls" => Parsed::Clear,
        "help" => Parsed::Help,
        "exit" => Parsed::Exit,
        w => {
            let known =
                SUBCOMMANDS.iter().any(|(s, _, _)| *s == w) || MORE_SUBCOMMANDS.contains(&w);
            Parsed::NotGit(w.to_string(), known.then(|| format!("git {}", line.trim())))
        }
    }
}

/// Splits a command line into words: spaces separate them, except inside
/// "double" or 'single' quotes. `None`: a quote is left open.
pub fn split_args(line: &str) -> Option<Vec<String>> {
    let mut words = Vec::new();
    let mut cur = String::new();
    let mut in_word = false;
    let mut quote: Option<char> = None;
    for c in line.chars() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), c) => cur.push(c),
            (None, '"' | '\'') => {
                quote = Some(c);
                in_word = true;
            }
            (None, c) if c.is_whitespace() => {
                if in_word {
                    words.push(std::mem::take(&mut cur));
                    in_word = false;
                }
            }
            (None, c) => {
                cur.push(c);
                in_word = true;
            }
        }
    }
    if quote.is_some() {
        return None;
    }
    if in_word {
        words.push(cur);
    }
    Some(words)
}

/// Whether the command may change the repository (refs, index, files): the
/// graph and the changes are read again after it. Read-only commands
/// (`status`, `log`, `branch` alone…) leave them as they are.
pub fn writes(args: &[String]) -> bool {
    let Some(pos) = args.iter().position(|a| !a.starts_with('-')) else {
        return false;
    };
    let sub = args[pos].as_str();
    let rest = &args[pos + 1..];
    let positional: Vec<&str> = rest
        .iter()
        .map(String::as_str)
        .filter(|a| !a.starts_with('-'))
        .collect();
    let flag = |names: &[&str]| rest.iter().any(|a| names.contains(&a.as_str()));
    match sub {
        "status" | "log" | "diff" | "show" | "blame" | "grep" | "shortlog" | "describe"
        | "rev-parse" | "rev-list" | "ls-files" | "ls-tree" | "ls-remote" | "cat-file" | "help"
        | "version" | "whatchanged" | "count-objects" | "show-ref" | "for-each-ref"
        | "name-rev" | "cherry" | "merge-base" | "range-diff" | "check-ignore" | "var" => false,
        "branch" => {
            !positional.is_empty()
                || flag(&[
                    "-d",
                    "-D",
                    "-m",
                    "-M",
                    "-c",
                    "-C",
                    "-u",
                    "--delete",
                    "--move",
                    "--copy",
                    "--set-upstream-to",
                    "--unset-upstream",
                ])
        }
        "tag" => !positional.is_empty() && !flag(&["-l", "--list", "-v", "--verify"]),
        "remote" => !matches!(positional.first(), None | Some(&"show" | &"get-url")),
        "stash" => !matches!(positional.first(), Some(&"list" | &"show")),
        "worktree" => !matches!(positional.first(), None | Some(&"list")),
        "reflog" => matches!(positional.first(), Some(&"expire" | &"delete")),
        "config" => !flag(&["--get", "--get-all", "--get-regexp", "-l", "--list"]),
        _ => true,
    }
}

/// Output of a command.
#[derive(Debug, Clone, PartialEq)]
pub struct Output {
    pub ok: bool,
    pub stdout: String,
    pub stderr: String,
    /// Stopped by the user.
    pub cancelled: bool,
}

/// Runs `git <args>` in `workdir`, with no terminal: no pager, no editor
/// (a commit without `-m` is aborted, a merge keeps its default message), no
/// password prompt (the credential manager may still show its own window).
pub fn run(workdir: &Path, args: &[String], cancel: &Cancel) -> Output {
    let mut cmd = Command::new("git");
    cmd.current_dir(workdir)
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_PAGER", "cat")
        .env("PAGER", "cat")
        .env("GIT_EDITOR", "true")
        .env("GIT_SEQUENCE_EDITOR", "true");
    // Not `git_cmd::command`: git answers in the user's language here.
    git_cmd::clean_env(&mut cmd);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW: no console flashing up.
        cmd.creation_flags(0x0800_0000);
    }
    match cancel::output(cmd, cancel) {
        Ok(Ended::Cancelled) => Output {
            ok: false,
            stdout: String::new(),
            stderr: String::new(),
            cancelled: true,
        },
        Ok(Ended::Done(out)) => Output {
            ok: out.status.success(),
            stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
            cancelled: false,
        },
        Err(e) => Output {
            ok: false,
            stdout: String::new(),
            stderr: format!(
                "{} git: {e}",
                i18n::tr("could not launch", "impossible de lancer")
            ),
            cancelled: false,
        },
    }
}

// -------------------------------------------------------------------- state

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineKind {
    /// The command as typed, after the prompt.
    Prompt,
    Out,
    Err,
    /// The console's own messages.
    Hint,
    /// One of them to notice: a cancelled command.
    Warn,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub text: String,
    pub kind: LineKind,
}

/// Completion offered for the word being typed: its highlighted item shows
/// in grey after the text (Tab takes it), the others in a list above.
#[derive(Debug, Clone, PartialEq)]
pub struct Popup {
    pub items: Vec<Candidate>,
    /// Highlighted item: the one shown in grey.
    pub sel: usize,
    /// Where the completed word starts in the input.
    pub start: usize,
    /// The word as typed.
    pub typed: String,
}

impl Popup {
    pub fn selected(&self) -> Option<&Candidate> {
        self.items.get(self.sel)
    }
}

/// State of the console panel.
#[derive(Debug, Default)]
pub struct Console {
    pub open: bool,
    /// Fills the window between the top bar and the status bar.
    pub full: bool,
    pub input: String,
    pub lines: Vec<Line>,
    pub history: Vec<String>,
    /// Position in the history while browsing it with ↑ / ↓.
    pub hist: Option<usize>,
    pub popup: Option<Popup>,
    /// No completion list while typing: only Tab opens it (setting).
    pub quiet: bool,
    /// Open when the app starts (setting); Ctrl+² opens it meanwhile.
    pub at_launch: bool,
    /// A command is running (the next one waits).
    pub running: Option<String>,
    /// The same command: its clock, and the way to cancel it.
    pub run: Option<Running>,
    pub ctx: Option<Context>,
    /// `repo (branch)`, written before each command in the output.
    pub label: String,
    /// The output as shown: a read-only editor, so it can be selected and
    /// copied. Rebuilt from `lines` by `sync`.
    pub view: text_editor::Content,
    /// Kind of each line of `view`, for its colours.
    pub view_kinds: Arc<Vec<LineKind>>,
    /// Bumped by each rebuild of `view`: the colours are redone.
    pub view_version: u64,
    dirty: bool,
    /// Output text being selected with the mouse (button held).
    pub selecting: bool,
    /// Last cursor position while selecting (window coordinates).
    pub pointer: Option<iced::Point>,
    /// The auto-scroll timer is running.
    pub ticking: bool,
}

/// What a submitted line leads to.
#[derive(Debug, Clone, PartialEq)]
pub enum Submit {
    Nothing,
    Close,
    Run(Vec<String>),
}

impl Console {
    /// The console at start: open only if set so (its welcome lines then).
    pub fn shown(at_launch: bool, quiet: bool) -> Self {
        let open = at_launch;
        let mut c = Console {
            open,
            quiet,
            at_launch,
            ..Console::default()
        };
        if open {
            c.welcome();
        }
        c.sync();
        c
    }

    pub fn welcome(&mut self) {
        if self.lines.is_empty() {
            self.hint(i18n::tr(
                "Git console: runs git commands in this project. Not a system shell: ls, cd, npm… are not available.",
                "Console Git : lance des commandes git dans ce projet. Ce n'est pas un shell système : ls, cd, npm… ne sont pas disponibles.",
            ));
            self.hint(i18n::tr(
                "Tab completes subcommands, branches, tags, remotes, files and options. Type help for examples.",
                "Tab complète sous-commandes, branches, tags, remotes, fichiers et options. Tapez help pour des exemples.",
            ));
        }
    }

    /// Rebuilds the shown output after `lines` changed (once per update,
    /// not per line: a command can print thousands).
    pub fn sync(&mut self) {
        if !self.dirty && self.lines.len() == self.view_kinds.len() {
            return;
        }
        let text = self
            .lines
            .iter()
            .map(|l| l.text.replace('\n', " "))
            .collect::<Vec<_>>()
            .join("\n");
        self.view = text_editor::Content::with_text(&text);
        self.view_kinds = Arc::new(self.lines.iter().map(|l| l.kind).collect());
        self.view_version += 1;
        self.dirty = false;
    }

    pub fn clear(&mut self) {
        self.lines.clear();
        self.dirty = true;
    }

    pub fn push(&mut self, kind: LineKind, text: &str) {
        self.dirty = true;
        self.lines.push(Line {
            text: text.to_string(),
            kind,
        });
        if self.lines.len() > MAX_LINES {
            let extra = self.lines.len() - MAX_LINES;
            self.lines.drain(..extra);
        }
    }

    fn hint(&mut self, text: &str) {
        self.push(LineKind::Hint, text);
    }

    /// Output of a finished command.
    pub fn output(&mut self, out: &Output) {
        let run = self.run.take();
        if out.cancelled {
            let clock = run.map(|r| r.clock()).unwrap_or_default();
            let msg = if i18n::is_fr() {
                format!("Commande annulée après {clock}. Ce que git avait déjà fait est conservé.")
            } else {
                format!("Command cancelled after {clock}. What git had already done is kept.")
            };
            self.push(LineKind::Warn, &msg);
            return;
        }
        let mut shown = 0;
        let mut cut = false;
        for (text, kind) in [
            (&out.stdout, LineKind::Out),
            (
                &out.stderr,
                if out.ok { LineKind::Out } else { LineKind::Err },
            ),
        ] {
            // git rewrites its progress lines with \r: keep the last state.
            for l in text.lines() {
                if shown == MAX_CMD_LINES {
                    cut = true;
                    break;
                }
                let l = l.rsplit('\r').next().unwrap_or(l).trim_end();
                self.push(kind, l);
                shown += 1;
            }
        }
        if cut {
            self.hint(i18n::tr(
                "… output cut: narrow the command (for example log -n 50).",
                "… sortie coupée : affinez la commande (par exemple log -n 50).",
            ));
        }
        if !out.ok && shown == 0 {
            self.push(LineKind::Err, i18n::tr("git failed", "git a échoué"));
        }
    }

    /// The command that runs, once it lasts: its line takes the place of the
    /// prompt, which would flicker for a quick one.
    pub fn run_shown(&self) -> Option<&Running> {
        self.run.as_ref().filter(|r| r.elapsed() >= RUN_SHOW_AFTER)
    }

    /// Takes the input line: console commands act here, git ones are returned
    /// to be run.
    pub fn submit(&mut self) -> Submit {
        self.popup = None;
        self.hist = None;
        let line = std::mem::take(&mut self.input);
        let trimmed = line.trim();
        if trimmed.is_empty() {
            return Submit::Nothing;
        }
        if self.history.last().map(String::as_str) != Some(trimmed) {
            self.history.push(trimmed.to_string());
        }
        let parsed = parse(trimmed);
        if parsed == Parsed::Clear {
            self.clear();
            return Submit::Nothing;
        }
        let shown = if self.label.is_empty() {
            format!("› {trimmed}")
        } else {
            format!("{} › {trimmed}", self.label)
        };
        self.push(LineKind::Prompt, &shown);
        match parsed {
            Parsed::Empty | Parsed::Clear => Submit::Nothing,
            Parsed::Exit => Submit::Close,
            Parsed::Help => {
                for (en, fr) in [
                    (
                        "Examples:  git status · git log --oneline -n 20 · git switch <Tab> · git add <Tab> · git diff --stat",
                        "Exemples :  git status · git log --oneline -n 20 · git switch <Tab> · git add <Tab> · git diff --stat",
                    ),
                    (
                        "No editor and no pager here: give the message with commit -m \"…\".",
                        "Pas d'éditeur ni de pager ici : donnez le message avec commit -m \"…\".",
                    ),
                    (
                        "Console: clear, help, exit · Tab complete · ↑↓ history · Ctrl+L clear · Ctrl+` show / hide",
                        "Console : clear, help, exit · Tab compléter · ↑↓ historique · Ctrl+L effacer · Ctrl+² afficher / masquer",
                    ),
                ] {
                    self.hint(i18n::tr(en, fr));
                }
                Submit::Nothing
            }
            Parsed::GitAlone => {
                self.hint(i18n::tr(
                    "usage: git <command> [<args>] (Tab after \"git \" lists the commands)",
                    "usage : git <commande> [<arguments>] (Tab après « git » liste les commandes)",
                ));
                Submit::Nothing
            }
            Parsed::Invalid => {
                self.push(
                    LineKind::Err,
                    i18n::tr("unclosed quote", "guillemet non fermé"),
                );
                Submit::Nothing
            }
            Parsed::NotGit(word, suggestion) => {
                let msg = if i18n::is_fr() {
                    format!(
                        "« {word} » n'est pas disponible : cette console lance seulement des commandes git."
                    )
                } else {
                    format!("'{word}' is not available: this console only runs git commands.")
                };
                self.push(LineKind::Err, &msg);
                match suggestion {
                    Some(s) => {
                        let msg = if i18n::is_fr() {
                            format!("Vouliez-vous dire : {s}")
                        } else {
                            format!("Did you mean: {s}")
                        };
                        self.hint(&msg);
                    }
                    None => self.hint(i18n::tr(
                        "Use your system terminal for anything else.",
                        "Utilisez le terminal de votre système pour le reste.",
                    )),
                }
                Submit::Nothing
            }
            Parsed::Git(args) => {
                if self.running.is_some() {
                    self.hint(i18n::tr(
                        "A command is still running: wait for it to finish, or cancel it.",
                        "Une commande est encore en cours : attendez sa fin ou annulez-la.",
                    ));
                    return Submit::Nothing;
                }
                self.running = Some(trimmed.to_string());
                self.run = Some(Running::new(trimmed.to_string()));
                Submit::Run(args)
            }
        }
    }

    /// What Tab would add, shown in grey after the input.
    pub fn ghost(&self) -> Option<&str> {
        let p = self.popup.as_ref()?;
        let rest = p.selected()?.value.strip_prefix(p.typed.as_str())?;
        (!rest.is_empty()).then_some(rest)
    }

    /// Offers completion for the word being typed (none for an empty word:
    /// Tab asks for it; none at all when quiet).
    fn suggest(&mut self) {
        self.popup = None;
        if self.quiet {
            return;
        }
        let empty = Context::default();
        let done = complete(&self.input, self.ctx.as_ref().unwrap_or(&empty));
        if done.word.is_empty() || done.items.is_empty() {
            return;
        }
        self.popup = Some(Popup {
            items: done.items,
            sel: 0,
            start: done.start,
            typed: done.word,
        });
    }

    /// Tab: takes the grey suggestion; with none, lists what fits here.
    /// Shift+Tab: the previous item.
    pub fn tab(&mut self, back: bool) {
        if back {
            self.move_sel(-1);
            return;
        }
        if self.input.trim().is_empty() {
            self.input = "git ".to_string();
            self.popup = None;
            return;
        }
        if self.popup.is_some() {
            self.accept();
            return;
        }
        let empty = Context::default();
        let done = complete(&self.input, self.ctx.as_ref().unwrap_or(&empty));
        match done.items.len() {
            0 => {}
            1 => {
                self.input = insert(&self.input, done.start, &done.items[0]);
                self.suggest();
            }
            _ => {
                self.popup = Some(Popup {
                    items: done.items,
                    sel: 0,
                    start: done.start,
                    typed: done.word,
                });
            }
        }
    }

    /// Highlights an item (it becomes the grey suggestion).
    pub fn select(&mut self, sel: usize) {
        if let Some(popup) = &mut self.popup
            && sel < popup.items.len()
        {
            popup.sel = sel;
        }
    }

    /// ↑ / ↓ in the list.
    pub fn move_sel(&mut self, delta: isize) {
        if let Some(popup) = &mut self.popup {
            let n = popup.items.len() as isize;
            popup.sel = (popup.sel as isize + delta).rem_euclid(n) as usize;
        }
    }

    /// The highlighted item goes in the input; a folder offers what it holds.
    pub fn accept(&mut self) -> bool {
        let Some(popup) = self.popup.take() else {
            return false;
        };
        let Some(c) = popup.selected() else {
            return false;
        };
        self.input = insert(&self.input, popup.start, c);
        self.suggest();
        true
    }

    /// Esc: no more suggestion until the next key.
    pub fn close_popup(&mut self) -> bool {
        self.popup.take().is_some()
    }

    /// The input was edited: the suggestion follows what is typed.
    pub fn edit(&mut self, value: String) {
        self.input = value;
        self.hist = None;
        self.suggest();
    }

    /// ↑ (-1) / ↓ (+1) through the commands typed before.
    pub fn browse(&mut self, delta: isize) {
        if self.history.is_empty() {
            return;
        }
        let n = self.history.len();
        let pos = self.hist.unwrap_or(n) as isize + delta;
        if pos < 0 {
            self.hist = Some(0);
        } else if pos as usize >= n {
            self.hist = None;
            self.input.clear();
            return;
        } else {
            self.hist = Some(pos as usize);
        }
        if let Some(i) = self.hist {
            self.input = self.history[i].clone();
        }
        self.popup = None;
    }
}

/// `line` with the word from `start` replaced by the candidate.
fn insert(line: &str, start: usize, c: &Candidate) -> String {
    let space = if c.ends_word() { " " } else { "" };
    format!("{}{}{space}", &line[..start], c.value)
}

/// The first word typed cannot become a command of the console: shown live,
/// before Enter.
pub fn not_git(input: &str) -> bool {
    let input = input.trim_start();
    let Some(word) = input.split_whitespace().next() else {
        return false;
    };
    let complete_word = input.len() > word.len();
    !["git", "clear", "cls", "help", "exit"].iter().any(|k| {
        if complete_word {
            *k == word
        } else {
            k.starts_with(word)
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx() -> Context {
        Context {
            current: Some("main".into()),
            branches: vec![
                "main".into(),
                "feat/diff-minimap".into(),
                "feat/worktree-panel".into(),
                "fix/utf8-paths".into(),
            ],
            remote_branches: vec!["origin/main".into(), "origin/feat/diff-minimap".into()],
            tags: vec!["v0.2.0".into(), "v0.3.0".into()],
            remotes: vec!["origin".into()],
            tracked: vec![
                "Cargo.toml".into(),
                "src/app.rs".into(),
                "src/changes.rs".into(),
                "src/ui/mod.rs".into(),
                "src/ui/sidebar.rs".into(),
            ],
            changed: vec![
                ("src/changes.rs".into(), ChangeKind::Modified, false),
                ("src/ui/console.rs".into(), ChangeKind::Untracked, false),
                ("src/app.rs".into(), ChangeKind::Modified, true),
            ],
        }
    }

    fn values(line: &str) -> Vec<String> {
        complete(line, &ctx())
            .items
            .into_iter()
            .map(|c| c.value)
            .collect()
    }

    #[test]
    fn completes_subcommands_and_refs() {
        assert_eq!(values("git ch"), ["checkout", "cherry-pick"]);
        assert_eq!(
            values("git checkout f"),
            ["feat/diff-minimap", "feat/worktree-panel", "fix/utf8-paths"]
        );
        assert_eq!(
            values("git checkout o"),
            ["origin/main", "origin/feat/diff-minimap"]
        );
        assert_eq!(values("git checkout v"), ["v0.2.0", "v0.3.0"]);
        // The current branch is not offered where it makes no sense.
        assert!(!values("git merge ").contains(&"main".to_string()));
        assert!(!values("git branch -d ").contains(&"main".to_string()));
        assert!(values("git checkout -b ").is_empty());
        assert_eq!(values("git push "), ["origin"]);
        assert!(values("git push origin ").contains(&"main".to_string()));
        assert_eq!(values("git log --on"), ["--oneline"]);
        assert_eq!(values("git st"), ["stash", "status"]);
        assert_eq!(values("cl"), ["clear"]);
        assert!(values("ls ").is_empty());
    }

    #[test]
    fn completes_files_by_folder() {
        // add: unstaged changes only, a folder at a time.
        assert_eq!(values("git add "), ["src/"]);
        assert_eq!(values("git add src/"), ["src/changes.rs", "src/ui/"]);
        assert_eq!(values("git add src/ui/"), ["src/ui/console.rs"]);
        assert_eq!(values("git restore --staged "), ["src/"]);
        assert_eq!(values("git restore --staged src/"), ["src/app.rs"]);
        assert_eq!(values("git rm src/u"), ["src/ui/"]);
        assert_eq!(values("git checkout -- C"), ["Cargo.toml"]);
    }

    #[test]
    fn quiet_waits_for_tab() {
        let mut c = Console {
            ctx: Some(ctx()),
            quiet: true,
            ..Console::default()
        };
        // Nothing offered while typing.
        c.edit("git checkout fe".into());
        assert!(c.popup.is_none());
        assert_eq!(c.ghost(), None);
        // Tab lists what fits, then takes the highlighted one.
        c.tab(false);
        assert_eq!(c.popup.as_ref().map(|p| p.items.len()), Some(2));
        c.tab(false);
        assert_eq!(c.input, "git checkout feat/diff-minimap ");
        assert!(c.popup.is_none());
        // One match: completed at once, nothing offered after.
        c.edit("git add s".into());
        c.tab(false);
        assert_eq!(c.input, "git add src/");
        assert!(c.popup.is_none());
    }

    #[test]
    fn grey_suggestion_and_tab() {
        let mut c = Console {
            ctx: Some(ctx()),
            ..Console::default()
        };
        c.tab(false);
        assert_eq!(c.input, "git ");
        // Typing offers the first match in grey; Tab takes it.
        c.edit("git checkout fe".into());
        assert_eq!(c.ghost(), Some("at/diff-minimap"));
        assert_eq!(c.popup.as_ref().map(|p| p.items.len()), Some(2));
        // ↓ / Shift+Tab choose another one; the input is not changed.
        c.move_sel(1);
        assert_eq!(c.ghost(), Some("at/worktree-panel"));
        c.tab(true);
        assert_eq!(c.ghost(), Some("at/diff-minimap"));
        assert_eq!(c.input, "git checkout fe");
        c.tab(false);
        assert_eq!(c.input, "git checkout feat/diff-minimap ");
        assert!(c.popup.is_none());
        // A folder: what it holds is offered next.
        c.edit("git add s".into());
        assert_eq!(c.ghost(), Some("rc/"));
        c.tab(false);
        assert_eq!(c.input, "git add src/");
        assert_eq!(c.ghost(), Some("changes.rs"));
        // Empty word: nothing in grey, Tab lists what fits.
        c.edit("git push ".into());
        assert_eq!(c.ghost(), None);
        c.tab(false);
        assert_eq!(c.input, "git push origin ");
        // Esc: the suggestion goes, the text stays.
        c.edit("git checkout f".into());
        assert!(c.close_popup());
        assert_eq!(c.input, "git checkout f");
        assert_eq!(c.ghost(), None);
        // A whole word typed: nothing left to add.
        c.edit("git status".into());
        assert_eq!(c.ghost(), None);
    }

    #[test]
    fn parses_lines() {
        assert_eq!(parse("  "), Parsed::Empty);
        assert_eq!(
            parse("git commit -m \"two words\""),
            Parsed::Git(vec!["commit".into(), "-m".into(), "two words".into()])
        );
        assert_eq!(parse("git"), Parsed::GitAlone);
        assert_eq!(
            parse("status -s"),
            Parsed::NotGit("status".into(), Some("git status -s".into()))
        );
        assert_eq!(parse("ls"), Parsed::NotGit("ls".into(), None));
        assert_eq!(parse("git commit -m 'oops"), Parsed::Invalid);
        assert_eq!(split_args("a '' b").unwrap(), ["a", "", "b"]);
    }

    #[test]
    fn knows_which_commands_write() {
        let w = |s: &str| writes(&split_args(s).unwrap());
        for ro in [
            "status",
            "log --oneline",
            "diff --stat",
            "branch",
            "branch -a",
            "tag",
            "stash list",
            "remote -v",
            "config --get user.name",
        ] {
            assert!(!w(ro), "{ro}");
        }
        for rw in [
            "checkout main",
            "switch -c x",
            "add .",
            "commit -m x",
            "branch new",
            "branch -d old",
            "fetch",
            "stash",
            "tag v1",
            "pull",
            "reset --hard",
        ] {
            assert!(w(rw), "{rw}");
        }
    }

    #[test]
    fn live_badge() {
        assert!(!not_git(""));
        assert!(!not_git("g"));
        assert!(!not_git("git st"));
        assert!(!not_git("cle"));
        assert!(not_git("ls"));
        assert!(not_git("gi x"));
        assert!(not_git("status"));
    }

    #[test]
    fn prefix_and_history() {
        let c = |v: &str| Candidate::new(v, Kind::Branch, "");
        assert_eq!(common_prefix(&[c("feat/a"), c("feat/b")]), "feat/");
        assert_eq!(common_prefix(&[c("é1"), c("é2")]), "é");
        let mut con = Console {
            history: vec!["git status".into(), "git log".into()],
            ..Console::default()
        };
        con.browse(-1);
        assert_eq!(con.input, "git log");
        con.browse(-1);
        con.browse(-1);
        assert_eq!(con.input, "git status");
        con.browse(1);
        con.browse(1);
        assert_eq!(con.input, "");
    }

    #[test]
    fn submit_keeps_git_commands_only() {
        let mut con = Console {
            input: "ls -la".into(),
            ..Console::default()
        };
        assert_eq!(con.submit(), Submit::Nothing);
        assert!(con.lines.iter().any(|l| l.kind == LineKind::Err));
        con.input = "git status".into();
        assert_eq!(con.submit(), Submit::Run(vec!["status".into()]));
        // One command at a time.
        con.input = "git log".into();
        assert_eq!(con.submit(), Submit::Nothing);
        con.input = "clear".into();
        con.submit();
        assert!(con.lines.is_empty());
    }
}
