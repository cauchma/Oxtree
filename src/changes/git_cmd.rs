//! Spawning `git` for the operations that must behave as in a terminal
//! (T-023: hooks, `commit.gpgsign`, LFS): `git commit`, `git merge`.

use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::i18n;

/// A hook or a GPG prompt waiting for ever: git is stopped after that.
const TIMEOUT: Duration = Duration::from_secs(600);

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
    // A repository chosen by `-C`, not by a variable inherited from a hook
    // or a terminal Oxtree was started from.
    for var in [
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_INDEX_FILE",
        "GIT_COMMON_DIR",
        "GIT_OBJECT_DIRECTORY",
    ] {
        cmd.env_remove(var);
    }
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
    // Written and read on their own threads: `pre-commit` runs before git
    // reads the message, and a hook's long output must not fill a pipe
    // while git waits on another. A write error (git already gone) shows
    // in its exit status.
    if let (Some(input), Some(mut pipe)) = (stdin, child.stdin.take()) {
        let input = input.to_string();
        std::thread::spawn(move || {
            let _ = pipe.write_all(input.as_bytes());
        });
    }
    let stdout = drain(child.stdout.take());
    let stderr = drain(child.stderr.take());
    let started = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().map_err(launch)? {
            break status;
        }
        if started.elapsed() > TIMEOUT {
            let _ = child.kill();
            let _ = child.wait();
            // The readers are left: a process started by a hook may keep
            // the pipes open.
            return Err(Failure::Refused(
                i18n::tr(
                    "git commit stopped after 10 minutes (hook or GPG prompt waiting?)",
                    "git commit arrêté après 10 minutes (hook ou demande GPG en attente\u{a0}?)",
                )
                .to_string(),
            ));
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&stdout.join().unwrap_or_default()),
        String::from_utf8_lossy(&stderr.join().unwrap_or_default())
    )
    .trim()
    .to_string();
    if status.success() {
        Ok(text)
    } else {
        Err(Failure::Refused(text))
    }
}

/// Reads `pipe` to its end on a thread of its own.
fn drain(pipe: Option<impl Read + Send + 'static>) -> std::thread::JoinHandle<Vec<u8>> {
    std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(mut pipe) = pipe {
            let _ = pipe.read_to_end(&mut buf);
        }
        buf
    })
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
