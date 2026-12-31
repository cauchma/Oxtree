//! Merge conflict resolution (J7). The only module that writes to the
//! repository, and only on an explicit user action: write a resolved file,
//! commit the merge, abort the merge.

use std::fmt;
use std::path::Path;

use git2::{MergeFileInput, MergeFileOptions, ObjectType, Oid, RepositoryState, ResetType};

use crate::i18n;
use crate::repo::{self, lossy};

mod start;
pub use start::{Expected, MergeMode, StartError, Started, start};

#[derive(Debug, Clone)]
pub enum MergeError {
    Git(String),
    Io(String),
    Invalid(String),
    /// The file on disk is no longer the one Oxtree read or wrote (edited in
    /// an editor): nothing is written.
    Changed(String),
    /// `git commit` refused to conclude the merge (a hook, signing…): its
    /// output. The merge is still in progress.
    Refused(String),
}

impl fmt::Display for MergeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MergeError::Git(m) => write!(f, "{}: {m}", i18n::tr("Git error", "erreur git")),
            MergeError::Io(m) => write!(f, "{}: {m}", i18n::tr("write error", "erreur d'écriture")),
            MergeError::Invalid(m) | MergeError::Refused(m) => f.write_str(m),
            MergeError::Changed(path) if i18n::is_fr() => {
                write!(f, "«\u{a0}{path}\u{a0}» a été modifié dans l'éditeur.")
            }
            MergeError::Changed(path) => write!(f, "\"{path}\" was changed in the editor."),
        }
    }
}

impl From<git2::Error> for MergeError {
    fn from(e: git2::Error) -> Self {
        MergeError::Git(e.message().to_string())
    }
}

impl From<std::io::Error> for MergeError {
    fn from(e: std::io::Error) -> Self {
        MergeError::Io(e.to_string())
    }
}

impl From<repo::RepoError> for MergeError {
    fn from(e: repo::RepoError) -> Self {
        MergeError::Git(e.to_string())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Ours,
    Theirs,
}

/// One conflict hunk. Lines keep their end-of-line characters.
#[derive(Debug, Clone)]
pub struct Block {
    pub ours: Vec<String>,
    pub theirs: Vec<String>,
    pub base: Vec<String>,
    /// First line of the hunk in our version (1-based).
    pub line: usize,
    /// Sides sent to the result, in the order they were chosen. Empty: unresolved.
    pub choice: Vec<Side>,
}

impl Block {
    pub fn is_resolved(&self) -> bool {
        !self.choice.is_empty()
    }

    pub fn side(&self, side: Side) -> &[String] {
        match side {
            Side::Ours => &self.ours,
            Side::Theirs => &self.theirs,
        }
    }

    /// Longest of the three versions, in lines (aligned height of variant B).
    pub fn height(&self) -> usize {
        self.ours.len().max(self.theirs.len()).max(self.base.len())
    }

    /// Lines kept in the result, with their origin.
    pub fn result(&self) -> Vec<(Side, &str)> {
        self.choice
            .iter()
            .flat_map(|&s| self.side(s).iter().map(move |l| (s, l.as_str())))
            .collect()
    }
}

#[derive(Debug, Clone)]
pub enum Segment {
    Common(Vec<String>),
    Conflict(Block),
}

#[derive(Debug, Clone)]
pub struct ConflictFile {
    pub path: String,
    pub segments: Vec<Segment>,
    /// Why the file cannot be resolved in the app (binary, not UTF-8).
    pub unsupported: Option<String>,
    /// The file on disk and in the index matches the current choices.
    pub written: bool,
    /// The file on disk when Oxtree read or last wrote it (`None`: absent):
    /// a different file on disk was edited outside, it is not overwritten.
    pub disk: Option<Vec<u8>>,
    /// A side is binary: nothing to open in an editor.
    pub binary: bool,
    /// Read again from disk ("Reload from disk"): its blocks are the
    /// editor's, a refresh keeps them (and `disk`) as they are.
    pub reloaded: bool,
    /// On load, the file on disk was not git's conflict file any more
    /// (edited before the screen opened).
    pub edited: bool,
}

impl ConflictFile {
    pub fn blocks(&self) -> impl Iterator<Item = &Block> {
        self.segments.iter().filter_map(|s| match s {
            Segment::Conflict(b) => Some(b),
            Segment::Common(_) => None,
        })
    }

    pub fn block_count(&self) -> usize {
        self.blocks().count()
    }

    pub fn resolved_count(&self) -> usize {
        self.blocks().filter(|b| b.is_resolved()).count()
    }

    pub fn is_resolved(&self) -> bool {
        self.unsupported.is_none() && self.resolved_count() == self.block_count()
    }

    /// The `n`-th conflict block.
    pub fn block_mut(&mut self, n: usize) -> Option<&mut Block> {
        self.segments
            .iter_mut()
            .filter_map(|s| match s {
                Segment::Conflict(b) => Some(b),
                Segment::Common(_) => None,
            })
            .nth(n)
    }

    /// The file as it will be written; `None` while a block is unresolved.
    pub fn render(&self) -> Option<String> {
        if !self.is_resolved() {
            return None;
        }
        let mut lines: Vec<&str> = Vec::new();
        for seg in &self.segments {
            match seg {
                Segment::Common(l) => lines.extend(l.iter().map(String::as_str)),
                Segment::Conflict(b) => lines.extend(b.result().into_iter().map(|(_, l)| l)),
            }
        }
        let mut out = String::new();
        let last = lines.len().saturating_sub(1);
        for (i, l) in lines.iter().enumerate() {
            out.push_str(l);
            // A line without end-of-line followed by more content.
            if i < last && !l.ends_with('\n') {
                out.push('\n');
            }
        }
        Some(out)
    }
}

/// A merge in progress.
#[derive(Debug, Clone)]
pub struct MergeState {
    pub ours_name: String,
    pub theirs_name: String,
    pub ours_short: String,
    pub theirs_short: String,
    /// MERGE_HEAD (`None` if unreadable): the second parent of the next commit.
    pub theirs_oid: Option<Oid>,
    pub files: Vec<ConflictFile>,
    /// Files changed by the merge and staged without conflict.
    pub auto_merged: usize,
    /// Content of MERGE_MSG.
    pub message: String,
}

impl MergeState {
    pub fn total_blocks(&self) -> usize {
        self.files.iter().map(ConflictFile::block_count).sum()
    }

    pub fn resolved_blocks(&self) -> usize {
        self.files.iter().map(ConflictFile::resolved_count).sum()
    }

    /// Every file is resolved and written (the merge can be committed).
    pub fn ready(&self) -> bool {
        self.files.iter().all(|f| f.is_resolved() && f.written)
    }

    /// Files written by Oxtree then edited again outside (`paths`, from
    /// `changed_on_disk`): back to "to stage", so that the merge is not
    /// committed with the version Oxtree staged.
    pub fn mark_changed(&mut self, paths: &[String]) {
        for f in self.files.iter_mut().filter(|f| paths.contains(&f.path)) {
            f.written = false;
        }
    }

    /// After a refresh (`self` read again): the choices made in `old` stay
    /// on the files still in conflict, a file reloaded from the editor stays
    /// whole (its blocks and `disk` go together), written files stay.
    pub fn carry_over(&mut self, old: MergeState) {
        let mut files = Vec::new();
        for f in old.files {
            match self.files.iter().position(|n| n.path == f.path) {
                Some(i) if f.reloaded => {
                    self.files.remove(i);
                    files.push(f);
                }
                Some(i) => {
                    let mut n = self.files.remove(i);
                    // What Oxtree last saw: an edit outside stays detected.
                    n.disk.clone_from(&f.disk);
                    if n.block_count() == f.block_count() {
                        for (a, b) in f.blocks().zip(0..) {
                            if let Some(nb) = n.block_mut(b) {
                                nb.choice = a.choice.clone();
                            }
                        }
                    }
                    files.push(n);
                }
                None if f.written => files.push(f),
                None => {}
            }
        }
        files.append(&mut self.files);
        self.files = files;
    }

    /// Replaces the choice of a block. The file is no longer in sync with disk.
    pub fn set_choice(&mut self, file: usize, block: usize, choice: Vec<Side>) {
        if let Some(f) = self.files.get_mut(file)
            && let Some(b) = f.block_mut(block)
        {
            b.choice = choice;
            f.written = false;
        }
    }

    /// Sends a side to the result after the ones already sent (variant B).
    pub fn send_side(&mut self, file: usize, block: usize, side: Side) {
        let Some(b) = self.files.get(file).and_then(|f| f.blocks().nth(block)) else {
            return;
        };
        if b.choice.contains(&side) {
            return;
        }
        let mut choice = b.choice.clone();
        choice.push(side);
        self.set_choice(file, block, choice);
    }

    /// Writes a resolved file to the working tree and stages it; refused
    /// (`MergeError::Changed`) when the file on disk was edited outside.
    pub fn write_file(&mut self, workdir: &Path, file: usize) -> Result<(), MergeError> {
        self.write_checked(workdir, file, false)
    }

    /// `write_file` over a file edited outside ("Overwrite with my choices").
    pub fn overwrite_file(&mut self, workdir: &Path, file: usize) -> Result<(), MergeError> {
        self.write_checked(workdir, file, true)
    }

    fn write_checked(
        &mut self,
        workdir: &Path,
        file: usize,
        force: bool,
    ) -> Result<(), MergeError> {
        let f = self.files.get_mut(file).ok_or_else(|| {
            MergeError::Invalid(i18n::tr("unknown file", "fichier inconnu").into())
        })?;
        let content = f.render().ok_or_else(|| {
            MergeError::Invalid(
                i18n::tr(
                    "conflicts remain in this file",
                    "il reste des conflits dans ce fichier",
                )
                .into(),
            )
        })?;
        let repo = repo::discover(workdir)?;
        let root = repo.workdir().ok_or_else(|| {
            MergeError::Invalid(
                i18n::tr(
                    "repository has no working directory",
                    "dépôt sans working tree",
                )
                .into(),
            )
        })?;
        let full = root.join(&f.path);
        let now = std::fs::read(&full).ok();
        // Edited outside since Oxtree read it, or before the screen opened
        // (`edited`): only "Overwrite with my choices" (`force`) writes.
        if !force && (now != f.disk || f.edited) {
            return Err(MergeError::Changed(f.path.clone()));
        }
        // Already as it should be (reloaded from the editor): staged as is.
        if now.as_deref() != Some(content.as_bytes()) {
            std::fs::write(&full, &content)?;
        }
        f.disk = Some(content.into_bytes());
        f.edited = false;
        let mut index = repo.index()?;
        index.add_path(Path::new(&f.path))?;
        index.write()?;
        f.written = true;
        Ok(())
    }
}

/// Reads a conflicted file again from disk (edited in an editor): its
/// markers become the blocks, unresolved; without markers left the file is
/// resolved, staged as it is (not rewritten).
pub fn reload_file(workdir: &Path, f: &mut ConflictFile) -> Result<(), MergeError> {
    let repo = repo::discover(workdir)?;
    let root = repo.workdir().ok_or_else(|| {
        MergeError::Invalid(
            i18n::tr(
                "repository has no working directory",
                "dépôt sans working tree",
            )
            .into(),
        )
    })?;
    let bytes = std::fs::read(root.join(&f.path)).map_err(|e| {
        MergeError::Invalid(if i18n::is_fr() {
            format!("Impossible de lire «\u{a0}{}\u{a0}» ({e})", f.path)
        } else {
            format!("Could not read \"{}\" ({e})", f.path)
        })
    })?;
    let text = String::from_utf8(bytes.clone()).map_err(|_| {
        MergeError::Invalid(
            i18n::tr(
                "non-UTF-8 file: resolve it in your editor, then stage it with git add",
                "fichier non UTF-8\u{a0}: résolvez-le dans votre éditeur, puis stagez-le avec git add",
            )
            .into(),
        )
    })?;
    // A block left half-edited would be cut from the file: refused.
    let segments = parse_markers(&text, true).ok_or_else(|| {
        MergeError::Invalid(if i18n::is_fr() {
            format!(
                "Marqueurs de conflit incomplets dans «\u{a0}{}\u{a0}»\u{a0}: corrigez-les dans l'éditeur.",
                f.path
            )
        } else {
            format!(
                "Incomplete conflict markers in \"{}\": fix them in the editor.",
                f.path
            )
        })
    })?;
    f.segments = segments;
    f.unsupported = None;
    f.written = false;
    f.disk = Some(bytes);
    f.reloaded = true;
    f.edited = false;
    Ok(())
}

/// The file on disk holds the same conflicts as git's (same common lines,
/// same sides; labels and the base may differ with the conflict style).
fn same_conflicts(disk: &[u8], git: &[Segment]) -> bool {
    // CRLF on disk (core.autocrlf) against LF from the index: not an edit.
    let lf = |l: &str| l.replace("\r\n", "\n");
    let Some(on_disk) = std::str::from_utf8(disk)
        .ok()
        .and_then(|t| parse_markers(t, true))
    else {
        return false;
    };
    let flat = |segs: &[Segment]| -> Vec<String> {
        let mut out = Vec::new();
        for s in segs {
            match s {
                Segment::Common(l) => out.extend(l.iter().map(|x| lf(x))),
                Segment::Conflict(b) => {
                    out.push("<".into());
                    out.extend(b.ours.iter().map(|x| lf(x)));
                    out.push("=".into());
                    out.extend(b.theirs.iter().map(|x| lf(x)));
                    out.push(">".into());
                }
            }
        }
        out
    };
    flat(&on_disk) == flat(git)
}

/// Paths of `files` (path, content Oxtree last read or wrote) whose file on
/// disk differs now. Reads the disk: off the UI thread.
pub fn changed_on_disk(workdir: &Path, files: &[(String, Option<Vec<u8>>)]) -> Vec<String> {
    let Some(root) = repo::discover(workdir)
        .ok()
        .and_then(|r| r.workdir().map(Path::to_path_buf))
    else {
        return Vec::new();
    };
    files
        .iter()
        .filter(|(path, disk)| std::fs::read(root.join(path)).ok() != *disk)
        .map(|(path, _)| path.clone())
        .collect()
}

/// Splits a diff3-style merge result into common lines and conflict blocks.
/// `strict` (a file from an editor): `None` for an unclosed block or a
/// marker out of place.
fn parse_markers(content: &str, strict: bool) -> Option<Vec<Segment>> {
    #[derive(PartialEq)]
    enum Zone {
        Common,
        Ours,
        Base,
        Theirs,
    }
    let mut segments = Vec::new();
    let mut common: Vec<String> = Vec::new();
    let mut zone = Zone::Common;
    let mut block = Block {
        ours: vec![],
        theirs: vec![],
        base: vec![],
        line: 0,
        choice: vec![],
    };
    let mut ours_line = 1;
    for line in content.split_inclusive('\n') {
        let bare = line.trim_end_matches(['\r', '\n']);
        let (open, base, mid, close) = (
            bare.starts_with("<<<<<<<"),
            bare.starts_with("|||||||"),
            bare == "=======",
            bare.starts_with(">>>>>>>"),
        );
        let misplaced = match zone {
            Zone::Common => base || mid || close,
            Zone::Ours => open || close,
            Zone::Base => open || base || close,
            Zone::Theirs => open || base || mid,
        };
        if strict && misplaced {
            return None;
        }
        match zone {
            Zone::Common if bare.starts_with("<<<<<<<") => {
                if !common.is_empty() {
                    segments.push(Segment::Common(std::mem::take(&mut common)));
                }
                block.line = ours_line;
                zone = Zone::Ours;
            }
            Zone::Ours if bare.starts_with("|||||||") => zone = Zone::Base,
            Zone::Ours | Zone::Base if bare == "=======" => zone = Zone::Theirs,
            Zone::Theirs if bare.starts_with(">>>>>>>") => {
                ours_line += block.ours.len();
                let finished = std::mem::replace(
                    &mut block,
                    Block {
                        ours: vec![],
                        theirs: vec![],
                        base: vec![],
                        line: 0,
                        choice: vec![],
                    },
                );
                segments.push(Segment::Conflict(finished));
                zone = Zone::Common;
            }
            Zone::Common => {
                ours_line += 1;
                common.push(line.to_string());
            }
            Zone::Ours => block.ours.push(line.to_string()),
            Zone::Base => block.base.push(line.to_string()),
            Zone::Theirs => block.theirs.push(line.to_string()),
        }
    }
    if strict && zone != Zone::Common {
        return None;
    }
    if !common.is_empty() {
        segments.push(Segment::Common(common));
    }
    Some(segments)
}

fn blob_text(
    repo: &git2::Repository,
    entry: Option<&git2::IndexEntry>,
) -> Result<Vec<u8>, git2::Error> {
    match entry {
        Some(e) => Ok(repo.find_blob(e.id)?.content().to_vec()),
        None => Ok(Vec::new()),
    }
}

/// Reads the three versions of a file and cuts them into conflict blocks.
fn read_conflict(
    repo: &git2::Repository,
    conflict: &git2::IndexConflict,
) -> Result<ConflictFile, MergeError> {
    let entry = conflict
        .our
        .as_ref()
        .or(conflict.their.as_ref())
        .or(conflict.ancestor.as_ref())
        .ok_or_else(|| {
            MergeError::Invalid(i18n::tr("conflict without entry", "conflit sans entrée").into())
        })?;
    let path = lossy(&entry.path);
    let disk = repo
        .workdir()
        .and_then(|root| std::fs::read(root.join(&path)).ok());
    let base = blob_text(repo, conflict.ancestor.as_ref())?;
    let ours = blob_text(repo, conflict.our.as_ref())?;
    let theirs = blob_text(repo, conflict.their.as_ref())?;

    let binary = [&base, &ours, &theirs].iter().any(|b| b.contains(&0));
    let unsupported = [&base, &ours, &theirs].iter().find_map(|b| {
        if b.contains(&0) {
            Some(
                i18n::tr(
                    "binary file: resolve it with Git from the command line",
                    "fichier binaire : à résoudre avec git en ligne de commande",
                )
                .to_string(),
            )
        } else if std::str::from_utf8(b).is_err() {
            Some(
                i18n::tr(
                    "non-UTF-8 file: resolve it in your editor, then stage it with git add",
                    "fichier non UTF-8\u{a0}: résolvez-le dans votre éditeur, puis stagez-le avec git add",
                )
                .to_string(),
            )
        } else {
            None
        }
    });
    if unsupported.is_some() {
        return Ok(ConflictFile {
            path,
            segments: Vec::new(),
            unsupported,
            written: false,
            disk,
            binary,
            reloaded: false,
            edited: false,
        });
    }

    fn input<'a>(content: &'a [u8], path: &str) -> MergeFileInput<'a> {
        let mut i = MergeFileInput::new();
        i.content(content);
        i.path(path);
        i
    }
    let mut opts = MergeFileOptions::new();
    opts.style_diff3(true);
    let merged = git2::merge_file(
        &input(&base, &path),
        &input(&ours, &path),
        &input(&theirs, &path),
        Some(&mut opts),
    )?;
    let text = String::from_utf8_lossy(merged.content()).into_owned();
    let segments = parse_markers(&text, false).unwrap_or_default();
    let edited = disk
        .as_deref()
        .is_some_and(|d| !same_conflicts(d, &segments));
    Ok(ConflictFile {
        path,
        segments,
        unsupported: None,
        written: false,
        disk,
        binary: false,
        reloaded: false,
        edited,
    })
}

/// Branch name from a MERGE_MSG first line ("Merge branch 'x' into main").
fn theirs_from_message(message: &str) -> Option<String> {
    let first = message.lines().next()?;
    let start = first.find('\'')? + 1;
    let len = first[start..].find('\'')?;
    Some(first[start..start + len].to_string())
}

/// The merge in progress in the repository of `workdir`, if any.
pub fn load(workdir: &Path) -> Result<Option<MergeState>, MergeError> {
    let mut repo = repo::discover(workdir)?;
    if repo.state() != RepositoryState::Merge {
        return Ok(None);
    }
    let mut heads = Vec::new();
    repo.mergehead_foreach(|oid| {
        heads.push(*oid);
        true
    })?;
    let message = repo.message().unwrap_or_default();
    let head_commit = repo.head()?.peel_to_commit()?;
    let short = |oid: Oid| oid.to_string().chars().take(7).collect::<String>();
    let theirs_short = heads.first().map(|o| short(*o)).unwrap_or_default();
    let ours_name = repo.head()?.shorthand().unwrap_or("HEAD").to_string();
    let theirs_name = theirs_from_message(&message).unwrap_or_else(|| theirs_short.clone());

    let index = repo.index()?;
    let mut files = Vec::new();
    for conflict in index.conflicts()? {
        files.push(read_conflict(&repo, &conflict?)?);
    }
    let conflicted: Vec<&str> = files.iter().map(|f| f.path.as_str()).collect();
    let head_tree = head_commit.tree()?;
    let diff = repo.diff_tree_to_index(Some(&head_tree), Some(&index), None)?;
    let auto_merged = diff
        .deltas()
        .filter(|d| {
            let p = d
                .new_file()
                .path()
                .map(|p| lossy(p.as_os_str().as_encoded_bytes()));
            p.is_some_and(|p| !conflicted.contains(&p.as_str()))
        })
        .count();
    // A merge with nothing to resolve (all staged) can still be committed.
    for f in &mut files {
        f.written = false;
    }
    Ok(Some(MergeState {
        ours_name,
        theirs_name,
        ours_short: short(head_commit.id()),
        theirs_short,
        theirs_oid: heads.first().copied(),
        files,
        auto_merged,
        message,
    }))
}

/// Creates the merge commit (HEAD and MERGE_HEAD as parents) and ends the
/// merge with `git commit --no-edit`, as in a terminal: hooks and
/// `commit.gpgsign` apply, the message is MERGE_MSG as git prepared it,
/// its "# Conflicts:" lines dropped (`--cleanup=strip`, as when saved from
/// the editor in a terminal).
pub fn commit(workdir: &Path) -> Result<Oid, MergeError> {
    let repo = repo::discover(workdir)?;
    if repo.state() != RepositoryState::Merge {
        return Err(MergeError::Invalid(
            i18n::tr("no merge in progress", "aucun merge en cours").into(),
        ));
    }
    let index = repo.index()?;
    if index.has_conflicts() {
        return Err(MergeError::Invalid(
            i18n::tr(
                "unresolved conflicts remain",
                "il reste des conflits non résolus",
            )
            .into(),
        ));
    }
    let before = repo.head()?.peel_to_commit()?.id();
    crate::changes::git_cmd::run(workdir, &["commit", "--no-edit", "--cleanup=strip"], None)
        .map_err(|e| match e {
            crate::changes::git_cmd::Failure::Refused(text) => MergeError::Refused(text),
            timeout @ crate::changes::git_cmd::Failure::TimedOut(_) => {
                MergeError::Refused(timeout.to_string())
            }
            launch @ crate::changes::git_cmd::Failure::Launch(_) => {
                MergeError::Invalid(launch.to_string())
            }
        })?;
    // Read again: git moved HEAD and ended the merge.
    let repo = repo::discover(workdir)?;
    let now = repo.head()?.peel_to_commit()?.id();
    if now == before || repo.state() == RepositoryState::Merge {
        return Err(MergeError::Invalid(
            i18n::tr("git created no commit", "git n'a créé aucun commit").into(),
        ));
    }
    Ok(now)
}

/// Abandons the merge: hard reset on HEAD (working tree changes are lost).
pub fn abort(workdir: &Path) -> Result<(), MergeError> {
    let repo = repo::discover(workdir)?;
    let head = repo.head()?.peel(ObjectType::Commit)?;
    repo.reset(&head, ResetType::Hard, None)?;
    repo.cleanup_state()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static COUNTER: AtomicUsize = AtomicUsize::new(0);

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> TempDir {
            let n = COUNTER.fetch_add(1, Ordering::SeqCst);
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos());
            let dir = std::env::temp_dir()
                .join(format!("oxtree-test-{}-{nanos}-{n}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            TempDir(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn lines(prefix: &str, a: &str, b: &str) -> String {
        (1..=12)
            .map(|i| match i {
                2 => format!("{a}\n"),
                11 => format!("{b}\n"),
                _ => format!("{prefix}{i}\n"),
            })
            .collect()
    }

    fn commit_all(repo: &git2::Repository, msg: &str) -> Oid {
        let mut index = repo.index().unwrap();
        index
            .add_all(["*"].iter(), git2::IndexAddOption::DEFAULT, None)
            .unwrap();
        index.write().unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let sig = git2::Signature::now("Test", "test@example.com").unwrap();
        let parents: Vec<git2::Commit<'_>> = repo
            .head()
            .ok()
            .and_then(|h| h.peel_to_commit().ok())
            .into_iter()
            .collect();
        let refs: Vec<&git2::Commit<'_>> = parents.iter().collect();
        repo.commit(Some("HEAD"), &sig, &sig, msg, &tree, &refs)
            .unwrap()
    }

    /// A repository in the middle of a conflicting merge: two blocks in `f.txt`,
    /// plus `clean.txt` changed only on the feature branch.
    fn conflicted() -> (TempDir, git2::Repository) {
        let dir = TempDir::new();
        let repo = git2::Repository::init(&dir.0).unwrap();
        crate::changes::git_cmd::isolate(&repo);
        let mut cfg = repo.config().unwrap();
        cfg.set_str("user.name", "Test").unwrap();
        cfg.set_str("user.email", "test@example.com").unwrap();
        std::fs::write(dir.0.join("f.txt"), lines("l", "l2", "l11")).unwrap();
        std::fs::write(dir.0.join("clean.txt"), "one\n").unwrap();
        let base = commit_all(&repo, "base");
        let main_branch = repo.head().unwrap().name().unwrap().to_string();
        {
            let base_commit = repo.find_commit(base).unwrap();
            repo.branch("feature", &base_commit, false).unwrap();
        }

        std::fs::write(dir.0.join("f.txt"), lines("l", "ours2", "ours11")).unwrap();
        commit_all(&repo, "ours");

        repo.set_head("refs/heads/feature").unwrap();
        repo.checkout_head(Some(git2::build::CheckoutBuilder::new().force()))
            .unwrap();
        std::fs::write(dir.0.join("f.txt"), lines("l", "theirs2", "theirs11")).unwrap();
        std::fs::write(dir.0.join("clean.txt"), "one\ntwo\n").unwrap();
        commit_all(&repo, "theirs");

        repo.set_head(&main_branch).unwrap();
        repo.checkout_head(Some(git2::build::CheckoutBuilder::new().force()))
            .unwrap();
        {
            let theirs = repo.find_reference("refs/heads/feature").unwrap();
            let annotated = repo.reference_to_annotated_commit(&theirs).unwrap();
            repo.merge(&[&annotated], None, None).unwrap();
        }
        (dir, repo)
    }

    /// "Marquer comme résolu" of the Modifications screen: staging the file as
    /// it is ends its conflict, whether it was edited or deleted.
    #[test]
    fn staging_a_conflicted_file_resolves_it() {
        use crate::changes::{self, ChangeKind};
        for delete in [false, true] {
            let (dir, repo) = conflicted();
            if delete {
                std::fs::remove_file(dir.0.join("f.txt")).unwrap();
            } else {
                std::fs::write(dir.0.join("f.txt"), "resolved\n").unwrap();
            }
            changes::stage(&dir.0, &["f.txt".to_string()]).unwrap();
            let mut index = repo.index().unwrap();
            index.read(true).unwrap();
            assert!(!index.has_conflicts(), "delete = {delete}");
            let st = changes::status(&dir.0).unwrap();
            assert!(st.unstaged.iter().all(|c| c.kind != ChangeKind::Conflicted));
            assert!(st.staged.iter().any(|c| c.path == "f.txt"));
            assert!(load(&dir.0).unwrap().unwrap().files.is_empty());
        }
    }

    #[test]
    fn splits_conflicts_into_blocks() {
        let (dir, _repo) = conflicted();
        let state = load(&dir.0).unwrap().unwrap();
        assert_eq!(state.theirs_name, "feature");
        assert_eq!(state.files.len(), 1);
        assert_eq!(state.auto_merged, 1);
        let f = &state.files[0];
        assert_eq!(f.path, "f.txt");
        assert_eq!(f.block_count(), 2);
        let blocks: Vec<&Block> = f.blocks().collect();
        assert_eq!(blocks[0].ours, ["ours2\n"]);
        assert_eq!(blocks[0].theirs, ["theirs2\n"]);
        assert_eq!(blocks[0].base, ["l2\n"]);
        assert_eq!(blocks[0].line, 2);
        assert_eq!(blocks[1].line, 11);
        assert_eq!(state.total_blocks(), 2);
        assert_eq!(state.resolved_blocks(), 0);
        assert!(f.render().is_none());
    }

    #[test]
    fn no_merge_means_none() {
        let dir = TempDir::new();
        let repo = git2::Repository::init(&dir.0).unwrap();
        std::fs::write(dir.0.join("a"), "a\n").unwrap();
        commit_all(&repo, "a");
        assert!(load(&dir.0).unwrap().is_none());
    }

    #[test]
    fn three_choices_render_and_commit() {
        let (dir, repo) = conflicted();
        let mut state = load(&dir.0).unwrap().unwrap();
        state.set_choice(0, 0, vec![Side::Ours]);
        assert!(state.files[0].render().is_none());
        // Both, in click order: theirs then ours.
        state.send_side(0, 1, Side::Theirs);
        state.send_side(0, 1, Side::Ours);
        state.send_side(0, 1, Side::Ours); // already sent: ignored
        assert!(state.files[0].is_resolved());
        let expected = lines("l", "ours2", "theirs11\nours11");
        assert_eq!(state.files[0].render().unwrap(), expected);

        // Not committable before the file is written.
        assert!(!state.ready());
        assert!(commit(&dir.0).is_err());
        state.write_file(&dir.0, 0).unwrap();
        assert!(state.ready());
        assert_eq!(
            std::fs::read_to_string(dir.0.join("f.txt")).unwrap(),
            expected
        );

        let oid = commit(&dir.0).unwrap();
        let merged = repo.find_commit(oid).unwrap();
        assert_eq!(merged.parent_count(), 2);
        assert!(
            merged
                .message()
                .unwrap()
                .starts_with("Merge branch 'feature'")
        );
        assert_eq!(repo.state(), RepositoryState::Clean);
        assert!(load(&dir.0).unwrap().is_none());
        // Auto-merged file is part of the commit.
        let blob = merged.tree().unwrap().get_name("clean.txt").unwrap().id();
        assert_eq!(repo.find_blob(blob).unwrap().content(), b"one\ntwo\n");
    }

    /// The merge is concluded by `git commit`: a refusing hook leaves it in
    /// progress, HEAD unchanged; once the hook agrees, it runs and commits.
    #[cfg(unix)]
    #[test]
    fn concluding_runs_the_hooks() {
        use crate::changes::git_cmd::hook;
        let (dir, repo) = conflicted();
        let mut state = load(&dir.0).unwrap().unwrap();
        state.set_choice(0, 0, vec![Side::Ours]);
        state.set_choice(0, 1, vec![Side::Theirs]);
        state.write_file(&dir.0, 0).unwrap();
        let before = repo.head().unwrap().target();
        hook(&repo, "commit-msg", "echo 'no merges here' >&2; exit 1");
        let err = commit(&dir.0).unwrap_err();
        assert!(matches!(&err, MergeError::Refused(t) if t == "no merges here"));
        assert_eq!(repo.head().unwrap().target(), before);
        assert_eq!(repo.state(), RepositoryState::Merge);
        hook(&repo, "commit-msg", "touch marker");
        let oid = commit(&dir.0).unwrap();
        assert!(dir.0.join("marker").exists(), "commit-msg ran");
        assert_eq!(repo.find_commit(oid).unwrap().parent_count(), 2);
        assert_eq!(repo.state(), RepositoryState::Clean);
    }

    #[test]
    fn theirs_and_reset() {
        let (dir, _repo) = conflicted();
        let mut state = load(&dir.0).unwrap().unwrap();
        state.set_choice(0, 0, vec![Side::Theirs]);
        state.set_choice(0, 1, vec![Side::Theirs]);
        assert_eq!(
            state.files[0].render().unwrap(),
            lines("l", "theirs2", "theirs11")
        );
        state.set_choice(0, 1, vec![]);
        assert_eq!(state.resolved_blocks(), 1);
        assert!(state.files[0].render().is_none());
    }

    #[test]
    fn file_edited_outside_is_not_overwritten() {
        let (dir, _repo) = conflicted();
        let mut state = load(&dir.0).unwrap().unwrap();
        state.set_choice(0, 0, vec![Side::Ours]);
        state.set_choice(0, 1, vec![Side::Ours]);
        std::fs::write(dir.0.join("f.txt"), "edited\n").unwrap();
        let files = [(state.files[0].path.clone(), state.files[0].disk.clone())];
        assert_eq!(changed_on_disk(&dir.0, &files), ["f.txt"]);
        assert!(matches!(
            state.write_file(&dir.0, 0),
            Err(MergeError::Changed(_))
        ));
        assert_eq!(
            std::fs::read_to_string(dir.0.join("f.txt")).unwrap(),
            "edited\n"
        );
        state.overwrite_file(&dir.0, 0).unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.0.join("f.txt")).unwrap(),
            lines("l", "ours2", "ours11")
        );
        let files = [(state.files[0].path.clone(), state.files[0].disk.clone())];
        assert!(changed_on_disk(&dir.0, &files).is_empty());
    }

    #[test]
    fn reloaded_file_without_markers_is_resolved() {
        let (dir, _repo) = conflicted();
        let mut state = load(&dir.0).unwrap().unwrap();
        std::fs::write(dir.0.join("f.txt"), "fixed by hand\nno newline").unwrap();
        reload_file(&dir.0, &mut state.files[0]).unwrap();
        assert_eq!(state.files[0].block_count(), 0);
        assert!(state.files[0].is_resolved());
        state.write_file(&dir.0, 0).unwrap();
        assert!(state.ready());
        assert_eq!(
            std::fs::read_to_string(dir.0.join("f.txt")).unwrap(),
            "fixed by hand\nno newline"
        );
        // Markers left: blocks again, unresolved.
        let (dir, _repo) = conflicted();
        let mut state = load(&dir.0).unwrap().unwrap();
        reload_file(&dir.0, &mut state.files[0]).unwrap();
        assert_eq!(state.files[0].block_count(), 2);
        assert!(!state.files[0].is_resolved());
    }

    #[test]
    fn incomplete_markers_are_refused() {
        for text in [
            "a\n<<<<<<< x\nb\n",
            "a\n=======\nb\n",
            "a\n>>>>>>> z\n",
            "<<<<<<< x\na\n<<<<<<< y\n=======\nb\n>>>>>>> z\n",
        ] {
            assert!(parse_markers(text, true).is_none(), "{text:?}");
        }
        let (dir, _repo) = conflicted();
        let mut state = load(&dir.0).unwrap().unwrap();
        assert!(!state.files[0].edited, "git's file as written by the merge");
        std::fs::write(dir.0.join("f.txt"), "a\n<<<<<<< x\nb\n").unwrap();
        assert!(matches!(
            reload_file(&dir.0, &mut state.files[0]),
            Err(MergeError::Invalid(_))
        ));
        assert!(!state.files[0].reloaded);
        // Edited before loading: flagged, and never written over without
        // "Overwrite".
        let mut state = load(&dir.0).unwrap().unwrap();
        assert!(state.files[0].edited);
        state.set_choice(0, 0, vec![Side::Ours]);
        state.set_choice(0, 1, vec![Side::Ours]);
        assert!(matches!(
            state.write_file(&dir.0, 0),
            Err(MergeError::Changed(_))
        ));
        assert_eq!(
            std::fs::read_to_string(dir.0.join("f.txt")).unwrap(),
            "a\n<<<<<<< x\nb\n"
        );
    }

    #[test]
    fn written_file_edited_again_is_to_stage_again() {
        let (dir, _repo) = conflicted();
        let mut state = load(&dir.0).unwrap().unwrap();
        state.set_choice(0, 0, vec![Side::Ours]);
        state.set_choice(0, 1, vec![Side::Ours]);
        state.write_file(&dir.0, 0).unwrap();
        assert!(state.ready());
        std::fs::write(dir.0.join("f.txt"), "edited after\n").unwrap();
        let files = [(state.files[0].path.clone(), state.files[0].disk.clone())];
        let changed = changed_on_disk(&dir.0, &files);
        assert_eq!(changed, ["f.txt"]);
        state.mark_changed(&changed);
        assert!(!state.files[0].written);
        assert!(!state.ready());
    }

    #[test]
    fn refresh_keeps_a_reloaded_file_whole() {
        let (dir, _repo) = conflicted();
        let mut old = load(&dir.0).unwrap().unwrap();
        std::fs::write(dir.0.join("f.txt"), "by hand\n").unwrap();
        reload_file(&dir.0, &mut old.files[0]).unwrap();
        let mut fresh = load(&dir.0).unwrap().unwrap();
        assert!(fresh.files[0].edited, "no markers left on disk");
        fresh.carry_over(old);
        assert_eq!(fresh.files[0].block_count(), 0);
        assert_eq!(fresh.files[0].render().unwrap(), "by hand\n");
        fresh.write_file(&dir.0, 0).unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.0.join("f.txt")).unwrap(),
            "by hand\n"
        );
    }

    #[test]
    fn abort_restores_head() {
        let (dir, repo) = conflicted();
        abort(&dir.0).unwrap();
        assert_eq!(repo.state(), RepositoryState::Clean);
        assert_eq!(
            std::fs::read_to_string(dir.0.join("f.txt")).unwrap(),
            lines("l", "ours2", "ours11")
        );
        assert!(load(&dir.0).unwrap().is_none());
    }

    #[test]
    fn marker_parser_handles_missing_trailing_newline() {
        let segs = parse_markers(
            "a\n<<<<<<< x\nb\n||||||| y\nc\n=======\nd\n>>>>>>> z\ne",
            true,
        )
        .unwrap();
        assert_eq!(segs.len(), 3);
        let file = ConflictFile {
            path: "f".into(),
            segments: segs,
            unsupported: None,
            written: false,
            disk: None,
            binary: false,
            reloaded: false,
            edited: false,
        };
        let mut file = file;
        if let Some(b) = file.block_mut(0) {
            b.choice = vec![Side::Ours, Side::Theirs];
        }
        assert_eq!(file.render().unwrap(), "a\nb\nd\ne");
    }
}
