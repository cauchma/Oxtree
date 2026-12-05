//! Merge preview (T-014): what merging a ref into a local branch would do,
//! computed in memory. Read-only, like the rest of `repo`.

use std::collections::BTreeSet;
use std::path::Path;

use git2::{ErrorCode, Oid, Repository, StatusOptions};

use super::{RepoError, discover, lossy};

/// How the merge would go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MergeKind {
    /// The target already contains the source.
    UpToDate,
    /// The target only lacks commits: its ref moves forward.
    FastForward,
    /// A merge commit is needed.
    Merge,
}

/// Merge of `source` into the local branch `target`, as seen now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergePreview {
    pub source: String,
    pub target: String,
    /// Tips when the preview was made: checked again before writing.
    pub source_oid: Oid,
    pub target_oid: Oid,
    pub kind: MergeKind,
    /// Commits of the source the target lacks.
    pub incoming: usize,
    /// Commits of the target the source lacks (what the swap would bring).
    pub reverse: usize,
    /// Files the in-memory merge leaves in conflict.
    pub conflicts: Vec<String>,
    /// The target is the checked-out branch of this working tree.
    pub target_is_head: bool,
    /// Tracked files modified or staged (untracked ones aside).
    pub dirty: Vec<String>,
    /// Of `dirty`, those the merge touches.
    pub overlap: Vec<String>,
    /// `merge.ff` is `false`: a merge commit even when fast-forward works.
    pub no_ff: bool,
}

/// Previews merging `source_ref` (a full ref name, or anything
/// `revparse_single` reads) into the local branch `target`.
pub fn merge_preview(
    workdir: &Path,
    source_ref: &str,
    target: &str,
) -> Result<MergePreview, RepoError> {
    let repo = discover(workdir)?;
    // The in-memory merge writes the blobs it merges: kept in memory (a
    // backend of highest priority), nothing reaches .git/objects.
    let odb = repo.odb()?;
    let _mempack = odb.add_new_mempack_backend(1000)?;
    let source_oid = repo.revparse_single(source_ref)?.peel_to_commit()?.id();
    let target_ref = format!("refs/heads/{target}");
    let target_oid = repo.find_reference(&target_ref)?.peel_to_commit()?.id();
    let (incoming, reverse) = repo.graph_ahead_behind(source_oid, target_oid)?;
    let kind = if incoming == 0 {
        MergeKind::UpToDate
    } else if reverse == 0 {
        MergeKind::FastForward
    } else {
        MergeKind::Merge
    };
    let mut conflicts = Vec::new();
    if kind == MergeKind::Merge {
        let ours = repo.find_commit(target_oid)?;
        let theirs = repo.find_commit(source_oid)?;
        let index = repo.merge_commits(&ours, &theirs, None)?;
        if index.has_conflicts() {
            let mut paths = BTreeSet::new();
            for c in index.conflicts()? {
                let c = c?;
                if let Some(e) = c.our.or(c.their).or(c.ancestor) {
                    paths.insert(lossy(&e.path));
                }
            }
            conflicts = paths.into_iter().collect();
        }
    }
    let target_is_head = repo
        .head()
        .ok()
        .is_some_and(|h| h.name().ok() == Some(target_ref.as_str()));
    let dirty = if repo.is_bare() {
        Vec::new()
    } else {
        tracked_changes(&repo)?
    };
    let overlap = if target_is_head && !dirty.is_empty() && kind != MergeKind::UpToDate {
        let touched = touched_files(&repo, source_oid, target_oid)?;
        dirty
            .iter()
            .filter(|p| touched.contains(p.as_str()))
            .cloned()
            .collect()
    } else {
        Vec::new()
    };
    Ok(MergePreview {
        source: source_ref.to_string(),
        target: target.to_string(),
        source_oid,
        target_oid,
        kind,
        incoming,
        reverse,
        conflicts,
        target_is_head,
        dirty,
        overlap,
        no_ff: no_ff(&repo),
    })
}

/// Local branch that is the repository's default one: `init.defaultBranch`,
/// then `main`, then `master`, the first that exists.
pub fn default_branch(workdir: &Path) -> Option<String> {
    let repo = discover(workdir).ok()?;
    let configured = repo
        .config()
        .ok()
        .and_then(|c| c.get_string("init.defaultBranch").ok());
    configured
        .into_iter()
        .chain(["main".to_string(), "master".to_string()])
        .find(|n| {
            repo.find_reference(&format!("refs/heads/{n}"))
                .is_ok_and(|r| r.is_branch())
        })
}

/// Tracked files of the working tree at `workdir` with a change, staged or
/// not (untracked ones aside).
pub fn tracked_changes_at(workdir: &Path) -> Result<Vec<String>, RepoError> {
    tracked_changes(&discover(workdir)?)
}

/// Files changed here (tracked changes, staged or not, and untracked
/// files) that differ between HEAD and `target`: git would refuse to switch
/// to it rather than overwrite them. Read-only.
pub fn switch_blockers(workdir: &Path, target: Oid) -> Result<Vec<String>, RepoError> {
    let repo = discover(workdir)?;
    let mut opts = StatusOptions::new();
    opts.include_untracked(true)
        .recurse_untracked_dirs(true)
        .include_ignored(false);
    let changed: Vec<String> = repo
        .statuses(Some(&mut opts))?
        .iter()
        .map(|e| lossy(e.path_bytes()))
        .collect();
    if changed.is_empty() {
        return Ok(Vec::new());
    }
    let head = repo.head().ok().and_then(|h| h.peel_to_tree().ok());
    let tree = repo.find_commit(target)?.tree()?;
    let diff = repo.diff_tree_to_tree(head.as_ref(), Some(&tree), None)?;
    let mut differ = BTreeSet::new();
    for d in diff.deltas() {
        for f in [d.old_file(), d.new_file()] {
            if let Some(p) = f.path_bytes() {
                differ.insert(lossy(p));
            }
        }
    }
    Ok(blocking(changed, &differ))
}

/// The changed files among those that differ on the target.
pub(crate) fn blocking(changed: Vec<String>, differ: &BTreeSet<String>) -> Vec<String> {
    changed.into_iter().filter(|p| differ.contains(p)).collect()
}

/// `merge.ff` set to false (git's boolean spellings).
fn no_ff(repo: &Repository) -> bool {
    repo.config()
        .ok()
        .and_then(|c| c.get_string("merge.ff").ok())
        .is_some_and(|v| {
            matches!(
                v.trim().to_ascii_lowercase().as_str(),
                "false" | "no" | "off" | "0"
            )
        })
}

/// Tracked files with a change, staged or not.
fn tracked_changes(repo: &Repository) -> Result<Vec<String>, RepoError> {
    let mut opts = StatusOptions::new();
    opts.include_untracked(false).include_ignored(false);
    let statuses = match repo.statuses(Some(&mut opts)) {
        Ok(s) => s,
        Err(e) if e.code() == ErrorCode::BareRepo => return Ok(Vec::new()),
        Err(e) => return Err(e.into()),
    };
    let mut out: Vec<String> = statuses
        .iter()
        .filter(|s| !s.status().is_empty() && !s.status().is_ignored())
        .map(|s| lossy(s.path_bytes()))
        .collect();
    out.sort();
    out.dedup();
    Ok(out)
}

/// Files the source changed since the merge base: those the merge brings.
fn touched_files(
    repo: &Repository,
    source: Oid,
    target: Oid,
) -> Result<BTreeSet<String>, RepoError> {
    let base = repo.merge_base(source, target)?;
    let old = repo.find_commit(base)?.tree()?;
    let new = repo.find_commit(source)?.tree()?;
    let diff = repo.diff_tree_to_tree(Some(&old), Some(&new), None)?;
    let mut out = BTreeSet::new();
    for d in diff.deltas() {
        for f in [d.old_file(), d.new_file()] {
            if let Some(p) = f.path_bytes() {
                out.insert(lossy(p));
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repo::testutil::TempRepo;

    #[test]
    fn a_change_to_a_file_that_differs_on_the_target_blocks_the_switch() {
        let mut t = TempRepo::new("blockers");
        let a = t.commit(
            Some("refs/heads/main"),
            "a",
            &[],
            &[("config.txt", "1\n"), ("other.txt", "x\n")],
        );
        let b = t.commit(Some("refs/heads/feat"), "b", &[a], &[("config.txt", "2\n")]);
        t.repo.set_head("refs/heads/main").expect("head");
        t.repo
            .checkout_head(Some(git2::build::CheckoutBuilder::new().force()))
            .expect("checkout");
        // Not changed here: nothing in the way.
        assert!(switch_blockers(&t.dir, b).expect("read").is_empty());
        // Changed here, the same on feat: it comes along.
        std::fs::write(t.dir.join("other.txt"), "y\n").expect("write");
        assert!(switch_blockers(&t.dir, b).expect("read").is_empty());
        // Changed here and different on feat: git would refuse.
        std::fs::write(t.dir.join("config.txt"), "3\n").expect("write");
        assert_eq!(switch_blockers(&t.dir, b).expect("read"), ["config.txt"]);
    }

    /// main: a <- b (HEAD, checked out on disk); feat: b <- c.
    fn setup(name: &str) -> (TempRepo, Oid, Oid, Oid) {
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
        (t, a, b, c)
    }

    #[test]
    fn fast_forward_and_its_reverse() {
        let (t, _, b, c) = setup("pv-ff");
        let p = merge_preview(&t.dir, "refs/heads/feat", "main").expect("preview");
        assert_eq!(p.kind, MergeKind::FastForward);
        assert_eq!((p.incoming, p.reverse), (1, 0));
        assert_eq!((p.source_oid, p.target_oid), (c, b));
        assert!(p.target_is_head && p.conflicts.is_empty() && p.dirty.is_empty());
        assert!(!p.no_ff);
        // main into feat: already up to date, the swap brings 1 commit.
        let p = merge_preview(&t.dir, "refs/heads/main", "feat").expect("reverse");
        assert_eq!(p.kind, MergeKind::UpToDate);
        assert_eq!((p.incoming, p.reverse), (0, 1));
        assert!(!p.target_is_head);
    }

    #[test]
    fn clean_merge_and_conflicts() {
        let (mut t, _, b, _) = setup("pv-merge");
        // main moves on another file: a clean merge.
        let d = t.commit(Some("refs/heads/main"), "d", &[b], &[("h", "1\n")]);
        let p = merge_preview(&t.dir, "refs/heads/feat", "main").expect("preview");
        assert_eq!(p.kind, MergeKind::Merge);
        assert_eq!((p.incoming, p.reverse), (1, 1));
        assert!(p.conflicts.is_empty());
        // Both change g: a conflict on g.
        t.commit(Some("refs/heads/main"), "e", &[d], &[("g", "3\n")]);
        let p = merge_preview(&t.dir, "refs/heads/feat", "main").expect("preview");
        assert_eq!(p.conflicts, vec!["g".to_string()]);
    }

    fn loose_objects(t: &TempRepo) -> usize {
        std::fs::read_dir(t.repo.path().join("objects"))
            .expect("objects")
            .flatten()
            .filter(|d| d.file_name().len() == 2)
            .map(|d| std::fs::read_dir(d.path()).map_or(0, Iterator::count))
            .sum()
    }

    #[test]
    fn preview_writes_no_object() {
        let mut t = TempRepo::new("pv-nowrite");
        let lines = |a: &str, z: &str| format!("{a}\n2\n3\n4\n5\n6\n7\n8\n{z}\n");
        let a = t.commit(
            Some("refs/heads/main"),
            "a",
            &[],
            &[("f", &lines("1", "9"))],
        );
        t.commit(
            Some("refs/heads/main"),
            "b",
            &[a],
            &[("f", &lines("x", "9"))],
        );
        t.commit(
            Some("refs/heads/feat"),
            "c",
            &[a],
            &[("f", &lines("1", "y"))],
        );
        let before = loose_objects(&t);
        let p = merge_preview(&t.dir, "refs/heads/feat", "main").expect("preview");
        assert_eq!(p.kind, MergeKind::Merge);
        assert!(p.conflicts.is_empty());
        assert_eq!(loose_objects(&t), before);
    }

    #[test]
    fn local_changes_overlap() {
        let (t, _, _, _) = setup("pv-dirty");
        // f is not touched by feat: modified, no overlap.
        std::fs::write(t.dir.join("f"), "local\n").expect("write");
        let p = merge_preview(&t.dir, "refs/heads/feat", "main").expect("preview");
        assert_eq!(p.dirty, vec!["f".to_string()]);
        assert!(p.overlap.is_empty());
        // g is: overlap.
        std::fs::write(t.dir.join("g"), "local\n").expect("write");
        let p = merge_preview(&t.dir, "refs/heads/feat", "main").expect("preview");
        assert_eq!(p.overlap, vec!["g".to_string()]);
        // Untracked files do not count.
        std::fs::write(t.dir.join("new"), "x\n").expect("write");
        let p = merge_preview(&t.dir, "refs/heads/feat", "main").expect("preview");
        assert_eq!(p.dirty.len(), 2);
    }

    #[test]
    fn merge_ff_config_and_default_branch() {
        let (t, _, _, _) = setup("pv-config");
        assert_eq!(default_branch(&t.dir).as_deref(), Some("main"));
        let mut config = t.repo.config().expect("config");
        config.set_str("merge.ff", "false").expect("set");
        config.set_str("init.defaultBranch", "feat").expect("set");
        let p = merge_preview(&t.dir, "refs/heads/feat", "main").expect("preview");
        assert!(p.no_ff);
        assert_eq!(default_branch(&t.dir).as_deref(), Some("feat"));
        config.set_str("init.defaultBranch", "gone").expect("set");
        assert_eq!(default_branch(&t.dir).as_deref(), Some("main"));
    }

    #[test]
    fn missing_target_is_an_error() {
        let (t, _, _, _) = setup("pv-missing");
        assert!(merge_preview(&t.dir, "refs/heads/feat", "nope").is_err());
    }
}
