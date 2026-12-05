//! Spawning `git` for the operations that must behave as in a terminal
//! (T-023: hooks, `commit.gpgsign`, LFS): `git commit`, `git merge`.

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use crate::i18n;

/// `git -C <workdir> -c core.quotePath=false`, with no prompt and no TTY:
/// English output (`LC_ALL=C`, read back), no credential prompt, an editor
/// that accepts the message as is, and no `GPG_TTY` (a curses pinentry
/// would wait on the terminal Oxtree was started from: gpg fails instead,
/// its error shown; a graphical pinentry still asks).
pub(crate) fn command(workdir: &Path) -> Command {
    let mut cmd = Command::new("git");
    cmd.arg("-C")
        .arg(workdir)
        .args(["-c", "core.quotePath=false"])
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_EDITOR", "true")
        .env("LC_ALL", "C")
        // Read before LC_ALL by gettext on some systems.
        .env_remove("LANGUAGE")
        .env_remove("GPG_TTY");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW: no console flashing up.
        cmd.creation_flags(0x0800_0000);
    }
    cmd
}

/// Why `git` did not do it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Failure {
    /// `git` could not be started (not in the PATH…).
    Launch(String),
    /// `git` ran and refused (non-zero exit): its output, trimmed.
    Refused(String),
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Failure::Launch(e) => write!(
                f,
                "{} {e}",
                i18n::tr("could not launch git:", "impossible de lancer git\u{a0}:")
            ),
            Failure::Refused(text) => f.write_str(text),
        }
    }
}

/// Runs `git <args>` in `workdir`, `stdin` written to its input (closed
/// right after). Its output (stdout then stderr) on success.
pub(crate) fn run(workdir: &Path, args: &[&str], stdin: Option<&str>) -> Result<String, Failure> {
    let launch = |e: std::io::Error| Failure::Launch(e.to_string());
    let mut child = command(workdir)
        .args(args)
        .stdin(if stdin.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(launch)?;
    if let (Some(input), Some(mut pipe)) = (stdin, child.stdin.take()) {
        // Git reads the whole message before running any hook; a write
        // error (git already gone) shows in its exit status below.
        let _ = pipe.write_all(input.as_bytes());
    }
    let out = child.wait_with_output().map_err(launch)?;
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    )
    .trim()
    .to_string();
    if out.status.success() {
        Ok(text)
    } else {
        Err(Failure::Refused(text))
    }
}

/// Test repositories: the user's global hooks and signing stay out.
#[cfg(test)]
pub(crate) fn isolate(repo: &git2::Repository) {
    let mut cfg = repo.config().expect("config");
    cfg.set_bool("commit.gpgsign", false).expect("gpgsign");
    cfg.set_bool("tag.gpgsign", false).expect("tag gpgsign");
    let hooks = repo.path().join("hooks");
    cfg.set_str("core.hooksPath", &hooks.to_string_lossy())
        .expect("hooksPath");
}

/// Installs an executable hook `name` running `script` (a shell body).
#[cfg(all(test, unix))]
pub(crate) fn hook(repo: &git2::Repository, name: &str, script: &str) {
    use std::os::unix::fs::PermissionsExt;
    let dir = repo.path().join("hooks");
    std::fs::create_dir_all(&dir).expect("hooks dir");
    let path = dir.join(name);
    std::fs::write(&path, format!("#!/bin/sh\n{script}\n")).expect("hook");
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).expect("chmod");
}
