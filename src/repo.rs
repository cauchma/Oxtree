//! Read-only access to a git repository: commits, refs, stashes, diffs.
//!
//! Everything here opens the repository by path so it can run on a
//! background thread; the UI never holds a `git2::Repository`.

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::path::{Path, PathBuf};

use crate::format;
use crate::i18n;

use git2::{BranchType, Delta, DiffFindOptions, DiffOptions, Oid, Repository, Sort};

mod preview;
pub use preview::{
    MergeKind, MergePreview, default_branch, merge_preview, switch_blockers, tracked_changes_at,
};

/// Errors surfaced to the user.
#[derive(Debug, Clone)]
pub enum RepoError {
    NotARepo(String),
    Git(String),
}

impl fmt::Display for RepoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RepoError::NotARepo(path) => {
                if i18n::is_fr() {
                    write!(
                        f,
                        "« {path} » n'est pas un dépôt git (ni un de ses sous-dossiers)."
                    )
                } else {
                    write!(
                        f,
                        "\"{path}\" is not a Git repository (or any of its subdirectories)."
                    )
                }
            }
            RepoError::Git(msg) => {
                write!(f, "{}: {msg}", i18n::tr("Git error", "Erreur git"))
            }
        }
    }
}

impl From<git2::Error> for RepoError {
    fn from(err: git2::Error) -> Self {
        RepoError::Git(err.message().to_string())
    }
}

/// One commit, as needed by the graph and the list.
#[derive(Debug, Clone)]
pub struct CommitInfo {
    pub oid: Oid,
    pub short: String,
    pub summary: String,
    pub message: String,
    pub author: String,
    pub email: String,
    /// Seconds since the Unix epoch.
    pub time: i64,
    /// Offset from UTC in minutes.
    pub offset_minutes: i32,
    /// Indices of the parents in the commit list (parents outside the walk are dropped).
    pub parents: Vec<usize>,
}

impl CommitInfo {
    pub fn is_merge(&self) -> bool {
        self.parents.len() > 1
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefKind {
    Local,
    Remote,
    Tag,
}

#[derive(Debug, Clone)]
pub struct RefInfo {
    /// Short name (`main`, `origin/main`, `v1.0`).
    pub name: String,
    pub kind: RefKind,
    /// Index of the commit the ref points to.
    pub target: usize,
    /// Local branches only: (ahead, behind) relative to the upstream.
    pub ahead_behind: Option<(usize, usize)>,
    /// Local branches only: upstream short name.
    pub upstream: Option<String>,
    /// True for the branch HEAD points to.
    pub is_head: bool,
    /// Remote branches only: the remote it belongs to (`None` when no
    /// configured remote's fetch refspec maps to it).
    pub remote: Option<String>,
}

#[derive(Debug, Clone)]
pub struct StashInfo {
    pub index: usize,
    /// Its reflog message ("On main: words", "WIP on main: abc1234 subject").
    pub message: String,
    /// The stash commit (names it whatever its index becomes).
    pub oid: Oid,
    /// Short hash of its base (the commit it was made on) and that commit
    /// in the graph, when loaded.
    pub base_short: String,
    pub base: Option<usize>,
    /// When it was made (seconds since the epoch) and its UTC offset.
    pub time: i64,
    pub offset_minutes: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HeadState {
    /// HEAD points to a branch with at least one commit.
    Branch { name: String, target: usize },
    /// Detached HEAD.
    Detached { target: usize },
    /// Branch without any commit yet (empty repository).
    Unborn { name: String },
}

impl HeadState {
    pub fn target(&self) -> Option<usize> {
        match self {
            HeadState::Branch { target, .. } | HeadState::Detached { target } => Some(*target),
            HeadState::Unborn { .. } => None,
        }
    }
}

/// Snapshot of the repository loaded at startup.
#[derive(Debug, Clone)]
pub struct RepoData {
    pub workdir: PathBuf,
    pub display_path: String,
    pub commits: Vec<CommitInfo>,
    pub refs: Vec<RefInfo>,
    pub stashes: Vec<StashInfo>,
    pub head: HeadState,
    /// Commit index -> indices into `refs`.
    pub refs_by_commit: HashMap<usize, Vec<usize>>,
    /// Branches checked out before, latest first (HEAD's reflog), for the
    /// branch selector's RECENT section.
    pub recent: Vec<String>,
}

/// Lossy conversion for paths and names that may not be UTF-8.
pub fn lossy(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn short_hash(oid: Oid) -> String {
    let s = oid.to_string();
    s.chars().take(7).collect()
}

/// Finds the repository containing `path` (works from a sub-folder).
pub fn discover(path: &Path) -> Result<Repository, RepoError> {
    Repository::discover(path).map_err(|_| RepoError::NotARepo(path.to_string_lossy().into_owned()))
}

/// The editor git would use (`core.editor` of the repository or the user,
/// then `VISUAL`, then `EDITOR`), as written: a command line. `GIT_EDITOR`
/// is left out: tools set it to `true` to skip the editor.
pub fn editor(path: &Path) -> Option<String> {
    let configured = discover(path)
        .ok()
        .and_then(|r| r.config().ok())
        .and_then(|c| c.get_string("core.editor").ok());
    configured
        .into_iter()
        .chain(
            ["VISUAL", "EDITOR"]
                .iter()
                .filter_map(|v| std::env::var(v).ok()),
        )
        .find(|e| !e.trim().is_empty())
}

/// Folder of the repository containing `path` (`RepoData::workdir`), to
/// check a folder before switching to it.
pub fn workdir_of(path: &Path) -> Result<PathBuf, RepoError> {
    let repo = discover(path)?;
    Ok(format::native_path(
        repo.workdir().unwrap_or_else(|| repo.path()),
    ))
}

/// Loads commits, refs and stashes. Read-only.
pub fn load(path: &Path) -> Result<RepoData, RepoError> {
    let mut repo = discover(path)?;
    let workdir = format::native_path(repo.workdir().unwrap_or_else(|| repo.path()));
    let display_path = workdir
        .to_string_lossy()
        .trim_end_matches(['/', '\\'])
        .to_string();

    // Stashes need `&mut Repository` but only read the reflog.
    let mut stashes = Vec::new();
    let mut stash_bases = Vec::new();
    repo.stash_foreach(|index, message, oid| {
        stashes.push(StashInfo {
            index,
            message: message.to_string(),
            oid: *oid,
            base_short: String::new(),
            base: None,
            time: 0,
            offset_minutes: 0,
        });
        true
    })?;
    for s in &mut stashes {
        let commit = repo.find_commit(s.oid)?;
        s.time = commit.time().seconds();
        s.offset_minutes = commit.time().offset_minutes();
        let base = commit.parent_id(0).ok();
        if let Some(b) = base {
            s.base_short = b.to_string().chars().take(7).collect();
        }
        stash_bases.push(base);
    }

    // Collect ref targets first; they are the starting points of the walk.
    struct RawRef {
        name: String,
        kind: RefKind,
        oid: Oid,
        upstream: Option<(String, Oid)>,
        is_head: bool,
        remote: Option<String>,
    }
    let head_ref = repo.head().ok();
    let head_branch_name = head_ref
        .as_ref()
        .filter(|r| r.is_branch())
        .map(|r| lossy(r.shorthand_bytes()));

    let mut raw_refs = Vec::new();
    for branch in repo.branches(None)? {
        let (branch, kind) = branch?;
        let reference = branch.get();
        let Some(oid) = reference.resolve().ok().and_then(|r| r.target()) else {
            continue;
        };
        let name = lossy(branch.name_bytes()?);
        if kind == BranchType::Remote && name.ends_with("/HEAD") {
            continue;
        }
        // "origin/feat/x" alone does not tell where the remote name ends.
        let remote = if kind == BranchType::Remote {
            reference
                .name()
                .ok()
                .and_then(|full| repo.branch_remote_name(full).ok())
                .and_then(|buf| buf.as_str().ok().map(str::to_string))
        } else {
            None
        };
        let upstream = if kind == BranchType::Local {
            branch.upstream().ok().and_then(|up| {
                let up_name = up.name_bytes().ok().map(lossy)?;
                let up_oid = up.get().target()?;
                Some((up_name, up_oid))
            })
        } else {
            None
        };
        let is_head =
            kind == BranchType::Local && head_branch_name.as_deref() == Some(name.as_str());
        raw_refs.push(RawRef {
            name,
            kind: if kind == BranchType::Local {
                RefKind::Local
            } else {
                RefKind::Remote
            },
            oid,
            upstream,
            is_head,
            remote,
        });
    }
    repo.tag_foreach(|oid, name| {
        let name = lossy(name);
        let name = name.strip_prefix("refs/tags/").unwrap_or(&name).to_string();
        raw_refs.push(RawRef {
            name,
            kind: RefKind::Tag,
            oid,
            upstream: None,
            is_head: false,
            remote: None,
        });
        true
    })?;
    // Peel annotated tags to their commit.
    for r in raw_refs.iter_mut().filter(|r| r.kind == RefKind::Tag) {
        if let Ok(obj) = repo.find_object(r.oid, None)
            && let Ok(commit) = obj.peel_to_commit()
        {
            r.oid = commit.id();
        }
    }
    raw_refs.retain(|r| repo.find_commit(r.oid).is_ok());

    let head_oid = head_ref
        .as_ref()
        .and_then(|r| r.peel_to_commit().ok())
        .map(|c| c.id());

    // Revwalk from every ref and HEAD.
    let mut walk = repo.revwalk()?;
    // Branch by branch (`git log --topo-order`), not by date: under a merge
    // come the commits it brought, instead of those of other branches made at
    // the same time.
    walk.set_sorting(Sort::TOPOLOGICAL)?;
    // The latest branch comes first: given last, as libgit2 starts from the
    // last tip it was given.
    let mut tips: Vec<(i64, Oid)> = raw_refs
        .iter()
        .map(|r| r.oid)
        .chain(head_oid)
        .collect::<HashSet<_>>()
        .into_iter()
        .map(|oid| Ok((repo.find_commit(oid)?.time().seconds(), oid)))
        .collect::<Result<_, git2::Error>>()?;
    tips.sort_unstable();
    for (_, oid) in tips {
        walk.push(oid)?;
    }
    let oids: Vec<Oid> = walk.collect::<Result<_, _>>()?;
    let index_of: HashMap<Oid, usize> = oids.iter().enumerate().map(|(i, o)| (*o, i)).collect();

    let mut commits = Vec::with_capacity(oids.len());
    for oid in &oids {
        let commit = repo.find_commit(*oid)?;
        let message = lossy(commit.message_bytes());
        let summary = message.lines().next().unwrap_or("").trim().to_string();
        let author = commit.author();
        let time = commit.time();
        let parents = commit
            .parent_ids()
            .filter_map(|p| index_of.get(&p).copied())
            .collect();
        commits.push(CommitInfo {
            oid: *oid,
            short: short_hash(*oid),
            summary,
            message,
            author: lossy(author.name_bytes()),
            email: lossy(author.email_bytes()),
            time: time.seconds(),
            offset_minutes: time.offset_minutes(),
            parents,
        });
    }

    let head = match (&head_ref, head_oid.and_then(|o| index_of.get(&o).copied())) {
        (Some(r), Some(target)) if r.is_branch() => HeadState::Branch {
            name: lossy(r.shorthand_bytes()),
            target,
        },
        (Some(_), Some(target)) => HeadState::Detached { target },
        _ => HeadState::Unborn {
            name: unborn_branch_name(&repo),
        },
    };

    let mut refs = Vec::new();
    for r in raw_refs {
        let Some(&target) = index_of.get(&r.oid) else {
            continue;
        };
        let (upstream, ahead_behind) = match r.upstream {
            Some((name, up_oid)) => {
                let ab = repo.graph_ahead_behind(r.oid, up_oid).ok();
                (Some(name), ab)
            }
            None => (None, None),
        };
        refs.push(RefInfo {
            name: r.name,
            kind: r.kind,
            target,
            ahead_behind,
            upstream,
            is_head: r.is_head,
            remote: r.remote,
        });
    }
    // By name, the checked-out branch in its place (not first): a switch
    // does not reorder the sidebar.
    refs.sort_by(|a, b| {
        let rank = |r: &RefInfo| match r.kind {
            RefKind::Local => 0,
            RefKind::Remote => 1,
            RefKind::Tag => 2,
        };
        rank(a).cmp(&rank(b)).then_with(|| match a.kind {
            // Newest tags first.
            RefKind::Tag => commits[b.target].time.cmp(&commits[a.target].time),
            _ => a.name.cmp(&b.name),
        })
    });
    let mut refs_by_commit: HashMap<usize, Vec<usize>> = HashMap::new();
    for (i, r) in refs.iter().enumerate() {
        refs_by_commit.entry(r.target).or_default().push(i);
    }

    // A missing reflog (new repository, `core.logAllRefUpdates` off): none.
    let locals: Vec<&str> = refs
        .iter()
        .filter(|r| r.kind == RefKind::Local)
        .map(|r| r.name.as_str())
        .collect();
    let current = match &head {
        HeadState::Branch { name, .. } | HeadState::Unborn { name } => Some(name.as_str()),
        HeadState::Detached { .. } => None,
    };
    let recent = repo
        .reflog("HEAD")
        .map(|log| {
            recent_branches(
                log.iter()
                    .filter_map(|e| e.message().ok().flatten().map(str::to_string)),
                &locals,
                current,
            )
        })
        .unwrap_or_default();

    for (s, base) in stashes.iter_mut().zip(stash_bases) {
        s.base = base.and_then(|b| index_of.get(&b).copied());
    }

    Ok(RepoData {
        workdir,
        display_path,
        commits,
        refs,
        stashes,
        head,
        refs_by_commit,
        recent,
    })
}

/// Branches left by the checkouts of a reflog (newest entry first:
/// "checkout: moving from A to B" gives A): only local branches that still
/// exist (`locals`), not the `current` one, without repeats, at most 10.
pub(crate) fn recent_branches(
    messages: impl Iterator<Item = String>,
    locals: &[&str],
    current: Option<&str>,
) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for m in messages {
        let Some(rest) = m.strip_prefix("checkout: moving from ") else {
            continue;
        };
        let Some((from, _)) = rest.rsplit_once(" to ") else {
            continue;
        };
        if locals.contains(&from) && current != Some(from) && !out.iter().any(|o| o == from) {
            out.push(from.to_string());
            if out.len() == 10 {
                break;
            }
        }
    }
    out
}

fn unborn_branch_name(repo: &Repository) -> String {
    repo.find_reference("HEAD")
        .ok()
        .and_then(|r| r.symbolic_target_bytes().map(lossy))
        .map(|s| s.strip_prefix("refs/heads/").unwrap_or(&s).to_string())
        .unwrap_or_else(|| "main".to_string())
}

/// Change status of a file in a commit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileStatus {
    Added,
    Modified,
    Deleted,
    Renamed,
}

impl FileStatus {
    pub fn letter(self) -> &'static str {
        match self {
            FileStatus::Added => "A",
            FileStatus::Modified => "M",
            FileStatus::Deleted => "D",
            FileStatus::Renamed => "R",
        }
    }
}

#[derive(Debug, Clone)]
pub struct FileChange {
    pub status: FileStatus,
    pub path: String,
    pub old_path: Option<String>,
    pub additions: usize,
    pub deletions: usize,
    pub binary: bool,
}

#[derive(Debug, Clone)]
pub struct CommitDetail {
    pub oid: Oid,
    pub files: Vec<FileChange>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineKind {
    Context,
    Added,
    Removed,
    Hunk,
}

#[derive(Debug, Clone)]
pub struct DiffLine {
    pub kind: LineKind,
    pub old_no: Option<u32>,
    pub new_no: Option<u32>,
    pub text: String,
}

#[derive(Debug, Clone)]
pub struct FileDiff {
    pub oid: Oid,
    pub path: String,
    pub binary: bool,
    pub lines: Vec<DiffLine>,
    pub truncated: bool,
}

/// Maximum number of diff lines kept for display.
pub(crate) const MAX_DIFF_LINES: usize = 4000;

fn commit_diff<'r>(
    repo: &'r Repository,
    oid: Oid,
    pathspec: Option<&str>,
) -> Result<git2::Diff<'r>, RepoError> {
    let commit = repo.find_commit(oid)?;
    let new_tree = commit.tree()?;
    let old_tree = match commit.parent(0) {
        Ok(parent) => Some(parent.tree()?),
        Err(_) => None,
    };
    let mut opts = DiffOptions::new();
    if let Some(p) = pathspec {
        opts.pathspec(p).disable_pathspec_match(true);
    }
    let mut diff = repo.diff_tree_to_tree(old_tree.as_ref(), Some(&new_tree), Some(&mut opts))?;
    if pathspec.is_none() {
        let mut find = DiffFindOptions::new();
        find.renames(true);
        diff.find_similar(Some(&mut find))?;
    }
    Ok(diff)
}

fn delta_path(delta: &git2::DiffDelta<'_>) -> String {
    delta
        .new_file()
        .path_bytes()
        .or_else(|| delta.old_file().path_bytes())
        .map(lossy)
        .unwrap_or_default()
}

/// Files changed by a commit (against its first parent).
pub fn commit_detail(workdir: &Path, oid: Oid) -> Result<CommitDetail, RepoError> {
    let repo = discover(workdir)?;
    let diff = commit_diff(&repo, oid, None)?;
    let mut files = Vec::new();
    for i in 0..diff.deltas().len() {
        let Some(delta) = diff.get_delta(i) else {
            continue;
        };
        let status = match delta.status() {
            Delta::Added | Delta::Copied => FileStatus::Added,
            Delta::Deleted => FileStatus::Deleted,
            Delta::Renamed => FileStatus::Renamed,
            _ => FileStatus::Modified,
        };
        let path = delta_path(&delta);
        let old_path = if status == FileStatus::Renamed {
            delta.old_file().path_bytes().map(lossy)
        } else {
            None
        };
        let (mut additions, mut deletions, mut binary) = (0, 0, delta.flags().is_binary());
        if let Ok(Some(patch)) = git2::Patch::from_diff(&diff, i) {
            if let Ok((_, add, del)) = patch.line_stats() {
                additions = add;
                deletions = del;
            }
            binary |= patch.delta().flags().is_binary();
        }
        files.push(FileChange {
            status,
            path,
            old_path,
            additions,
            deletions,
            binary,
        });
    }
    Ok(CommitDetail { oid, files })
}

/// Line-by-line diff of one file of a commit.
pub fn file_diff(workdir: &Path, oid: Oid, path: &str) -> Result<FileDiff, RepoError> {
    let repo = discover(workdir)?;
    let diff = commit_diff(&repo, oid, Some(path))?;
    let (lines, binary, truncated) = diff_lines(&diff)?;
    Ok(FileDiff {
        oid,
        path: path.to_string(),
        binary,
        lines,
        truncated,
    })
}

/// The two diffs show the same lines (a re-read found nothing new).
pub(crate) fn same_lines(a: &FileDiff, b: &FileDiff) -> bool {
    a.lines.len() == b.lines.len()
        && a.lines.iter().zip(&b.lines).all(|(x, y)| {
            x.kind == y.kind && x.old_no == y.old_no && x.new_no == y.new_no && x.text == y.text
        })
}

/// A diff line as shown: lossy UTF-8, no line ending, tabs as 4 spaces.
pub(crate) fn display_text(content: &[u8]) -> String {
    lossy(content)
        .trim_end_matches(['\n', '\r'])
        .replace('\t', "    ")
}

/// Lines of a diff (hunk headers included), whether it is binary and
/// whether it was cut at `MAX_DIFF_LINES`.
pub(crate) fn diff_lines(diff: &git2::Diff<'_>) -> Result<(Vec<DiffLine>, bool, bool), RepoError> {
    let mut lines = Vec::new();
    let mut binary = false;
    let mut truncated = false;
    for i in 0..diff.deltas().len() {
        let Some(patch) = git2::Patch::from_diff(diff, i)? else {
            if diff.get_delta(i).is_some_and(|d| d.flags().is_binary()) {
                binary = true;
            }
            continue;
        };
        if patch.delta().flags().is_binary() {
            binary = true;
            continue;
        }
        for h in 0..patch.num_hunks() {
            let Ok((hunk, count)) = patch.hunk(h) else {
                continue;
            };
            lines.push(DiffLine {
                kind: LineKind::Hunk,
                old_no: None,
                new_no: None,
                text: lossy(hunk.header()).trim_end().to_string(),
            });
            for l in 0..count {
                let Ok(line) = patch.line_in_hunk(h, l) else {
                    continue;
                };
                let kind = match line.origin() {
                    '+' => LineKind::Added,
                    '-' => LineKind::Removed,
                    ' ' => LineKind::Context,
                    _ => continue,
                };
                if lines.len() >= MAX_DIFF_LINES {
                    truncated = true;
                    break;
                }
                lines.push(DiffLine {
                    kind,
                    old_no: line.old_lineno(),
                    new_no: line.new_lineno(),
                    text: display_text(line.content()),
                });
            }
            // Nothing after the cut: a block that looks whole is whole.
            if truncated {
                break;
            }
        }
        if truncated {
            break;
        }
    }
    Ok((lines, binary, truncated))
}

/// Commits (as given) that touch `path` (a file or a directory prefix).
pub fn commits_touching(
    workdir: &Path,
    oids: &[Oid],
    path: &str,
) -> Result<HashSet<Oid>, RepoError> {
    let repo = discover(workdir)?;
    let mut out = HashSet::new();
    let path = path.trim().trim_start_matches("./").replace('\\', "/");
    let path = path.trim_end_matches('/');
    if path.is_empty() {
        return Ok(oids.iter().copied().collect());
    }
    for oid in oids {
        let commit = repo.find_commit(*oid)?;
        let new_tree = commit.tree()?;
        let old_tree = commit.parent(0).ok().and_then(|p| p.tree().ok());
        let mut opts = DiffOptions::new();
        opts.pathspec(path);
        let diff = repo.diff_tree_to_tree(old_tree.as_ref(), Some(&new_tree), Some(&mut opts))?;
        if diff.deltas().len() > 0 {
            out.insert(*oid);
        }
    }
    Ok(out)
}

#[cfg(test)]
pub(crate) mod testutil {
    //! Builds small repositories on disk for tests.
    use git2::{Oid, Repository, Signature, Time};
    use std::path::PathBuf;

    pub struct TempRepo {
        pub dir: PathBuf,
        pub repo: Repository,
        tick: i64,
    }

    impl TempRepo {
        pub fn new(name: &str) -> TempRepo {
            let dir = std::env::temp_dir().join(format!(
                "oxtree-test-{}-{}-{}",
                name,
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_nanos())
                    .unwrap_or(0)
            ));
            std::fs::create_dir_all(&dir).expect("create temp dir");
            let repo = Repository::init(&dir).expect("init repo");
            TempRepo {
                dir,
                repo,
                tick: 1_700_000_000,
            }
        }

        /// Commits `files` (path, content) on top of `parents`, updating `refname` if given.
        pub fn commit(
            &mut self,
            refname: Option<&str>,
            msg: &str,
            parents: &[Oid],
            files: &[(&str, &str)],
        ) -> Oid {
            self.tick += 60;
            let sig = Signature::new("Test User", "test@example.com", &Time::new(self.tick, 60))
                .expect("sig");
            // In-memory index seeded with the first parent's tree.
            let mut index = git2::Index::new().expect("index");
            if let Some(p) = parents.first() {
                let tree = self
                    .repo
                    .find_commit(*p)
                    .and_then(|c| c.tree())
                    .expect("tree");
                index.read_tree(&tree).expect("read tree");
            }
            for (path, content) in files {
                let blob = self.repo.blob(content.as_bytes()).expect("blob");
                let entry = git2::IndexEntry {
                    ctime: git2::IndexTime::new(0, 0),
                    mtime: git2::IndexTime::new(0, 0),
                    dev: 0,
                    ino: 0,
                    mode: 0o100644,
                    uid: 0,
                    gid: 0,
                    file_size: 0,
                    id: blob,
                    flags: 0,
                    flags_extended: 0,
                    path: path.as_bytes().to_vec(),
                };
                index.add(&entry).expect("add");
            }
            let tree_id = index.write_tree_to(&self.repo).expect("write tree");
            let tree = self.repo.find_tree(tree_id).expect("find tree");
            let parent_commits: Vec<_> = parents
                .iter()
                .map(|p| self.repo.find_commit(*p).expect("parent"))
                .collect();
            let refs: Vec<_> = parent_commits.iter().collect();
            self.repo
                .commit(refname, &sig, &sig, msg, &tree, &refs)
                .expect("commit")
        }
    }

    impl Drop for TempRepo {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::testutil::TempRepo;
    use super::*;

    #[test]
    fn not_a_repo_is_an_error() {
        let dir = std::env::temp_dir().join(format!("oxtree-norepo-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        // A temp dir may live inside a repository on some machines; only check when it does not.
        if Repository::discover(&dir).is_err() {
            assert!(matches!(load(&dir), Err(RepoError::NotARepo(_))));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn empty_repo_has_unborn_head() {
        let t = TempRepo::new("empty");
        let data = load(&t.dir).expect("load");
        assert!(data.commits.is_empty());
        assert!(matches!(data.head, HeadState::Unborn { .. }));
    }

    #[test]
    fn loads_commits_refs_and_diff() {
        let mut t = TempRepo::new("load");
        let a = t.commit(
            Some("refs/heads/main"),
            "first\n\nbody",
            &[],
            &[("a.txt", "1\n")],
        );
        let b = t.commit(
            Some("refs/heads/main"),
            "second",
            &[a],
            &[("a.txt", "1\n2\n"), ("dir/b.txt", "x\n")],
        );
        t.repo.set_head("refs/heads/main").expect("head");
        let c = t.commit(
            Some("refs/heads/feature"),
            "third",
            &[a],
            &[("c.txt", "c\n")],
        );
        let commit_b = t.repo.find_commit(b).expect("b");
        t.repo
            .tag_lightweight("v1", commit_b.as_object(), false)
            .expect("tag");

        let data = load(&t.dir).expect("load");
        assert_eq!(data.commits.len(), 3);
        assert_eq!(data.commits.last().map(|c| c.oid), Some(a));
        assert!(matches!(&data.head, HeadState::Branch { name, .. } if name == "main"));
        assert_eq!(data.commits[data.head.target().expect("target")].oid, b);
        assert!(
            data.refs
                .iter()
                .any(|r| r.name == "feature" && r.kind == RefKind::Local)
        );
        assert!(
            data.refs
                .iter()
                .any(|r| r.name == "v1" && r.kind == RefKind::Tag)
        );
        let first = data.commits.iter().find(|c| c.oid == a).expect("a");
        assert_eq!(first.summary, "first");

        let detail = commit_detail(&t.dir, b).expect("detail");
        assert_eq!(detail.files.len(), 2);
        let a_txt = detail
            .files
            .iter()
            .find(|f| f.path == "a.txt")
            .expect("a.txt");
        assert_eq!(
            (a_txt.status, a_txt.additions, a_txt.deletions),
            (FileStatus::Modified, 1, 0)
        );

        let fd = file_diff(&t.dir, b, "a.txt").expect("file diff");
        assert!(
            fd.lines
                .iter()
                .any(|l| l.kind == LineKind::Added && l.text == "2" && l.new_no == Some(2))
        );

        let touching = commits_touching(&t.dir, &[a, b, c], "dir/").expect("touching");
        assert_eq!(touching.len(), 1);
        assert!(touching.contains(&b));
    }

    #[test]
    fn recent_branches_from_the_reflog() {
        let mut t = TempRepo::new("reflog");
        let a = t.commit(Some("refs/heads/main"), "a", &[], &[("a", "a")]);
        for b in ["feat", "fix/login"] {
            t.repo
                .reference(&format!("refs/heads/{b}"), a, true, "test")
                .expect("branch");
        }
        // HEAD on main (an `init` may name its first branch otherwise).
        t.repo.set_head("refs/heads/main").expect("head");
        let sig = git2::Signature::new("T", "t@example.com", &git2::Time::new(1, 0)).expect("sig");
        let mut log = t.repo.reflog("HEAD").expect("reflog");
        for m in [
            "checkout: moving from main to feat",
            "commit: x",
            "checkout: moving from feat to main",
            "checkout: moving from main to fix/login",
            "checkout: moving from fix/login to 0123456789abcdef0123456789abcdef01234567",
        ] {
            log.append(a, &sig, Some(m)).expect("append");
        }
        log.write().expect("write");
        let data = load(&t.dir).expect("load");
        // Newest first, once each, without the current branch (main) nor a
        // detached HEAD.
        assert_eq!(data.recent, ["fix/login", "feat"]);
    }

    #[test]
    fn recent_branches_count_only_the_kept_names() {
        let sha = "0123456789abcdef0123456789abcdef01234567";
        let mut log: Vec<String> = (0..12)
            .map(|_| format!("checkout: moving from {sha} to {sha}"))
            .collect();
        log.push("checkout: moving from gone to main".to_string());
        log.push("checkout: moving from feat to main".to_string());
        let got = recent_branches(log.into_iter(), &["main", "feat"], Some("main"));
        assert_eq!(got, ["feat"]);
    }

    #[test]
    fn detached_head() {
        let mut t = TempRepo::new("detached");
        let a = t.commit(Some("refs/heads/main"), "a", &[], &[("a", "a")]);
        t.repo.set_head_detached(a).expect("detach");
        let data = load(&t.dir).expect("load");
        assert_eq!(data.head, HeadState::Detached { target: 0 });
    }
}

#[cfg(test)]
mod upstream_tests {
    use super::testutil::TempRepo;
    use super::*;

    #[test]
    fn local_branches_stay_in_name_order() {
        let mut t = TempRepo::new("order");
        let a = t.commit(Some("refs/heads/main"), "a", &[], &[("a", "a")]);
        t.repo
            .reference("refs/heads/feat", a, true, "test")
            .expect("feat");
        t.repo
            .reference("refs/heads/zeta", a, true, "test")
            .expect("zeta");
        let names = |head: &str| {
            t.repo.set_head(head).expect("head");
            let data = load(&t.dir).expect("load");
            data.refs
                .iter()
                .filter(|r| r.kind == RefKind::Local)
                .map(|r| r.name.clone())
                .collect::<Vec<_>>()
        };
        // The checked-out branch is not moved first: a switch keeps the order.
        assert_eq!(names("refs/heads/main"), ["feat", "main", "zeta"]);
        assert_eq!(names("refs/heads/zeta"), ["feat", "main", "zeta"]);
    }

    #[test]
    fn upstream_ahead_behind() {
        let mut t = TempRepo::new("upstream");
        let a = t.commit(Some("refs/heads/main"), "a", &[], &[("a", "a")]);
        let b = t.commit(Some("refs/heads/main"), "b", &[a], &[("a", "b")]);
        t.repo.set_head("refs/heads/main").expect("head");
        t.repo
            .reference("refs/remotes/origin/main", a, true, "test")
            .expect("remote ref");
        t.repo
            .remote("origin", "https://example.invalid/r.git")
            .expect("remote");
        let mut cfg = t.repo.config().expect("config");
        cfg.set_str("branch.main.remote", "origin").expect("remote");
        cfg.set_str("branch.main.merge", "refs/heads/main")
            .expect("merge");
        let _ = b;
        let data = load(&t.dir).expect("load");
        let main = data
            .refs
            .iter()
            .find(|r| r.name == "main" && r.kind == RefKind::Local)
            .expect("main");
        assert!(main.is_head);
        assert_eq!(main.upstream.as_deref(), Some("origin/main"));
        assert_eq!(main.ahead_behind, Some((1, 0)));
        let remote = data
            .refs
            .iter()
            .find(|r| r.kind == RefKind::Remote)
            .expect("origin/main");
        assert_eq!(remote.remote.as_deref(), Some("origin"));
        assert_eq!(main.remote, None);
    }

    #[test]
    fn remote_name_with_a_slash() {
        let mut t = TempRepo::new("remote-slash");
        let a = t.commit(Some("refs/heads/main"), "a", &[], &[("a", "a")]);
        t.repo.set_head("refs/heads/main").expect("head");
        t.repo
            .remote("team/one", "https://example.invalid/r.git")
            .expect("remote");
        t.repo
            .reference("refs/remotes/team/one/feat/x", a, true, "test")
            .expect("remote ref");
        // Matches no fetch refspec: unresolved.
        t.repo
            .reference("refs/remotes/stray/y", a, true, "test")
            .expect("stray ref");
        let data = load(&t.dir).expect("load");
        let remote_of = |name: &str| {
            data.refs
                .iter()
                .find(|r| r.name == name)
                .and_then(|r| r.remote.clone())
        };
        assert_eq!(remote_of("team/one/feat/x").as_deref(), Some("team/one"));
        assert_eq!(remote_of("stray/y"), None);
    }

    /// Two branches worked on in turn, then merged: each one's commits stay
    /// together, those the merge brought first.
    #[test]
    fn commits_are_listed_branch_by_branch() {
        let mut t = testutil::TempRepo::new("topo");
        let base = t.commit(None, "base", &[], &[]);
        let m1 = t.commit(None, "m1", &[base], &[]);
        let f1 = t.commit(None, "f1", &[base], &[]);
        let m2 = t.commit(None, "m2", &[m1], &[]);
        let f2 = t.commit(None, "f2", &[f1], &[]);
        t.commit(Some("refs/heads/main"), "merge", &[m2, f2], &[]);
        t.repo.set_head("refs/heads/main").expect("head");
        let data = load(&t.dir).expect("load");
        let order: Vec<&str> = data.commits.iter().map(|c| c.summary.as_str()).collect();
        assert_eq!(order, ["merge", "f2", "f1", "m2", "m1", "base"]);

        // Branches not merged: the latest first, whatever their names.
        t.commit(Some("refs/heads/a-old"), "old", &[base], &[]);
        t.commit(Some("refs/heads/z-new"), "new", &[base], &[]);
        let data = load(&t.dir).expect("load");
        let order: Vec<&str> = data.commits.iter().map(|c| c.summary.as_str()).collect();
        assert_eq!(
            order,
            ["new", "old", "merge", "f2", "f1", "m2", "m1", "base"]
        );
    }
}
