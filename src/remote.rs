//! Fetch / pull / push, on explicit user action (with `merge.rs`, the only
//! code that changes the repository or uses the network).
//!
//! Implemented with the `git` executable rather than `git2`: libgit2 is built
//! without `https`/`ssh` (no extra dependency), and `git` reuses the user's
//! credentials, SSH agent and config.

use std::path::Path;
use std::process::Command;

use crate::i18n;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemoteOp {
    Fetch,
    Pull,
    Push,
    /// First push of a branch: publishes it and sets its upstream.
    PushNew,
    /// Pull request through `gh` (see `create_pr`).
    PullRequest,
    /// Deletion of a branch on a remote (see `delete_remote_branch`).
    DeleteBranch,
}

impl RemoteOp {
    pub fn label(self) -> &'static str {
        match self {
            RemoteOp::Fetch => "Fetch",
            RemoteOp::Pull => "Pull",
            RemoteOp::Push | RemoteOp::PushNew => "Push",
            RemoteOp::PullRequest => "Pull request",
            RemoteOp::DeleteBranch => "Delete",
        }
    }

    fn args(self) -> &'static [&'static str] {
        match self {
            // --prune: remote-tracking refs of branches deleted on the remote
            // disappear, so the "on origin" list is truthful.
            RemoteOp::Fetch => &["fetch", "--all", "--prune"],
            // Never creates a merge commit or rewrites history on its own.
            RemoteOp::Pull => &["pull", "--ff-only"],
            RemoteOp::Push => &["push"],
            RemoteOp::PushNew => &["push", "-u", "origin", "HEAD"],
            // Never go through `run`: `create_pr` and `delete_remote_branch`
            // build their own command lines.
            RemoteOp::PullRequest | RemoteOp::DeleteBranch => &[],
        }
    }
}

/// Runs the operation in `workdir`. `Ok` carries git's own summary, `Err` its
/// error message.
pub fn run(workdir: &Path, op: RemoteOp) -> Result<String, String> {
    let mut cmd = Command::new("git");
    cmd.arg("-C").arg(workdir).args(op.args());
    exec(cmd, "git", op.label())
}

/// Deletes `branch` on `remote` (`git push <remote> --delete`), for
/// everyone, only if it still points to `expected` (the commit the user saw:
/// `--force-with-lease`). `Ok` carries git's output.
pub fn delete_remote_branch(
    workdir: &Path,
    remote: &str,
    branch: &str,
    expected: &str,
) -> Result<String, String> {
    // Never read as an option; the full name cannot match a tag.
    if remote.is_empty()
        || branch.is_empty()
        || remote.starts_with('-')
        || expected.is_empty()
        || !expected.chars().all(|c| c.is_ascii_hexdigit())
    {
        return Err(i18n::tr("invalid branch name", "nom de branche invalide").to_string());
    }
    let mut cmd = Command::new("git");
    cmd.arg("-C")
        .arg(workdir)
        .args(["push", remote])
        .arg(format!("--force-with-lease=refs/heads/{branch}:{expected}"))
        .arg("--delete")
        .arg(format!("refs/heads/{branch}"));
    exec(cmd, "git", "Push --delete")
}

/// Opens a pull request for the current branch with the GitHub CLI (`gh`,
/// already signed in by the user: no token is handled here). The branch must
/// have been pushed. `Ok` carries the URL of the pull request.
pub fn create_pr(workdir: &Path, title: &str, body: &str, base: &str) -> Result<String, String> {
    let mut cmd = Command::new("gh");
    cmd.current_dir(workdir)
        .args([
            "pr", "create", "--title", title, "--body", body, "--base", base,
        ])
        // Never ask questions on a terminal that does not exist.
        .env("GH_PROMPT_DISABLED", "1");
    exec(cmd, "gh", "Pull request")
}

/// Last `http(s)` URL of a text (the pull request link `gh` prints last).
pub fn find_url(text: &str) -> Option<String> {
    text.split_whitespace()
        .rev()
        .find(|w| w.starts_with("https://") || w.starts_with("http://"))
        .map(str::to_string)
}

/// Opens a web page with the system browser. Only plain http(s) URLs.
pub fn open_url(url: &str) -> Result<(), String> {
    let plain = (url.starts_with("https://") || url.starts_with("http://"))
        && !url
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || matches!(c, '"' | '<' | '>'));
    if !plain {
        return Err(format!(
            "{}: {url}",
            i18n::tr("link rejected", "lien refusé")
        ));
    }
    launch(std::ffi::OsStr::new(url)).map_err(|e| {
        format!(
            "{}: {e}",
            i18n::tr(
                "could not open browser",
                "impossible d'ouvrir le navigateur"
            )
        )
    })
}

/// Shows a folder in the system's file manager (the settings folder). No
/// network: it shares the launcher of `open_url`.
pub(crate) fn open_folder(dir: &std::path::Path) -> Result<(), String> {
    let sep = if i18n::is_fr() { "\u{a0}: " } else { ": " };
    if !dir.is_dir() {
        return Err(format!(
            "{}{sep}{}",
            i18n::tr("folder not found", "dossier introuvable"),
            dir.display()
        ));
    }
    launch(dir.as_os_str()).map_err(|e| {
        format!(
            "{}{sep}{e}",
            i18n::tr(
                "could not open file manager",
                "impossible d'ouvrir le gestionnaire de fichiers"
            )
        )
    })
}

/// Opens a file of the working tree in the user's editor (`editor`: git's
/// editor command, `repo::editor`), else with the system's default
/// application. No network: it sits here, next to `open_url`, which shares
/// the launcher.
pub fn open_file(file: &std::path::Path, editor: Option<&str>) -> Result<(), String> {
    if !file.is_file() {
        return Err(format!(
            "{}: {}",
            i18n::tr("file not found", "fichier introuvable"),
            file.display()
        ));
    }
    if let Some(program) = editor.and_then(editor_program)
        && spawn_editor(&program, file).is_ok()
    {
        return Ok(());
    }
    // The system opener *runs* a program or a script: those go to a text
    // editor (Notepad on Windows), or are refused.
    if runs_when_opened(file) {
        if cfg!(windows) {
            return spawn_editor("notepad.exe", file).map_err(|e| {
                format!(
                    "{}: {e}",
                    i18n::tr("could not open file", "impossible d'ouvrir le fichier")
                )
            });
        }
        return Err(if i18n::is_fr() {
            format!(
                "« {} » est un programme : réglez l'éditeur de git (core.editor) pour l'ouvrir ici",
                file.display()
            )
        } else {
            format!(
                "\"{}\" is a program: set Git's editor (core.editor) to open it here",
                file.display()
            )
        });
    }
    launch(file.as_os_str()).map_err(|e| {
        format!(
            "{}: {e}",
            i18n::tr("could not open file", "impossible d'ouvrir le fichier")
        )
    })
}

/// Extensions Windows runs on a double click (or hands to a script host).
const RUNNABLE: &[&str] = &[
    "exe",
    "com",
    "bat",
    "cmd",
    "ps1",
    "psm1",
    "vbs",
    "vbe",
    "js",
    "jse",
    "wsf",
    "wsh",
    "hta",
    "lnk",
    "url",
    "msi",
    "msp",
    "scr",
    "pif",
    "cpl",
    "reg",
    "jar",
    "msc",
    "scf",
    "inf",
    "application",
    "appref-ms",
    "desktop",
    "app",
    "command",
    "sh",
];

/// Would the system opener run this file rather than show it? A runnable
/// extension, or (Unix) the exec bit.
fn runs_when_opened(file: &std::path::Path) -> bool {
    let ext = file
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if RUNNABLE.contains(&ext.as_str()) {
        return true;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if std::fs::metadata(file).is_ok_and(|m| m.permissions().mode() & 0o111 != 0) {
            return true;
        }
    }
    false
}

/// Editors that run in a terminal: no window to open them in.
const TERMINAL_EDITORS: &[&str] = &[
    "vi", "vim", "nvim", "nano", "emacs", "pico", "micro", "joe", "ed", "hx", "kak", "true",
];

/// The program of a git editor command line, without its options: they are
/// for editing a commit message ("code --wait", "notepad++ -multiInst
/// -nosession"), not a file of the project. `None` for a terminal editor.
fn editor_program(command: &str) -> Option<String> {
    let command = command.trim();
    let program = match command.strip_prefix(['"', '\'']) {
        Some(rest) => {
            let quote = command.chars().next()?;
            rest.split(quote).next()?
        }
        None => command.split_whitespace().next()?,
    };
    let name = program
        .rsplit(['/', '\\'])
        .next()?
        .trim_end_matches(".exe")
        .to_ascii_lowercase();
    (!name.is_empty() && !TERMINAL_EDITORS.contains(&name.as_str())).then(|| program.to_string())
}

fn spawn_editor(program: &str, file: &std::path::Path) -> std::io::Result<()> {
    let run = |p: &str| {
        let mut cmd = Command::new(p);
        cmd.arg(file);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }
        cmd.spawn().map(|_| ())
    };
    match run(program) {
        // Windows only finds `.exe` on the PATH: "code" is `code.cmd`.
        Err(e) if cfg!(windows) && e.kind() == std::io::ErrorKind::NotFound => {
            run(&format!("{program}.cmd"))
        }
        r => r,
    }
}

/// Hands `target` to the system's opener (explorer, open, xdg-open).
fn launch(target: &std::ffi::OsStr) -> std::io::Result<()> {
    let mut cmd = if cfg!(windows) {
        Command::new("explorer")
    } else if cfg!(target_os = "macos") {
        Command::new("open")
    } else {
        Command::new("xdg-open")
    };
    cmd.arg(target);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    // explorer.exe reports 1 even on success: only a failure to start counts.
    cmd.spawn().map(|_| ())
}

/// A readable sentence for the usual git failures.
pub fn explain(raw: &str) -> Option<&'static str> {
    let has = |s: &str| raw.contains(s);
    if has("non-fast-forward") || has("fetch first") || has("tip of your current branch is behind")
    {
        Some(i18n::tr(
            "Push rejected: the remote has commits you don't have. Pull first.",
            "Push refusé : le remote a des commits que vous n'avez pas. Faites d'abord un Pull.",
        ))
    } else if has("Not possible to fast-forward") || has("diverging branches") {
        Some(i18n::tr(
            "Cannot pull: branches have diverged (a manual merge is required).",
            "Pull impossible : les branches ont divergé (une fusion manuelle est nécessaire).",
        ))
    } else if has("would be overwritten") {
        Some(i18n::tr(
            "Cancelled: your local changes would be overwritten. Commit them first.",
            "Annulé : vos modifications locales seraient écrasées. Committez-les d'abord.",
        ))
    } else if has("Authentication failed")
        || has("could not read Username")
        || has("Permission denied (publickey)")
    {
        Some(i18n::tr(
            "Authentication failed: check your Git credential manager or SSH key.",
            "Identifiants refusés : vérifiez votre gestionnaire d'identifiants git ou votre clé SSH.",
        ))
    } else if has("No configured push destination")
        || has("does not appear to be a git repository")
        || has("No such remote")
    {
        Some(i18n::tr(
            "No \"origin\" remote configured for this repository.",
            "Aucun remote « origin » configuré pour ce dépôt.",
        ))
    } else if has("has no upstream branch") {
        Some(i18n::tr(
            "This branch has no upstream branch yet: use Push to publish it.",
            "Cette branche n'a pas encore de branche distante : utilisez Push pour la publier.",
        ))
    } else if has("deletion of the current branch prohibited")
        || has("refusing to delete the current branch")
    {
        Some(i18n::tr(
            "The remote refuses to delete its default branch.",
            "Le remote refuse de supprimer sa branche par défaut.",
        ))
    } else if has("stale info") {
        Some(i18n::tr(
            "The branch has changed on the remote: run Fetch, then try again.",
            "La branche a changé sur le remote\u{a0}: faites un Fetch, puis recommencez.",
        ))
    } else if has("protected branch") || has("protected ref") {
        Some(i18n::tr(
            "The remote refuses: this branch is protected.",
            "Le remote refuse\u{a0}: cette branche est protégée.",
        ))
    } else if has("remote ref does not exist") {
        Some(i18n::tr(
            "This branch no longer exists on the remote: run Fetch to update the list.",
            "Cette branche n'existe plus sur le remote\u{a0}: faites un Fetch pour mettre la liste à jour.",
        ))
    } else if has("Could not resolve host") || has("unable to access") {
        Some(i18n::tr(
            "Network unreachable: check your connection.",
            "Réseau injoignable : vérifiez votre connexion.",
        ))
    } else if has("already exists") && has("pull request") {
        Some(i18n::tr(
            "A pull request already exists for this branch.",
            "Une pull request existe déjà pour cette branche.",
        ))
    } else if has("must first push") || has("Head sha can't be blank") {
        Some(i18n::tr(
            "The branch is not on the remote: Push it first.",
            "La branche n'est pas sur le remote : faites d'abord un Push.",
        ))
    } else {
        None
    }
}

fn exec(mut cmd: Command, program: &str, label: &str) -> Result<String, String> {
    // Never wait for a password on a terminal that does not exist.
    cmd.env("GIT_TERMINAL_PROMPT", "0").env("LC_ALL", "C");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW: no console flashing up.
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd.output().map_err(|e| {
        if program == "gh" {
            if i18n::is_fr() {
                format!(
                    "GitHub CLI (gh) introuvable : installez-le (cli.github.com) puis `gh auth login` ({e})"
                )
            } else {
                format!(
                    "GitHub CLI (gh) not found: install it (cli.github.com) then run `gh auth login` ({e})"
                )
            }
        } else {
            format!(
                "{} {program}: {e}",
                i18n::tr("could not launch", "impossible de lancer")
            )
        }
    })?;
    // git writes its progress and summaries on stderr.
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let text = text.trim().to_string();
    if out.status.success() {
        Ok(if text.is_empty() {
            format!("{label} {}", i18n::tr("finished", "terminé"))
        } else {
            text
        })
    } else if text.is_empty() {
        Err(format!(
            "{label} {} ({})",
            i18n::tr("failed", "a échoué"),
            out.status
        ))
    } else {
        Err(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    #[test]
    fn editor_program_drops_options_and_terminal_editors() {
        let np = r#""C:\Program Files\Notepad++\notepad++.exe" -multiInst -notabbar -nosession"#;
        assert_eq!(
            editor_program(np).as_deref(),
            Some(r"C:\Program Files\Notepad++\notepad++.exe")
        );
        assert_eq!(editor_program("code --wait").as_deref(), Some("code"));
        assert_eq!(
            editor_program("'/usr/bin/subl' -w").as_deref(),
            Some("/usr/bin/subl")
        );
        assert_eq!(editor_program("vim"), None);
        assert_eq!(editor_program("/usr/bin/nano -w"), None);
        assert_eq!(editor_program("  "), None);
    }

    #[test]
    fn scripts_are_never_run_by_open_file() {
        assert!(runs_when_opened(Path::new("scripts/deploy.CMD")));
        assert!(runs_when_opened(Path::new("setup.exe")));
        assert!(runs_when_opened(Path::new("a/b.ps1")));
        assert!(!runs_when_opened(Path::new("src/main.rs")));
        assert!(!runs_when_opened(Path::new("README")));
    }

    fn git(dir: &Path, args: &[&str]) {
        let st = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(["-c", "user.name=t", "-c", "user.email=t@t"])
            .args(args)
            .output()
            .expect("git");
        assert!(st.status.success(), "{args:?}: {st:?}");
    }

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("oxtree-remote-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).expect("mkdir");
        d
    }

    #[test]
    fn push_fetch_pull_roundtrip() {
        let root = tmp("rt");
        let bare = root.join("origin.git");
        let a = root.join("a");
        let b = root.join("b");
        fs::create_dir_all(&bare).expect("mkdir");
        git(&bare, &["init", "--bare", "-b", "main"]);
        git(&root, &["clone", bare.to_str().expect("utf8"), "a"]);
        fs::write(a.join("f.txt"), "1").expect("write");
        git(&a, &["add", "."]);
        git(&a, &["commit", "-m", "one"]);
        git(&a, &["branch", "-M", "main"]);
        git(&a, &["push", "-u", "origin", "main"]);
        git(&root, &["clone", bare.to_str().expect("utf8"), "b"]);

        fs::write(a.join("f.txt"), "2").expect("write");
        git(&a, &["commit", "-am", "two"]);
        assert!(run(&a, RemoteOp::Push).is_ok());
        assert!(run(&b, RemoteOp::Fetch).is_ok());
        assert!(run(&b, RemoteOp::Pull).is_ok());
        assert_eq!(fs::read_to_string(b.join("f.txt")).expect("read"), "2");

        // A new branch is published with its upstream set.
        git(&b, &["checkout", "-b", "feature"]);
        assert!(run(&b, RemoteOp::Push).is_err(), "no upstream yet");
        assert!(run(&b, RemoteOp::PushNew).is_ok());
        assert!(run(&b, RemoteOp::Push).is_ok(), "upstream now set");

        // A branch deleted on the remote disappears after a fetch.
        git(&a, &["push", "origin", "main:tmp"]);
        assert!(run(&b, RemoteOp::Fetch).is_ok());
        git(&a, &["push", "origin", "--delete", "tmp"]);
        assert!(run(&b, RemoteOp::Fetch).is_ok());
        let refs = Command::new("git")
            .arg("-C")
            .arg(&b)
            .args(["branch", "-r"])
            .output()
            .expect("git");
        assert!(!String::from_utf8_lossy(&refs.stdout).contains("origin/tmp"));

        // A branch deleted on the remote from here (its tracking ref goes too).
        git(&a, &["push", "origin", "main:gone"]);
        assert!(run(&b, RemoteOp::Fetch).is_ok());
        let tip = String::from_utf8_lossy(
            &Command::new("git")
                .arg("-C")
                .arg(&b)
                .args(["rev-parse", "origin/gone"])
                .output()
                .expect("git")
                .stdout,
        )
        .trim()
        .to_string();
        // Seen at another commit: refused (the lease), explained.
        let first = String::from_utf8_lossy(
            &Command::new("git")
                .arg("-C")
                .arg(&b)
                .args(["rev-list", "--max-parents=0", "HEAD"])
                .output()
                .expect("git")
                .stdout,
        )
        .trim()
        .to_string();
        let stale = delete_remote_branch(&b, "origin", "gone", &first).expect_err("lease");
        assert!(explain(&stale).is_some(), "{stale}");
        assert!(delete_remote_branch(&b, "origin", "gone", &tip).is_ok());
        assert!(delete_remote_branch(&b, "--upload-pack=x", "main", &tip).is_err());
        let refs = Command::new("git")
            .arg("-C")
            .arg(&b)
            .args(["branch", "-r"])
            .output()
            .expect("git");
        assert!(!String::from_utf8_lossy(&refs.stdout).contains("origin/gone"));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn friendly_messages_and_urls() {
        assert!(explain("! [rejected] main -> main (non-fast-forward)").is_some());
        assert!(explain("fatal: Not possible to fast-forward, aborting.").is_some());
        assert!(explain("something unknown").is_none());
        assert!(
            explain("! [remote rejected] main (deletion of the current branch prohibited)")
                .is_some()
        );
        assert!(explain("error: unable to delete 'x': remote ref does not exist").is_some());
        assert_eq!(
            find_url(
                "Creating pull request
https://github.com/a/b/pull/7
"
            )
            .as_deref(),
            Some("https://github.com/a/b/pull/7")
        );
        assert!(open_url("file:///etc/passwd").is_err());
        assert!(open_url("https://x.y/a b").is_err());
    }

    #[test]
    fn error_is_reported() {
        let root = tmp("err");
        git(&root, &["init"]);
        // No remote configured.
        assert!(run(&root, RemoteOp::Push).is_err());
        let _ = fs::remove_dir_all(&root);
    }
}
