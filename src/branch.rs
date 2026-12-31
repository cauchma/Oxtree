//! Local branches: create one, delete one, restore it, switch to one. All
//! write to the
//! repository, on explicit user action only; deleting asks for a
//! confirmation first (see the UI). Deleting a branch on a remote goes
//! through `remote.rs`.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;

use git2::{BranchType, ConfigLevel, ErrorCode, Oid, Repository, RepositoryState, StatusOptions};

use crate::i18n;
use crate::repo::{self, RepoError};
use crate::worktree;

mod name;

pub(crate) use name::{NameProblem, name_problem};

/// Upstream settings of a branch (`branch.<name>.remote` / `.merge`), kept
/// as they were so that a restore puts them back exactly.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tracking {
    pub remote: String,
    pub merge: String,
}

/// What a deletion removed: enough to restore the branch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Deleted {
    pub oid: Oid,
    pub tracking: Option<Tracking>,
}

fn err(message: impl Into<String>) -> RepoError {
    RepoError::Git(message.into())
}

fn short(oid: Oid) -> String {
    let id = oid.to_string();
    id[..id.len().min(7)].to_string()
}

/// Deletes the local branch `name`, which the user saw at `tip`. Refused
/// for the checked-out branch, a branch checked out in another worktree, a
/// branch that moved since, and a branch with more than `allowed_lost`
/// commits on no other ref (they would disappear from the graph): the
/// number the user agreed to.
pub fn delete(
    workdir: &Path,
    name: &str,
    tip: Oid,
    allowed_lost: usize,
) -> Result<Deleted, RepoError> {
    let repo = repo::discover(workdir)?;
    let mut branch = match repo.find_branch(name, BranchType::Local) {
        Ok(b) => b,
        Err(e) if e.code() == ErrorCode::NotFound => {
            return Err(err(if i18n::is_fr() {
                format!("la branche {name} n'existe plus")
            } else {
                format!("branch {name} no longer exists")
            }));
        }
        Err(e) => return Err(e.into()),
    };
    if branch.is_head() {
        return Err(err(i18n::tr(
            "Checked-out branch (HEAD): cannot be deleted",
            "Branche en checkout (HEAD)\u{a0}: suppression impossible",
        )));
    }
    for w in worktree::list(workdir)? {
        if !w.current && w.head == name {
            return Err(err(if i18n::is_fr() {
                format!(
                    "{name} est en checkout dans le worktree {}\u{a0}: supprimez ce worktree \
                     ou changez sa branche d'abord",
                    w.path.display()
                )
            } else {
                format!(
                    "{name} is checked out in worktree {}: delete that worktree \
                     or switch its branch first",
                    w.path.display()
                )
            }));
        }
    }
    let current = branch.get().peel_to_commit()?.id();
    if current != tip {
        return Err(err(if i18n::is_fr() {
            format!(
                "la branche {name} a bougé (pointe {} au lieu de {})\u{a0}: \
                 suppression annulée, vérifiez puis recommencez",
                short(current),
                short(tip)
            )
        } else {
            format!(
                "branch {name} has moved (tip {} instead of {}): deletion cancelled, \
                 check it and try again",
                short(current),
                short(tip)
            )
        }));
    }
    let refname = format!("refs/heads/{name}");
    let lost = lost_commits(&repo, &refname, tip)?;
    if lost > allowed_lost {
        return Err(err(if i18n::is_fr() {
            format!(
                "{name} a maintenant {lost} commit(s) présent(s) sur aucune autre branche\u{a0}: \
                 suppression annulée, vérifiez puis recommencez"
            )
        } else {
            format!(
                "{name} now has {lost} commit(s) on no other branch: deletion cancelled, \
                 check it and try again"
            )
        }));
    }
    let tracking = tracking_of(&repo, name)?;
    clear_branch_config(&repo, name)?;
    #[cfg(windows)]
    clear_readonly_ref_dirs(&repo, name);
    branch.delete()?;
    Ok(Deleted { oid: tip, tracking })
}

/// Clears the Windows `ReadOnly` attribute on parent directories of a branch's
/// ref and reflog (e.g. `.git/logs/refs/heads/feat/`).
///
/// OneDrive and Windows Explorer often set `ReadOnly` on folders; on Windows
/// `rmdir` on a non-empty `ReadOnly` directory returns `EACCES` instead of
/// `ENOTEMPTY`, causing libgit2's `branch.delete()` to fail when pruning
/// parent directories of slash-separated branch names.
#[cfg(windows)]
fn clear_readonly_ref_dirs(repo: &Repository, name: &str) {
    let Some(parent) = Path::new(name).parent() else {
        return;
    };
    if parent.as_os_str().is_empty() {
        return;
    }
    let common = repo.commondir();
    for base in [common.join("refs/heads"), common.join("logs/refs/heads")] {
        let mut dir = base.join(parent);
        while dir != base && dir.starts_with(&base) {
            if let Ok(meta) = std::fs::metadata(&dir) {
                let mut perms = meta.permissions();
                if perms.readonly() {
                    perms.set_readonly(false);
                    let _ = std::fs::set_permissions(&dir, perms);
                }
            }
            let Some(next) = dir.parent() else { break };
            dir = next.to_path_buf();
        }
    }
}

/// Removes local `branch.<name>.*` config entries once per unique key.
///
/// Works around a libgit2 bug in `git_branch_delete` where duplicate
/// multivar keys (e.g. `github-pr-owner-number` written repeatedly by
/// VS Code's GitHub PR extension) cause `NotFound` on the second entry
/// and abort branch deletion.
fn clear_branch_config(repo: &Repository, name: &str) -> Result<(), git2::Error> {
    let mut config = match repo.config()?.open_level(ConfigLevel::Local) {
        Ok(c) => c,
        Err(e) if e.code() == ErrorCode::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    let prefix = format!("branch.{name}.");
    let mut keys = BTreeSet::new();
    let mut entries = config.entries(None)?;
    while let Some(entry) = entries.next() {
        let entry = entry?;
        if let Ok(key) = entry.name()
            && let Some(rest) = key.strip_prefix(&prefix)
            && !rest.contains('.')
        {
            keys.insert(key.to_string());
        }
    }
    drop(entries);
    for key in keys {
        match config.remove_multivar(&key, ".*") {
            Ok(()) => {}
            Err(e) if e.code() == ErrorCode::NotFound => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

/// Recreates the local branch `name` at `oid`, with its upstream settings.
pub fn restore(
    workdir: &Path,
    name: &str,
    oid: Oid,
    tracking: Option<&Tracking>,
) -> Result<(), RepoError> {
    let repo = repo::discover(workdir)?;
    if repo.find_branch(name, BranchType::Local).is_ok() {
        return Err(err(if i18n::is_fr() {
            format!("une branche {name} existe déjà")
        } else {
            format!("a branch {name} already exists")
        }));
    }
    let commit = repo.find_commit(oid)?;
    repo.branch(name, &commit, false)?;
    if let Some(t) = tracking {
        let mut config = repo.config()?;
        config.set_str(&format!("branch.{name}.remote"), &t.remote)?;
        config.set_str(&format!("branch.{name}.merge"), &t.merge)?;
    }
    Ok(())
}

/// Moves the local branch `name`, checked out nowhere, from `old` to `new`
/// (a fast-forward merge of `source` without switching): a conditional
/// update, refused if the branch moved since the preview or `new` does not
/// descend from `old`. Returns the commits added.
pub fn fast_forward(
    workdir: &Path,
    name: &str,
    source: &str,
    old: Oid,
    new: Oid,
) -> Result<usize, RepoError> {
    let repo = repo::discover(workdir)?;
    for w in worktree::list(workdir)? {
        if w.head == name {
            return Err(err(if i18n::is_fr() {
                format!(
                    "{name} est en checkout dans le worktree {}",
                    w.path.display()
                )
            } else {
                format!("{name} is checked out in worktree {}", w.path.display())
            }));
        }
    }
    if repo
        .head()
        .is_ok_and(|h| h.name().ok() == Some(format!("refs/heads/{name}").as_str()))
    {
        return Err(err(if i18n::is_fr() {
            format!("{name} est la branche en checkout")
        } else {
            format!("{name} is the checked-out branch")
        }));
    }
    if !repo.graph_descendant_of(new, old)? {
        return Err(err(i18n::tr(
            "not a fast-forward",
            "ce n'est pas un fast-forward",
        )));
    }
    let refname = format!("refs/heads/{name}");
    let current = repo.find_reference(&refname)?.target();
    if current != Some(old) {
        return Err(err(i18n::tr(
            "The repository changed since the preview: check, then try again",
            "Le dépôt a changé depuis l'aperçu\u{a0}: vérifiez puis recommencez",
        )));
    }
    repo.reference_matching(
        &refname,
        new,
        true,
        old,
        &format!("merge {source}: Fast-forward"),
    )?;
    Ok(repo.graph_ahead_behind(new, old)?.0)
}

/// Creates the local branch `name` at `start` (the commit the user saw),
/// without switching and without upstream. Refused, writing nothing, when
/// the name is invalid or taken.
pub fn create(workdir: &Path, name: &str, start: Oid) -> Result<(), RepoError> {
    if name.is_empty() {
        return Err(err(i18n::tr("empty branch name", "nom de branche vide")));
    }
    if let Some(p) = name_problem(name) {
        return Err(err(p.message(name)));
    }
    let repo = repo::discover(workdir)?;
    let commit = repo.find_commit(start)?;
    repo.branch(name, &commit, false)?;
    Ok(())
}

/// Branch to switch to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SwitchTarget {
    /// An existing local branch.
    Local { name: String },
    /// A new local branch `local` created from (and tracking) the
    /// remote-tracking branch `remote_ref` ("origin/x").
    Track { local: String, remote_ref: String },
    /// A new local branch `local`, with no upstream, created at `start`
    /// (`None`: at HEAD, git given no start point).
    New { local: String, start: Option<Oid> },
}

impl SwitchTarget {
    /// Local branch checked out at the end.
    pub fn local(&self) -> &str {
        match self {
            SwitchTarget::Local { name } => name,
            SwitchTarget::Track { local, .. } | SwitchTarget::New { local, .. } => local,
        }
    }
}

/// Outcome of a successful switch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Switched {
    /// The local branch was created (`SwitchTarget::Track` or `New`).
    pub created: bool,
    /// Changed or untracked files that came along.
    pub carried: usize,
    /// Commits the branch lacks from its upstream, when there are any.
    pub behind: Option<usize>,
    /// Upstream short name ("origin/x"), if any.
    pub upstream: Option<String>,
    /// Git failed once HEAD had moved: its message.
    pub warning: Option<String>,
}

/// Why a switch did not happen. Git refuses before writing anything.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SwitchError {
    /// Local changes to these files would be overwritten.
    WouldOverwrite(Vec<String>),
    /// These untracked (or ignored) files would be overwritten.
    Untracked(Vec<String>),
    /// The branch is checked out in that other worktree.
    Worktree(PathBuf),
    /// A git operation is in progress ("merge", "rebase", ...).
    Busy(String),
    Bare,
    /// Anything else: git's message.
    Other(String),
}

/// Switches the working tree at `workdir` to `target` with `git switch`
/// (hooks, LFS, sparse-checkout and worktrees behave as in a terminal).
/// Never forces: local changes come along when git can carry them, and git
/// refuses (writing nothing) when they, or an untracked or ignored file,
/// would be overwritten.
pub fn switch(workdir: &Path, target: &SwitchTarget) -> Result<Switched, SwitchError> {
    let valid = |n: &str| !n.is_empty() && !n.starts_with('-');
    let names_ok = match target {
        SwitchTarget::Local { name } => valid(name),
        SwitchTarget::Track { local, remote_ref } => valid(local) && valid(remote_ref),
        SwitchTarget::New { local, .. } => valid(local) && name_problem(local).is_none(),
    };
    if !names_ok {
        return Err(SwitchError::Other(
            i18n::tr("invalid branch name", "nom de branche invalide").to_string(),
        ));
    }
    let other = |e: RepoError| SwitchError::Other(e.to_string());
    let repo = repo::discover(workdir).map_err(other)?;
    if repo.is_bare() {
        return Err(SwitchError::Bare);
    }
    if let Some(op) = operation_in_progress(repo.state()) {
        return Err(SwitchError::Busy(op.to_string()));
    }
    let name = target.local();
    for w in worktree::list(workdir).map_err(other)? {
        if !w.current && w.head == name {
            return Err(SwitchError::Worktree(w.path));
        }
    }
    let carried = changed_files(&repo).map_err(other)?;
    let head_name = |repo: &Repository| {
        repo.head()
            .ok()
            .and_then(|h| h.shorthand().ok().map(str::to_string))
    };
    let before = head_name(&repo);
    let mut cmd = Command::new("git");
    cmd.arg("-C")
        .arg(workdir)
        // Paths listed as they are (not octal-quoted) in refusals.
        .args(["-c", "core.quotePath=false"])
        .args(["switch", "--no-guess", "--no-overwrite-ignore"]);
    match target {
        SwitchTarget::Local { name } => {
            cmd.args(["--", name]);
        }
        SwitchTarget::Track { local, remote_ref } => {
            cmd.args(["-c", local, "--track", remote_ref]);
        }
        // Never an upstream, whatever `branch.autoSetupMerge` says: Push
        // would target the base's branch otherwise. Git creates the branch
        // only once the checkout succeeds: a refusal writes nothing.
        SwitchTarget::New { local, start } => {
            cmd.args(["--no-track", "-c", local]);
            if let Some(oid) = start {
                cmd.arg(oid.to_string());
            }
        }
    }
    cmd.env("GIT_TERMINAL_PROMPT", "0").env("LC_ALL", "C");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW: no console flashing up.
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd.output().map_err(|e| {
        SwitchError::Other(format!(
            "{} git: {e}",
            i18n::tr("could not launch", "impossible de lancer")
        ))
    })?;
    let mut warning = None;
    if !out.status.success() {
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        let error = parse_switch_error(text.trim());
        // Failed after HEAD moved (a post-checkout hook, say): switched,
        // with git's message.
        // Not when it was already there (creating the current branch's
        // name fails without moving anything).
        let moved = head_name(&repo).as_deref() == Some(name) && before.as_deref() != Some(name);
        match error {
            SwitchError::Other(text) if moved => warning = Some(text),
            e => return Err(e),
        }
    }
    let (behind, upstream) = behind_upstream(&repo, name);
    Ok(Switched {
        created: matches!(
            target,
            SwitchTarget::Track { .. } | SwitchTarget::New { .. }
        ),
        carried,
        behind,
        upstream,
        warning,
    })
}

/// Name of the git operation `state` stands for, when one is in progress.
pub(crate) fn operation_in_progress(state: RepositoryState) -> Option<&'static str> {
    match state {
        RepositoryState::Clean => None,
        RepositoryState::Merge => Some("merge"),
        RepositoryState::Revert | RepositoryState::RevertSequence => Some("revert"),
        RepositoryState::CherryPick | RepositoryState::CherryPickSequence => Some("cherry-pick"),
        RepositoryState::Bisect => Some("bisect"),
        RepositoryState::Rebase
        | RepositoryState::RebaseInteractive
        | RepositoryState::RebaseMerge => Some("rebase"),
        RepositoryState::ApplyMailbox | RepositoryState::ApplyMailboxOrRebase => Some("am"),
    }
}

/// Files with a change, staged or not, untracked ones included (ignored
/// ones aside), as the "Changes" badge counts them.
fn changed_files(repo: &Repository) -> Result<usize, RepoError> {
    let mut opts = StatusOptions::new();
    opts.include_untracked(true)
        .recurse_untracked_dirs(true)
        .include_ignored(false);
    Ok(repo.statuses(Some(&mut opts))?.len())
}

/// Commits `name` lacks from its upstream (when > 0), and that upstream.
/// A read error only loses the hint.
fn behind_upstream(repo: &Repository, name: &str) -> (Option<usize>, Option<String>) {
    let Ok(branch) = repo.find_branch(name, BranchType::Local) else {
        return (None, None);
    };
    let Ok(up) = branch.upstream() else {
        return (None, None);
    };
    let up_name = up.name().ok().flatten().map(str::to_string);
    let behind = match (branch.get().target(), up.get().target()) {
        (Some(local), Some(remote)) => repo
            .graph_ahead_behind(local, remote)
            .ok()
            .map(|(_, b)| b)
            .filter(|b| *b > 0),
        _ => None,
    };
    (behind, up_name)
}

/// Reads git's refusal (`LC_ALL=C`): which files are in the way, or which
/// worktree holds the branch.
fn parse_switch_error(text: &str) -> SwitchError {
    // Paths listed one per line, indented with a tab, under the error line.
    let listed = |marker: &str| -> Option<Vec<String>> {
        let start = text.find(marker)?;
        Some(
            text[start..]
                .lines()
                .skip(1)
                .take_while(|l| l.starts_with('\t'))
                .map(|l| l.trim().to_string())
                .collect(),
        )
    };
    if let Some(files) = listed("Your local changes to the following files would be overwritten") {
        return SwitchError::WouldOverwrite(files);
    }
    if let Some(files) = listed("The following untracked working tree files would be overwritten") {
        return SwitchError::Untracked(files);
    }
    // "fatal: 'x' is already used by worktree at '/path'" (older git:
    // "is already checked out at '/path'").
    for marker in [
        "is already used by worktree at '",
        "is already checked out at '",
    ] {
        if let Some(start) = text.find(marker) {
            let rest = &text[start + marker.len()..];
            if let Some(end) = rest.find('\'') {
                return SwitchError::Worktree(PathBuf::from(&rest[..end]));
            }
        }
    }
    SwitchError::Other(text.to_string())
}

/// Upstream settings of the local branch `name`, when it has both.
fn tracking_of(repo: &Repository, name: &str) -> Result<Option<Tracking>, RepoError> {
    let config = repo.config()?.snapshot()?;
    let get = |key: &str| match config.get_string(&format!("branch.{name}.{key}")) {
        Ok(v) => Ok(Some(v)),
        Err(e) if e.code() == ErrorCode::NotFound => Ok(None),
        Err(e) => Err(RepoError::from(e)),
    };
    Ok(match (get("remote")?, get("merge")?) {
        (Some(remote), Some(merge)) => Some(Tracking { remote, merge }),
        _ => None,
    })
}

/// Commits reachable from `tip` and from no ref other than `refname`
/// (branches, remote branches, tags, HEAD; stashes and notes aside, as in
/// the graph).
fn lost_commits(repo: &Repository, refname: &str, tip: Oid) -> Result<usize, RepoError> {
    let mut walk = repo.revwalk()?;
    walk.push(tip)?;
    for r in repo.references()? {
        let r = r?;
        let Ok(name) = r.name() else {
            continue;
        };
        if name == refname || name == "refs/stash" || r.is_note() {
            continue;
        }
        if let Ok(commit) = r.peel_to_commit() {
            walk.hide(commit.id())?;
        }
    }
    if let Ok(head) = repo.head()
        && head.name().ok() != Some(refname)
        && let Ok(commit) = head.peel_to_commit()
    {
        walk.hide(commit.id())?;
    }
    let mut n = 0;
    for oid in walk {
        oid?;
        n += 1;
    }
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repo::testutil::TempRepo;

    /// main: a <- b (HEAD); feat: b <- c; merged: a.
    fn setup(name: &str) -> (TempRepo, Oid, Oid, Oid) {
        let mut t = TempRepo::new(name);
        let a = t.commit(Some("refs/heads/main"), "a", &[], &[("f", "1")]);
        let b = t.commit(Some("refs/heads/main"), "b", &[a], &[("f", "2")]);
        let c = t.commit(Some("refs/heads/feat"), "c", &[b], &[("f", "3")]);
        t.repo
            .reference("refs/heads/merged", a, true, "test")
            .expect("ref");
        t.repo.set_head("refs/heads/main").expect("head");
        (t, a, b, c)
    }

    #[test]
    fn head_branch_is_refused() {
        let (t, _, b, _) = setup("br-head");
        assert!(delete(&t.dir, "main", b, usize::MAX).is_err());
        assert!(t.repo.find_branch("main", BranchType::Local).is_ok());
    }

    #[test]
    fn unmerged_needs_force() {
        let (t, a, _, c) = setup("br-force");
        // Merged into main: deleted without force.
        let d = delete(&t.dir, "merged", a, 0).expect("merged branch");
        assert_eq!(d.oid, a);
        assert!(t.repo.find_branch("merged", BranchType::Local).is_err());
        // Commit c is only on feat.
        assert!(delete(&t.dir, "feat", c, 0).is_err());
        assert!(t.repo.find_branch("feat", BranchType::Local).is_ok());
        // Seen at another tip: refused even with force.
        assert!(delete(&t.dir, "feat", a, 1).is_err());
        delete(&t.dir, "feat", c, 1).expect("one commit agreed");
        assert!(t.repo.find_branch("feat", BranchType::Local).is_err());
        // Restored where it was.
        restore(&t.dir, "feat", c, None).expect("restore");
        let back = t.repo.find_branch("feat", BranchType::Local).expect("back");
        assert_eq!(back.get().target(), Some(c));
        assert!(restore(&t.dir, "feat", c, None).is_err(), "exists already");
    }

    #[test]
    fn upstream_is_restored() {
        let (t, _, _, c) = setup("br-upstream");
        t.repo
            .remote("origin", "/nowhere/origin.git")
            .expect("remote");
        t.repo
            .reference("refs/remotes/origin/feat", c, true, "test")
            .expect("remote ref");
        let mut feat = t.repo.find_branch("feat", BranchType::Local).expect("feat");
        feat.set_upstream(Some("origin/feat")).expect("upstream");
        // Same tip as its upstream: nothing lost, no force needed.
        let d = delete(&t.dir, "feat", c, 0).expect("delete");
        let tracking = d.tracking.expect("tracking kept");
        assert_eq!(tracking.remote, "origin");
        assert_eq!(tracking.merge, "refs/heads/feat");
        restore(&t.dir, "feat", d.oid, Some(&tracking)).expect("restore");
        let feat = t.repo.find_branch("feat", BranchType::Local).expect("feat");
        let up = feat.upstream().expect("upstream back");
        assert_eq!(up.name().ok().flatten(), Some("origin/feat"));
    }

    #[test]
    fn delete_handles_duplicate_config_keys() {
        let (t, _, _, c) = setup("br-dup-cfg");
        let mut cfg = t
            .repo
            .config()
            .expect("config")
            .open_level(ConfigLevel::Local)
            .expect("local config");
        // Duplicate multivar key (the exact pattern VS Code's GitHub PR extension writes).
        cfg.set_multivar("branch.feat.github-pr-owner-number", "^$", "org#repo#1")
            .expect("set 1");
        cfg.set_multivar("branch.feat.github-pr-owner-number", "^$", "org#repo#1")
            .expect("set 2");
        // Another branch sharing the same prefix must not have its config touched.
        cfg.set_str("branch.feat-v2.remote", "origin")
            .expect("set sibling");
        drop(cfg);

        delete(&t.dir, "feat", c, 1).expect("delete with duplicate config keys");
        assert!(t.repo.find_branch("feat", BranchType::Local).is_err());

        let cfg = t
            .repo
            .config()
            .expect("config")
            .open_level(ConfigLevel::Local)
            .expect("local config");
        assert!(
            cfg.get_string("branch.feat.github-pr-owner-number")
                .is_err()
        );
        assert_eq!(
            cfg.get_string("branch.feat-v2.remote")
                .expect("sibling kept"),
            "origin"
        );
    }

    #[cfg(windows)]
    #[test]
    fn delete_handles_readonly_ref_parent_dir() {
        let (t, a, _, _) = setup("br-ro-dir");
        create(&t.dir, "topic/one", a).expect("create topic/one");
        create(&t.dir, "topic/two", a).expect("create topic/two");
        for sub in ["refs/heads/topic", "logs/refs/heads/topic"] {
            let dir = t.dir.join(".git").join(sub);
            if let Ok(meta) = std::fs::metadata(&dir) {
                let mut perms = meta.permissions();
                perms.set_readonly(true);
                std::fs::set_permissions(&dir, perms).expect("set readonly");
            }
        }
        delete(&t.dir, "topic/one", a, 0).expect("delete with readonly parent dir");
        assert!(t.repo.find_branch("topic/one", BranchType::Local).is_err());
        assert!(t.repo.find_branch("topic/two", BranchType::Local).is_ok());
    }

    #[test]
    fn worktree_branch_is_refused() {
        let (t, _, _, c) = setup("br-wt");
        let wt_dir = t.dir.with_extension("wt");
        let _ = std::fs::remove_dir_all(&wt_dir);
        worktree::create(&t.dir, &wt_dir, "feat").expect("worktree");
        let e = delete(&t.dir, "feat", c, usize::MAX).expect_err("checked out elsewhere");
        assert!(e.to_string().contains("worktree"), "{e}");
        assert!(t.repo.find_branch("feat", BranchType::Local).is_ok());
        let _ = std::fs::remove_dir_all(&wt_dir);
    }

    #[test]
    fn fast_forward_moves_a_branch_not_checked_out() {
        let (t, a, b, c) = setup("br-ff");
        // merged (at a) catches up with feat (at c): 2 commits.
        assert!(
            fast_forward(&t.dir, "merged", "feat", b, c).is_err(),
            "moved"
        );
        assert_eq!(fast_forward(&t.dir, "merged", "feat", a, c).ok(), Some(2));
        let r = t.repo.find_reference("refs/heads/merged").expect("ref");
        assert_eq!(r.target(), Some(c));
        // Not a descendant, or the checked-out branch: refused.
        assert!(fast_forward(&t.dir, "merged", "x", c, a).is_err());
        assert!(fast_forward(&t.dir, "main", "feat", b, c).is_err());
    }

    #[test]
    fn fast_forward_refused_in_another_worktree() {
        let (t, a, _, c) = setup("br-ff-wt");
        let wt_dir = t.dir.with_extension("ffwt");
        let _ = std::fs::remove_dir_all(&wt_dir);
        worktree::create(&t.dir, &wt_dir, "merged").expect("worktree");
        let e = fast_forward(&t.dir, "merged", "feat", a, c).expect_err("checked out elsewhere");
        assert!(e.to_string().contains("worktree"), "{e}");
        let r = t.repo.find_reference("refs/heads/merged").expect("ref");
        assert_eq!(r.target(), Some(a));
        let _ = std::fs::remove_dir_all(&wt_dir);
    }

    mod switching {
        use super::super::*;
        use std::fs;

        fn git(dir: &Path, args: &[&str]) -> std::process::Output {
            Command::new("git")
                .arg("-C")
                .arg(dir)
                .args(["-c", "user.name=t", "-c", "user.email=t@t"])
                .args(args)
                .env("LC_ALL", "C")
                .output()
                .expect("git")
        }

        fn ok(dir: &Path, args: &[&str]) {
            let out = git(dir, args);
            assert!(out.status.success(), "{args:?}: {out:?}");
        }

        fn head(dir: &Path) -> String {
            let out = git(dir, &["symbolic-ref", "--short", "HEAD"]);
            String::from_utf8_lossy(&out.stdout).trim().to_string()
        }

        fn read(dir: &Path, file: &str) -> String {
            fs::read_to_string(dir.join(file)).expect("read")
        }

        /// main: f=1, .gitignore "*.log"; feat: f=2, new.txt, b.log
        /// (forced in), same.txt unchanged.
        fn setup(name: &str) -> PathBuf {
            let dir =
                std::env::temp_dir().join(format!("oxtree-switch-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).expect("mkdir");
            ok(&dir, &["init", "-q", "-b", "main"]);
            // The user's global hooks and signing stay out.
            ok(&dir, &["config", "commit.gpgsign", "false"]);
            ok(&dir, &["config", "core.hooksPath", ".git/hooks"]);
            fs::write(dir.join("f"), "1").expect("write");
            fs::write(dir.join("same.txt"), "s").expect("write");
            fs::write(dir.join(".gitignore"), "*.log\n").expect("write");
            ok(&dir, &["add", "."]);
            ok(&dir, &["commit", "-qm", "a"]);
            ok(&dir, &["switch", "-qc", "feat"]);
            fs::write(dir.join("f"), "2").expect("write");
            fs::write(dir.join("new.txt"), "n").expect("write");
            fs::write(dir.join("b.log"), "tracked").expect("write");
            ok(&dir, &["add", "-f", "."]);
            ok(&dir, &["commit", "-qm", "b"]);
            ok(&dir, &["switch", "-q", "main"]);
            dir
        }

        fn local(name: &str) -> SwitchTarget {
            SwitchTarget::Local {
                name: name.to_string(),
            }
        }

        #[test]
        fn clean_switch() {
            let dir = setup("clean");
            let s = switch(&dir, &local("feat")).expect("switch");
            assert_eq!(head(&dir), "feat");
            assert_eq!(read(&dir, "f"), "2");
            assert!(!s.created);
            assert_eq!(s.carried, 0);
            assert_eq!(s.behind, None);
            let _ = fs::remove_dir_all(&dir);
        }

        #[test]
        fn changes_come_along() {
            let dir = setup("carry");
            fs::write(dir.join("same.txt"), "edited").expect("write");
            let s = switch(&dir, &local("feat")).expect("switch");
            assert_eq!(head(&dir), "feat");
            assert_eq!(read(&dir, "same.txt"), "edited");
            assert_eq!(s.carried, 1);
            let _ = fs::remove_dir_all(&dir);
        }

        #[test]
        fn overwrite_is_refused_without_writing() {
            let dir = setup("overwrite");
            fs::write(dir.join("f"), "mine").expect("write");
            let e = switch(&dir, &local("feat")).expect_err("refused");
            assert_eq!(e, SwitchError::WouldOverwrite(vec!["f".to_string()]));
            assert_eq!(head(&dir), "main");
            assert_eq!(read(&dir, "f"), "mine");
            assert!(!dir.join("new.txt").exists());
            let _ = fs::remove_dir_all(&dir);
        }

        #[test]
        fn untracked_file_in_the_way_is_refused() {
            let dir = setup("untracked");
            fs::write(dir.join("new.txt"), "local").expect("write");
            let e = switch(&dir, &local("feat")).expect_err("refused");
            assert_eq!(e, SwitchError::Untracked(vec!["new.txt".to_string()]));
            assert_eq!(head(&dir), "main");
            assert_eq!(read(&dir, "new.txt"), "local");
            let _ = fs::remove_dir_all(&dir);
        }

        #[test]
        fn ignored_file_is_kept() {
            let dir = setup("ignored");
            fs::write(dir.join("b.log"), "precious").expect("write");
            let e = switch(&dir, &local("feat")).expect_err("refused");
            assert_eq!(e, SwitchError::Untracked(vec!["b.log".to_string()]));
            assert_eq!(head(&dir), "main");
            assert_eq!(read(&dir, "b.log"), "precious");
            let _ = fs::remove_dir_all(&dir);
        }

        #[test]
        fn remote_branch_creates_a_tracking_branch() {
            let dir = setup("track");
            ok(&dir, &["remote", "add", "origin", "/nowhere/origin.git"]);
            ok(&dir, &["update-ref", "refs/remotes/origin/x", "feat"]);
            let target = SwitchTarget::Track {
                local: "x".to_string(),
                remote_ref: "refs/remotes/origin/x".to_string(),
            };
            let s = switch(&dir, &target).expect("switch");
            assert!(s.created);
            assert_eq!(head(&dir), "x");
            assert_eq!(s.upstream.as_deref(), Some("origin/x"));
            assert_eq!(s.behind, None);
            // The remote moves on: switching back says how far behind.
            ok(&dir, &["switch", "-q", "main"]);
            fs::write(dir.join("same.txt"), "later").expect("write");
            ok(&dir, &["commit", "-qam", "c"]);
            ok(&dir, &["update-ref", "refs/remotes/origin/x", "main"]);
            let s = switch(&dir, &local("x")).expect("switch back");
            assert_eq!(s.behind, Some(1));
            let _ = fs::remove_dir_all(&dir);
        }

        #[test]
        fn branch_of_another_worktree_is_refused() {
            let dir = setup("wt");
            let wt = dir.with_extension("wt");
            let _ = fs::remove_dir_all(&wt);
            ok(
                &dir,
                &["worktree", "add", "-q", wt.to_str().expect("utf8"), "feat"],
            );
            let e = switch(&dir, &local("feat")).expect_err("refused");
            assert!(matches!(e, SwitchError::Worktree(_)), "{e:?}");
            assert_eq!(head(&dir), "main");
            let _ = fs::remove_dir_all(&wt);
            let _ = fs::remove_dir_all(&dir);
        }

        #[test]
        fn merge_in_progress_is_refused() {
            let dir = setup("merge");
            fs::write(dir.join("f"), "3").expect("write");
            ok(&dir, &["commit", "-qam", "conflicting"]);
            assert!(!git(&dir, &["merge", "feat"]).status.success());
            let e = switch(&dir, &local("feat")).expect_err("refused");
            assert_eq!(e, SwitchError::Busy("merge".to_string()));
            assert_eq!(head(&dir), "main");
            let _ = fs::remove_dir_all(&dir);
        }

        #[test]
        fn option_like_names_are_refused() {
            let dir = setup("dash");
            assert!(matches!(
                switch(&dir, &local("-f")),
                Err(SwitchError::Other(_))
            ));
            let _ = fs::remove_dir_all(&dir);
        }

        fn oid(dir: &Path, rev: &str) -> Oid {
            let out = git(dir, &["rev-parse", rev]);
            Oid::from_str(String::from_utf8_lossy(&out.stdout).trim()).expect("oid")
        }

        fn new(local: &str, start: Option<Oid>) -> SwitchTarget {
            SwitchTarget::New {
                local: local.to_string(),
                start,
            }
        }

        fn upstream(dir: &Path, name: &str) -> Option<String> {
            let out = git(dir, &["config", &format!("branch.{name}.merge")]);
            out.status
                .success()
                .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
        }

        #[test]
        fn create_without_switching() {
            let dir = setup("create");
            let feat = oid(&dir, "feat");
            create(&dir, "topic", feat).expect("create");
            assert_eq!(oid(&dir, "topic"), feat);
            assert_eq!(head(&dir), "main");
            assert_eq!(upstream(&dir, "topic"), None);
            // Taken or invalid: refused, nothing moves.
            let main = oid(&dir, "main");
            assert!(create(&dir, "feat", main).is_err());
            assert_eq!(oid(&dir, "feat"), feat);
            assert!(create(&dir, "fix?", main).is_err());
            assert!(create(&dir, "", main).is_err());
            let _ = fs::remove_dir_all(&dir);
        }

        #[test]
        fn create_and_switch_from_head_carries_changes() {
            let dir = setup("new-head");
            fs::write(dir.join("f"), "mine").expect("write");
            let s = switch(&dir, &new("dark-mode", None)).expect("switch");
            assert!(s.created);
            assert_eq!(s.carried, 1);
            assert_eq!(head(&dir), "dark-mode");
            assert_eq!(oid(&dir, "dark-mode"), oid(&dir, "main"));
            assert_eq!(read(&dir, "f"), "mine");
            let _ = fs::remove_dir_all(&dir);
        }

        #[test]
        fn existing_name_is_refused() {
            let dir = setup("new-exists");
            let feat = oid(&dir, "feat");
            let e = switch(&dir, &new("feat", None)).expect_err("taken");
            assert!(matches!(e, SwitchError::Other(_)), "{e:?}");
            assert_eq!(head(&dir), "main");
            assert_eq!(oid(&dir, "feat"), feat);
            let _ = fs::remove_dir_all(&dir);
        }

        #[test]
        fn refused_switch_creates_nothing() {
            let dir = setup("new-refused");
            fs::write(dir.join("f"), "mine").expect("write");
            let start = Some(oid(&dir, "feat"));
            let e = switch(&dir, &new("n", start)).expect_err("refused");
            assert_eq!(e, SwitchError::WouldOverwrite(vec!["f".to_string()]));
            assert_eq!(head(&dir), "main");
            assert!(
                !git(&dir, &["rev-parse", "--verify", "-q", "n"])
                    .status
                    .success()
            );
            assert_eq!(read(&dir, "f"), "mine");
            let _ = fs::remove_dir_all(&dir);
        }

        #[test]
        fn no_upstream_from_a_remote_branch() {
            let dir = setup("new-notrack");
            ok(&dir, &["config", "branch.autoSetupMerge", "always"]);
            ok(&dir, &["remote", "add", "origin", "/nowhere/origin.git"]);
            ok(&dir, &["update-ref", "refs/remotes/origin/x", "feat"]);
            let start = oid(&dir, "origin/x");
            let s = switch(&dir, &new("y", Some(start))).expect("switch");
            assert!(s.created);
            assert_eq!(s.upstream, None);
            assert_eq!(head(&dir), "y");
            assert_eq!(oid(&dir, "y"), start);
            assert_eq!(upstream(&dir, "y"), None);
            let _ = fs::remove_dir_all(&dir);
        }

        #[test]
        fn no_upstream_from_head_despite_inherit() {
            let dir = setup("new-inherit");
            ok(&dir, &["remote", "add", "origin", "/nowhere/origin.git"]);
            ok(&dir, &["update-ref", "refs/remotes/origin/main", "main"]);
            ok(&dir, &["config", "branch.main.remote", "origin"]);
            ok(&dir, &["config", "branch.main.merge", "refs/heads/main"]);
            ok(&dir, &["config", "branch.autoSetupMerge", "inherit"]);
            let s = switch(&dir, &new("y", None)).expect("switch");
            assert_eq!(head(&dir), "y");
            assert_eq!(s.upstream, None);
            assert_eq!(upstream(&dir, "y"), None);
            let _ = fs::remove_dir_all(&dir);
        }

        #[test]
        fn worktree_message_is_parsed() {
            let e = parse_switch_error("fatal: 'feat' is already used by worktree at '/a/b c'");
            assert_eq!(e, SwitchError::Worktree(PathBuf::from("/a/b c")));
        }
    }
}
