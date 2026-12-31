//! Running a process the user can cancel: `git` and `gh` on the network, and
//! the commands of the console. They may take long for good reasons, so they
//! have no time limit but a "Cancel" button.

use std::io;
use std::process::{Command, Output, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use crate::changes::git_cmd;

/// Time given to git to stop by itself (it removes its locks), before it is
/// killed.
const GRACE: Duration = Duration::from_secs(3);
/// Still there that long after a request: said to the user.
const STUCK: Duration = Duration::from_secs(6);
/// How often the process is looked at.
const POLL: Duration = Duration::from_millis(20);
/// Output of a process that ended although cancelled: not waited for longer
/// (a process it left behind may keep the pipes open).
const LAST_WORDS: Duration = Duration::from_millis(200);

/// Asks a running process to stop, from another thread. Each request counts:
/// one more is a new try.
#[derive(Debug, Clone, Default)]
pub struct Cancel(Arc<AtomicU32>);

impl Cancel {
    pub fn request(&self) {
        self.0.fetch_add(1, Ordering::Relaxed);
    }

    fn requests(&self) -> u32 {
        self.0.load(Ordering::Relaxed)
    }
}

/// An operation in progress, as the interface shows it.
#[derive(Debug)]
pub struct Running {
    /// What runs ("Fetch in progress…").
    pub label: String,
    started: Instant,
    cancel: Cancel,
    /// Last request to stop.
    asked: Option<Instant>,
}

impl Running {
    pub fn new(label: String) -> Self {
        Running {
            label,
            started: Instant::now(),
            cancel: Cancel::default(),
            asked: None,
        }
    }

    /// For the thread that runs the process.
    pub fn handle(&self) -> Cancel {
        self.cancel.clone()
    }

    /// Asks to stop; ignored while a request is being served.
    pub fn stop(&mut self) {
        if self.asked.is_none() || self.stuck() {
            self.asked = Some(Instant::now());
            self.cancel.request();
        }
    }

    pub fn elapsed(&self) -> Duration {
        self.started.elapsed()
    }

    /// "0:12".
    pub fn clock(&self) -> String {
        let s = self.elapsed().as_secs();
        format!("{}:{:02}", s / 60, s % 60)
    }

    pub fn stopping(&self) -> bool {
        self.asked.is_some()
    }

    /// Asked to stop, and still running.
    pub fn stuck(&self) -> bool {
        self.asked.is_some_and(|t| t.elapsed() >= STUCK)
    }

    /// As if it had started `by` earlier, and been asked to stop then.
    #[cfg(test)]
    pub fn age(&mut self, by: Duration) {
        self.started = self.started.checked_sub(by).expect("clock");
        self.asked = self.asked.map(|t| t.checked_sub(by).expect("clock"));
    }
}

/// How a process ended.
#[derive(Debug)]
pub(crate) enum Ended {
    /// By itself; also when it succeeded before a request reached it.
    Done(Output),
    Cancelled,
}

/// `Command::output`, stopped with everything it started when `cancel` asks.
pub(crate) fn output(cmd: Command, cancel: &Cancel) -> io::Result<Ended> {
    output_within(cmd, cancel, GRACE)
}

fn output_within(mut cmd: Command, cancel: &Cancel, grace: Duration) -> io::Result<Ended> {
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let stdout = git_cmd::drain(child.stdout.take());
    let stderr = git_cmd::drain(child.stderr.take());
    let mut served = 0;
    // When git was asked politely; `None` before, and once killed.
    let mut polite: Option<Instant> = None;
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        let asked = cancel.requests();
        if asked > served {
            // A new try goes straight to the kill.
            let force = served > 0;
            stop_tree(child.id(), force);
            polite = (!force).then(Instant::now);
            served = asked;
        } else if polite.is_some_and(|t| t.elapsed() >= grace) {
            stop_tree(child.id(), true);
            let _ = child.kill();
            polite = None;
        }
        std::thread::sleep(POLL);
    };
    if served > 0 && !status.success() {
        return Ok(Ended::Cancelled);
    }
    let ended = Instant::now();
    while !(stdout.is_finished() && stderr.is_finished()) {
        if cancel.requests() > 0 && ended.elapsed() >= LAST_WORDS {
            break;
        }
        std::thread::sleep(POLL);
    }
    let text = |reader: std::thread::JoinHandle<Vec<u8>>| {
        if reader.is_finished() {
            reader.join().unwrap_or_default()
        } else {
            Vec::new()
        }
    };
    Ok(Ended::Done(Output {
        status,
        stdout: text(stdout),
        stderr: text(stderr),
    }))
}

/// Stops the process `pid` and those it started (`ssh`, hooks…): git alone
/// would leave them running.
///
/// Not a process group: `ssh` could no longer ask for a passphrase in the
/// terminal Oxtree was started from.
#[cfg(unix)]
fn stop_tree(pid: u32, force: bool) {
    let mut pids = vec![pid];
    if let Ok(out) = Command::new("ps")
        .args(["-A", "-o", "pid=,ppid="])
        .stdin(Stdio::null())
        .output()
    {
        pids = tree(pid, &String::from_utf8_lossy(&out.stdout));
    }
    // The shell's own `kill`: no other program needed.
    let _ = Command::new("sh")
        .args(["-c", "s=$1; shift; kill -s \"$s\" \"$@\"", "sh"])
        .arg(if force { "KILL" } else { "TERM" })
        .args(pids.iter().map(u32::to_string))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

/// Windows has no polite stop for a program without a window.
#[cfg(windows)]
fn stop_tree(pid: u32, _force: bool) {
    use std::os::windows::process::CommandExt;
    let _ = Command::new("taskkill")
        .args(["/T", "/F", "/PID", &pid.to_string()])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        // CREATE_NO_WINDOW: no console flashing up.
        .creation_flags(0x0800_0000)
        .status();
}

/// `root` and its descendants, from lines of "pid parent".
#[cfg(unix)]
fn tree(root: u32, table: &str) -> Vec<u32> {
    let links: Vec<(u32, u32)> = table
        .lines()
        .filter_map(|l| {
            let mut words = l.split_whitespace();
            Some((words.next()?.parse().ok()?, words.next()?.parse().ok()?))
        })
        .collect();
    let mut found = vec![root];
    let mut next = 0;
    while let Some(&parent) = found.get(next) {
        for &(pid, of) in &links {
            if of == parent && !found.contains(&pid) {
                found.push(pid);
            }
        }
        next += 1;
    }
    found
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn sh(script: &str) -> Command {
        let mut cmd = Command::new("sh");
        cmd.args(["-c", script]);
        cmd
    }

    /// Cancels once the process has had time to start.
    fn soon(cancel: &Cancel) {
        let cancel = cancel.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            cancel.request();
        });
    }

    fn alive(pid: &str) -> bool {
        let out = Command::new("ps")
            .args(["-o", "stat=", "-p", pid])
            .output()
            .expect("ps");
        let stat = String::from_utf8_lossy(&out.stdout).trim().to_string();
        !stat.is_empty() && !stat.starts_with('Z')
    }

    #[test]
    fn descendants_are_found_at_any_depth() {
        let table = " 1 0\n 10 1\n 11 10\n 12 11\n 20 1\n junk\n";
        assert_eq!(tree(10, table), [10, 11, 12]);
        assert_eq!(tree(20, table), [20]);
    }

    #[test]
    fn what_ends_by_itself_gives_its_output() {
        let ended = output(sh("echo out; echo err >&2; exit 3"), &Cancel::default());
        let Ok(Ended::Done(out)) = ended else {
            panic!("{ended:?}");
        };
        assert_eq!(out.status.code(), Some(3));
        assert_eq!(out.stdout, b"out\n");
        assert_eq!(out.stderr, b"err\n");
    }

    #[test]
    fn cancelling_stops_the_children_too() {
        let file = std::env::temp_dir().join(format!("oxtree-cancel-{}", std::process::id()));
        let cancel = Cancel::default();
        soon(&cancel);
        let started = Instant::now();
        let ended = output(
            sh(&format!("sleep 30 & echo $! > '{}'; wait", file.display())),
            &cancel,
        );
        assert!(matches!(ended, Ok(Ended::Cancelled)), "{ended:?}");
        assert!(started.elapsed() < Duration::from_secs(10));
        let pid = std::fs::read_to_string(&file).expect("pid");
        let _ = std::fs::remove_file(&file);
        let until = Instant::now() + Duration::from_secs(5);
        while alive(pid.trim()) {
            assert!(Instant::now() < until, "child still running");
            std::thread::sleep(POLL);
        }
    }

    #[test]
    fn a_process_that_refuses_to_stop_is_killed() {
        let cancel = Cancel::default();
        soon(&cancel);
        let started = Instant::now();
        let ended = output_within(
            sh("trap '' TERM; while :; do sleep 0.1; done"),
            &cancel,
            Duration::from_millis(200),
        );
        assert!(matches!(ended, Ok(Ended::Cancelled)), "{ended:?}");
        assert!(started.elapsed() < Duration::from_secs(10));
    }
}
