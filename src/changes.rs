//! Working tree changes and commits, on explicit user action: list modified
//! files, stage / unstage, diff, commit (or amend). Writes to the repository.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{BufRead, BufReader, Read};
use std::path::Path;

use git2::{
    DiffOptions, ErrorCode, FileMode, IndexEntry, IndexTime, Oid, Patch, Repository,
    RepositoryState, Status, StatusOptions,
};

use crate::commit_rules;
use crate::i18n;
use crate::repo::{self, FileDiff, RepoError, diff_lines, lossy};

pub(crate) mod git_cmd;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeKind {
    Added,
    Modified,
    Deleted,
    Renamed,
    Untracked,
    Conflicted,
}

impl ChangeKind {
    pub fn letter(self) -> &'static str {
        match self {
            ChangeKind::Added => "A",
            ChangeKind::Modified => "M",
            ChangeKind::Deleted => "D",
            ChangeKind::Renamed => "R",
            // As VS Code (issue #14): U untracked, C conflict.
            ChangeKind::Untracked => "U",
            ChangeKind::Conflicted => "C",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Change {
    pub path: String,
    pub kind: ChangeKind,
}

#[derive(Debug, Clone, Default)]
pub struct Changes {
    pub staged: Vec<Change>,
    pub unstaged: Vec<Change>,
    /// A merge, rebase... is in progress: committing here is not offered.
    pub busy_state: bool,
    /// Message of the HEAD commit (to pre-fill an amend).
    pub head_message: Option<String>,
    /// Current branch (its short name), to find a ticket in it.
    pub branch: Option<String>,
    /// Commit message rules of the working tree, read again with the status
    /// (the file may be edited outside Oxtree).
    pub rules: commit_rules::Loaded,
}

/// What the "Changes" button counts: files with a change (a file both
/// staged and modified again is one file) and, among them, the conflicted
/// ones.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct ChangeCount {
    pub files: usize,
    /// Among `files`, those git tracks (untracked ones left out): what a
    /// merge could lose on abort.
    pub tracked: usize,
    pub conflicts: usize,
    /// Entries of the Modifications screen's lists, for the "Uncommitted
    /// changes" row of the graph (T-015): `staged.len()`, the unstaged
    /// entries neither untracked nor conflicted, and the untracked ones. A
    /// file staged then modified again counts in `staged` and `unstaged`.
    pub staged: usize,
    pub unstaged: usize,
    pub untracked: usize,
}

impl Changes {
    /// Distinct paths of both lists, and the conflicted files.
    pub(crate) fn count(&self) -> ChangeCount {
        let files = self
            .staged
            .iter()
            .chain(&self.unstaged)
            .map(|c| c.path.as_str())
            .collect::<BTreeSet<_>>()
            .len();
        let tracked = self
            .staged
            .iter()
            .chain(&self.unstaged)
            .filter(|c| c.kind != ChangeKind::Untracked)
            .map(|c| c.path.as_str())
            .collect::<BTreeSet<_>>()
            .len();
        let conflicts = self
            .unstaged
            .iter()
            .filter(|c| c.kind == ChangeKind::Conflicted)
            .count();
        let untracked = self
            .unstaged
            .iter()
            .filter(|c| c.kind == ChangeKind::Untracked)
            .count();
        ChangeCount {
            files,
            tracked,
            conflicts,
            staged: self.staged.len(),
            unstaged: self.unstaged.len() - untracked - conflicts,
            untracked,
        }
    }
}

fn open(workdir: &Path) -> Result<Repository, RepoError> {
    repo::discover(workdir)
}

/// Staged and unstaged changes of the working tree.
pub fn status(workdir: &Path) -> Result<Changes, RepoError> {
    let repo = open(workdir)?;
    let mut opts = StatusOptions::new();
    opts.include_untracked(true)
        .recurse_untracked_dirs(true)
        .renames_head_to_index(true);
    let statuses = repo.statuses(Some(&mut opts))?;
    let mut out = Changes {
        busy_state: repo.state() != RepositoryState::Clean,
        head_message: repo
            .head()
            .ok()
            .and_then(|h| h.peel_to_commit().ok())
            .and_then(|c| c.message().ok().map(str::to_string)),
        branch: repo
            .head()
            .ok()
            .filter(git2::Reference::is_branch)
            .and_then(|h| h.shorthand().ok().map(str::to_string)),
        rules: commit_rules::load(repo.workdir().unwrap_or(workdir)),
        ..Changes::default()
    };
    for e in statuses.iter() {
        let fallback = lossy(e.path_bytes());
        let st = e.status();
        if st.is_conflicted() {
            out.unstaged.push(Change {
                path: fallback,
                kind: ChangeKind::Conflicted,
            });
            continue;
        }
        let staged = if st.contains(Status::INDEX_NEW) {
            Some(ChangeKind::Added)
        } else if st.contains(Status::INDEX_DELETED) {
            Some(ChangeKind::Deleted)
        } else if st.contains(Status::INDEX_RENAMED) {
            Some(ChangeKind::Renamed)
        } else if st.intersects(Status::INDEX_MODIFIED | Status::INDEX_TYPECHANGE) {
            Some(ChangeKind::Modified)
        } else {
            None
        };
        if let Some(kind) = staged {
            let path = e
                .head_to_index()
                .and_then(|d| {
                    d.new_file()
                        .path_bytes()
                        .or_else(|| d.old_file().path_bytes())
                })
                .map(lossy)
                .unwrap_or_else(|| fallback.clone());
            out.staged.push(Change { path, kind });
        }
        let unstaged = if st.contains(Status::WT_NEW) {
            Some(ChangeKind::Untracked)
        } else if st.contains(Status::WT_DELETED) {
            Some(ChangeKind::Deleted)
        } else if st.intersects(Status::WT_MODIFIED | Status::WT_TYPECHANGE | Status::WT_RENAMED) {
            Some(ChangeKind::Modified)
        } else {
            None
        };
        if let Some(kind) = unstaged {
            let path = e
                .index_to_workdir()
                .and_then(|d| {
                    d.new_file()
                        .path_bytes()
                        .or_else(|| d.old_file().path_bytes())
                })
                .map(lossy)
                .unwrap_or(fallback);
            out.unstaged.push(Change { path, kind });
        }
    }
    Ok(out)
}

/// Diff options for a single exact working-tree or index path.
///
/// `disable_pathspec_match(true)` restricts both the index and workdir iterators
/// to `path`, so for an untracked file in a subdirectory the index iterator yields
/// nothing (`oitem == NULL`) and libgit2 will not descend into its parent folders
/// unless `recurse_untracked_dirs` (and `recurse_ignored_dirs`, when a negated
/// file lives under an ignored directory with a tracked sibling) are enabled.
fn diff_options(path: &str) -> DiffOptions {
    let mut opts = DiffOptions::new();
    opts.pathspec(path)
        .disable_pathspec_match(true)
        .include_untracked(true)
        .recurse_untracked_dirs(true)
        .recurse_ignored_dirs(true)
        .show_untracked_content(true);
    opts
}

/// Diff of one file: index against HEAD (`staged`) or working tree against
/// the index. An untracked file is shown whole, as added.
pub fn diff(workdir: &Path, path: &str, staged: bool) -> Result<FileDiff, RepoError> {
    let repo = open(workdir)?;
    let (lines, binary, truncated) = if staged {
        let mut opts = diff_options(path);
        let head = repo.head().ok().and_then(|h| h.peel_to_tree().ok());
        let diff = repo.diff_tree_to_index(head.as_ref(), None, Some(&mut opts))?;
        diff_lines(&diff)?
    } else {
        // Retry once if the file changed on disk between libgit2's stat and read.
        let mut attempt = 0;
        loop {
            let mut opts = diff_options(path);
            let diff = repo.diff_index_to_workdir(None, Some(&mut opts))?;
            match diff_lines(&diff) {
                Ok((lines, binary, truncated)) => {
                    if diff.deltas().len() == 0
                        && let Some(direct) = untracked_file_diff(&repo, path)
                    {
                        break direct;
                    }
                    break (lines, binary, truncated);
                }
                Err(_) if attempt == 0 => {
                    attempt += 1;
                }
                Err(e) => return Err(e),
            }
        }
    };
    Ok(FileDiff {
        oid: Oid::ZERO_SHA1,
        path: path.to_string(),
        binary,
        lines,
        truncated,
    })
}

/// Direct diff for an untracked regular file on disk when `diff_index_to_workdir`
/// yielded no delta (for example, inside a directory containing a `.git` entry
/// alongside a tracked sibling). Returns `None` if the path is tracked, ignored,
/// or not a regular file on disk.
fn untracked_file_diff(repo: &Repository, path: &str) -> Option<(Vec<repo::DiffLine>, bool, bool)> {
    if path.is_empty() || path.split('/').any(|p| p == "..") {
        return None;
    }
    let index = repo.index().ok()?;
    let rel = Path::new(path);
    if (0..=3).any(|stage| index.get_path(rel, stage).is_some()) {
        return None;
    }
    if repo.status_should_ignore(rel).unwrap_or(false) {
        return None;
    }
    let root = repo.workdir()?;
    let file_path = path
        .split('/')
        .fold(root.to_path_buf(), |dir, part| dir.join(part));
    let meta = std::fs::symlink_metadata(&file_path).ok()?;
    if !meta.file_type().is_file() {
        return None;
    }
    let len = meta.len();
    if len == 0 {
        return Some((Vec::new(), false, false));
    }
    // Same 512 MiB cap as libgit2's DIFF_MAX_FILESIZE.
    const MAX_TEXT_BYTES: u64 = 512 * 1024 * 1024;
    if len > MAX_TEXT_BYTES {
        return Some((Vec::new(), true, false));
    }
    let mut file = std::fs::File::open(&file_path).ok()?;
    // Same 8000-byte binary sniff window as git / libgit2.
    const BINARY_SNIFF: usize = 8000;
    let mut sniff = vec![0u8; BINARY_SNIFF.min(len as usize)];
    let mut read_n = 0;
    while read_n < sniff.len() {
        match file.read(&mut sniff[read_n..]) {
            Ok(0) => break,
            Ok(n) => read_n += n,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => return None,
        }
    }
    sniff.truncate(read_n);
    if sniff.is_empty() {
        return Some((Vec::new(), false, false));
    }
    if sniff.contains(&0) {
        return Some((Vec::new(), true, false));
    }

    // Cap total bytes buffered to avoid huge allocations on single-line files.
    const MAX_FALLBACK_READ: u64 = 16 * 1024 * 1024;
    let mut reader = BufReader::new(
        std::io::Cursor::new(sniff)
            .chain(file)
            .take(MAX_FALLBACK_READ),
    );
    let mut lines = vec![repo::DiffLine {
        kind: repo::LineKind::Hunk,
        old_no: None,
        new_no: None,
        text: String::new(),
    }];
    let mut truncated = false;
    let mut buf = Vec::new();
    let mut bytes_read: u64 = 0;
    let mut line_no: u32 = 0;
    loop {
        buf.clear();
        let n = reader.read_until(b'\n', &mut buf).ok()?;
        if n == 0 {
            break;
        }
        bytes_read += n as u64;
        line_no = line_no.saturating_add(1);
        if lines.len() >= repo::MAX_DIFF_LINES {
            truncated = true;
            break;
        }
        lines.push(repo::DiffLine {
            kind: repo::LineKind::Added,
            old_no: None,
            new_no: Some(line_no),
            text: repo::display_text(&buf),
        });
    }
    if !truncated && len > bytes_read {
        truncated = true;
    }
    if lines.len() <= 1 {
        return Some((Vec::new(), false, false));
    }
    let shown = (lines.len() - 1) as u32;
    lines[0].text = if !truncated && shown == 1 {
        "@@ -0,0 +1 @@".into()
    } else {
        format!("@@ -0,0 +1,{shown} @@")
    };
    Some((lines, false, truncated))
}

fn no_workdir() -> RepoError {
    RepoError::Git(
        i18n::tr(
            "repository has no working directory",
            "dépôt sans dossier de travail",
        )
        .into(),
    )
}

/// Adds the paths to the index (a deleted file is recorded as deleted).
pub fn stage(workdir: &Path, paths: &[String]) -> Result<(), RepoError> {
    let repo = open(workdir)?;
    let root = repo.workdir().ok_or_else(no_workdir)?.to_path_buf();
    let mut index = repo.index()?;
    for p in paths {
        // `symlink_metadata`: a link to a missing target is still a file.
        if std::fs::symlink_metadata(root.join(p)).is_ok() {
            index.add_path(Path::new(p))?;
        } else {
            index.remove_path(Path::new(p))?;
        }
    }
    index.write()?;
    Ok(())
}

/// Does the file still hold conflict markers (a line that starts with
/// `<<<<<<<` or `>>>>>>>`)? Asked before a conflicted file is marked resolved
/// as it is. A missing file (deleted to resolve) holds none, nor does a
/// folder (submodule, file / folder conflict): staging says what goes wrong.
pub fn has_conflict_markers(workdir: &Path, path: &str) -> Result<bool, RepoError> {
    let repo = open(workdir)?;
    let root = repo.workdir().ok_or_else(no_workdir)?;
    let file = root.join(path);
    if file.is_dir() {
        return Ok(false);
    }
    match std::fs::read(file) {
        Ok(bytes) => Ok(markers_in(&bytes)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(RepoError::Git(if i18n::is_fr() {
            format!("lecture de « {path} » : {e}")
        } else {
            format!("reading \"{path}\": {e}")
        })),
    }
}

/// A line made of 7 `<` or 7 `>`, alone or followed by a space (the side's
/// name), as git writes them. `=======` alone is not looked for: it is also
/// a Markdown heading underline.
fn markers_in(bytes: &[u8]) -> bool {
    bytes.split(|&b| b == b'\n').any(|line| {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        [b"<<<<<<<", b">>>>>>>"]
            .iter()
            .any(|m| line.starts_with(*m) && matches!(line.get(7), None | Some(b' ')))
    })
}

/// Removes the paths from the index (the working tree is left untouched):
/// each entry goes back to its HEAD version, or leaves the index when HEAD
/// does not have it. Exact paths: `reset_default` reads them as patterns,
/// and unstaging `app/[id].tsx` would unstage `app/i.tsx` too.
pub fn unstage(workdir: &Path, paths: &[String]) -> Result<(), RepoError> {
    let repo = open(workdir)?;
    let head_tree = match repo.head() {
        Ok(head) => Some(head.peel_to_tree()?),
        // No commit yet: the index simply forgets the files.
        Err(e) if e.code() == ErrorCode::UnbornBranch => None,
        Err(e) => return Err(e.into()),
    };
    let mut index = repo.index()?;
    for p in paths {
        let path = Path::new(p);
        match head_tree.as_ref().map(|t| t.get_path(path)) {
            Some(Ok(entry)) => index.add(&index_entry(
                p,
                entry.id(),
                u32::try_from(entry.filemode()).unwrap_or(0o100_644),
            ))?,
            Some(Err(e)) if e.code() != ErrorCode::NotFound => return Err(e.into()),
            // Not in HEAD (a new file): out of the index.
            _ => match index.remove_path(path) {
                Err(e) if e.code() != ErrorCode::NotFound => return Err(e.into()),
                _ => {}
            },
        }
    }
    index.write()?;
    Ok(())
}

/// Where a changed file (`path`, relative to the repository, `/`-separated)
/// is on disk, with the system's separators.
pub fn file_on_disk(workdir: &Path, path: &str) -> Result<std::path::PathBuf, RepoError> {
    let repo = open(workdir)?;
    let root = repo.workdir().ok_or_else(no_workdir)?;
    Ok(path
        .split('/')
        .fold(root.to_path_buf(), |dir, part| dir.join(part)))
}

/// Discards the unstaged changes of the paths, as VS Code does: a file the
/// index knows goes back to its indexed version (`git checkout -- path`); a
/// file it does not know (untracked) is deleted. Staged changes are kept.
pub fn discard(workdir: &Path, paths: &[String]) -> Result<(), RepoError> {
    let repo = open(workdir)?;
    let root = repo.workdir().ok_or_else(no_workdir)?.to_path_buf();
    let index = repo.index()?;
    let mut checkout = git2::build::CheckoutBuilder::new();
    // Exact paths, not patterns (as `unstage`).
    checkout.force().disable_pathspec_match(true);
    let (tracked, untracked): (Vec<&String>, Vec<&String>) = paths
        .iter()
        .partition(|p| index.get_path(Path::new(p.as_str()), 0).is_some());
    // Tracked files first: a deletion that fails below leaves them restored.
    if !tracked.is_empty() {
        for p in &tracked {
            checkout.path(p.as_str());
        }
        repo.checkout_index(None, Some(&mut checkout))?;
    }
    // Every untracked file is tried; the failures are reported together.
    let mut failed = Vec::new();
    for p in untracked {
        let file = root.join(p);
        if file.is_dir() {
            // A nested repository, reported as a folder: left alone.
            failed.push(if i18n::is_fr() {
                format!("« {p} » : dossier non supprimé")
            } else {
                format!("\"{p}\": folder not deleted")
            });
            continue;
        }
        match std::fs::remove_file(&file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                failed.push(if i18n::is_fr() {
                    format!("« {p} » : {e}")
                } else {
                    format!("\"{p}\": {e}")
                });
            }
            _ => {}
        }
    }
    if failed.is_empty() {
        Ok(())
    } else {
        Err(RepoError::Git(format!(
            "{}\n{}",
            i18n::tr("could not delete", "suppression impossible"),
            failed.join("\n")
        )))
    }
}

/// Index entry of `path` with the content `id`, without stat data: git
/// compares the content on the next status.
fn index_entry(path: &str, id: Oid, mode: u32) -> IndexEntry {
    IndexEntry {
        ctime: IndexTime::new(0, 0),
        mtime: IndexTime::new(0, 0),
        dev: 0,
        ino: 0,
        mode,
        uid: 0,
        gid: 0,
        file_size: 0,
        id,
        flags: 0,
        flags_extended: 0,
        path: path.as_bytes().to_vec(),
    }
}

/// A changed line of a file diff, as the diff shows it: a removed line by
/// its number in the old version, an added line by its number in the new one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum LineRef {
    Old(u32),
    New(u32),
}

/// A changed line picked in a diff: where it is, and its text as shown
/// (checked again before writing: a line that moved is not taken).
pub type Picked = (LineRef, String);

/// The line of a diff as `apply_lines` takes it (changed lines only).
pub fn picked(line: &repo::DiffLine) -> Option<Picked> {
    let at = match line.kind {
        repo::LineKind::Added => line.new_no.map(LineRef::New),
        repo::LineKind::Removed => line.old_no.map(LineRef::Old),
        repo::LineKind::Context | repo::LineKind::Hunk => None,
    };
    at.map(|at| (at, line.text.clone()))
}

/// Stages part of a file (issue #2): the lines picked in its "non indexé"
/// diff (`staged == false`), or unstages the lines picked in its "indexé"
/// diff (`staged == true`). The working tree is never touched.
///
/// The diff is computed again, with the options of `diff`, and the index
/// content rebuilt from its old side (the index, or HEAD) and the changes
/// kept. A picked line that is no longer the same change (another number
/// or another text) means the diff shown is out of date: nothing is written.
pub fn apply_lines(
    workdir: &Path,
    path: &str,
    staged: bool,
    picked: &[Picked],
) -> Result<(), RepoError> {
    if picked.is_empty() {
        return Ok(());
    }
    let repo = open(workdir)?;
    let mut index = repo.index()?;
    let file = Path::new(path);
    if (1..=3).any(|stage| index.get_path(file, stage).is_some()) {
        return Err(RepoError::Git(
            i18n::tr(
                "file is in conflict: resolve it in the merge screen",
                "fichier en conflit\u{a0}: résolvez-le dans l'écran Conflits",
            )
            .into(),
        ));
    }
    let head_tree = match repo.head() {
        Ok(head) => Some(head.peel_to_tree()?),
        Err(e) if e.code() == ErrorCode::UnbornBranch => None,
        Err(e) => return Err(e.into()),
    };
    let mut opts = diff_options(path);
    let diff = if staged {
        repo.diff_tree_to_index(head_tree.as_ref(), Some(&index), Some(&mut opts))?
    } else {
        repo.diff_index_to_workdir(Some(&index), Some(&mut opts))?
    };
    if diff.deltas().len() != 1 {
        return Err(stale());
    }
    let whole = || {
        RepoError::Git(
            i18n::tr(
                "binary file, symlink or submodule: stage the whole file",
                "fichier binaire, lien ou sous-module\u{a0}: stagez-le en entier",
            )
            .into(),
        )
    };
    let patch = Patch::from_diff(&diff, 0)?.ok_or_else(whole)?;
    let delta = patch.delta();
    let text_mode = |m: FileMode| {
        matches!(
            m,
            FileMode::Blob | FileMode::BlobExecutable | FileMode::Unreadable
        )
    };
    if delta.flags().is_binary()
        || !text_mode(delta.old_file().mode())
        || !text_mode(delta.new_file().mode())
    {
        return Err(whole());
    }

    let mut changed = BTreeMap::new();
    for h in 0..patch.num_hunks() {
        for l in 0..patch.num_lines_in_hunk(h)? {
            let line = patch.line_in_hunk(h, l)?;
            let at = match (line.origin(), line.old_lineno(), line.new_lineno()) {
                ('-', Some(o), _) => LineRef::Old(o),
                ('+', _, Some(n)) => LineRef::New(n),
                _ => continue,
            };
            changed.insert(at, repo::display_text(line.content()));
        }
    }
    if picked
        .iter()
        .any(|(at, text)| changed.get(at) != Some(text))
    {
        return Err(stale());
    }
    let picked: BTreeSet<LineRef> = picked.iter().map(|(at, _)| *at).collect();
    // Every change picked: the whole file, deletions and modes included.
    if picked.len() == changed.len() {
        let paths = [path.to_string()];
        return if staged {
            unstage(workdir, &paths)
        } else {
            stage(workdir, &paths)
        };
    }

    let old_id = delta.old_file().id();
    let old = if old_id.is_zero() {
        Vec::new()
    } else {
        repo.find_blob(old_id)?.content().to_vec()
    };
    // Staging applies the picked changes; unstaging keeps all the others.
    let content = rebuild(&old, &patch, |r| picked.contains(&r) != staged)?;
    let id = repo.blob(&content)?;
    // Mode: the index entry's, else (a new or deleted file) the other side's.
    let mode = index.get_path(file, 0).map_or_else(
        || {
            [delta.new_file().mode(), delta.old_file().mode()]
                .into_iter()
                .find(|&m| m != FileMode::Unreadable)
                .map_or(0o100_644, u32::from)
        },
        |e| e.mode,
    );
    index.add(&index_entry(path, id, mode))?;
    index.write()?;
    Ok(())
}

fn stale() -> RepoError {
    RepoError::Git(
        i18n::tr(
            "the file changed since the diff was loaded: reload (F5)",
            "le fichier a changé depuis l'affichage du diff : rechargez (F5)",
        )
        .into(),
    )
}

/// The old content with the changes `take` keeps: context and changes not
/// taken stay as they were; removed lines taken go, added lines taken come in.
fn rebuild(
    old: &[u8],
    patch: &Patch<'_>,
    take: impl Fn(LineRef) -> bool,
) -> Result<Vec<u8>, RepoError> {
    /// Appends a line; a last line without a newline gets one when another
    /// line follows it.
    fn push(out: &mut Vec<u8>, line: &[u8]) {
        if out.last().is_some_and(|&b| b != b'\n') {
            out.push(b'\n');
        }
        out.extend_from_slice(line);
    }
    let old_lines: Vec<&[u8]> = old.split_inclusive(|&b| b == b'\n').collect();
    // Copies the old lines up to `end` (a line number, inclusive).
    let copy_to = |out: &mut Vec<u8>, next: &mut usize, end: usize| {
        if end > old_lines.len() {
            return Err(stale());
        }
        while *next < end {
            push(out, old_lines[*next]);
            *next += 1;
        }
        Ok(())
    };
    let mut out = Vec::with_capacity(old.len());
    // Old lines already copied or dropped.
    let mut next = 0;
    for h in 0..patch.num_hunks() {
        for l in 0..patch.num_lines_in_hunk(h)? {
            let line = patch.line_in_hunk(h, l)?;
            match (line.origin(), line.old_lineno(), line.new_lineno()) {
                (' ', Some(o), _) => copy_to(&mut out, &mut next, o as usize)?,
                ('-', Some(o), _) => {
                    copy_to(&mut out, &mut next, (o as usize).saturating_sub(1))?;
                    if take(LineRef::Old(o)) {
                        next = o as usize;
                    } else {
                        copy_to(&mut out, &mut next, o as usize)?;
                    }
                }
                ('+', _, Some(n)) if take(LineRef::New(n)) => push(&mut out, line.content()),
                // "\ No newline at end of file": the bytes already say it.
                _ => {}
            }
        }
    }
    copy_to(&mut out, &mut next, old_lines.len())?;
    Ok(out)
}

/// Why nothing was committed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommitError {
    /// Checked before running git (empty message, nothing staged…).
    Invalid(String),
    /// `git commit` refused (a hook, signing…): its output. Nothing was
    /// committed; the index is as it was.
    Refused(String),
}

impl std::fmt::Display for CommitError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CommitError::Invalid(m) | CommitError::Refused(m) => f.write_str(m),
        }
    }
}

impl From<RepoError> for CommitError {
    fn from(e: RepoError) -> Self {
        CommitError::Invalid(e.to_string())
    }
}

impl From<git2::Error> for CommitError {
    fn from(e: git2::Error) -> Self {
        CommitError::Invalid(e.message().to_string())
    }
}

impl From<git_cmd::Failure> for CommitError {
    fn from(e: git_cmd::Failure) -> Self {
        match e {
            git_cmd::Failure::Launch(_) => CommitError::Invalid(e.to_string()),
            git_cmd::Failure::Refused(text) => CommitError::Refused(text),
            git_cmd::Failure::TimedOut(_) => CommitError::Refused(e.to_string()),
        }
    }
}

/// Commits the index (or amends HEAD) with `git commit`, as in a terminal:
/// hooks (`pre-commit`, `commit-msg`…) and `commit.gpgsign` apply. The
/// index, partial staging included, is committed as it is on disk. The
/// message is kept exactly as typed (`--cleanup=verbatim`): the rules
/// checked it, and `commit.cleanup=strip` would drop a "#12" line. Returns
/// the new commit.
pub fn commit(workdir: &Path, message: &str, amend: bool) -> Result<Oid, CommitError> {
    let message = message.trim();
    if message.is_empty() {
        return Err(CommitError::Invalid(
            i18n::tr("commit message is empty", "le message de commit est vide").into(),
        ));
    }
    let repo = open(workdir)?;
    if repo.state() != RepositoryState::Clean {
        return Err(CommitError::Invalid(
            i18n::tr(
                "a merge or rebase is in progress: finish it first",
                "un merge ou un rebase est en cours\u{a0}: terminez-le d'abord",
            )
            .into(),
        ));
    }
    let mut index = repo.index()?;
    let tree = repo.find_tree(index.write_tree()?)?;
    let parent = match repo.head() {
        Ok(h) => Some(h.peel_to_commit()?),
        Err(e) if e.code() == ErrorCode::UnbornBranch => None,
        Err(e) => return Err(e.into()),
    };
    if amend && parent.is_none() {
        return Err(CommitError::Invalid(
            i18n::tr("no commit to amend", "aucun commit à amender").into(),
        ));
    }
    if !amend
        && (parent.as_ref().is_some_and(|p| p.tree_id() == tree.id())
            || (parent.is_none() && tree.is_empty()))
    {
        return Err(CommitError::Invalid(
            i18n::tr(
                "nothing is staged: stage files first",
                "rien n'est stagé\u{a0}: stagez des fichiers",
            )
            .into(),
        ));
    }
    let mut args = vec!["commit", "--cleanup=verbatim", "-F", "-"];
    if amend {
        args.push("--amend");
    }
    let before = parent.map(|p| p.id());
    let result = git_cmd::run(workdir, &args, Some(&format!("{message}\n")));
    // Git's own wording is kept for anything else (hooks, signing).
    if let Err(git_cmd::Failure::Refused(out)) = &result
        && (out.contains("Please tell me who you are") || out.contains("unable to auto-detect"))
    {
        return Err(CommitError::Invalid(
            i18n::tr(
                "unknown identity: set user.name and user.email in Git",
                "identité inconnue\u{a0}: définissez user.name et user.email dans git",
            )
            .into(),
        ));
    }
    result?;
    // Read again: git moved HEAD.
    let now = open(workdir)?.head()?.peel_to_commit()?.id();
    if Some(now) == before {
        return Err(CommitError::Invalid(
            i18n::tr("git created no commit", "git n'a créé aucun commit").into(),
        ));
    }
    Ok(now)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn tmp(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("oxtree-changes-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).expect("mkdir");
        d
    }

    #[test]
    fn count_takes_a_partly_staged_file_once() {
        let dir = init("count");
        fs::write(dir.join("a.txt"), "1\n").expect("write");
        fs::write(dir.join("b.txt"), "1\n").expect("write");
        stage(&dir, &["a.txt".into(), "b.txt".into()]).expect("stage");
        commit(&dir, "first", false).expect("commit");
        assert_eq!(
            status(&dir).expect("status").count(),
            ChangeCount::default()
        );

        // a.txt: staged, then modified again (in both lists); b.txt staged;
        // new.txt untracked.
        fs::write(dir.join("a.txt"), "2\n").expect("write");
        fs::write(dir.join("b.txt"), "2\n").expect("write");
        stage(&dir, &["a.txt".into(), "b.txt".into()]).expect("stage");
        fs::write(dir.join("a.txt"), "3\n").expect("write");
        fs::write(dir.join("new.txt"), "x\n").expect("write");
        let c = status(&dir).expect("status");
        assert_eq!(c.staged.len() + c.unstaged.len(), 4);
        assert_eq!(
            c.count(),
            ChangeCount {
                files: 3,
                tracked: 2,
                conflicts: 0,
                staged: 2,
                unstaged: 1,
                untracked: 1,
            }
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn count_reports_conflicts() {
        let change = |path: &str, kind| Change {
            path: path.into(),
            kind,
        };
        let c = Changes {
            staged: vec![change("a", ChangeKind::Modified)],
            unstaged: vec![
                change("a", ChangeKind::Modified),
                change("b", ChangeKind::Conflicted),
                change("c", ChangeKind::Conflicted),
                change("d", ChangeKind::Untracked),
            ],
            ..Changes::default()
        };
        assert_eq!(
            c.count(),
            ChangeCount {
                files: 4,
                tracked: 3,
                conflicts: 2,
                staged: 1,
                unstaged: 1,
                untracked: 1,
            }
        );
    }

    #[test]
    fn finds_conflict_markers() {
        assert!(markers_in(
            b"a\n<<<<<<< HEAD\nb\n=======\nc\n>>>>>>> topic\n"
        ));
        assert!(markers_in(b"a\r\n>>>>>>> topic\r\n"));
        assert!(markers_in(b"<<<<<<<\n"));
        // A Markdown underline, or a longer run of signs, is not a marker.
        assert!(!markers_in(b"Title\n=======\ntext\n"));
        assert!(!markers_in(b"<<<<<<<<<< not a marker\n x <<<<<<< y\n"));
        assert!(!markers_in(b""));
    }

    #[test]
    fn conflict_markers_of_a_missing_file() {
        let dir = tmp("markers");
        Repository::init(&dir).expect("init");
        fs::write(dir.join("f.txt"), "ok\n>>>>>>> theirs\n").expect("write");
        assert!(has_conflict_markers(&dir, "f.txt").expect("read"));
        // Deleted to resolve the conflict: nothing left to check.
        assert!(!has_conflict_markers(&dir, "gone.txt").expect("missing"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn unstage_takes_paths_literally() {
        let dir = tmp("literal");
        let repo = Repository::init(&dir).expect("init");
        git_cmd::isolate(&repo);
        let mut cfg = repo.config().expect("config");
        cfg.set_str("user.name", "T").expect("name");
        cfg.set_str("user.email", "t@t").expect("email");
        fs::create_dir_all(dir.join("app")).expect("mkdir");
        fs::write(dir.join("app/i.tsx"), "1\n").expect("write");
        stage(&dir, &["app/i.tsx".into()]).expect("stage");
        commit(&dir, "first", false).expect("commit");

        // "[id]" as a pattern matches "i": only the bracketed file must move.
        fs::write(dir.join("app/i.tsx"), "2\n").expect("write");
        fs::write(dir.join("app/[id].tsx"), "new\n").expect("write");
        stage(&dir, &["app/i.tsx".into(), "app/[id].tsx".into()]).expect("stage");
        unstage(&dir, &["app/[id].tsx".into()]).expect("unstage");
        let c = status(&dir).expect("status");
        let staged: Vec<&str> = c.staged.iter().map(|s| s.path.as_str()).collect();
        assert_eq!(staged, vec!["app/i.tsx"]);

        // Back to the HEAD version (not out of the index) for a tracked file.
        unstage(&dir, &["app/i.tsx".into()]).expect("unstage");
        let c = status(&dir).expect("status");
        assert!(c.staged.is_empty());
        assert!(
            c.unstaged
                .iter()
                .any(|u| u.path == "app/i.tsx" && u.kind == ChangeKind::Modified)
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn discard_restores_the_index_version_and_deletes_untracked() {
        let dir = init("discard");
        fs::write(dir.join("a.txt"), "1\n").expect("write");
        fs::write(dir.join("[b].txt"), "1\n").expect("write");
        fs::write(dir.join("b.txt"), "1\n").expect("write");
        stage(&dir, &["a.txt".into(), "[b].txt".into(), "b.txt".into()]).expect("stage");
        commit(&dir, "first", false).expect("commit");

        // a.txt: staged "2", then "3" in the working tree.
        fs::write(dir.join("a.txt"), "2\n").expect("write");
        stage(&dir, &["a.txt".into()]).expect("stage");
        fs::write(dir.join("a.txt"), "3\n").expect("write");
        fs::write(dir.join("[b].txt"), "2\n").expect("write");
        fs::write(dir.join("b.txt"), "2\n").expect("write");
        fs::write(dir.join("new.txt"), "x\n").expect("write");
        discard(&dir, &["a.txt".into(), "[b].txt".into(), "new.txt".into()]).expect("discard");

        // Back to the staged version, the staged change kept.
        assert_eq!(fs::read_to_string(dir.join("a.txt")).expect("read"), "2\n");
        assert_eq!(
            fs::read_to_string(dir.join("[b].txt")).expect("read"),
            "1\n"
        );
        // "[b]" is not a pattern: b.txt keeps its change.
        assert_eq!(fs::read_to_string(dir.join("b.txt")).expect("read"), "2\n");
        assert!(!dir.join("new.txt").exists());
        let c = status(&dir).expect("status");
        let unstaged: Vec<&str> = c.unstaged.iter().map(|s| s.path.as_str()).collect();
        assert_eq!(unstaged, vec!["b.txt"]);
        assert_eq!(c.staged.len(), 1);
        let _ = fs::remove_dir_all(&dir);
    }

    /// The changed lines `refs` of the current diff, as the UI picks them.
    fn pk(dir: &Path, path: &str, staged: bool, refs: &[LineRef]) -> Vec<Picked> {
        diff(dir, path, staged)
            .expect("diff")
            .lines
            .iter()
            .filter_map(picked)
            .filter(|(at, _)| refs.contains(at))
            .collect()
    }

    fn init(name: &str) -> std::path::PathBuf {
        let dir = tmp(name);
        let repo = Repository::init(&dir).expect("init");
        git_cmd::isolate(&repo);
        let mut cfg = repo.config().expect("config");
        cfg.set_str("user.name", "T").expect("name");
        cfg.set_str("user.email", "t@t").expect("email");
        dir
    }

    #[test]
    fn some_lines_of_deletions_and_crlf() {
        use LineRef::{New, Old};
        // A file deleted on disk: one removed line staged.
        let dir = init("deleted");
        fs::write(dir.join("a.txt"), "1\n2\n3\n").expect("write");
        stage(&dir, &["a.txt".into()]).expect("stage");
        commit(&dir, "first", false).expect("commit");
        fs::remove_file(dir.join("a.txt")).expect("rm");
        apply_lines(&dir, "a.txt", false, &pk(&dir, "a.txt", false, &[Old(2)])).expect("one");
        assert_eq!(index_text(&dir, "a.txt"), "1\n3\n");
        // The whole deletion staged, then one line of it unstaged: it comes back.
        stage(&dir, &["a.txt".into()]).expect("stage deletion");
        apply_lines(&dir, "a.txt", true, &pk(&dir, "a.txt", true, &[Old(1)])).expect("back");
        assert_eq!(index_text(&dir, "a.txt"), "1\n");
        let _ = fs::remove_dir_all(&dir);

        // CRLF on disk with core.autocrlf: the index keeps LF.
        let dir = init("crlf");
        Repository::open(&dir)
            .expect("open")
            .config()
            .expect("config")
            .set_bool("core.autocrlf", true)
            .expect("autocrlf");
        fs::write(dir.join("c.txt"), "a\r\nb\r\nc\r\n").expect("write");
        stage(&dir, &["c.txt".into()]).expect("stage");
        commit(&dir, "first", false).expect("commit");
        assert_eq!(index_text(&dir, "c.txt"), "a\nb\nc\n");
        fs::write(dir.join("c.txt"), "a\r\nB\r\nc\r\nd\r\n").expect("write");
        apply_lines(&dir, "c.txt", false, &pk(&dir, "c.txt", false, &[New(4)])).expect("crlf");
        assert_eq!(index_text(&dir, "c.txt"), "a\nb\nc\nd\n");
        let _ = fs::remove_dir_all(&dir);
    }

    fn index_text(dir: &Path, path: &str) -> String {
        let repo = Repository::open(dir).expect("open");
        let index = repo.index().expect("index");
        let entry = index.get_path(Path::new(path), 0).expect("in the index");
        let blob = repo.find_blob(entry.id).expect("blob");
        String::from_utf8(blob.content().to_vec()).expect("utf-8")
    }

    #[test]
    fn stage_and_unstage_some_lines() {
        let dir = tmp("lines");
        let repo = Repository::init(&dir).expect("init");
        git_cmd::isolate(&repo);
        let mut cfg = repo.config().expect("config");
        cfg.set_str("user.name", "T").expect("name");
        cfg.set_str("user.email", "t@t").expect("email");
        let base = "1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n";
        fs::write(dir.join("a.txt"), base).expect("write");
        stage(&dir, &["a.txt".into()]).expect("stage");
        commit(&dir, "first", false).expect("commit");

        // Two changes far apart, and a last line without a newline.
        fs::write(dir.join("a.txt"), "1\nTWO\n3\n4\n5\n6\n7\n8\nNINE\n10\n11").expect("write");
        use LineRef::{New, Old};
        apply_lines(
            &dir,
            "a.txt",
            false,
            &pk(&dir, "a.txt", false, &[Old(2), New(2)]),
        )
        .expect("first change");
        assert_eq!(
            index_text(&dir, "a.txt"),
            "1\nTWO\n3\n4\n5\n6\n7\n8\n9\n10\n"
        );
        apply_lines(&dir, "a.txt", false, &pk(&dir, "a.txt", false, &[New(11)]))
            .expect("added line");
        assert_eq!(
            index_text(&dir, "a.txt"),
            "1\nTWO\n3\n4\n5\n6\n7\n8\n9\n10\n11"
        );

        // Unstaging from the staged diff keeps the other staged change.
        apply_lines(
            &dir,
            "a.txt",
            true,
            &pk(&dir, "a.txt", true, &[Old(2), New(2)]),
        )
        .expect("unstage");
        assert_eq!(
            index_text(&dir, "a.txt"),
            "1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n11"
        );
        // Half a change: the removal alone.
        apply_lines(&dir, "a.txt", false, &pk(&dir, "a.txt", false, &[Old(9)])).expect("removal");
        assert_eq!(index_text(&dir, "a.txt"), "1\n2\n3\n4\n5\n6\n7\n8\n10\n11");

        // A line that is not a change: the diff shown is out of date.
        assert!(apply_lines(&dir, "a.txt", false, &[(Old(5), "5".into())]).is_err());
        // The right number, another text: the line moved since it was shown.
        assert!(apply_lines(&dir, "a.txt", false, &[(New(9), "9".into())]).is_err());
        assert_eq!(index_text(&dir, "a.txt"), "1\n2\n3\n4\n5\n6\n7\n8\n10\n11");

        // Every change picked: the whole file, as with "+".
        let all: Vec<Picked> = diff(&dir, "a.txt", false)
            .expect("diff")
            .lines
            .iter()
            .filter_map(picked)
            .collect();
        apply_lines(&dir, "a.txt", false, &all).expect("all");
        assert!(status(&dir).expect("status").unstaged.is_empty());

        // A new file: part of it staged, the rest stays untracked work.
        fs::write(dir.join("b.txt"), "x\ny\nz\n").expect("write");
        apply_lines(&dir, "b.txt", false, &pk(&dir, "b.txt", false, &[New(2)])).expect("new file");
        assert_eq!(index_text(&dir, "b.txt"), "y\n");
        let c = status(&dir).expect("status");
        assert!(c.staged.iter().any(|s| s.path == "b.txt"));
        assert!(c.unstaged.iter().any(|s| s.path == "b.txt"));
        let _ = fs::remove_dir_all(&dir);
    }

    fn added_lines(d: &FileDiff) -> Vec<&str> {
        d.lines
            .iter()
            .filter(|l| l.kind == crate::repo::LineKind::Added)
            .map(|l| l.text.as_str())
            .collect()
    }

    #[test]
    fn untracked_file_in_untracked_subdir_has_diff_and_line_staging() {
        let dir = init("untracked-subdir");
        // Tracked parent dir with a committed file, plus untracked nested subdirs
        // (mirrors docs/existing.md + docs/tests/analyse_scenarios_chatbot.md).
        fs::create_dir_all(dir.join("docs")).expect("mkdir");
        fs::write(dir.join("docs/existing.md"), "old\n").expect("write");
        stage(&dir, &["docs/existing.md".into()]).expect("stage");
        commit(&dir, "first", false).expect("commit");

        fs::write(dir.join("docs/new.md"), "in tracked dir\n").expect("write");
        fs::create_dir_all(dir.join("docs/tests")).expect("mkdir");
        fs::write(
            dir.join("docs/tests/analyse_scenarios_chatbot.md"),
            "# TP 21 — Scénarios\n\nContenu\n",
        )
        .expect("write");
        fs::create_dir_all(dir.join("tests/chatbot")).expect("mkdir");
        fs::write(dir.join("tests/chatbot/scenarios.yaml"), "a: 1\nb: 2\n").expect("write");
        fs::create_dir_all(dir.join("app")).expect("mkdir");
        fs::write(dir.join("app/[id].tsx"), "export default 1;\n").expect("write");
        fs::write(dir.join("docs/résumé éà.md"), "ligne 1\n").expect("write");
        fs::create_dir_all(dir.join("data/parquet")).expect("mkdir");
        fs::write(dir.join("data/parquet/sample.parquet"), b"PAR1\0\x01\x02").expect("write");
        fs::write(dir.join("docs/empty.md"), "").expect("write");

        assert_eq!(
            added_lines(&diff(&dir, "docs/new.md", false).expect("diff")),
            vec!["in tracked dir"]
        );
        assert_eq!(
            added_lines(
                &diff(&dir, "docs/tests/analyse_scenarios_chatbot.md", false).expect("diff")
            ),
            vec!["# TP 21 — Scénarios", "", "Contenu"]
        );
        assert_eq!(
            added_lines(&diff(&dir, "tests/chatbot/scenarios.yaml", false).expect("diff")),
            vec!["a: 1", "b: 2"]
        );
        assert_eq!(
            added_lines(&diff(&dir, "app/[id].tsx", false).expect("diff")),
            vec!["export default 1;"]
        );
        assert_eq!(
            added_lines(&diff(&dir, "docs/résumé éà.md", false).expect("diff")),
            vec!["ligne 1"]
        );
        let bin = diff(&dir, "data/parquet/sample.parquet", false).expect("binary diff");
        assert!(bin.binary, "binary untracked file in subdir is detected");
        let empty = diff(&dir, "docs/empty.md", false).expect("empty diff");
        assert!(!empty.binary && empty.lines.is_empty());

        let picked = vec![(LineRef::New(1), "a: 1".into())];
        apply_lines(&dir, "tests/chatbot/scenarios.yaml", false, &picked).expect("stage line");
        assert_eq!(index_text(&dir, "tests/chatbot/scenarios.yaml"), "a: 1\n");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn untracked_file_under_ignored_parent_dir_with_negation_has_diff() {
        let dir = init("ignored-parent");
        fs::write(
            dir.join(".gitignore"),
            "out/*\n!out/sub/\nout/sub/*\n!out/sub/keep.txt\n",
        )
        .expect("gitignore");
        stage(&dir, &[".gitignore".into()]).expect("stage");
        commit(&dir, "first", false).expect("commit");

        fs::create_dir_all(dir.join("out/sub")).expect("mkdir");
        fs::write(dir.join("out/ignored.txt"), "skip\n").expect("write");
        fs::write(dir.join("out/sub/keep.txt"), "kept 1\nkept 2\n").expect("write");
        let c = status(&dir).expect("status");
        assert!(
            c.unstaged
                .iter()
                .any(|u| u.path == "out/sub/keep.txt" && u.kind == ChangeKind::Untracked),
            "status lists negated file under ignored dir: {:?}",
            c.unstaged
        );
        assert_eq!(
            added_lines(&diff(&dir, "out/sub/keep.txt", false).expect("diff")),
            vec!["kept 1", "kept 2"]
        );
        let picked = vec![(LineRef::New(1), "kept 1".into())];
        apply_lines(&dir, "out/sub/keep.txt", false, &picked).expect("stage line");
        assert_eq!(index_text(&dir, "out/sub/keep.txt"), "kept 1\n");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn untracked_file_fallback_handles_nested_git_dir_with_tracked_sibling() {
        let dir = init("nested-git-fallback");
        fs::create_dir_all(dir.join("sub")).expect("mkdir");
        fs::write(dir.join("sub/tracked.txt"), "v1\n").expect("write");
        stage(&dir, &["sub/tracked.txt".into()]).expect("stage");
        commit(&dir, "first", false).expect("commit");

        // A nested .git entry next to a tracked file causes libgit2's
        // single-pathspec diff to stop descending into `sub/` even though
        // `status()` descends into it because of the tracked sibling.
        Repository::init(dir.join("sub")).expect("nested init");
        fs::write(dir.join("sub/new.txt"), "hello\nworld\n").expect("write");
        fs::write(dir.join("sub/bin.dat"), b"abc\0def").expect("write bin");

        let c = status(&dir).expect("status");
        assert!(
            c.unstaged
                .iter()
                .any(|u| u.path == "sub/new.txt" && u.kind == ChangeKind::Untracked)
        );
        assert_eq!(
            added_lines(&diff(&dir, "sub/new.txt", false).expect("diff")),
            vec!["hello", "world"]
        );
        assert!(diff(&dir, "sub/bin.dat", false).expect("bin diff").binary);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn renamed_staged_file_with_unstaged_edits_uses_new_path_and_has_diff() {
        let dir = init("renamed-edit");
        fs::write(dir.join("old.txt"), "line 1\nline 2\nline 3\n").expect("write");
        stage(&dir, &["old.txt".into()]).expect("stage");
        commit(&dir, "first", false).expect("commit");

        fs::rename(dir.join("old.txt"), dir.join("new.txt")).expect("rename");
        stage(&dir, &["old.txt".into(), "new.txt".into()]).expect("stage rename");
        fs::write(dir.join("new.txt"), "line 1\nline 2\nline 3\nline 4\n").expect("edit");

        let c = status(&dir).expect("status");
        assert!(
            c.staged
                .iter()
                .any(|s| s.path == "new.txt" && s.kind == ChangeKind::Renamed),
            "staged rename reports new path: {:?}",
            c.staged
        );
        assert!(
            c.unstaged
                .iter()
                .any(|u| u.path == "new.txt" && u.kind == ChangeKind::Modified),
            "unstaged edit after rename reports new path: {:?}",
            c.unstaged
        );
        assert_eq!(
            added_lines(&diff(&dir, "new.txt", true).expect("staged diff")),
            vec!["line 1", "line 2", "line 3"]
        );
        assert_eq!(
            added_lines(&diff(&dir, "new.txt", false).expect("unstaged diff")),
            vec!["line 4"]
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn stage_commit_amend_cycle() {
        let dir = tmp("cycle");
        let repo = Repository::init(&dir).expect("init");
        git_cmd::isolate(&repo);
        let mut cfg = repo.config().expect("config");
        cfg.set_str("user.name", "T").expect("name");
        cfg.set_str("user.email", "t@t").expect("email");

        fs::write(dir.join("a.txt"), "1\n").expect("write");
        let c = status(&dir).expect("status");
        assert_eq!(c.unstaged.len(), 1);
        assert_eq!(c.unstaged[0].kind, ChangeKind::Untracked);
        assert!(commit(&dir, "x", false).is_err(), "nothing staged");

        stage(&dir, &["a.txt".into()]).expect("stage");
        let c = status(&dir).expect("status");
        assert_eq!((c.staged.len(), c.unstaged.len()), (1, 0));
        assert!(!diff(&dir, "a.txt", true).expect("diff").lines.is_empty());
        assert!(commit(&dir, "  ", false).is_err(), "empty message");
        commit(&dir, "first", false).expect("commit");

        fs::write(dir.join("a.txt"), "2\n").expect("write");
        let c = status(&dir).expect("status");
        assert_eq!(c.unstaged[0].kind, ChangeKind::Modified);
        assert!(!diff(&dir, "a.txt", false).expect("diff").lines.is_empty());
        stage(&dir, &["a.txt".into()]).expect("stage");
        unstage(&dir, &["a.txt".into()]).expect("unstage");
        assert_eq!(status(&dir).expect("status").staged.len(), 0);
        stage(&dir, &["a.txt".into()]).expect("stage");
        commit(&dir, "first, reworded", true).expect("amend");
        let head = repo.head().expect("head").peel_to_commit().expect("commit");
        assert_eq!(head.message().ok(), Some("first, reworded\n"));
        assert_eq!(head.parent_count(), 0, "amend keeps a single commit");

        fs::remove_file(dir.join("a.txt")).expect("rm");
        stage(&dir, &["a.txt".into()]).expect("stage deletion");
        let c = status(&dir).expect("status");
        assert_eq!(c.staged[0].kind, ChangeKind::Deleted);
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    fn head(dir: &Path) -> Option<Oid> {
        let repo = Repository::open(dir).expect("open");
        repo.head().ok().and_then(|h| h.target())
    }

    #[test]
    fn message_is_kept_verbatim() {
        let dir = init("verbatim");
        fs::write(dir.join("a.txt"), "1\n").expect("write");
        stage(&dir, &["a.txt".into()]).expect("stage");
        let repo = Repository::open(&dir).expect("open");
        repo.config()
            .expect("config")
            .set_str("commit.cleanup", "strip")
            .expect("cleanup");
        commit(&dir, "feat: x\n\n#12 closes it", false).expect("commit");
        let c = repo.head().expect("head").peel_to_commit().expect("commit");
        assert_eq!(c.message().ok(), Some("feat: x\n\n#12 closes it\n"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn commit_runs_the_pre_commit_hook() {
        let dir = init("hook-pre");
        let repo = Repository::open(&dir).expect("open");
        git_cmd::hook(&repo, "pre-commit", "touch marker");
        fs::write(dir.join("a.txt"), "1\n").expect("write");
        stage(&dir, &["a.txt".into()]).expect("stage");
        commit(&dir, "first", false).expect("commit");
        assert!(dir.join("marker").exists(), "pre-commit ran");
        assert!(head(&dir).is_some());
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn a_failing_commit_msg_hook_refuses() {
        let dir = init("hook-msg");
        fs::write(dir.join("a.txt"), "1\n").expect("write");
        stage(&dir, &["a.txt".into()]).expect("stage");
        commit(&dir, "first", false).expect("commit");
        let before = head(&dir);
        let repo = Repository::open(&dir).expect("open");
        git_cmd::hook(&repo, "commit-msg", "echo 'bad message' >&2; exit 1");
        fs::write(dir.join("a.txt"), "2\n").expect("write");
        stage(&dir, &["a.txt".into()]).expect("stage");
        let err = commit(&dir, "second", false).expect_err("refused");
        assert_eq!(err, CommitError::Refused("bad message".into()));
        assert_eq!(head(&dir), before, "nothing committed");
        let c = status(&dir).expect("status");
        assert_eq!(c.staged.len(), 1, "staging kept");
        let err = commit(&dir, "reworded", true).expect_err("amend refused too");
        assert!(matches!(err, CommitError::Refused(_)));
        assert_eq!(head(&dir), before);
        let _ = fs::remove_dir_all(&dir);
    }
}
