//! Starting a merge (T-014): `git merge` into the checked-out branch, on
//! the user's click, after checking nothing moved since the preview.

use std::collections::BTreeSet;
use std::path::Path;
use std::process::Command;

use git2::{Oid, RepositoryState};

use crate::i18n;
use crate::repo::{self, lossy};

/// `--ff-only` or `--no-ff`: the effect the button announced, nothing else.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MergeMode {
    FastForwardOnly,
    /// No flag: git decides (`merge.ff`), used without a preview.
    Default,
    MergeCommit,
}

/// What `start` did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Started {
    /// The branch moved forward by that many commits, to `oid`.
    FastForward { commits: usize, oid: Oid },
    /// A merge commit was created.
    Merged(Oid),
    /// The merge stopped on these conflicted files (merge in progress).
    Conflicts(Vec<String>),
    /// The merge stopped with nothing in conflict (a `pre-merge-commit` hook
    /// failed, say): a merge in progress awaits its commit. Git's output.
    Stopped(String),
}

/// Why nothing was merged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StartError {
    /// The source or the target moved since the preview.
    Changed,
    /// Git refused (its output), or a check failed.
    Refused(String),
}

impl std::fmt::Display for StartError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StartError::Changed => f.write_str(i18n::tr(
                "The repository changed since the preview: check, then try again",
                "Le dépôt a changé depuis l'aperçu\u{a0}: vérifiez puis recommencez",
            )),
            StartError::Refused(text) => f.write_str(text),
        }
    }
}

/// Tips seen by the preview, checked again before anything is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Expected {
    pub source: Oid,
    pub target: Oid,
}

/// Merges `source_ref` (a full ref name) into the checked-out branch with
/// `git merge --no-edit` (hooks and LFS as in a terminal; git's standard
/// message "Merge branch 'x'"). Refused when HEAD or the source no longer
/// point where the preview saw them (`expected`: `None` without a preview).
pub fn start(
    workdir: &Path,
    source_ref: &str,
    target: &str,
    mode: MergeMode,
    expected: Option<Expected>,
) -> Result<Started, StartError> {
    let refused = |e: repo::RepoError| StartError::Refused(e.to_string());
    if source_ref.is_empty() || source_ref.starts_with('-') {
        return Err(StartError::Refused(
            i18n::tr("invalid branch name", "nom de branche invalide").to_string(),
        ));
    }
    let repo = repo::discover(workdir).map_err(refused)?;
    if repo.state() != RepositoryState::Clean {
        return Err(StartError::Refused(
            i18n::tr(
                "A git operation is already in progress",
                "Une opération git est déjà en cours",
            )
            .to_string(),
        ));
    }
    let source = repo
        .revparse_single(source_ref)
        .and_then(|o| o.peel_to_commit())
        .map(|c| c.id())
        .map_err(|e| StartError::Refused(e.message().to_string()))?;
    let head = repo
        .head()
        .and_then(|h| h.peel_to_commit())
        .map(|c| c.id())
        .map_err(|e| StartError::Refused(e.message().to_string()))?;
    let target_ref = format!("refs/heads/{target}");
    let head_is_target = repo
        .head()
        .is_ok_and(|h| h.name().ok() == Some(target_ref.as_str()));
    let moved = expected.is_some_and(|e| e.source != source || e.target != head);
    if moved || !head_is_target {
        return Err(StartError::Changed);
    }
    let mut cmd = Command::new("git");
    cmd.arg("-C")
        .arg(workdir)
        .args(["-c", "core.quotePath=false", "merge", "--no-edit"])
        .args(match mode {
            MergeMode::FastForwardOnly => &["--ff-only"][..],
            MergeMode::Default => &[][..],
            MergeMode::MergeCommit => &["--no-ff"][..],
        })
        .args(["--", &spelled(&repo, source_ref, source)])
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("LC_ALL", "C");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW: no console flashing up.
        cmd.creation_flags(0x0800_0000);
    }
    let out = cmd.output().map_err(|e| {
        StartError::Refused(format!(
            "{} git: {e}",
            i18n::tr("could not launch", "impossible de lancer")
        ))
    })?;
    // Read again: git changed the repository.
    let repo = repo::discover(workdir).map_err(refused)?;
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    if repo.state() == RepositoryState::Merge {
        let paths = conflicted(&repo);
        if paths.is_empty() {
            return Ok(Started::Stopped(text.trim().to_string()));
        }
        return Ok(Started::Conflicts(paths));
    }
    let now = repo
        .head()
        .and_then(|h| h.peel_to_commit())
        .map(|c| c.id())
        .map_err(|e| StartError::Refused(e.message().to_string()))?;
    if now == head {
        return Err(StartError::Refused(text.trim().to_string()));
    }
    if now == source {
        let commits = repo
            .graph_ahead_behind(source, head)
            .map_or(0, |(ahead, _)| ahead);
        return Ok(Started::FastForward { commits, oid: now });
    }
    Ok(Started::Merged(now))
}

/// The short name of `full` ("feat", "origin/feat", "v1") when it reads
/// back as the same commit, for git's standard message ("Merge branch
/// 'feat'"); the full name otherwise (ambiguous, or an option look-alike).
fn spelled(repo: &git2::Repository, full: &str, oid: Oid) -> String {
    let short = repo
        .find_reference(full)
        .ok()
        .and_then(|r| r.shorthand().ok().map(str::to_string));
    match short {
        Some(s)
            if !s.starts_with('-')
                && (!full.starts_with("refs/heads/")
                    || repo.find_reference(&format!("refs/tags/{s}")).is_err())
                && repo
                    .revparse_single(&s)
                    .and_then(|o| o.peel_to_commit())
                    .is_ok_and(|c| c.id() == oid) =>
        {
            s
        }
        _ => full.to_string(),
    }
}

/// Paths in conflict in the index.
fn conflicted(repo: &git2::Repository) -> Vec<String> {
    let mut paths = BTreeSet::new();
    if let Ok(index) = repo.index()
        && let Ok(conflicts) = index.conflicts()
    {
        for c in conflicts.flatten() {
            if let Some(e) = c.our.or(c.their).or(c.ancestor) {
                paths.insert(lossy(&e.path));
            }
        }
    }
    paths.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repo::testutil::TempRepo;

    /// main: a <- b (checked out); feat: b <- c (changes g).
    fn setup(name: &str) -> (TempRepo, Oid, Oid) {
        let mut t = TempRepo::new(name);
        let a = t.commit(
            Some("refs/heads/main"),
            "a",
            &[],
            &[("f", "1\n"), ("g", "1\n")],
        );
        let b = t.commit(Some("refs/heads/main"), "b", &[a], &[("f", "2\n")]);
        let c = t.commit(Some("refs/heads/feat"), "c", &[b], &[("g", "2\n")]);
        t.repo.set_head("refs/heads/main").expect("head");
        t.repo
            .checkout_head(Some(git2::build::CheckoutBuilder::new().force()))
            .expect("checkout");
        let mut config = t.repo.config().expect("config");
        config.set_str("user.name", "Test").expect("name");
        config
            .set_str("user.email", "t@example.com")
            .expect("email");
        (t, b, c)
    }

    fn head(t: &TempRepo) -> Oid {
        t.repo.head().expect("head").target().expect("oid")
    }

    #[test]
    fn fast_forward() {
        let (t, b, c) = setup("st-ff");
        let exp = Expected {
            source: c,
            target: b,
        };
        let r = start(
            &t.dir,
            "refs/heads/feat",
            "main",
            MergeMode::FastForwardOnly,
            Some(exp),
        );
        assert_eq!(r, Ok(Started::FastForward { commits: 1, oid: c }));
        assert_eq!(head(&t), c);
    }

    #[test]
    fn no_ff_creates_a_merge_commit() {
        let (t, b, c) = setup("st-noff");
        let exp = Expected {
            source: c,
            target: b,
        };
        let Ok(Started::Merged(m)) = start(
            &t.dir,
            "refs/heads/feat",
            "main",
            MergeMode::MergeCommit,
            Some(exp),
        ) else {
            panic!("merge commit expected");
        };
        let commit = t.repo.find_commit(m).expect("commit");
        assert_eq!(commit.parent_count(), 2);
        assert_eq!(commit.summary().ok().flatten(), Some("Merge branch 'feat'"));
    }

    #[test]
    fn conflicts_leave_a_merge_in_progress() {
        let (mut t, b, c) = setup("st-conflict");
        let d = t.commit(Some("refs/heads/main"), "d", &[b], &[("g", "3\n")]);
        t.repo
            .checkout_head(Some(git2::build::CheckoutBuilder::new().force()))
            .expect("checkout");
        let exp = Expected {
            source: c,
            target: d,
        };
        let r = start(
            &t.dir,
            "refs/heads/feat",
            "main",
            MergeMode::MergeCommit,
            Some(exp),
        );
        assert_eq!(r, Ok(Started::Conflicts(vec!["g".to_string()])));
        let state = crate::merge::load(&t.dir).expect("load").expect("merge");
        assert_eq!(state.theirs_name, "feat");
    }

    #[test]
    fn default_mode_and_remote_source() {
        let (t, b, c) = setup("st-default");
        t.repo
            .reference("refs/remotes/origin/feat", c, true, "test")
            .expect("remote ref");
        // No preview, no flag: git fast-forwards.
        let r = start(
            &t.dir,
            "refs/remotes/origin/feat",
            "main",
            MergeMode::Default,
            None,
        );
        assert_eq!(r, Ok(Started::FastForward { commits: 1, oid: c }));
        assert_eq!(head(&t), c);
        let _ = b;
    }

    #[test]
    fn remote_source_merge_message() {
        let (mut t, b, c) = setup("st-remote");
        let d = t.commit(Some("refs/heads/main"), "d", &[b], &[("h", "1\n")]);
        t.repo
            .checkout_head(Some(git2::build::CheckoutBuilder::new().force()))
            .expect("checkout");
        t.repo
            .reference("refs/remotes/origin/feat", c, true, "test")
            .expect("remote ref");
        let exp = Expected {
            source: c,
            target: d,
        };
        let Ok(Started::Merged(m)) = start(
            &t.dir,
            "refs/remotes/origin/feat",
            "main",
            MergeMode::MergeCommit,
            Some(exp),
        ) else {
            panic!("merge commit expected");
        };
        let commit = t.repo.find_commit(m).expect("commit");
        assert_eq!(
            commit.summary().ok().flatten(),
            Some("Merge remote-tracking branch 'origin/feat'")
        );
    }

    #[test]
    fn wrong_target_is_refused() {
        let (t, b, c) = setup("st-target");
        let exp = Expected {
            source: c,
            target: b,
        };
        let r = start(
            &t.dir,
            "refs/heads/feat",
            "other",
            MergeMode::MergeCommit,
            Some(exp),
        );
        assert_eq!(r, Err(StartError::Changed));
        let r = start(&t.dir, "refs/heads/feat", "other", MergeMode::Default, None);
        assert_eq!(r, Err(StartError::Changed));
        assert_eq!(head(&t), b);
    }

    #[test]
    fn moved_refs_and_refusals() {
        let (t, b, c) = setup("st-refused");
        // Seen elsewhere: nothing written.
        let stale = Expected {
            source: b,
            target: b,
        };
        let r = start(
            &t.dir,
            "refs/heads/feat",
            "main",
            MergeMode::MergeCommit,
            Some(stale),
        );
        assert_eq!(r, Err(StartError::Changed));
        assert_eq!(head(&t), b);
        // Local change to the file the merge brings: git refuses.
        std::fs::write(t.dir.join("g"), "local\n").expect("write");
        let exp = Expected {
            source: c,
            target: b,
        };
        let r = start(
            &t.dir,
            "refs/heads/feat",
            "main",
            MergeMode::FastForwardOnly,
            Some(exp),
        );
        assert!(matches!(r, Err(StartError::Refused(_))), "{r:?}");
        assert_eq!(head(&t), b);
    }
}
