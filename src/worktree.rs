//! Git worktrees (issue #4): list them, create one, delete one. Creating and
//! deleting write to the repository (and to the disk), on explicit user
//! action only; deleting asks for a confirmation first (see the UI).

use std::path::{Path, PathBuf};

use git2::{
    BranchType, ErrorCode, Repository, StatusOptions, WorktreeAddOptions, WorktreeLockStatus,
    WorktreePruneOptions,
};

use crate::format;
use crate::i18n;
use crate::repo::{self, RepoError};

/// A working tree of the repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorktreeInfo {
    /// Name of a linked worktree (`.git/worktrees/<name>`); `None` for the
    /// main working tree.
    pub name: Option<String>,
    pub path: PathBuf,
    /// Branch checked out, "détachée abc1234", or empty when unreadable.
    pub head: String,
    pub locked: bool,
    /// Its folder no longer exists: only the administrative files are left.
    pub missing: bool,
    /// The working tree open in Oxtree.
    pub current: bool,
}

fn err(message: impl Into<String>) -> RepoError {
    RepoError::Git(message.into())
}

/// The main repository (the one that owns `.git`), from any of its working trees.
fn main_repo(workdir: &Path) -> Result<Repository, RepoError> {
    let repo = repo::discover(workdir)?;
    if repo.is_worktree() {
        Ok(Repository::open(repo.commondir())?)
    } else {
        Ok(repo)
    }
}

/// What HEAD of a working tree shows: its branch, or "détachée <hash>".
fn head_label(repo: &Repository) -> String {
    match repo.head() {
        Ok(head) if head.is_branch() => head.shorthand().unwrap_or_default().to_string(),
        Ok(head) => head.target().map_or_else(String::new, |oid| {
            let id = oid.to_string();
            format!(
                "{} {}",
                i18n::tr("detached", "détachée"),
                &id[..id.len().min(7)]
            )
        }),
        // No commit yet: the branch HEAD points to.
        Err(e) if e.code() == ErrorCode::UnbornBranch => repo
            .find_reference("HEAD")
            .ok()
            .and_then(|r| r.symbolic_target().ok().flatten().map(str::to_string))
            .map(|t| t.trim_start_matches("refs/heads/").to_string())
            .unwrap_or_default(),
        Err(_) => String::new(),
    }
}

/// The main working tree first, then the linked ones by name.
pub fn list(workdir: &Path) -> Result<Vec<WorktreeInfo>, RepoError> {
    let open = repo::discover(workdir)?;
    let current = open.workdir().map(format::native_path);
    let is_current = |p: &Path| current.as_deref().is_some_and(|c| format::same_path(c, p));
    let main = main_repo(workdir)?;
    let mut out = Vec::new();
    if let Some(dir) = main.workdir() {
        let path = format::native_path(dir);
        out.push(WorktreeInfo {
            name: None,
            head: head_label(&main),
            locked: false,
            missing: false,
            current: is_current(&path),
            path,
        });
    }
    let names = main.worktrees()?;
    let mut names: Vec<&str> = names.iter().filter_map(|n| n.ok().flatten()).collect();
    names.sort_unstable();
    for name in names {
        let wt = main.find_worktree(name)?;
        let path = format::native_path(wt.path());
        let missing = wt.validate().is_err();
        let head = if missing {
            String::new()
        } else {
            Repository::open_from_worktree(&wt)
                .map(|r| head_label(&r))
                .unwrap_or_default()
        };
        out.push(WorktreeInfo {
            name: Some(name.to_string()),
            head,
            locked: matches!(wt.is_locked(), Ok(WorktreeLockStatus::Locked(_))),
            missing,
            current: is_current(&path),
            path,
        });
    }
    Ok(out)
}

/// Folder suggested for a new worktree of `branch`: next to the main
/// working tree, "<repository>-<branch>" ("oxtree-feat-x").
pub fn suggested_path(main_workdir: &Path, branch: &str) -> PathBuf {
    let repo_name = main_workdir
        .file_name()
        .map_or_else(|| "worktree".into(), |n| n.to_string_lossy());
    let slug = sanitize(branch);
    let name = if slug.is_empty() {
        format!("{repo_name}-worktree")
    } else {
        format!("{repo_name}-{slug}")
    };
    main_workdir
        .parent()
        .map_or_else(|| PathBuf::from(&name), |p| p.join(&name))
}

/// Letters, digits, "-", "_" and "."; anything else becomes "-".
fn sanitize(s: &str) -> String {
    let mapped: String = s
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, '-' | '_' | '.') {
                c
            } else {
                '-'
            }
        })
        .collect();
    mapped.trim_matches(['-', '.']).to_string()
}

/// Creates a worktree in the folder `path` (which must not exist yet) on
/// `branch`: an existing local branch that no working tree uses, or a new
/// branch started from HEAD of the open working tree.
pub fn create(workdir: &Path, path: &Path, branch: &str) -> Result<PathBuf, RepoError> {
    let branch = branch.trim();
    if branch.is_empty() {
        return Err(err(i18n::tr("enter a branch name", "indiquez une branche")));
    }
    if !git2::Branch::name_is_valid(branch)? {
        return Err(err(if i18n::is_fr() {
            format!("« {branch} » n'est pas un nom de branche valide")
        } else {
            format!("\"{branch}\" is not a valid branch name")
        }));
    }
    if path.as_os_str().is_empty() {
        return Err(err(i18n::tr(
            "enter the worktree folder",
            "indiquez le dossier du worktree",
        )));
    }
    // A relative path would depend on where Oxtree was started.
    if !path.is_absolute() {
        return Err(err(if i18n::is_fr() {
            format!(
                "indiquez le chemin complet du dossier (pas « {} »)",
                path.display()
            )
        } else {
            format!("enter the full folder path (not \"{}\")", path.display())
        }));
    }
    if path.exists() {
        return Err(err(if i18n::is_fr() {
            format!(
                "le dossier {} existe déjà : choisissez-en un nouveau",
                path.display()
            )
        } else {
            format!("folder {} already exists: choose a new one", path.display())
        }));
    }
    let open = repo::discover(workdir)?;
    let main = main_repo(workdir)?;
    // A unique administrative name, from the folder name.
    let base = path
        .file_name()
        .map(|n| sanitize(&n.to_string_lossy()))
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| "worktree".to_string());
    let mut name = base.clone();
    let mut n = 2;
    while main.find_worktree(&name).is_ok() || main.path().join("worktrees").join(&name).exists() {
        name = format!("{base}-{n}");
        n += 1;
    }

    let (reference, created) = match open.find_branch(branch, BranchType::Local) {
        Ok(b) => (b.into_reference(), None),
        Err(e) if e.code() == ErrorCode::NotFound => {
            // A branch of the remote ("origin/feature" for "feature"): the
            // new local branch starts there and tracks it, like `git switch`.
            let remote = remote_branch(&open, branch)?;
            let start = match &remote {
                Some(r) => open.find_reference(r)?.peel_to_commit()?,
                None => open.head().and_then(|h| h.peel_to_commit()).map_err(|_| {
                    err(i18n::tr(
                        "no commit to create the branch from",
                        "aucun commit à partir duquel créer la branche",
                    ))
                })?,
            };
            let mut b = open.branch(branch, &start, false)?;
            if let Some(r) = &remote {
                b.set_upstream(Some(r.trim_start_matches("refs/remotes/")))?;
            }
            (b.into_reference(), Some(branch))
        }
        Err(e) => return Err(e.into()),
    };
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| err(format!("{} : {e}", parent.display())))?;
    }
    let mut opts = WorktreeAddOptions::new();
    opts.reference(Some(&reference));
    match main.worktree(&name, path, Some(&opts)) {
        Ok(wt) => Ok(format::native_path(wt.path())),
        Err(e) => {
            // The folder did not exist before: whatever is there was made by
            // this attempt, and would block the next one.
            if path.exists() {
                let _ = std::fs::remove_dir_all(path);
            }
            // Do not leave the branch just made for nothing.
            if let Some(b) = created
                && let Ok(mut b) = open.find_branch(b, BranchType::Local)
            {
                let _ = b.delete();
            }
            if e.message().contains("already checked out") {
                Err(err(if i18n::is_fr() {
                    format!("la branche {branch} est déjà utilisée par un autre worktree")
                } else {
                    format!("branch {branch} is already checked out by another worktree")
                }))
            } else {
                Err(e.into())
            }
        }
    }
}

/// Deletes the linked worktree `name`: its folder (ignored files included)
/// and its administrative files. The branch stays. Refused for the working
/// tree open in Oxtree, a locked worktree, or one with changes not
/// committed (untracked files included). A worktree whose folder is gone
/// only loses its administrative files.
pub fn remove(workdir: &Path, name: &str) -> Result<(), RepoError> {
    let main = main_repo(workdir)?;
    let wt = main.find_worktree(name)?;
    let open = repo::discover(workdir)?;
    // Real paths (links, short names, "\\?\"): the open working tree, or
    // one inside the folder to delete, is never deleted.
    let real = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| format::native_path(p));
    let target = real(wt.path());
    if let Some(dir) = open.workdir() {
        let dir = real(dir);
        if format::same_path(&dir, &target) || dir.starts_with(&target) {
            return Err(err(i18n::tr(
                "this is the open worktree: open another one first",
                "c'est le worktree ouvert : ouvrez-en un autre d'abord",
            )));
        }
    }
    if main
        .workdir()
        .is_some_and(|m| format::same_path(&real(m), &target) || real(m).starts_with(&target))
    {
        return Err(err(i18n::tr(
            "this folder contains the main repository",
            "le dossier contient le dépôt principal",
        )));
    }
    if matches!(wt.is_locked()?, WorktreeLockStatus::Locked(_)) {
        return Err(err(if i18n::is_fr() {
            format!("le worktree {name} est verrouillé (git worktree unlock)")
        } else {
            format!("worktree {name} is locked (git worktree unlock)")
        }));
    }
    let mut opts = WorktreePruneOptions::new();
    if wt.validate().is_ok() {
        let repo = Repository::open_from_worktree(&wt)?;
        let mut status = StatusOptions::new();
        status.include_untracked(true).include_ignored(false);
        if !repo.statuses(Some(&mut status))?.is_empty() {
            return Err(err(if i18n::is_fr() {
                format!(
                    "le worktree {name} a des modifications non commitées : \
                     commitez-les ou annulez-les d'abord"
                )
            } else {
                format!(
                    "worktree {name} has uncommitted changes: \
                     commit or discard them first"
                )
            }));
        }
        // A detached HEAD may hold commits no branch has: they would be lost.
        if repo.head_detached()?
            && let Some(head) = repo.head()?.target()
            && !reachable_from_refs(&repo, head)?
        {
            return Err(err(if i18n::is_fr() {
                format!(
                    "le worktree {name} est sur une HEAD détachée dont les commits ne sont \
                     dans aucune branche : créez une branche d'abord"
                )
            } else {
                format!(
                    "worktree {name} is on a detached HEAD whose commits are not \
                     on any branch: create a branch first"
                )
            }));
        }
        opts.valid(true).working_tree(true);
    }
    wt.prune(Some(&mut opts))?;
    Ok(())
}

/// Full name of a remote branch for `branch` ("refs/remotes/origin/x"),
/// "origin" first.
fn remote_branch(repo: &Repository, branch: &str) -> Result<Option<String>, RepoError> {
    let mut found = Vec::new();
    for b in repo.branches(Some(BranchType::Remote))? {
        let (b, _) = b?;
        let reference = b.get();
        if let (Ok(full), Ok(short)) = (reference.name(), reference.shorthand())
            && short
                .split_once('/')
                .is_some_and(|(_, rest)| rest == branch)
        {
            found.push((short.starts_with("origin/"), full.to_string()));
        }
    }
    found.sort();
    Ok(found.pop().map(|(_, full)| full))
}

/// Is `commit` one of the commits of a branch, a remote branch or a tag?
fn reachable_from_refs(repo: &Repository, commit: git2::Oid) -> Result<bool, RepoError> {
    for r in repo.references()? {
        let r = r?;
        if r.name().is_ok_and(|n| n == "HEAD") || r.is_note() {
            continue;
        }
        let Ok(target) = r.peel_to_commit() else {
            continue;
        };
        let tip = target.id();
        if tip == commit || repo.graph_descendant_of(tip, commit)? {
            return Ok(true);
        }
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn repo_with_commit(name: &str) -> (PathBuf, PathBuf) {
        let root = std::env::temp_dir().join(format!("oxtree-wt-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let dir = root.join("main");
        fs::create_dir_all(&dir).expect("mkdir");
        let repo = Repository::init(&dir).expect("init");
        let sig = git2::Signature::now("T", "t@t").expect("sig");
        fs::write(dir.join("a.txt"), "1\n").expect("write");
        let mut index = repo.index().expect("index");
        index.add_path(Path::new("a.txt")).expect("add");
        index.write().expect("write index");
        let tree = repo
            .find_tree(index.write_tree().expect("tree"))
            .expect("find tree");
        repo.commit(Some("HEAD"), &sig, &sig, "first", &tree, &[])
            .expect("commit");
        (root, dir)
    }

    #[test]
    fn suggested_paths() {
        let main = Path::new("/home/moi/oxtree");
        assert_eq!(
            suggested_path(main, "feat/x"),
            PathBuf::from("/home/moi/oxtree-feat-x")
        );
        assert_eq!(
            suggested_path(main, ""),
            PathBuf::from("/home/moi/oxtree-worktree")
        );
        assert_eq!(sanitize("../a b/"), "a-b");
    }

    #[test]
    fn create_list_remove() {
        let (root, dir) = repo_with_commit("cycle");
        let wt_dir = root.join("main-feat-x");
        let made = create(&dir, &wt_dir, "feat/x").expect("create on a new branch");
        assert!(made.join("a.txt").exists(), "checked out");

        let all = list(&dir).expect("list");
        assert_eq!(all.len(), 2);
        assert!(all[0].name.is_none() && all[0].current);
        assert_eq!(all[1].head, "feat/x");
        assert!(!all[1].current && !all[1].missing);
        // Seen from the linked worktree: the same list, the other one current.
        let from_wt = list(&wt_dir).expect("list from the worktree");
        assert!(from_wt[1].current && !from_wt[0].current);

        // A branch used by a worktree, a folder that exists: refused.
        assert!(create(&dir, &root.join("other"), "feat/x").is_err());
        assert!(create(&dir, &wt_dir, "feat/y").is_err());
        assert!(create(&dir, &root.join("bad"), "a..b").is_err());
        assert!(create(&dir, Path::new("relative"), "feat/r").is_err());

        // Changes not committed: kept.
        let name = all[1].name.clone().expect("linked");
        fs::write(wt_dir.join("new.txt"), "x").expect("write");
        assert!(remove(&dir, &name).is_err());
        assert!(wt_dir.join("new.txt").exists());
        // The open working tree: kept.
        assert!(remove(&wt_dir, &name).is_err());

        fs::remove_file(wt_dir.join("new.txt")).expect("rm");
        remove(&dir, &name).expect("remove");
        assert!(!wt_dir.exists(), "folder deleted");
        assert_eq!(list(&dir).expect("list").len(), 1);
        let repo = Repository::open(&dir).expect("open");
        assert!(
            repo.find_branch("feat/x", BranchType::Local).is_ok(),
            "branch kept"
        );

        // A detached HEAD with a commit no branch has: kept.
        let lone = root.join("lone");
        create(&dir, &lone, "feat/lone").expect("create");
        let wrepo = Repository::open(&lone).expect("open");
        let sig = git2::Signature::now("T", "t@t").expect("sig");
        let parent = wrepo
            .head()
            .expect("head")
            .peel_to_commit()
            .expect("commit");
        let tree = parent.tree().expect("tree");
        let orphan = wrepo
            .commit(None, &sig, &sig, "lone", &tree, &[&parent])
            .expect("commit");
        wrepo.set_head_detached(orphan).expect("detach");
        let lone_name = list(&dir).expect("list")[1].name.clone().expect("linked");
        assert!(remove(&dir, &lone_name).is_err(), "orphan commit kept");
        // On a commit of a branch, detached: deleted.
        wrepo.set_head_detached(parent.id()).expect("detach");
        remove(&dir, &lone_name).expect("remove detached");

        // A worktree whose folder was deleted by hand: listed as missing,
        // then forgotten.
        let gone = root.join("gone");
        create(&dir, &gone, "feat/z").expect("create");
        fs::remove_dir_all(&gone).expect("rm -r");
        let all = list(&dir).expect("list");
        assert!(all[1].missing);
        remove(&dir, all[1].name.as_deref().expect("linked")).expect("prune");
        assert_eq!(list(&dir).expect("list").len(), 1);
        let _ = fs::remove_dir_all(&root);
    }
}
