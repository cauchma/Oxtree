//! Deleting a branch from the sidebar (local or on its remote), and
//! restoring a deleted local branch from the notice that follows.

use std::path::Path;

use git2::Oid;
use iced::Task;

use super::{App, Message, NoticeAction, RemoteOp, background};
use crate::branch;
use crate::graph;
use crate::i18n;
use crate::remote;
use crate::repo::RefKind;

/// A branch deletion waiting for the user's confirmation.
#[derive(Debug, Clone)]
pub struct BranchConfirm {
    /// Index into `refs` of the row the question shows under.
    pub ref_index: usize,
    /// Name as listed ("feat/x", "origin/feat/x").
    pub name: String,
    pub oid: Oid,
    pub hash: String,
    /// Commits on no other ref: they disappear from the graph.
    pub lost: usize,
    pub target: BranchTarget,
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
}

fn interrupted() -> String {
    i18n::tr("operation interrupted", "opération interrompue").to_string()
}

impl App {
    /// The graph screen is the one shown (the sidebar is on it).
    pub(super) fn graph_shown(&self) -> bool {
        !(self.projects_open
            || self.changes_open
            || self.pr_open
            || (self.conflicts_open && self.merge.is_some()))
    }

    /// Can the ✕ of the ref at `index` be used now? Not on the checked-out
    /// branch, a tag, while a question is open or a deletion is running.
    pub fn can_delete_ref(&self, index: usize) -> bool {
        let Some(r) = self.loaded().and_then(|l| l.data.refs.get(index)) else {
            return false;
        };
        let free = match r.kind {
            RefKind::Local => !r.is_head && !self.branch_busy,
            RefKind::Remote => self.remote_busy.is_none(),
            RefKind::Tag => false,
        };
        free && self.branch_confirm.is_none()
    }

    /// Opens the confirmation under the row of ref `index`, with the number
    /// of commits found on no other ref (read from the loaded graph).
    pub(super) fn ask_delete_branch(&mut self, index: usize) {
        if !self.can_delete_ref(index) {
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
                let Some((remote, branch)) = r.name.split_once('/') else {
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
                    remote: remote.to_string(),
                    branch: branch.to_string(),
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
        });
    }

    pub(super) fn confirm_delete_branch(&mut self) -> Task<Message> {
        let Some(c) = self.branch_confirm.take() else {
            return Task::none();
        };
        let path = self.path.clone();
        match c.target {
            BranchTarget::Local { .. } => {
                if self.branch_busy {
                    return Task::none();
                }
                self.branch_busy = true;
                self.remote_notice = None;
                self.notice_action = None;
                // Announced as losing commits: forced; otherwise checked again.
                let force = c.lost > 0;
                let (name, hash, oid) = (c.name, c.hash, c.oid);
                let asked = path.clone();
                let n = name.clone();
                Task::perform(
                    background(move || {
                        branch::delete(&path, &n, oid, force).map_err(|e| e.to_string())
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
                if self.remote_busy.is_some() {
                    return Task::none();
                }
                self.remote_busy = Some(RemoteOp::DeleteBranch);
                self.remote_notice = None;
                self.notice_action = None;
                let (r, b) = (remote.clone(), branch.clone());
                Task::perform(
                    background(move || remote::delete_remote_branch(&path, &r, &b)),
                    move |r| {
                        Message::RemoteBranchDeleted(
                            remote.clone(),
                            branch.clone(),
                            r.unwrap_or_else(|| Err(interrupted())),
                        )
                    },
                )
            }
        }
    }

    pub(super) fn branch_deleted(
        &mut self,
        asked: &Path,
        name: String,
        hash: &str,
        result: Result<branch::Deleted, String>,
    ) -> Task<Message> {
        self.branch_busy = false;
        if asked != self.path {
            return Task::none();
        }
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
                Task::batch([self.reload(), self.arm_notice()])
            }
            Err(e) => {
                let headline = if i18n::is_fr() {
                    format!("Impossible de supprimer la branche {name}")
                } else {
                    format!("Could not delete branch {name}")
                };
                self.remote_notice = Some((false, format!("{headline}\n{e}")));
                self.notice_action = None;
                self.arm_notice()
            }
        }
    }

    pub(super) fn remote_branch_deleted(
        &mut self,
        remote: &str,
        branch: &str,
        result: Result<String, String>,
    ) -> Task<Message> {
        self.remote_busy = None;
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
            Err(e) => {
                let headline = remote::explain(&e).map_or_else(
                    || {
                        if i18n::is_fr() {
                            format!("Impossible de supprimer {branch} sur {remote}")
                        } else {
                            format!("Could not delete {branch} on {remote}")
                        }
                    },
                    str::to_string,
                );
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
        self.branch_busy = false;
        if asked != self.path {
            return Task::none();
        }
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
