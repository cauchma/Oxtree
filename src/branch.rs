//! Local branches: delete one, restore it. Both write to the repository, on
//! explicit user action only; deleting asks for a confirmation first (see
//! the UI). Deleting a branch on a remote goes through `remote.rs`.

use std::path::Path;

use git2::{BranchType, ErrorCode, Oid, Repository};

use crate::i18n;
use crate::repo::{self, RepoError};
use crate::worktree;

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
            "Branche extraite (HEAD)\u{a0}: suppression impossible",
        )));
    }
    for w in worktree::list(workdir)? {
        if !w.current && w.head == name {
            return Err(err(if i18n::is_fr() {
                format!(
                    "{name} est extraite dans le worktree {}\u{a0}: supprimez ce worktree \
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
    branch.delete()?;
    Ok(Deleted { oid: tip, tracking })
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
}
