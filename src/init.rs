//! Creating a repository (`git init`) in a folder that has none. Writes in
//! the folder (a `.git` directory, nothing else), on an explicit click.

use std::path::{Path, PathBuf};

use git2::Repository;

use crate::format;
use crate::i18n;

/// Why no repository was created.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InitError {
    /// Not a folder (or gone since it was chosen).
    NotAFolder,
    /// The folder is already in a repository: nothing to create.
    AlreadyInRepo,
    /// git said no: its message.
    Git(String),
}

impl std::fmt::Display for InitError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            InitError::NotAFolder => {
                f.write_str(i18n::tr("Not a folder.", "Ce n'est pas un dossier."))
            }
            InitError::AlreadyInRepo => f.write_str(i18n::tr(
                "This folder is already in a Git repository.",
                "Ce dossier est déjà dans un dépôt git.",
            )),
            InitError::Git(msg) => write!(
                f,
                "{}: {msg}",
                i18n::tr(
                    "Could not create the repository",
                    "Création du dépôt impossible"
                )
            ),
        }
    }
}

/// Creates a repository in `path` (the default branch name is git's:
/// `init.defaultBranch`) and returns its working folder.
pub fn init(path: &Path) -> Result<PathBuf, InitError> {
    if !path.is_dir() {
        return Err(InitError::NotAFolder);
    }
    if Repository::discover(path).is_ok() {
        return Err(InitError::AlreadyInRepo);
    }
    let repo = Repository::init(path).map_err(|e| InitError::Git(e.message().to_string()))?;
    Ok(format::native_path(
        repo.workdir().unwrap_or_else(|| repo.path()),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("oxtree-init-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create");
        dir
    }

    #[test]
    fn creates_a_repository_in_a_plain_folder() {
        let dir = temp("plain");
        let workdir = init(&dir).expect("init");
        assert!(dir.join(".git").is_dir());
        // Same folder, maybe not the same spelling: TEMP can be a short
        // 8.3 path (C:\Users\LONGNA~1\…) where git gives the long one.
        let real = |p: &Path| std::fs::canonicalize(p).expect("canonicalize");
        assert_eq!(real(&workdir), real(&dir));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn refuses_a_folder_already_in_a_repository() {
        let dir = temp("again");
        init(&dir).expect("init");
        let sub = dir.join("sub");
        std::fs::create_dir_all(&sub).expect("sub");
        assert_eq!(init(&dir), Err(InitError::AlreadyInRepo));
        assert_eq!(init(&sub), Err(InitError::AlreadyInRepo));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn refuses_a_missing_folder() {
        let dir = temp("missing").join("nope");
        assert_eq!(init(&dir), Err(InitError::NotAFolder));
    }
}
