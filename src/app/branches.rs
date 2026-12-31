//! Deleting a branch from the sidebar (local or on its remote), and
//! restoring a deleted local branch from the notice that follows.

use std::path::Path;

use git2::Oid;
use iced::Task;

use super::switch::SwitchAsk;
use super::{App, Message, NoticeAction, RemoteOp, background};
use crate::branch;
use crate::graph;
use crate::i18n;
use crate::remote;
use crate::repo::RefKind;

/// A branch deletion or switch waiting for the user's confirmation (one
/// question at a time).
#[derive(Debug, Clone)]
pub struct BranchConfirm {
    /// Index into `refs` of the row the question shows under.
    pub ref_index: usize,
    /// Name as listed ("feat/x", "origin/feat/x"); for a switch, the local
    /// branch checked out at the end.
    pub name: String,
    pub oid: Oid,
    /// Short hash of the tip (deletion) or of the detached HEAD (switch).
    pub hash: String,
    /// Commits on no other ref: they disappear from the graph (for a
    /// switch: those of the detached HEAD left).
    pub lost: usize,
    pub target: BranchTarget,
    /// Confirmed: the deletion runs (the question stays until its result).
    pub running: bool,
    /// Asked from the branch selector: shown in the popup, not the sidebar.
    pub popup: bool,
}

#[derive(Debug, Clone)]
pub enum BranchTarget {
    /// A local branch, and its upstream (kept on the remote).
    Local { upstream: Option<String> },
    /// A branch of `remote`, and the local branch that stays, if any.
    Remote {
        remote: String,
        branch: String,
        local: Option<String>,
    },
    /// Not a deletion: a switch to a branch, and what it asks about.
    Switch(SwitchAsk),
}

fn interrupted() -> String {
    i18n::tr("operation interrupted", "opération interrompue").to_string()
}

fn head_refused() -> &'static str {
    i18n::tr(
        "Checked-out branch (HEAD): cannot be deleted",
        "Branche en checkout (HEAD)\u{a0}: suppression impossible",
    )
}

impl App {
    /// The graph screen is the one shown (the sidebar is on it).
    pub(super) fn graph_shown(&self) -> bool {
        !(self.projects_open
            || self.settings_open
            || self.changes_open
            || self.pr_open
            || (self.conflicts_open && self.merge.is_some()))
    }

    /// Why the ✕ of the ref at `index` cannot be used now, or `None` when
    /// it can.
    pub fn delete_blocked(&self, index: usize) -> Option<&'static str> {
        let Some(r) = self.loaded().and_then(|l| l.data.refs.get(index)) else {
            return Some("");
        };
        let busy = match r.kind {
            RefKind::Local if r.is_head => return Some(head_refused()),
            RefKind::Local => self.branch_busy,
            RefKind::Remote if r.remote.is_none() => {
                return Some(i18n::tr(
                    "No configured remote matches this branch: cannot be deleted from here",
                    "Aucun remote configuré ne correspond à cette branche\u{a0}: \
                     suppression impossible d'ici",
                ));
            }
            RefKind::Remote => self.remote_busy.is_some(),
            RefKind::Tag => return Some(""),
        };
        if self.branch_confirm.is_some() {
            Some(i18n::tr(
                "A confirmation is already open",
                "Une confirmation est déjà ouverte",
            ))
        } else if busy {
            Some(i18n::tr(
                "An operation is already in progress…",
                "Une opération est déjà en cours…",
            ))
        } else {
            None
        }
    }

    /// Del on the highlighted branch: the question, or why not.
    pub(super) fn delete_key(&mut self) -> Task<Message> {
        let Some(index) = self.highlight.as_ref().map(|h| h.ref_index) else {
            return Task::none();
        };
        let head = self
            .loaded()
            .and_then(|l| l.data.refs.get(index))
            .is_some_and(|r| r.kind == RefKind::Local && r.is_head);
        if head {
            self.remote_notice = Some((false, head_refused().to_string()));
            self.notice_action = None;
            return self.arm_notice();
        }
        self.ask_delete_branch(index);
        Task::none()
    }

    /// Opens the confirmation under the row of ref `index`, with the number
    /// of commits found on no other ref (read from the loaded graph).
    pub(super) fn ask_delete_branch(&mut self, index: usize) {
        if self.delete_blocked(index).is_some() {
            return;
        }
        let Some(loaded) = self.loaded() else {
            return;
        };
        let data = &loaded.data;
        let Some(r) = data.refs.get(index) else {
            return;
        };
        let parents: Vec<Vec<usize>> = data.commits.iter().map(|c| c.parents.clone()).collect();
        let others: Vec<usize> = data
            .refs
            .iter()
            .enumerate()
            .filter(|(j, _)| *j != index)
            .map(|(_, o)| o.target)
            .chain(data.head.target())
            .collect();
        let lost = graph::unique_commits(&parents, r.target, &others);
        let target = match r.kind {
            RefKind::Local => BranchTarget::Local {
                upstream: r.upstream.clone(),
            },
            RefKind::Remote => {
                // Resolved on load (a remote name may hold a "/").
                let Some(remote) = r.remote.clone() else {
                    return;
                };
                let Some(branch) = r
                    .name
                    .strip_prefix(remote.as_str())
                    .and_then(|b| b.strip_prefix('/'))
                    .map(str::to_string)
                else {
                    return;
                };
                // The local branch tracking it, or of the same name.
                let local = data
                    .refs
                    .iter()
                    .filter(|l| l.kind == RefKind::Local)
                    .find(|l| l.upstream.as_deref() == Some(r.name.as_str()))
                    .or_else(|| {
                        data.refs
                            .iter()
                            .find(|l| l.kind == RefKind::Local && l.name == branch)
                    })
                    .map(|l| l.name.clone());
                BranchTarget::Remote {
                    remote,
                    branch,
                    local,
                }
            }
            RefKind::Tag => return,
        };
        let commit = &data.commits[r.target];
        self.branch_confirm = Some(BranchConfirm {
            ref_index: index,
            name: r.name.clone(),
            oid: commit.oid,
            hash: commit.short.clone(),
            lost,
            target,
            running: false,
            popup: false,
        });
    }

    /// Cancel / Esc: not once the deletion runs.
    pub(super) fn cancel_delete_branch(&mut self) {
        if self.branch_confirm.as_ref().is_some_and(|c| !c.running) {
            self.branch_confirm = None;
        }
    }

    pub(super) fn confirm_delete_branch(&mut self) -> Task<Message> {
        let local_busy = self.branch_busy;
        let remote_busy = self.remote_busy.is_some();
        let Some(c) = self.branch_confirm.as_mut().filter(|c| !c.running) else {
            return Task::none();
        };
        let path = self.path.clone();
        match &c.target {
            BranchTarget::Local { .. } => {
                if local_busy {
                    return Task::none();
                }
                c.running = true;
                // At most the commits announced may go: checked again.
                let (name, hash, oid, allowed) = (c.name.clone(), c.hash.clone(), c.oid, c.lost);
                self.branch_busy = true;
                self.hold_notice(if i18n::is_fr() {
                    format!("Suppression de {name}…")
                } else {
                    format!("Deleting {name}…")
                });
                let asked = path.clone();
                let n = name.clone();
                Task::perform(
                    background(move || {
                        branch::delete(&path, &n, oid, allowed).map_err(|e| e.to_string())
                    }),
                    move |r| {
                        Message::BranchDeleted(
                            asked.clone(),
                            name.clone(),
                            hash.clone(),
                            r.unwrap_or_else(|| Err(interrupted())),
                        )
                    },
                )
            }
            BranchTarget::Remote { remote, branch, .. } => {
                if remote_busy {
                    return Task::none();
                }
                c.running = true;
                let (remote, branch, expected) =
                    (remote.clone(), branch.clone(), c.oid.to_string());
                let label = if i18n::is_fr() {
                    format!("Suppression de {branch} sur {remote}…")
                } else {
                    format!("Deleting {branch} on {remote}…")
                };
                let (cancel, tick) = self.start_remote(RemoteOp::DeleteBranch, label);
                let (r, b) = (remote.clone(), branch.clone());
                let work = Task::perform(
                    background(move || {
                        remote::delete_remote_branch(&path, &r, &b, &expected, &cancel)
                    }),
                    move |r| {
                        Message::RemoteBranchDeleted(
                            remote.clone(),
                            branch.clone(),
                            r.unwrap_or_else(|| Err(remote::Failure::Failed(interrupted()))),
                        )
                    },
                );
                Task::batch([work, tick])
            }
            BranchTarget::Switch(_) => self.confirm_switch(),
        }
    }

    pub(super) fn branch_deleted(
        &mut self,
        asked: &Path,
        name: String,
        hash: &str,
        result: Result<branch::Deleted, String>,
    ) -> Task<Message> {
        // Another project since: `switch_to` already reset everything.
        if asked != self.path {
            return Task::none();
        }
        self.branch_busy = false;
        self.branch_confirm = None;
        match result {
            Ok(deleted) => {
                let headline = if i18n::is_fr() {
                    format!("Branche {name} supprimée (pointait sur {hash})")
                } else {
                    format!("Branch {name} deleted (was {hash})")
                };
                self.remote_notice = Some((true, headline));
                self.notice_action = Some(NoticeAction::Restore {
                    name,
                    oid: deleted.oid,
                    upstream: deleted.tracking,
                });
            }
            Err(e) => {
                let headline = if i18n::is_fr() {
                    format!("Impossible de supprimer la branche {name}")
                } else {
                    format!("Could not delete branch {name}")
                };
                self.remote_notice = Some((false, format!("{headline}\n{e}")));
                self.notice_action = None;
            }
        }
        // Refused because the branch changed: the graph shows it as it is now.
        Task::batch([self.reload(), self.arm_notice()])
    }

    pub(super) fn remote_branch_deleted(
        &mut self,
        remote: &str,
        branch: &str,
        result: Result<String, remote::Failure>,
    ) -> Task<Message> {
        self.end_remote();
        self.branch_confirm = None;
        self.notice_action = None;
        match result {
            Ok(text) => {
                let headline = if i18n::is_fr() {
                    format!("Branche {branch} supprimée sur {remote}")
                } else {
                    format!("Branch {branch} deleted on {remote}")
                };
                self.remote_notice = Some((true, format!("{headline}\n{text}")));
                Task::batch([self.reload(), self.arm_notice()])
            }
            Err(remote::Failure::Cancelled { moved }) => {
                self.remote_cancelled(RemoteOp::DeleteBranch, moved)
            }
            Err(remote::Failure::Failed(e)) => {
                let headline = match (remote::explain(&e), i18n::is_fr()) {
                    (Some(cause), true) => {
                        format!("Impossible de supprimer {branch} sur {remote}\u{a0}: {cause}")
                    }
                    (Some(cause), false) => {
                        format!("Could not delete {branch} on {remote}: {cause}")
                    }
                    (None, true) => format!("Impossible de supprimer {branch} sur {remote}"),
                    (None, false) => format!("Could not delete {branch} on {remote}"),
                };
                self.remote_notice = Some((false, format!("{headline}\n{e}")));
                self.arm_notice()
            }
        }
    }

    pub(super) fn restore_branch(&mut self) -> Task<Message> {
        let Some(NoticeAction::Restore {
            name,
            oid,
            upstream,
        }) = self.notice_action.clone()
        else {
            return Task::none();
        };
        if self.branch_busy {
            return Task::none();
        }
        self.branch_busy = true;
        let path = self.path.clone();
        let asked = path.clone();
        let n = name.clone();
        Task::perform(
            background(move || {
                branch::restore(&path, &n, oid, upstream.as_ref()).map_err(|e| e.to_string())
            }),
            move |r| {
                Message::BranchRestored(
                    asked.clone(),
                    name.clone(),
                    r.unwrap_or_else(|| Err(interrupted())),
                )
            },
        )
    }

    pub(super) fn branch_restored(
        &mut self,
        asked: &Path,
        name: &str,
        result: Result<(), String>,
    ) -> Task<Message> {
        if asked != self.path {
            return Task::none();
        }
        self.branch_busy = false;
        self.notice_action = None;
        match result {
            Ok(()) => {
                let headline = if i18n::is_fr() {
                    format!("Branche {name} restaurée")
                } else {
                    format!("Branch {name} restored")
                };
                self.remote_notice = Some((true, headline));
                Task::batch([self.reload(), self.arm_notice()])
            }
            Err(e) => {
                let headline = if i18n::is_fr() {
                    format!("Impossible de restaurer la branche {name}")
                } else {
                    format!("Could not restore branch {name}")
                };
                self.remote_notice = Some((false, format!("{headline}\n{e}")));
                self.arm_notice()
            }
        }
    }
}
