//! "Cancel" for the operations that may last: fetch, pull, push, pull
//! request, deletion on a remote, and the console's command.

use std::time::Duration;

use iced::Task;

use super::{App, Message, NoticeAction, background};
use crate::cancel::{Cancel, Running};
use crate::i18n;
use crate::remote::{self, RemoteOp};
use crate::repo::RefKind;

/// A quick operation ends before its bar shows: nothing moves for it.
const SHOW_AFTER: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, Copy)]
pub enum RunMsg {
    /// The clock shown moves on.
    Tick,
    CancelRemote,
    CancelConsole,
}

impl App {
    /// `op` starts: its handle for the thread that runs it, and the clock.
    pub(super) fn start_remote(&mut self, op: RemoteOp, label: String) -> (Cancel, Task<Message>) {
        self.remote_busy = Some(op);
        self.hold_notice(label.clone());
        let run = Running::new(label);
        let cancel = run.handle();
        self.remote_run = Some(run);
        (cancel, self.tick())
    }

    pub(super) fn end_remote(&mut self) {
        self.remote_busy = None;
        self.remote_run = None;
    }

    /// One timer at a time, only while something runs.
    pub(super) fn tick(&mut self) -> Task<Message> {
        if self.run_ticking || (self.remote_run.is_none() && self.console.run.is_none()) {
            return Task::none();
        }
        self.run_ticking = true;
        Task::perform(
            background(|| std::thread::sleep(Duration::from_secs(1))),
            |_| Message::Run(RunMsg::Tick),
        )
    }

    pub(super) fn run_update(&mut self, msg: RunMsg) -> Task<Message> {
        match msg {
            RunMsg::Tick => {
                self.run_ticking = false;
                return self.tick();
            }
            RunMsg::CancelRemote => {
                if let Some(run) = &mut self.remote_run {
                    run.stop();
                }
            }
            RunMsg::CancelConsole => {
                if let Some(run) = &mut self.console.run {
                    run.stop();
                }
            }
        }
        Task::none()
    }

    /// The remote operation, when its bar shows: at once in the place of a
    /// notice (`hold_notice`), else after `SHOW_AFTER`. A notice that came
    /// since is shown first.
    pub fn running_shown(&self) -> Option<(RemoteOp, &Running)> {
        let run = self.remote_run.as_ref()?;
        let shown = if self.remote_notice.is_some() {
            self.notice_waiting().is_some()
        } else {
            run.elapsed() >= SHOW_AFTER
        };
        shown.then_some((self.remote_busy?, run))
    }

    /// Notice of a cancelled operation: what is known of its effect, and the
    /// way to find out. The graph is read again: some of it may be done.
    pub(super) fn remote_cancelled(&mut self, op: RemoteOp, moved: bool) -> Task<Message> {
        let branch = self.loaded().and_then(|l| {
            l.data
                .refs
                .iter()
                .find(|r| r.is_head && r.kind == RefKind::Local)
                .map(|r| r.name.clone())
        });
        let branch = branch.unwrap_or_else(|| "HEAD".into());
        let fr = i18n::is_fr();
        let (headline, detail) = match op {
            RemoteOp::Fetch => (
                i18n::tr("Fetch cancelled", "Fetch annulé"),
                i18n::tr(
                    "Branches already received are kept. Run Fetch again for the rest.",
                    "Les branches déjà reçues sont gardées. Relancez Fetch pour le reste.",
                )
                .to_string(),
            ),
            RemoteOp::Pull => (
                i18n::tr("Pull cancelled", "Pull annulé"),
                match (moved, fr) {
                    (false, true) => format!("La branche {branch} n'a pas bougé."),
                    (false, false) => format!("Branch {branch} has not moved."),
                    (true, true) => format!("La branche {branch} avait déjà avancé."),
                    (true, false) => format!("Branch {branch} had already moved forward."),
                },
            ),
            RemoteOp::Push | RemoteOp::PushNew => (
                i18n::tr(
                    "Push cancelled, but it may already have reached the remote",
                    "Push annulé, mais il est peut-être déjà arrivé sur le remote",
                ),
                if fr {
                    format!("Faites un Fetch pour voir où en est {branch} sur le remote.")
                } else {
                    format!("Run Fetch to see where {branch} is on the remote.")
                },
            ),
            RemoteOp::DeleteBranch => (
                i18n::tr(
                    "Deletion cancelled, but the remote may already have done it",
                    "Suppression annulée, mais le remote l'a peut-être déjà faite",
                ),
                i18n::tr(
                    "Run Fetch to see if the branch is still there.",
                    "Faites un Fetch pour voir si la branche existe encore.",
                )
                .to_string(),
            ),
            RemoteOp::PullRequest => (
                i18n::tr(
                    "Creation cancelled, but the pull request may already exist",
                    "Création annulée, mais la pull request existe peut-être déjà",
                ),
                i18n::tr(
                    "Check on GitHub before trying again.",
                    "Vérifiez sur GitHub avant de recommencer.",
                )
                .to_string(),
            ),
        };
        let page = (op == RemoteOp::PullRequest)
            .then(|| remote::pulls_page(&self.path))
            .flatten();
        self.remote_notice = Some((false, format!("{headline}\n{detail}")));
        self.notice_action = Some(NoticeAction::Cancelled(op, page));
        Task::batch([self.reload(), self.refresh_changes(), self.arm_notice()])
    }
}
