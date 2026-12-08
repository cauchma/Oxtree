//! Switching to a branch of the sidebar (double-click on its row, or
//! "Switch" in the highlight bar): the question asked first when needed,
//! the switch in the background and the notice that follows.

use std::path::Path;
use std::time::Instant;

use iced::Task;

use super::{App, BranchConfirm, BranchTarget, DOUBLE_CLICK, Message, NoticeAction, background};
use crate::branch::{self, SwitchError, SwitchTarget, Switched};
use crate::format::plural;
use crate::graph;
use crate::i18n;
use crate::repo::{HeadState, RefInfo, RefKind};

/// What a switch from a ref row would do, read from the loaded graph.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SwitchPlan {
    pub target: SwitchTarget,
    /// The branch is already the checked-out one: nothing to switch.
    pub current: bool,
    /// From a remote branch whose local namesake does not track it: that
    /// local branch's upstream (`None`: no upstream). Asked first.
    pub homonym: Option<Option<String>>,
}

/// What the question before a switch is about (any combination).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SwitchAsk {
    pub target: SwitchTarget,
    pub homonym: Option<Option<String>>,
    /// Changed files that would come along (the "Changes" badge).
    pub carried: usize,
    /// Changed files that differ on the target: git would refuse the
    /// switch, the question says so ahead (no Switch button).
    pub refused: Vec<String>,
}

/// A second click on the same ref row within `DOUBLE_CLICK`.
pub(crate) fn is_double_click(last: Option<(usize, Instant)>, row: usize, now: Instant) -> bool {
    last.is_some_and(|(r, t)| r == row && now.duration_since(t) < DOUBLE_CLICK)
}

pub(super) fn interrupted() -> String {
    i18n::tr("operation interrupted", "opération interrompue").to_string()
}

/// Up to five paths, then "and n more".
pub(super) fn file_list(files: &[String]) -> String {
    let mut text = files
        .iter()
        .take(5)
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join(", ");
    if files.len() > 5 {
        let more = files.len() - 5;
        text.push_str(&if i18n::is_fr() {
            format!(" et {more} autres")
        } else {
            format!(" and {more} more")
        });
    }
    text
}

/// "n modified file(s)" with the French agreement.
pub(crate) fn modified_files(n: usize) -> String {
    plural(
        n,
        "modified file",
        "modified files",
        "fichier modifié",
        "fichiers modifiés",
    )
}

/// Notice text (headline, then detail lines) of a refused switch to `name`.
pub(super) fn refusal(name: &str, e: &SwitchError) -> String {
    let fr = i18n::is_fr();
    let nb = '\u{a0}';
    match e {
        SwitchError::WouldOverwrite(files) => {
            let n = plural(files.len(), "file", "files", "fichier", "fichiers");
            let advice = i18n::tr(
                "Commit or discard them, then try again.",
                "Commitez-les ou abandonnez-les, puis recommencez.",
            );
            if fr {
                format!(
                    "Switch vers {name} impossible{nb}: vos modifications de {n} \
                     seraient écrasées\n{}\n{advice}",
                    file_list(files)
                )
            } else {
                format!(
                    "Could not switch to {name}: your changes to {n} would be overwritten\n{}\n{advice}",
                    file_list(files)
                )
            }
        }
        SwitchError::Untracked(files) => {
            let n = files.len();
            let advice = i18n::tr(
                "Add, rename or delete them, then try again.",
                "Ajoutez-les, renommez-les ou supprimez-les, puis recommencez.",
            );
            let what = if fr {
                let (s, ont) = if n > 1 {
                    ("s", "seraient écrasés")
                } else {
                    ("", "serait écrasé")
                };
                format!("Switch vers {name} impossible{nb}: {n} fichier{s} untracked {ont}")
            } else {
                let s = if n == 1 { "" } else { "s" };
                format!("Could not switch to {name}: {n} untracked file{s} would be overwritten")
            };
            format!("{what}\n{}\n{advice}", file_list(files))
        }
        SwitchError::Worktree(path) => worktree_reason(name, path),
        SwitchError::Busy(op) => busy_reason(op),
        SwitchError::Bare => i18n::tr(
            "Bare repository: no working tree",
            "Dépôt bare\u{a0}: pas de working tree",
        )
        .to_string(),
        SwitchError::Other(text) if text.contains("invalid reference") => {
            if fr {
                format!("La branche {name} n'existe plus")
            } else {
                format!("Branch {name} no longer exists")
            }
        }
        SwitchError::Other(text) => {
            if fr {
                format!("Switch vers {name} impossible\n{text}")
            } else {
                format!("Could not switch to {name}\n{text}")
            }
        }
    }
}

pub(super) fn worktree_reason(name: &str, path: &Path) -> String {
    if i18n::is_fr() {
        format!("{name} est en checkout dans le worktree {}", path.display())
    } else {
        format!("{name} is checked out in worktree {}", path.display())
    }
}

pub(crate) fn busy_reason(op: &str) -> String {
    if op == "merge" {
        i18n::tr(
            "A merge is in progress: finish or abort it first (Conflicts screen)",
            "Merge en cours\u{a0}: terminez-le ou annulez-le d'abord (écran Conflits)",
        )
        .to_string()
    } else if i18n::is_fr() {
        format!("Une opération git est en cours ({op})\u{a0}: terminez-la d'abord dans un terminal")
    } else {
        format!("A git operation is in progress ({op}): finish it in a terminal first")
    }
}

/// Success notice: headline and the details that apply (`at`: short hash
/// of the base of a branch created without upstream).
fn success(name: &str, s: &Switched, at: Option<&str>) -> String {
    let fr = i18n::is_fr();
    let mut lines = vec![if fr {
        format!("Vous êtes maintenant sur {name}")
    } else {
        format!("Switched to {name}")
    }];
    if let Some(at) = at.filter(|_| s.created) {
        lines.push(if fr {
            format!("Branche {name} créée sur {at}, sans upstream\u{a0}: Publish au premier push")
        } else {
            format!("Branch {name} created at {at}, no upstream: Publish on first push")
        });
    } else if s.created {
        let up = s.upstream.as_deref().unwrap_or_default();
        lines.push(if fr {
            format!("Branche {name} créée (upstream {up})")
        } else {
            format!("Branch {name} created, tracking {up}")
        });
    }
    if s.carried > 0 {
        let n = s.carried;
        lines.push(if fr {
            let e = if n > 1 { "s" } else { "" };
            format!("{} emporté{e}", modified_files(n))
        } else {
            format!("{} brought along", modified_files(n))
        });
    }
    if let (Some(n), Some(up)) = (s.behind, s.upstream.as_deref()) {
        let commits = plural(n, "commit", "commits", "commit", "commits");
        lines.push(if fr {
            format!("En retard de {commits} sur {up}\u{a0}: Pull pour la mettre à jour")
        } else {
            format!("Behind {up} by {commits}: Pull to update it")
        });
    }
    lines.join("\n")
}

/// What switching from `refs[index]` would do, `head` being checked out;
/// `None` for a tag or a remote branch of no known remote.
pub(crate) fn plan_switch(refs: &[RefInfo], head: &HeadState, index: usize) -> Option<SwitchPlan> {
    let r = refs.get(index)?;
    let head_branch = match head {
        HeadState::Branch { name, .. } | HeadState::Unborn { name } => Some(name.as_str()),
        HeadState::Detached { .. } => None,
    };
    match r.kind {
        RefKind::Tag => None,
        RefKind::Local => Some(SwitchPlan {
            target: SwitchTarget::Local {
                name: r.name.clone(),
            },
            current: head_branch == Some(r.name.as_str()),
            homonym: None,
        }),
        RefKind::Remote => {
            // Resolved on load: a remote name may hold a "/".
            let remote = r.remote.as_deref()?;
            let branch = r.name.strip_prefix(remote)?.strip_prefix('/')?;
            let local = refs
                .iter()
                .find(|l| l.kind == RefKind::Local && l.name == branch);
            Some(match local {
                Some(l) => SwitchPlan {
                    target: SwitchTarget::Local {
                        name: l.name.clone(),
                    },
                    current: head_branch == Some(l.name.as_str()),
                    homonym: (l.upstream.as_deref() != Some(r.name.as_str()))
                        .then(|| l.upstream.clone()),
                },
                None => SwitchPlan {
                    target: SwitchTarget::Track {
                        local: branch.to_string(),
                        // Full name: never ambiguous, never read as an option.
                        remote_ref: format!("refs/remotes/{}", r.name),
                    },
                    current: false,
                    homonym: None,
                },
            })
        }
    }
}

impl App {
    /// What switching from the ref at `index` would do (`plan_switch`).
    pub fn switch_plan(&self, index: usize) -> Option<SwitchPlan> {
        let data = &self.loaded()?.data;
        plan_switch(&data.refs, &data.head, index)
    }

    /// Commits of a detached HEAD on no branch, and its short hash.
    pub(super) fn detached_orphans(&self) -> (usize, Option<String>) {
        let Some(data) = self.loaded().map(|l| &l.data) else {
            return (0, None);
        };
        match data.head {
            HeadState::Detached { target } => {
                let parents: Vec<Vec<usize>> =
                    data.commits.iter().map(|c| c.parents.clone()).collect();
                let others: Vec<usize> = data.refs.iter().map(|r| r.target).collect();
                let n = graph::unique_commits(&parents, target, &others);
                (n, data.commits.get(target).map(|c| c.short.clone()))
            }
            _ => (0, None),
        }
    }

    /// Why a switch to `target` cannot start now, from what is already
    /// loaded (git checks the rest in the background).
    pub fn switch_blocked(&self, target: &SwitchTarget) -> Option<String> {
        if let Some(reason) = self.switch_refused(target) {
            return Some(reason);
        }
        if self.branch_confirm.is_some() {
            return Some(
                i18n::tr(
                    "A confirmation is already open",
                    "Une confirmation est déjà ouverte",
                )
                .to_string(),
            );
        }
        None
    }

    /// `switch_blocked` except for an open question (the one confirmed).
    pub fn switch_refused(&self, target: &SwitchTarget) -> Option<String> {
        if self.branch_busy || self.remote_busy.is_some() || self.committing {
            return Some(
                i18n::tr(
                    "An operation is already in progress…",
                    "Une opération est déjà en cours…",
                )
                .to_string(),
            );
        }
        if self.merge.is_some() {
            return Some(busy_reason("merge"));
        }
        if let Some(Ok(list)) = &self.worktrees
            && let Some(w) = list.iter().find(|w| !w.current && w.head == target.local())
        {
            return Some(worktree_reason(target.local(), &w.path));
        }
        None
    }

    /// Scrolls the sidebar to the question just opened (asked from the
    /// highlight bar or a notice: its row may be out of sight).
    pub(super) fn reveal_question(&self) -> Task<Message> {
        let y = self.branch_confirm.as_ref().and_then(|c| {
            self.loaded()
                .and_then(|l| crate::ui::sidebar::row_y(self, l, c.ref_index))
        });
        match y {
            Some(y) => iced::widget::operation::scroll_to(
                iced::widget::Id::new(super::SIDEBAR_ID),
                iced::widget::scrollable::AbsoluteOffset {
                    x: None,
                    y: Some((y - crate::theme::ITEM_H).max(0.0)),
                },
            ),
            None => Task::none(),
        }
    }

    /// Double-click on a ref row (the first click already highlighted it,
    /// or cleared the highlight: it is put back).
    pub(super) fn double_click_ref(&mut self, index: usize) -> Task<Message> {
        let tag = self
            .loaded()
            .and_then(|l| l.data.refs.get(index))
            .is_none_or(|r| r.kind == RefKind::Tag);
        if tag {
            return self.click_ref(index);
        }
        let highlight = if self
            .highlight
            .as_ref()
            .is_some_and(|h| h.ref_index == index)
        {
            Task::none()
        } else {
            self.click_ref(index)
        };
        Task::batch([highlight, self.ask_switch(index)])
    }

    /// Switch to the branch of the ref at `index`: at once on a clean
    /// working tree, after a question otherwise.
    pub(super) fn ask_switch(&mut self, index: usize) -> Task<Message> {
        self.ask_switch_in(index, false)
    }

    /// `ask_switch`; `popup`: asked from the branch selector, the question
    /// shows under its row there (the sidebar is left as it is).
    pub(super) fn ask_switch_in(&mut self, index: usize, popup: bool) -> Task<Message> {
        let Some(plan) = self.switch_plan(index) else {
            return Task::none();
        };
        // That very question is already open (a second double-click).
        let asked = self
            .branch_confirm
            .as_ref()
            .is_some_and(|c| c.ref_index == index && matches!(c.target, BranchTarget::Switch(_)));
        if asked {
            return Task::none();
        }
        // Another question, not confirmed yet: this one replaces it, but
        // only once the switch is known to go ahead (a refused switch keeps
        // it).
        let replacing = self.branch_confirm.as_ref().is_some_and(|c| !c.running);
        let Some(loaded) = self.loaded() else {
            return Task::none();
        };
        let data = &loaded.data;
        if plan.current {
            // As "Go to HEAD".
            return match data.head.target() {
                Some(t) => self.update(Message::SelectCommit(t)),
                None => Task::none(),
            };
        }
        let blocked = if replacing {
            self.switch_refused(&plan.target)
        } else {
            self.switch_blocked(&plan.target)
        };
        if let Some(reason) = blocked {
            let worktree = self
                .worktrees
                .as_ref()
                .and_then(|w| w.as_ref().ok())
                .and_then(|l| {
                    l.iter()
                        .find(|w| !w.current && w.head == plan.target.local())
                        .map(|w| w.path.clone())
                });
            self.remote_notice = Some((false, reason));
            self.notice_action = worktree.map(NoticeAction::OpenWorktree);
            return self.arm_notice();
        }
        // Leaving a detached HEAD: its commits on no branch.
        let (orphans, hash) = match data.head {
            HeadState::Detached { target } => {
                let parents: Vec<Vec<usize>> =
                    data.commits.iter().map(|c| c.parents.clone()).collect();
                let others: Vec<usize> = data.refs.iter().map(|r| r.target).collect();
                let n = graph::unique_commits(&parents, target, &others);
                (n, data.commits.get(target).map(|c| c.short.clone()))
            }
            _ => (0, None),
        };
        let carried = self.change_count.map_or(0, |c| c.files);
        if orphans == 0 && carried == 0 && plan.homonym.is_none() {
            if replacing {
                self.branch_confirm = None;
            }
            return self.run_switch(plan.target, false);
        }
        let Some(tip) = data
            .refs
            .get(index)
            .and_then(|r| data.commits.get(r.target))
        else {
            return Task::none();
        };
        // Changes git would refuse to carry: said now, not after "Switch".
        // A read error leaves it to git's own refusal.
        let refused = if carried > 0 {
            crate::repo::switch_blockers(&self.path, tip.oid).unwrap_or_default()
        } else {
            Vec::new()
        };
        self.branch_confirm = Some(BranchConfirm {
            ref_index: index,
            name: plan.target.local().to_string(),
            oid: tip.oid,
            hash: hash.unwrap_or_default(),
            lost: orphans,
            target: BranchTarget::Switch(SwitchAsk {
                target: plan.target,
                homonym: plan.homonym,
                carried,
                refused,
            }),
            running: false,
            popup,
        });
        if popup {
            return Task::none();
        }
        // Never a question out of sight ("Back to" with the sidebar hidden
        // or the row filtered out): its row is shown.
        // One step at a time, the least intrusive first: "On origin only"
        // (a saved setting) is turned off only if the row is still hidden.
        let saved = (self.sidebar_open, self.only_origin);
        if !self.ref_row_shown(index) {
            self.sidebar_open = true;
        }
        if !self.ref_row_shown(index) {
            self.ref_filter.clear();
        }
        if !self.ref_row_shown(index) {
            self.only_origin = false;
        }
        if saved == (self.sidebar_open, self.only_origin) {
            Task::none()
        } else {
            self.save_settings()
        }
    }

    /// The row of the ref at `index` is in the sidebar (open, not filtered
    /// out).
    fn ref_row_shown(&self, index: usize) -> bool {
        self.sidebar_open
            && self
                .loaded()
                .and_then(|l| crate::ui::sidebar::row_y(self, l, index))
                .is_some()
    }

    /// "Switch" of the question.
    pub(super) fn confirm_switch(&mut self) -> Task<Message> {
        let Some(BranchTarget::Switch(ask)) = self
            .branch_confirm
            .as_ref()
            .filter(|c| !c.running)
            .map(|c| &c.target)
        else {
            return Task::none();
        };
        if !ask.refused.is_empty() {
            return Task::none();
        }
        let target = ask.target.clone();
        // A Pull started since would move the wrong branch.
        if self.switch_refused(&target).is_some() {
            return Task::none();
        }
        if let Some(c) = self.branch_confirm.as_mut() {
            c.running = true;
        }
        self.run_switch(target, false)
    }

    /// "Back to x" of the notice: the same way as from the sidebar.
    pub(super) fn switch_back(&mut self, name: &str) -> Task<Message> {
        let index = self.loaded().and_then(|l| {
            l.data
                .refs
                .iter()
                .position(|r| r.kind == RefKind::Local && r.name == name)
        });
        match index {
            // The notice stays: replaced by the switch's result, or kept
            // (its button still there) if a question opens first.
            Some(i) => Task::batch([self.ask_switch(i), self.reveal_question()]),
            None => {
                self.remote_notice = Some((
                    false,
                    if i18n::is_fr() {
                        format!("La branche {name} n'existe plus")
                    } else {
                        format!("Branch {name} no longer exists")
                    },
                ));
                self.notice_action = None;
                self.arm_notice()
            }
        }
    }

    /// Amending the commit of a branch left (or merged into) makes no
    /// sense: back to the draft.
    pub(super) fn leave_amend(&mut self) {
        if self.amend {
            self.amend = false;
            if let Some((subject, body)) = self.draft_before_amend.take() {
                self.commit_subject = subject;
                self.commit_body = iced::widget::text_editor::Content::with_text(&body);
            }
            self.recheck();
        }
    }

    /// `clean_only`: refused (before git runs) when a tracked file has a
    /// change: a switch that must carry nothing ("Switch and merge").
    pub(super) fn run_switch(&mut self, target: SwitchTarget, clean_only: bool) -> Task<Message> {
        if self.branch_busy {
            return Task::none();
        }
        let prev = self.loaded().and_then(|l| match &l.data.head {
            HeadState::Branch { name, .. } => Some(name.clone()),
            _ => None,
        });
        let (orphans, hash) = self.detached_orphans();
        // A branch created at a detached HEAD keeps its commits.
        let keeps = matches!(target, SwitchTarget::New { start: None, .. });
        self.switch_orphans = hash.filter(|_| orphans > 0 && !keeps);
        self.branch_busy = true;
        self.switching = true;
        self.switch_name = Some(target.local().to_string());
        self.hold_notice(if matches!(target, SwitchTarget::New { .. }) {
            super::branch_popup::creating(target.local())
        } else if i18n::is_fr() {
            format!("Switch vers {}…", target.local())
        } else {
            format!("Switching to {}…", target.local())
        });
        let path = self.path.clone();
        let asked = path.clone();
        let name = target.local().to_string();
        Task::perform(
            background(move || {
                if clean_only {
                    let dirty = crate::repo::tracked_changes_at(&path)
                        .map_err(|e| SwitchError::Other(e.to_string()))?;
                    if !dirty.is_empty() {
                        return Err(SwitchError::Other(super::merge_bar::dirty_switch(
                            target.local(),
                        )));
                    }
                }
                branch::switch(&path, &target)
            }),
            move |r| {
                Message::BranchSwitched(
                    asked.clone(),
                    name.clone(),
                    prev.clone(),
                    r.unwrap_or_else(|| Err(SwitchError::Other(interrupted()))),
                )
            },
        )
    }

    pub(super) fn branch_switched(
        &mut self,
        asked: &Path,
        name: &str,
        prev: Option<String>,
        result: Result<Switched, SwitchError>,
    ) -> Task<Message> {
        // Another project since: `switch_to` already reset everything.
        if asked != self.path {
            return Task::none();
        }
        self.branch_busy = false;
        self.switching = false;
        self.switch_name = None;
        self.branch_confirm = None;
        let stashed = std::mem::take(&mut self.stash_switched);
        // The base of a branch created (or not: dropped either way).
        let at = self.new_branch_at.take();
        let then = self.new_branch_then.take();
        match result {
            Ok(s) => {
                // The form that asked for it closes (it is done).
                if self.form_running(name).is_some() {
                    self.branch_popup = None;
                }
                self.highlight = None;
                self.select_head_on_load = true;
                self.leave_amend();
                let mut text = success(name, &s, at.as_deref());
                if let Some(w) = &s.warning {
                    let (head, rest) = text.split_once('\n').unwrap_or((&text, ""));
                    let head = if i18n::is_fr() {
                        format!("{head}, mais git a signalé\u{a0}:")
                    } else {
                        format!("{head}, but git reported:")
                    };
                    text = [head.as_str(), rest, w.as_str()]
                        .iter()
                        .filter(|l| !l.is_empty())
                        .copied()
                        .collect::<Vec<_>>()
                        .join("\n");
                }
                // git's warning or the hash of the commits left behind: the
                // only trace, the notice stays until closed.
                let orphans = self.switch_orphans.take();
                let keep = s.warning.is_some() || orphans.is_some();
                if let Some(hash) = &orphans {
                    text.push('\n');
                    text.push_str(&if i18n::is_fr() {
                        format!("{hash} n'est plus sur aucune branche")
                    } else {
                        format!("{hash} is no longer on any branch")
                    });
                }
                if stashed {
                    let from = prev.as_deref().unwrap_or("HEAD");
                    text.push('\n');
                    text.push_str(&if i18n::is_fr() {
                        format!(
                            "Vos modifications de {from} sont dans stash@{{0}}\u{a0}: \
                             revenez sur {from} pour les remettre."
                        )
                    } else {
                        format!(
                            "Your changes from {from} are in stash@{{0}}: switch back to \
                             {from} to pop them."
                        )
                    });
                }
                // Back on a branch left with "Stash and switch": its changes
                // offered back (read before the reload: the list is the same).
                let pop = self.auto_stash_for(name);
                if let Some((_, label)) = &pop {
                    text.push('\n');
                    text.push_str(&if i18n::is_fr() {
                        format!("Les modifications laissées ici sont dans {label}")
                    } else {
                        format!("The changes you left here are in {label}")
                    });
                }
                self.remote_notice = Some((true, text));
                // One action: back (none when leaving a detached HEAD), else
                // what to keep of the notice.
                self.notice_action = then
                    .map(NoticeAction::SwitchToThen)
                    .or(prev.filter(|p| p != name).map(NoticeAction::SwitchBack))
                    .or_else(|| orphans.map(NoticeAction::CopyHash))
                    .or_else(|| s.warning.as_ref().map(|_| NoticeAction::CopyMessage));
                if let Some((oid, label)) = pop {
                    self.notice_action = Some(NoticeAction::PopStash(oid, label));
                }
                let expire = if keep {
                    // A new notice: an older timer must not close it.
                    self.notice_id += 1;
                    Task::none()
                } else {
                    self.arm_notice()
                };
                Task::batch([self.reload(), expire])
            }
            Err(e) => {
                // A creation refused while its form is open: said there,
                // the name kept.
                if self.creation_refused(name, &e) {
                    return Task::none();
                }
                let mut text = refusal(name, &e);
                // Stashed then refused: the stash was popped back, unless
                // it is still there (that pop failed too).
                let left = stashed
                    .then(|| crate::stash::find_auto(&self.path, name))
                    .flatten();
                if stashed {
                    text.push('\n');
                    text.push_str(&match (left, i18n::is_fr()) {
                        (None, true) => {
                            "Vos modifications ont été remises depuis le stash.".to_string()
                        }
                        (None, false) => "Your changes were put back from the stash.".to_string(),
                        (Some((_, i)), true) => format!(
                            "Vos modifications sont toujours dans stash@{{{i}}}\u{a0}: \
                             faites un pop une fois le problème réglé."
                        ),
                        (Some((_, i)), false) => format!(
                            "Your changes are still in stash@{{{i}}}: pop it once the problem \
                             is fixed."
                        ),
                    });
                }
                self.remote_notice = Some((false, text));
                self.notice_action = match &e {
                    _ if left.is_some() => {
                        left.map(|(oid, i)| NoticeAction::PopStash(oid, format!("stash@{{{i}}}")))
                    }
                    SwitchError::WouldOverwrite(_) | SwitchError::Untracked(_) => {
                        Some(NoticeAction::OpenChanges)
                    }
                    SwitchError::Worktree(p) => Some(NoticeAction::OpenWorktree(p.clone())),
                    _ => None,
                };
                let reload = if matches!(e, SwitchError::Other(_)) {
                    // Whatever git did before failing shows.
                    self.reload()
                } else {
                    Task::none()
                };
                Task::batch([reload, self.arm_notice()])
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn double_click_on_the_same_row_only() {
        let t0 = Instant::now();
        assert!(!is_double_click(None, 3, t0));
        let soon = t0 + Duration::from_millis(200);
        assert!(is_double_click(Some((3, t0)), 3, soon));
        assert!(!is_double_click(Some((2, t0)), 3, soon));
        let late = t0 + Duration::from_millis(800);
        assert!(!is_double_click(Some((3, t0)), 3, late));
    }

    fn r(name: &str, kind: RefKind, upstream: Option<&str>, remote: Option<&str>) -> RefInfo {
        RefInfo {
            name: name.to_string(),
            kind,
            target: 0,
            ahead_behind: None,
            upstream: upstream.map(str::to_string),
            is_head: false,
            remote: remote.map(str::to_string),
        }
    }

    fn local(name: &str) -> SwitchTarget {
        SwitchTarget::Local {
            name: name.to_string(),
        }
    }

    #[test]
    fn plans() {
        let refs = vec![
            r("main", RefKind::Local, Some("origin/main"), None),
            r("feat", RefKind::Local, None, None),
            r("fix", RefKind::Local, Some("origin/fix"), None),
            r("origin/main", RefKind::Remote, None, Some("origin")),
            r("origin/feat", RefKind::Remote, None, Some("origin")),
            r("origin/fix", RefKind::Remote, None, Some("origin")),
            r("origin/new", RefKind::Remote, None, Some("origin")),
            r("my/remote/x", RefKind::Remote, None, Some("my/remote")),
            r("lost/y", RefKind::Remote, None, None),
            r("v1", RefKind::Tag, None, None),
        ];
        let head = HeadState::Branch {
            name: "main".to_string(),
            target: 0,
        };
        let plan = |i| plan_switch(&refs, &head, i);
        // Local: current or not.
        let p = plan(0).expect("main");
        assert!(p.current);
        let p = plan(1).expect("feat");
        assert_eq!(
            (p.target, p.current, p.homonym),
            (local("feat"), false, None)
        );
        // Remote whose local tracks it: that local, current or not.
        assert!(plan(3).expect("origin/main").current);
        let p = plan(5).expect("origin/fix");
        assert_eq!((p.target, p.homonym), (local("fix"), None));
        // Namesake that does not track it: asked.
        let p = plan(4).expect("origin/feat");
        assert_eq!((p.target, p.homonym), (local("feat"), Some(None)));
        // No local: created, tracking the full remote ref.
        let track = |l: &str, r: &str| SwitchTarget::Track {
            local: l.to_string(),
            remote_ref: r.to_string(),
        };
        assert_eq!(
            plan(6).expect("origin/new").target,
            track("new", "refs/remotes/origin/new")
        );
        // A remote name with a "/".
        assert_eq!(
            plan(7).expect("my/remote/x").target,
            track("x", "refs/remotes/my/remote/x")
        );
        // No known remote, tag, out of range: nothing.
        assert!(plan(8).is_none());
        assert!(plan(9).is_none());
        assert!(plan(42).is_none());
        // Detached HEAD: no branch is current.
        let detached = HeadState::Detached { target: 0 };
        assert!(!plan_switch(&refs, &detached, 0).expect("main").current);
    }

    #[test]
    fn long_file_lists_are_cut() {
        let files: Vec<String> = (0..7).map(|i| format!("f{i}")).collect();
        let text = file_list(&files);
        assert!(text.starts_with("f0, f1, f2, f3, f4"), "{text}");
        assert!(!text.contains("f5"), "{text}");
    }
}
