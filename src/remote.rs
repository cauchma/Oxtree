//! Fetch / pull / push, on explicit user action (with `merge.rs`, the only
//! code that changes the repository or uses the network).
//!
//! Implemented with the `git` executable rather than `git2`: libgit2 is built
//! without `https`/`ssh` (no extra dependency), and `git` reuses the user's
//! credentials, SSH agent and config.

use std::path::Path;
use std::process::Command;

use crate::cancel::{self, Cancel, Ended};
use crate::changes::git_cmd;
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

/// Why an operation did not go through.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// Stopped by the user; `moved`: the current branch moved meanwhile.
    Cancelled { moved: bool },
    /// Git's (or `gh`'s) error message.
    Failed(String),
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Failure::Cancelled { .. } => f.write_str(i18n::tr("cancelled", "annulé")),
            Failure::Failed(text) => f.write_str(text),
        }
    }
}

/// Commit of HEAD, read from disk.
fn head(workdir: &Path) -> Option<git2::Oid> {
    crate::repo::discover(workdir).ok()?.head().ok()?.target()
}

/// Runs the operation in `workdir`. `Ok` carries git's own summary.
pub fn run(workdir: &Path, op: RemoteOp, cancel: &Cancel) -> Result<String, Failure> {
    let before = head(workdir);
    let mut cmd = git_cmd::command(workdir);
    cmd.args(op.args());
    exec(cmd, "git", op.label(), cancel).map_err(|e| match e {
        Failure::Cancelled { .. } => Failure::Cancelled {
            moved: head(workdir) != before,
        },
        failed @ Failure::Failed(_) => failed,
    })
}

/// Deletes `branch` on `remote` (`git push <remote> --delete`), for
/// everyone, only if it still points to `expected` (the commit the user saw:
/// `--force-with-lease`). `Ok` carries git's output.
pub fn delete_remote_branch(
    workdir: &Path,
    remote: &str,
    branch: &str,
    expected: &str,
    cancel: &Cancel,
) -> Result<String, Failure> {
    // Never read as an option; the full name cannot match a tag.
    if remote.is_empty()
        || branch.is_empty()
        || remote.starts_with('-')
        || expected.is_empty()
        || !expected.chars().all(|c| c.is_ascii_hexdigit())
    {
        return Err(Failure::Failed(
            i18n::tr("invalid branch name", "nom de branche invalide").to_string(),
        ));
    }
    let mut cmd = git_cmd::command(workdir);
    cmd.args(["push", remote])
        .arg(format!("--force-with-lease=refs/heads/{branch}:{expected}"))
        .arg("--delete")
        .arg(format!("refs/heads/{branch}"));
    exec(cmd, "git", "Push --delete", cancel)
}

/// Opens a pull request for the current branch with the GitHub CLI (`gh`,
/// already signed in by the user: no token is handled here). The branch must
/// have been pushed. `Ok` carries the URL of the pull request.
pub fn create_pr(
    workdir: &Path,
    title: &str,
    body: &str,
    base: &str,
    cancel: &Cancel,
) -> Result<String, Failure> {
    let mut cmd = Command::new("gh");
    cmd.current_dir(workdir)
        .args([
            "pr", "create", "--title", title, "--body", body, "--base", base,
        ])
        // Never ask questions on a terminal that does not exist.
        .env("GH_PROMPT_DISABLED", "1");
    // `gh` asks git for the repository and the branch.
    git_cmd::clean_env(&mut cmd);
    exec(cmd, "gh", "Pull request", cancel)
}

/// Web page of the pull requests of `origin`, if its address tells it.
pub fn pulls_page(workdir: &Path) -> Option<String> {
    let repo = crate::repo::discover(workdir).ok()?;
    let origin = repo.find_remote("origin").ok()?;
    pulls_url(origin.url().ok()?)
}

/// `https://host/owner/repo/pulls` from the URL of a remote, without the
/// credentials it may hold.
fn pulls_url(url: &str) -> Option<String> {
    let (host, path) = match url.split_once("://") {
        Some((_, rest)) => rest.split_once('/')?,
        // git@host:owner/repo
        None => url.split_once(':')?,
    };
    let host = host.rsplit('@').next()?.split(':').next()?;
    let path = path.trim_end_matches('/').trim_end_matches(".git");
    (host.contains('.') && path.contains('/')).then(|| format!("https://{host}/{path}/pulls"))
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
    crate::editor::system_open(std::ffi::OsStr::new(url)).map_err(|e| {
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
/// network: it shares the system opener of `open_url` (`editor::system_open`).
pub(crate) fn open_folder(dir: &std::path::Path) -> Result<(), String> {
    let sep = if i18n::is_fr() { "\u{a0}: " } else { ": " };
    if !dir.is_dir() {
        return Err(format!(
            "{}{sep}{}",
            i18n::tr("folder not found", "dossier introuvable"),
            dir.display()
        ));
    }
    crate::editor::system_open(dir.as_os_str()).map_err(|e| {
        format!(
            "{}{sep}{e}",
            i18n::tr(
                "could not open file manager",
                "impossible d'ouvrir le gestionnaire de fichiers"
            )
        )
    })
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
            "Pull impossible\u{a0}: les branches ont divergé (un merge manuel est nécessaire).",
        ))
    } else if has("would be overwritten") {
        Some(i18n::tr(
            "Cancelled: your local changes would be overwritten. Commit them first.",
            "Annulé\u{a0}: vos modifications locales seraient écrasées. Commitez-les d'abord.",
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
            "This branch has no upstream yet: click \"Publish\".",
            "Cette branche n'a pas encore d'upstream\u{a0}: cliquez sur «\u{a0}Publish\u{a0}».",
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

fn exec(mut cmd: Command, program: &str, label: &str, cancel: &Cancel) -> Result<String, Failure> {
    // Never wait for a password on a terminal that does not exist.
    cmd.env("GIT_TERMINAL_PROMPT", "0").env("LC_ALL", "C");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW: no console flashing up.
        cmd.creation_flags(0x0800_0000);
    }
    let ended = cancel::output(cmd, cancel).map_err(|e| {
        Failure::Failed(if program == "gh" {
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
        })
    })?;
    let out = match ended {
        Ended::Done(out) => out,
        Ended::Cancelled => return Err(Failure::Cancelled { moved: false }),
    };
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
        Err(Failure::Failed(format!(
            "{label} {} ({})",
            i18n::tr("failed", "a échoué"),
            out.status
        )))
    } else {
        Err(Failure::Failed(text))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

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
        assert!(run(&a, RemoteOp::Push, &Cancel::default()).is_ok());
        assert!(run(&b, RemoteOp::Fetch, &Cancel::default()).is_ok());
        assert!(run(&b, RemoteOp::Pull, &Cancel::default()).is_ok());
        assert_eq!(fs::read_to_string(b.join("f.txt")).expect("read"), "2");

        // A new branch is published with its upstream set.
        git(&b, &["checkout", "-b", "feature"]);
        assert!(
            run(&b, RemoteOp::Push, &Cancel::default()).is_err(),
            "no upstream yet"
        );
        assert!(run(&b, RemoteOp::PushNew, &Cancel::default()).is_ok());
        assert!(
            run(&b, RemoteOp::Push, &Cancel::default()).is_ok(),
            "upstream now set"
        );

        // A branch deleted on the remote disappears after a fetch.
        git(&a, &["push", "origin", "main:tmp"]);
        assert!(run(&b, RemoteOp::Fetch, &Cancel::default()).is_ok());
        git(&a, &["push", "origin", "--delete", "tmp"]);
        assert!(run(&b, RemoteOp::Fetch, &Cancel::default()).is_ok());
        let refs = Command::new("git")
            .arg("-C")
            .arg(&b)
            .args(["branch", "-r"])
            .output()
            .expect("git");
        assert!(!String::from_utf8_lossy(&refs.stdout).contains("origin/tmp"));

        // A branch deleted on the remote from here (its tracking ref goes too).
        git(&a, &["push", "origin", "main:gone"]);
        assert!(run(&b, RemoteOp::Fetch, &Cancel::default()).is_ok());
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
        let stale = delete_remote_branch(&b, "origin", "gone", &first, &Cancel::default())
            .expect_err("lease")
            .to_string();
        assert!(explain(&stale).is_some(), "{stale}");
        assert!(delete_remote_branch(&b, "origin", "gone", &tip, &Cancel::default()).is_ok());
        assert!(
            delete_remote_branch(&b, "--upload-pack=x", "main", &tip, &Cancel::default()).is_err()
        );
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
        assert!(run(&root, RemoteOp::Push, &Cancel::default()).is_err());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn github_pages_come_from_any_form_of_url() {
        for url in [
            "https://github.com/a/b.git",
            "https://user:secret@github.com/a/b",
            "git@github.com:a/b.git",
            "ssh://git@github.com:22/a/b.git/",
        ] {
            assert_eq!(
                pulls_url(url).as_deref(),
                Some("https://github.com/a/b/pulls"),
                "{url}"
            );
        }
        // An alias of ~/.ssh/config, a folder: no page to open.
        assert_eq!(pulls_url("git@work:a/b.git"), None);
        assert_eq!(pulls_url("/srv/git/b.git"), None);
        assert_eq!(pulls_url("C:\\git\\b.git"), None);
    }

    /// A remote that never answers (its `ssh` sleeps).
    #[cfg(unix)]
    #[test]
    fn a_hanging_operation_is_cancelled() {
        let root = tmp("cancel");
        git(&root, &["init", "-b", "main"]);
        git(&root, &["commit", "--allow-empty", "-m", "one"]);
        git(
            &root,
            &["remote", "add", "origin", "ssh://example.invalid/x"],
        );
        git(&root, &["config", "core.sshCommand", "sleep 30 #"]);
        git(&root, &["config", "branch.main.remote", "origin"]);
        git(&root, &["config", "branch.main.merge", "refs/heads/main"]);
        for op in [RemoteOp::Fetch, RemoteOp::Pull, RemoteOp::PushNew] {
            let cancel = Cancel::default();
            let asked = cancel.clone();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(500));
                asked.request();
            });
            let started = std::time::Instant::now();
            let result = run(&root, op, &cancel);
            assert_eq!(result, Err(Failure::Cancelled { moved: false }), "{op:?}");
            assert!(started.elapsed() < std::time::Duration::from_secs(10));
        }
        let _ = fs::remove_dir_all(&root);
    }
}
