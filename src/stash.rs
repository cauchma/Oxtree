//! Stashes: saving local changes aside and bringing them back.
//!
//! Writes go through `git stash` (as in a terminal: the same messages, the
//! same refusals); reads use `git2`. Every action on an existing stash
//! names it by its commit: the index (`stash@{n}`) is looked up again just
//! before git runs, so that a stash pushed or dropped meanwhile (in a
//! terminal) never makes Oxtree touch the wrong one.

use std::collections::HashSet;
use std::path::Path;

use git2::{Oid, Repository};

use crate::branch;
use crate::changes::git_cmd::{self, Failure};
use crate::i18n;
use crate::repo::{self, CommitDetail, FileDiff, RepoError};

/// Message of the stashes made by "Stash and switch" (then offered back
/// on that branch): `<AUTO_PREFIX><target branch>`.
pub const AUTO_PREFIX: &str = "Auto-stash before switching to ";

/// What "Stash" saves (`git stash push`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PushOpts {
    /// Empty: git's own ("WIP on main: abc1234 subject").
    pub message: String,
    /// `-u`: untracked files too.
    pub untracked: bool,
    /// `--keep-index`: staged changes also stay in the working tree.
    pub keep_index: bool,
    /// `--staged`: only the staged changes.
    pub staged: bool,
    /// Only these files (all when empty). Ignored with `staged`.
    pub paths: Vec<String>,
}

impl PushOpts {
    /// The `git stash push` arguments, as run (and shown).
    pub fn args(&self) -> Vec<String> {
        let mut args = vec!["stash".to_string(), "push".to_string()];
        if self.staged {
            args.push("--staged".into());
        } else {
            if self.untracked {
                args.push("--include-untracked".into());
            }
            if self.keep_index {
                args.push("--keep-index".into());
            }
        }
        let message = self.message.trim();
        if !message.is_empty() {
            args.push("--message".into());
            args.push(message.to_string());
        }
        if !self.staged && !self.paths.is_empty() {
            args.push("--".into());
            args.extend(self.paths.iter().cloned());
        }
        args
    }
}

/// Files of a stash and where their diff comes from.
#[derive(Debug, Clone)]
pub struct StashDetail {
    /// Tracked changes (against the base) then untracked files, as one list.
    pub detail: CommitDetail,
    /// The commit holding the untracked files (`stash^3`), if any.
    pub untracked_oid: Option<Oid>,
    /// Paths of `detail.files` that are untracked files.
    pub untracked: HashSet<String>,
}

/// Outcome of an apply or a pop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Applied {
    /// Files left with conflict markers (the stash was kept).
    pub conflicts: Vec<String>,
    /// git's output, when it said more than usual (kept for the notice).
    pub output: String,
    /// The staged part could not be staged again (`--index` refused): the
    /// changes are back, all unstaged.
    pub index_lost: bool,
}

/// Index of the stash whose commit is `oid` (`None`: it is gone).
pub fn index_of(repo: &mut Repository, oid: Oid) -> Result<Option<usize>, RepoError> {
    let mut found = None;
    repo.stash_foreach(|i, _, o| {
        if *o == oid {
            found = Some(i);
            false
        } else {
            true
        }
    })?;
    Ok(found)
}

fn gone() -> String {
    i18n::tr(
        "This stash no longer exists (changed outside Oxtree?)",
        "Ce stash n'existe plus (modifié hors d'Oxtree\u{a0}?)",
    )
    .to_string()
}

/// `stash@{n}` of `oid`, refused while another operation runs.
fn locate(workdir: &Path, oid: Oid) -> Result<String, String> {
    let mut repo = repo::discover(workdir).map_err(|e| e.to_string())?;
    if let Some(op) = branch::operation_in_progress(repo.state()) {
        return Err(crate::app::busy_reason(op));
    }
    match index_of(&mut repo, oid).map_err(|e| e.to_string())? {
        Some(i) => Ok(format!("stash@{{{i}}}")),
        None => Err(gone()),
    }
}

fn run(workdir: &Path, args: &[&str]) -> Result<String, String> {
    git_cmd::run(workdir, args, None).map_err(|e| e.to_string())
}

/// `git stash push`: the new stash, or `None` when there was nothing to
/// save (git says so and writes nothing).
pub fn push(workdir: &Path, opts: &PushOpts) -> Result<Option<Oid>, String> {
    let mut repo = repo::discover(workdir).map_err(|e| e.to_string())?;
    if let Some(op) = branch::operation_in_progress(repo.state()) {
        return Err(crate::app::busy_reason(op));
    }
    let before = top(&mut repo);
    let args = opts.args();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    run(workdir, &args)?;
    let after = top(&mut repo);
    Ok(after.filter(|a| Some(*a) != before))
}

/// Commit of `stash@{0}`.
fn top(repo: &mut Repository) -> Option<Oid> {
    let mut first = None;
    let _ = repo.stash_foreach(|_, _, oid| {
        first = Some(*oid);
        false
    });
    first
}

/// Conflicted paths of the index.
fn conflicts(workdir: &Path) -> Vec<String> {
    let Ok(repo) = repo::discover(workdir) else {
        return Vec::new();
    };
    let Ok(index) = repo.index() else {
        return Vec::new();
    };
    let Ok(list) = index.conflicts() else {
        return Vec::new();
    };
    let mut out: Vec<String> = list
        .filter_map(Result::ok)
        .filter_map(|c| c.our.or(c.their).or(c.ancestor))
        .map(|e| repo::lossy(&e.path))
        .collect();
    out.dedup();
    out
}

/// `git stash apply` (or `pop`) of the stash `oid`. Conflicts are not an
/// error: the files are listed, and git keeps the stash (even on pop).
/// Local changes in the way: git refuses and writes nothing.
pub fn apply(workdir: &Path, oid: Oid, pop: bool) -> Result<Applied, String> {
    apply_with(workdir, oid, pop, |args| git_cmd::run(workdir, args, None))
}

/// `apply`, git run by `git`.
fn apply_with(
    workdir: &Path,
    oid: Oid,
    pop: bool,
    git: impl Fn(&[&str]) -> Result<String, Failure>,
) -> Result<Applied, String> {
    let name = locate(workdir, oid)?;
    let verb = if pop { "pop" } else { "apply" };
    // `--index` first: what was staged comes back staged. git refuses it
    // before writing anything when the index cannot take it back; then a
    // plain apply, said in the notice. Not after a timeout: git was stopped
    // midway, maybe leaving its lock or half the files.
    let mut index_lost = false;
    let mut result = git(&["stash", verb, "--index", &name]);
    if let Err(Failure::Refused(out)) = &result
        && conflicts(workdir).is_empty()
        && !out.contains("would be overwritten")
        && !out.contains("already exists")
    {
        index_lost = true;
        result = git(&["stash", verb, &name]);
    }
    applied(workdir, result.map_err(|e| e.to_string()), index_lost)
}

/// What a command that applies a stash left: done, conflicts, or refused.
fn applied(
    workdir: &Path,
    result: Result<String, String>,
    index_lost: bool,
) -> Result<Applied, String> {
    match result {
        Ok(output) => Ok(Applied {
            conflicts: Vec::new(),
            output,
            index_lost,
        }),
        Err(output) => {
            let conflicts = conflicts(workdir);
            if conflicts.is_empty() {
                Err(output)
            } else {
                Ok(Applied {
                    conflicts,
                    output,
                    index_lost,
                })
            }
        }
    }
}

/// The newest auto-stash made to leave for `target` (its commit, index).
pub fn find_auto(workdir: &Path, target: &str) -> Option<(Oid, usize)> {
    let mut repo = repo::discover(workdir).ok()?;
    let mut found = None;
    repo.stash_foreach(|i, message, oid| {
        if auto_target(message) == Some(target) {
            found = Some((*oid, i));
            return false;
        }
        true
    })
    .ok()?;
    found
}

/// `git stash drop` of the stash `oid`.
pub fn drop_stash(workdir: &Path, oid: Oid) -> Result<(), String> {
    let name = locate(workdir, oid)?;
    run(workdir, &["stash", "drop", &name]).map(|_| ())
}

/// Puts a dropped stash back (`git stash store`): on top of the list.
pub fn store(workdir: &Path, oid: Oid, message: &str) -> Result<(), String> {
    let hash = oid.to_string();
    run(workdir, &["stash", "store", "--message", message, &hash]).map(|_| ())
}

/// Drops every stash, only if the list is still `expected` (top first).
pub fn clear(workdir: &Path, expected: &[Oid]) -> Result<(), String> {
    let mut repo = repo::discover(workdir).map_err(|e| e.to_string())?;
    let mut now = Vec::new();
    repo.stash_foreach(|_, _, oid| {
        now.push(*oid);
        true
    })
    .map_err(|e| e.to_string())?;
    if now != expected {
        return Err(i18n::tr(
            "The stashes changed outside Oxtree: nothing dropped",
            "Les stashes ont changé hors d'Oxtree\u{a0}: rien n'a été supprimé",
        )
        .to_string());
    }
    run(workdir, &["stash", "clear"]).map(|_| ())
}

/// `git stash branch`: a new branch at the stash's base, checked out, the
/// stash popped on it (dropped only if it applied cleanly).
pub fn branch(workdir: &Path, oid: Oid, name: &str) -> Result<Applied, String> {
    if name.is_empty() {
        return Err(i18n::tr("Name the branch", "Nommez la branche").to_string());
    }
    if let Some(problem) = branch::name_problem(name) {
        return Err(problem.message(name));
    }
    let stash = locate(workdir, oid)?;
    applied(
        workdir,
        run(workdir, &["stash", "branch", name, &stash]),
        false,
    )
}

/// Writes the stash's version of one file to the working tree (the index
/// and the stash are left as they are).
pub fn restore_file(workdir: &Path, oid: Oid, path: &str, untracked: bool) -> Result<(), String> {
    locate(workdir, oid)?;
    let source = if untracked {
        format!("--source={oid}^3")
    } else {
        format!("--source={oid}")
    };
    run(workdir, &["restore", &source, "--worktree", "--", path]).map(|_| ())
}

/// The files of the stash `oid`: its tracked changes against its base,
/// then its untracked files.
pub fn detail(workdir: &Path, oid: Oid) -> Result<StashDetail, RepoError> {
    let mut detail = repo::commit_detail(workdir, oid)?;
    let repo = repo::discover(workdir)?;
    let commit = repo.find_commit(oid)?;
    let untracked_oid = commit.parent_id(2).ok();
    let mut untracked = HashSet::new();
    if let Some(u) = untracked_oid {
        // A root commit: every file it holds is "added".
        for f in repo::commit_detail(workdir, u)?.files {
            untracked.insert(f.path.clone());
            detail.files.push(f);
        }
    }
    Ok(StashDetail {
        detail,
        untracked_oid,
        untracked,
    })
}

/// Diff of one file of the stash `oid` (from `stash^3` for an untracked
/// one), reported under the stash's commit.
pub fn file_diff(
    workdir: &Path,
    oid: Oid,
    untracked_oid: Option<Oid>,
    path: &str,
) -> Result<FileDiff, RepoError> {
    let mut fd = repo::file_diff(workdir, untracked_oid.unwrap_or(oid), path)?;
    fd.oid = oid;
    Ok(fd)
}

/// Branch a stash was made on and its own words, from its reflog message:
/// "On main: msg" and "WIP on main: abc1234 subject".
pub fn split_message(message: &str) -> (Option<&str>, &str) {
    for prefix in ["WIP on ", "On "] {
        if let Some(rest) = message.strip_prefix(prefix)
            && let Some((branch, text)) = rest.split_once(": ")
        {
            return (Some(branch), text);
        }
    }
    (None, message)
}

/// Branch an auto-stash was made to leave for (`AUTO_PREFIX`).
pub fn auto_target(message: &str) -> Option<&str> {
    split_message(message).1.strip_prefix(AUTO_PREFIX)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repo::testutil::TempRepo;
    use std::fs;

    fn setup(name: &str) -> TempRepo {
        let mut t = TempRepo::new(name);
        git_cmd::isolate(&t.repo);
        let base = t.commit(
            Some("refs/heads/main"),
            "base",
            &[],
            &[("a.txt", "one\n"), ("b.txt", "two\n")],
        );
        t.repo.set_head("refs/heads/main").expect("head");
        t.repo
            .checkout_head(Some(git2::build::CheckoutBuilder::new().force()))
            .expect("checkout");
        let mut cfg = t.repo.config().expect("config");
        cfg.set_str("user.name", "Test").expect("name");
        cfg.set_str("user.email", "t@example.com").expect("email");
        let _ = base;
        t
    }

    fn count(t: &mut TempRepo) -> usize {
        let mut n = 0;
        t.repo
            .stash_foreach(|_, _, _| {
                n += 1;
                true
            })
            .expect("list");
        n
    }

    #[test]
    fn args_follow_the_options() {
        let o = PushOpts {
            message: " wip ".into(),
            untracked: true,
            keep_index: true,
            staged: false,
            paths: vec!["a.txt".into()],
        };
        assert_eq!(
            o.args(),
            [
                "stash",
                "push",
                "--include-untracked",
                "--keep-index",
                "--message",
                "wip",
                "--",
                "a.txt"
            ]
        );
        let staged = PushOpts {
            staged: true,
            untracked: true,
            paths: vec!["a.txt".into()],
            ..PushOpts::default()
        };
        assert_eq!(staged.args(), ["stash", "push", "--staged"]);
    }

    #[test]
    fn messages_are_split() {
        assert_eq!(split_message("On main: hello"), (Some("main"), "hello"));
        assert_eq!(
            split_message("WIP on feat/x: abc1234 subject"),
            (Some("feat/x"), "abc1234 subject")
        );
        assert_eq!(split_message("odd"), (None, "odd"));
        assert_eq!(
            auto_target(&format!("On main: {AUTO_PREFIX}fix/y")),
            Some("fix/y")
        );
        assert_eq!(auto_target("On main: other"), None);
    }

    #[test]
    fn pop_keeps_the_staged_part_and_auto_stashes_are_found() {
        let mut t = setup("stash-index");
        let dir = t.dir.clone();
        fs::write(
            dir.join("a.txt"),
            "staged
",
        )
        .expect("write");
        git_cmd::run(&dir, &["add", "a.txt"], None).expect("add");
        let opts = PushOpts {
            message: format!("{AUTO_PREFIX}feature"),
            ..PushOpts::default()
        };
        let oid = push(&dir, &opts).expect("push").expect("stash");
        assert_eq!(find_auto(&dir, "feature"), Some((oid, 0)));
        assert_eq!(find_auto(&dir, "other"), None);
        let a = apply(&dir, oid, true).expect("pop");
        assert!(!a.index_lost);
        let staged = git_cmd::run(&dir, &["diff", "--cached", "--name-only"], None).expect("diff");
        assert_eq!(staged.trim(), "a.txt");
        assert_eq!(count(&mut t), 0);
    }

    #[test]
    fn push_apply_pop_drop_and_store() {
        let mut t = setup("stash-cycle");
        let dir = t.dir.clone();
        fs::write(dir.join("a.txt"), "changed\n").expect("write");
        fs::write(dir.join("new.txt"), "fresh\n").expect("write");
        // Nothing saved without changes is reported as such.
        let opts = PushOpts {
            message: "mine".into(),
            untracked: true,
            ..PushOpts::default()
        };
        let oid = push(&dir, &opts).expect("push").expect("a stash");
        assert_eq!(fs::read_to_string(dir.join("a.txt")).expect("a"), "one\n");
        assert!(!dir.join("new.txt").exists());
        assert_eq!(push(&dir, &opts).expect("push"), None);

        let d = detail(&dir, oid).expect("detail");
        let paths: Vec<&str> = d.detail.files.iter().map(|f| f.path.as_str()).collect();
        assert_eq!(paths, ["a.txt", "new.txt"]);
        assert!(d.untracked.contains("new.txt"));
        let fd = file_diff(&dir, oid, d.untracked_oid, "new.txt").expect("diff");
        assert_eq!(fd.oid, oid);
        assert!(fd.lines.iter().any(|l| l.text == "fresh"));

        // Apply keeps it, pop removes it.
        let a = apply(&dir, oid, false).expect("apply");
        assert!(a.conflicts.is_empty());
        assert_eq!(count(&mut t), 1);
        assert_eq!(
            fs::read_to_string(dir.join("a.txt")).expect("a"),
            "changed\n"
        );
        // Local changes in the way: refused, nothing written.
        assert!(apply(&dir, oid, true).is_err());
        git_cmd::run(&dir, &["checkout", "--", "a.txt"], None).expect("reset");
        fs::remove_file(dir.join("new.txt")).expect("rm");
        apply(&dir, oid, true).expect("pop");
        assert_eq!(count(&mut t), 0);
        // Gone: refused by its commit, not by a stale index.
        assert!(drop_stash(&dir, oid).is_err());

        // Drop, then put back.
        let oid = push(&dir, &opts).expect("push").expect("stash");
        drop_stash(&dir, oid).expect("drop");
        assert_eq!(count(&mut t), 0);
        store(&dir, oid, "On main: mine").expect("store");
        assert_eq!(count(&mut t), 1);
        let mut repo = Repository::open(&dir).expect("open");
        assert_eq!(index_of(&mut repo, oid).expect("index"), Some(0));
    }

    #[test]
    fn a_stash_that_timed_out_is_not_applied_again() {
        let t = setup("stash-timeout");
        let dir = t.dir.clone();
        fs::write(dir.join("a.txt"), "changed\n").expect("write");
        let oid = push(&dir, &PushOpts::default())
            .expect("push")
            .expect("stash");
        let calls = std::cell::Cell::new(0);
        let answer = |failure: Failure| {
            calls.set(0);
            apply_with(&dir, oid, false, |_| {
                calls.set(calls.get() + 1);
                Err(failure.clone())
            })
        };
        let error = answer(Failure::TimedOut("stash".into())).expect_err("stopped");
        assert!(error.starts_with("git stash "), "{error}");
        assert_eq!(calls.get(), 1);
        // Refused with --index: tried once more without it.
        assert!(answer(Failure::Refused("index".into())).is_err());
        assert_eq!(calls.get(), 2);
    }

    #[test]
    fn conflicts_keep_the_stash() {
        let mut t = setup("stash-conflict");
        let dir = t.dir.clone();
        fs::write(dir.join("a.txt"), "stashed\n").expect("write");
        let oid = push(&dir, &PushOpts::default())
            .expect("push")
            .expect("stash");
        // The same line changed and committed meanwhile.
        fs::write(dir.join("a.txt"), "committed\n").expect("write");
        git_cmd::run(&dir, &["commit", "-am", "other"], None).expect("commit");
        let a = apply(&dir, oid, true).expect("pop");
        assert_eq!(a.conflicts, ["a.txt"]);
        assert_eq!(count(&mut t), 1, "a conflicting pop keeps the stash");
    }

    #[test]
    fn partial_staged_branch_restore_and_clear() {
        let mut t = setup("stash-partial");
        let dir = t.dir.clone();
        fs::write(dir.join("a.txt"), "A\n").expect("write");
        fs::write(dir.join("b.txt"), "B\n").expect("write");
        // One file only.
        let only_a = PushOpts {
            paths: vec!["a.txt".into()],
            ..PushOpts::default()
        };
        let first = push(&dir, &only_a).expect("push").expect("stash");
        assert_eq!(fs::read_to_string(dir.join("a.txt")).expect("a"), "one\n");
        assert_eq!(fs::read_to_string(dir.join("b.txt")).expect("b"), "B\n");
        // Staged only.
        git_cmd::run(&dir, &["add", "b.txt"], None).expect("add");
        let staged = PushOpts {
            staged: true,
            ..PushOpts::default()
        };
        let second = push(&dir, &staged).expect("push").expect("stash");
        assert_eq!(fs::read_to_string(dir.join("b.txt")).expect("b"), "two\n");

        // One file back from a stash, the stash untouched.
        restore_file(&dir, first, "a.txt", false).expect("restore");
        assert_eq!(fs::read_to_string(dir.join("a.txt")).expect("a"), "A\n");
        assert_eq!(count(&mut t), 2);
        git_cmd::run(&dir, &["checkout", "--", "a.txt"], None).expect("reset");

        // A branch from a stash.
        assert!(branch(&dir, second, "bad name").is_err());
        branch(&dir, second, "from-stash").expect("branch");
        assert_eq!(count(&mut t), 1);
        let head = t.repo.head().expect("head");
        assert_eq!(head.shorthand().ok(), Some("from-stash"));
        std::mem::drop(head);

        // Clear only the list seen.
        assert!(clear(&dir, &[second]).is_err());
        clear(&dir, &[first]).expect("clear");
        assert_eq!(count(&mut t), 0);
    }
}
