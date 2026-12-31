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
    clean_env(&mut cmd);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW: no console flashing up.
        cmd.creation_flags(0x0800_0000);
    }
    cmd
}

/// The repository is the one of `-C` (or of the current directory), not of
/// a variable inherited from a hook or a terminal Oxtree was started from:
/// `GIT_DIR` wins over both. For every process that is, or starts, `git`.
pub(crate) fn clean_env(cmd: &mut Command) {
    for var in [
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_INDEX_FILE",
        "GIT_COMMON_DIR",
        "GIT_OBJECT_DIRECTORY",
    ] {
        cmd.env_remove(var);
    }
}

/// Why `git` did not do it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Failure {
    /// `git` could not be started (not in the PATH…).
    Launch(String),
    /// `git` ran and refused (non-zero exit): its output, trimmed.
    Refused(String),
    /// `git <subcommand>` was stopped after `TIMEOUT`: it may have written
    /// part of its work, so it is never run again on its own.
    TimedOut(String),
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
            Failure::TimedOut(sub) => {
                let minutes = TIMEOUT.as_secs() / 60;
                if i18n::is_fr() {
                    write!(f, "git {sub} arrêté après {minutes} minutes")?;
                } else {
                    write!(f, "git {sub} stopped after {minutes} minutes")?;
                }
                // Only a commit signs and runs the usual hooks.
                if sub == "commit" {
                    f.write_str(i18n::tr(
                        " (hook or GPG prompt waiting?)",
                        " (hook ou demande GPG en attente\u{a0}?)",
                    ))?;
                }
                Ok(())
            }
        }
    }
}

/// Runs `git <args>` (the subcommand first) in `workdir`, `stdin` written to
/// its input (closed right after). Its output (stdout then stderr) on success.
pub(crate) fn run(workdir: &Path, args: &[&str], stdin: Option<&str>) -> Result<String, Failure> {
    run_within(workdir, args, stdin, TIMEOUT)
}

fn run_within(
    workdir: &Path,
    args: &[&str],
    stdin: Option<&str>,
    timeout: Duration,
) -> Result<String, Failure> {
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
        if started.elapsed() > timeout {
            let _ = child.kill();
            let _ = child.wait();
            // The readers are left: a process started by a hook may keep
            // the pipes open.
            return Err(Failure::TimedOut(
                args.first().copied().unwrap_or_default().to_string(),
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
pub(crate) fn drain(pipe: Option<impl Read + Send + 'static>) -> std::thread::JoinHandle<Vec<u8>> {
    std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(mut pipe) = pipe {
            let _ = pipe.read_to_end(&mut buf);
        }
        buf
    })
}

/// Test repositories: the user's global hooks and signing stay out, and so
/// does the CRLF conversion Git for Windows turns on.
#[cfg(test)]
pub(crate) fn isolate(repo: &git2::Repository) {
    let mut cfg = repo.config().expect("config");
    cfg.set_bool("commit.gpgsign", false).expect("gpgsign");
    cfg.set_bool("tag.gpgsign", false).expect("tag gpgsign");
    cfg.set_bool("core.autocrlf", false).expect("autocrlf");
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::branch::{self, SwitchTarget};
    use crate::cancel::Cancel;
    use crate::remote::{self, RemoteOp};
    use crate::repo::testutil::TempRepo;
    use std::path::PathBuf;

    fn setup(name: &str) -> TempRepo {
        let mut t = TempRepo::new(name);
        isolate(&t.repo);
        t.commit(Some("refs/heads/main"), "base", &[], &[("a.txt", "one\n")]);
        t.repo.set_head("refs/heads/main").expect("head");
        t.repo
            .checkout_head(Some(git2::build::CheckoutBuilder::new().force()))
            .expect("checkout");
        let mut cfg = t.repo.config().expect("config");
        cfg.set_str("user.name", "Test").expect("name");
        cfg.set_str("user.email", "t@example.com").expect("email");
        t
    }

    #[test]
    fn a_timeout_names_the_command_that_ran() {
        let stash = Failure::TimedOut("stash".into()).to_string();
        assert!(stash.starts_with("git stash "), "{stash}");
        assert!(!stash.contains("GPG"), "{stash}");
        let commit = Failure::TimedOut("commit".into()).to_string();
        assert!(commit.starts_with("git commit "), "{commit}");
        assert!(commit.contains("GPG"), "{commit}");
    }

    #[cfg(unix)]
    #[test]
    fn a_command_that_hangs_is_stopped() {
        let t = setup("git-timeout");
        hook(&t.repo, "pre-commit", "exec sleep 5");
        let started = Instant::now();
        let result = run_within(
            &t.dir,
            &["commit", "--allow-empty", "-m", "x"],
            None,
            Duration::from_millis(200),
        );
        assert_eq!(result, Err(Failure::TimedOut("commit".into())));
        assert!(started.elapsed() < Duration::from_secs(4));
    }

    const CHILD_REPO: &str = "OXTREE_TEST_SHOWN_REPO";

    /// Started with `GIT_DIR` naming another repository, Oxtree still acts
    /// on the one it shows. The variable is set on a process of its own
    /// (this test binary, running `inherited_git_dir_child` only).
    #[test]
    fn an_inherited_git_dir_is_ignored() {
        let shown = setup("env-shown");
        let other = setup("env-other");
        let remote = TempRepo::new("env-remote");
        for t in [&shown, &other] {
            t.repo
                .remote("origin", &remote.dir.to_string_lossy())
                .expect("remote");
        }
        let out = Command::new(std::env::current_exe().expect("exe"))
            .args([
                "--exact",
                "changes::git_cmd::tests::inherited_git_dir_child",
                "--nocapture",
            ])
            .env(CHILD_REPO, &shown.dir)
            .env("GIT_DIR", other.repo.path())
            .output()
            .expect("child");
        assert!(out.status.success(), "{out:?}");
        for name in ["switched", "from-console"] {
            let name = format!("refs/heads/{name}");
            assert!(shown.repo.find_reference(&name).is_ok(), "{name} missing");
            assert!(other.repo.find_reference(&name).is_err(), "{name} in other");
        }
        assert!(remote.repo.find_reference("refs/heads/switched").is_ok());
    }

    /// Does nothing unless started by `an_inherited_git_dir_is_ignored`.
    #[test]
    fn inherited_git_dir_child() {
        let Some(dir) = std::env::var_os(CHILD_REPO).map(PathBuf::from) else {
            return;
        };
        let target = SwitchTarget::New {
            local: "switched".into(),
            start: None,
        };
        branch::switch(&dir, &target).expect("switch");
        remote::run(&dir, RemoteOp::PushNew, &Cancel::default()).expect("push");
        let args = ["branch", "from-console"].map(String::from);
        let out = crate::console::run(&dir, &args, &Cancel::default());
        assert!(out.ok, "{out:?}");
    }
}
