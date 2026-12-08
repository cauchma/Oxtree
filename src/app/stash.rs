//! Stashes: the form that saves local changes aside, the stash shown in
//! the detail panel, its actions (pop, apply, branch, drop, restore a
//! file), "Stash and switch", and the notices that follow.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;

use git2::Oid;
use iced::Task;

use super::{App, BranchTarget, Message, NoticeAction, background};
use crate::branch::{self, SwitchError};
use crate::format::plural;
use crate::i18n;
use crate::repo::{HeadState, RepoError, StashInfo};
use crate::stash::{self, Applied, PushOpts, StashDetail};

/// The "Stash changes" form (detail panel).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StashForm {
    pub message: String,
    pub untracked: bool,
    pub keep_index: bool,
    pub staged: bool,
    /// Files unticked (all ticked by default).
    pub excluded: HashSet<String>,
    /// Opened from the Changes screen: shown there, in place of the commit
    /// form (else in the detail panel of the graph).
    pub in_changes: bool,
}

impl Default for StashForm {
    fn default() -> Self {
        // Untracked files too: otherwise new files stay behind, the usual
        // surprise of a plain `git stash`.
        StashForm {
            message: String::new(),
            untracked: true,
            keep_index: false,
            staged: false,
            excluded: HashSet::new(),
            in_changes: false,
        }
    }
}

/// A question about stashes, asked inline before acting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StashAsk {
    Drop(Oid),
    Clear,
    /// "Branch…": the name being typed.
    Branch {
        oid: Oid,
        name: String,
    },
    /// "Restore <file>" over local changes to that file.
    Restore(String),
}

/// The stash shown in the detail panel, once its files are read.
#[derive(Debug, Clone)]
pub struct StashView {
    pub oid: Oid,
    pub untracked_oid: Option<Oid>,
    pub untracked: HashSet<String>,
}

/// What ran (its result's notice).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StashOp {
    Push,
    Apply,
    Pop,
    Drop { message: String },
    Clear(usize),
    Branch(String),
    Restore(String),
    Store,
}

#[derive(Debug, Clone)]
pub enum StashOutcome {
    /// A new stash (`None`: nothing to save).
    Pushed(Option<Oid>),
    Applied(Applied),
    Done,
}

#[derive(Debug, Clone)]
pub enum StashMsg {
    /// Click on a stash (sidebar): shown in the detail panel.
    Select(Oid),
    DetailLoaded(Oid, Arc<Result<StashDetail, RepoError>>),
    OpenForm,
    CloseForm,
    FormMessage(String),
    FormUntracked(bool),
    FormKeepIndex(bool),
    FormStaged(bool),
    FormFile(String, bool),
    Push,
    Apply(Oid),
    Pop(Oid),
    AskDrop(Oid),
    AskClear,
    AskBranch(Oid),
    BranchName(String),
    CancelAsk,
    ConfirmAsk,
    /// The selected file of the shown stash, back in the working tree.
    Restore(String),
    /// "Undo" of a drop: the stash put back.
    Undo(Oid, String),
    RowHover(Oid, bool),
    /// (working tree it ran in, what, result).
    Done(PathBuf, StashOp, Result<StashOutcome, String>),
    /// "Stash and switch" of the question asked before a switch.
    AndSwitch,
}

fn interrupted() -> String {
    i18n::tr("operation interrupted", "opération interrompue").to_string()
}

/// "stash@{n}".
pub(crate) fn stash_ref(s: &StashInfo) -> String {
    format!("stash@{{{}}}", s.index)
}

/// The arguments of `git stash push` for the form, over the changed files
/// of the last status read (`paths`: none when all are ticked).
pub(crate) fn push_opts(form: &StashForm, files: &[(String, bool)]) -> PushOpts {
    let chosen: Vec<String> = files
        .iter()
        .filter(|(p, untracked)| !form.excluded.contains(p) && (form.untracked || !untracked))
        .map(|(p, _)| p.clone())
        .collect();
    let all = files
        .iter()
        .filter(|(_, untracked)| form.untracked || !untracked)
        .count();
    PushOpts {
        message: form.message.clone(),
        untracked: form.untracked,
        keep_index: form.keep_index,
        staged: form.staged,
        paths: if chosen.len() == all {
            Vec::new()
        } else {
            chosen
        },
    }
}

impl App {
    pub(crate) fn stash_info(&self, oid: Oid) -> Option<&StashInfo> {
        self.loaded()?.data.stashes.iter().find(|s| s.oid == oid)
    }

    /// Changed files (path, untracked?) the form lists, staged ones first,
    /// each once.
    pub(crate) fn stash_files(&self) -> Vec<(String, bool)> {
        let Some(c) = self.changes.as_ref() else {
            return Vec::new();
        };
        let mut seen = HashSet::new();
        c.staged
            .iter()
            .chain(&c.unstaged)
            .filter(|x| seen.insert(x.path.clone()))
            .map(|x| {
                (
                    x.path.clone(),
                    x.kind == crate::changes::ChangeKind::Untracked,
                )
            })
            .collect()
    }

    /// Staged paths (what `--staged` saves).
    pub(crate) fn staged_paths(&self) -> HashSet<String> {
        self.changes
            .as_ref()
            .map(|c| c.staged.iter().map(|x| x.path.clone()).collect())
            .unwrap_or_default()
    }

    /// Why no stash action can start now.
    pub(crate) fn stash_blocked(&self) -> Option<String> {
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
            return Some(super::busy_reason("merge"));
        }
        if self.change_count.is_some_and(|c| c.conflicts > 0) {
            return Some(
                i18n::tr(
                    "Resolve the conflicts first (Changes)",
                    "Résolvez d'abord les conflits (Modifications)",
                )
                .to_string(),
            );
        }
        None
    }

    /// The file has local changes (staged or not) a restore would replace.
    fn locally_changed(&self, path: &str) -> bool {
        self.changes
            .as_ref()
            .is_some_and(|c| c.staged.iter().chain(&c.unstaged).any(|x| x.path == path))
    }

    /// Shows the stash `oid` in the detail panel.
    pub(super) fn select_stash(&mut self, oid: Oid) -> Task<Message> {
        let Some(loaded) = self.loaded() else {
            return Task::none();
        };
        let workdir = loaded.data.workdir.clone();
        let same = self.stash_selected == Some(oid) && self.detail.is_some();
        self.stash_selected = Some(oid);
        self.stash_form = None;
        self.selected = None;
        self.wip_selected = false;
        self.highlight = None;
        self.detail_open = true;
        self.diff_full = false;
        if same {
            return Task::none();
        }
        if !matches!(&self.stash_ask, Some(StashAsk::Clear)) {
            self.stash_ask = None;
        }
        self.copied = false;
        self.branches.clear();
        self.detail = None;
        self.stash_view = None;
        self.selected_file = None;
        self.file_diff = None;
        Task::perform(background(move || stash::detail(&workdir, oid)), move |r| {
            Message::Stash(StashMsg::DetailLoaded(
                oid,
                Arc::new(r.unwrap_or_else(|| Err(RepoError::Git(interrupted())))),
            ))
        })
    }

    /// Diff of file `file` of the shown stash.
    pub(super) fn load_stash_file_diff(&mut self, file: usize) -> Task<Message> {
        let (Some(view), Some(Ok(detail))) = (self.stash_view.as_ref(), &self.detail) else {
            return Task::none();
        };
        let Some(change) = detail.files.get(file) else {
            return Task::none();
        };
        let workdir = self.path.clone();
        let oid = view.oid;
        let path = change.path.clone();
        let untracked = view
            .untracked
            .contains(&path)
            .then_some(view.untracked_oid)
            .flatten();
        self.selected_file = Some(file);
        self.file_diff = None;
        Task::perform(
            background(move || stash::file_diff(&workdir, oid, untracked, &path)),
            |r| {
                Message::FileDiffLoaded(Arc::new(
                    r.unwrap_or_else(|| Err(RepoError::Git(interrupted()))),
                ))
            },
        )
    }

    /// After a reload: the stash shown, if still there (its index may have
    /// changed), else nothing.
    pub(super) fn stash_reloaded(&mut self, keep: Option<Oid>) -> Option<Task<Message>> {
        let oid = keep.filter(|o| self.stash_info(*o).is_some())?;
        Some(self.select_stash(oid))
    }

    pub(super) fn stash_update(&mut self, msg: StashMsg) -> Task<Message> {
        match msg {
            StashMsg::Select(oid) => {
                self.list_focus = super::ListFocus::Sidebar;
                self.select_stash(oid)
            }
            StashMsg::DetailLoaded(oid, result) => {
                if self.stash_selected != Some(oid) {
                    return Task::none();
                }
                match Arc::unwrap_or_clone(result) {
                    Ok(d) => {
                        let has_files = !d.detail.files.is_empty();
                        self.stash_view = Some(StashView {
                            oid,
                            untracked_oid: d.untracked_oid,
                            untracked: d.untracked,
                        });
                        self.detail = Some(Ok(d.detail));
                        if has_files {
                            self.load_stash_file_diff(0)
                        } else {
                            Task::none()
                        }
                    }
                    Err(e) => {
                        self.detail = Some(Err(e));
                        Task::none()
                    }
                }
            }
            StashMsg::OpenForm => {
                if self.loaded().is_none() {
                    return Task::none();
                }
                // From Changes: the form takes the commit form's place, and
                // what is staged there is what goes (when something is).
                if self.changes_open {
                    let staged = !self.staged_paths().is_empty();
                    if !self.stash_form.as_ref().is_some_and(|f| f.in_changes) {
                        self.stash_form = Some(StashForm {
                            staged,
                            in_changes: true,
                            ..StashForm::default()
                        });
                    }
                    self.pr_open = false;
                    return Task::batch([
                        self.refresh_changes(),
                        iced::widget::operation::focus(iced::widget::Id::new(STASH_MESSAGE_ID)),
                    ]);
                }
                if self.stash_form.as_ref().is_none_or(|f| f.in_changes) {
                    self.stash_form = Some(StashForm::default());
                }
                self.stash_selected = None;
                self.stash_view = None;
                self.detail_open = true;
                self.diff_full = false;
                self.pr_open = false;
                // The list may be old: read again (the form follows it).
                Task::batch([
                    self.refresh_changes(),
                    iced::widget::operation::focus(iced::widget::Id::new(STASH_MESSAGE_ID)),
                ])
            }
            StashMsg::CloseForm => {
                self.stash_form = None;
                Task::none()
            }
            StashMsg::FormMessage(m) => {
                if let Some(f) = self.stash_form.as_mut() {
                    f.message = m;
                }
                Task::none()
            }
            StashMsg::FormUntracked(on) => {
                if let Some(f) = self.stash_form.as_mut().filter(|f| !f.staged) {
                    f.untracked = on;
                }
                Task::none()
            }
            StashMsg::FormKeepIndex(on) => {
                if let Some(f) = self.stash_form.as_mut() {
                    f.keep_index = on;
                    if on {
                        f.staged = false;
                    }
                }
                Task::none()
            }
            StashMsg::FormStaged(on) => {
                if let Some(f) = self.stash_form.as_mut() {
                    f.staged = on;
                    if on {
                        f.keep_index = false;
                    }
                }
                Task::none()
            }
            StashMsg::FormFile(path, on) => {
                if let Some(f) = self.stash_form.as_mut() {
                    if on {
                        f.excluded.remove(&path);
                    } else {
                        f.excluded.insert(path);
                    }
                }
                Task::none()
            }
            StashMsg::Push => self.stash_push(),
            StashMsg::Apply(oid) => self.stash_apply(oid, false),
            StashMsg::Pop(oid) => self.stash_apply(oid, true),
            StashMsg::AskDrop(oid) => {
                self.stash_ask = Some(StashAsk::Drop(oid));
                Task::none()
            }
            StashMsg::AskClear => {
                self.stash_ask = Some(StashAsk::Clear);
                Task::none()
            }
            StashMsg::AskBranch(oid) => {
                let name = self
                    .stash_info(oid)
                    .map(|s| suggested_branch(stash::split_message(&s.message).1))
                    .unwrap_or_default();
                self.stash_ask = Some(StashAsk::Branch { oid, name });
                iced::widget::operation::focus(iced::widget::Id::new(STASH_BRANCH_ID))
            }
            StashMsg::BranchName(n) => {
                if let Some(StashAsk::Branch { name, .. }) = self.stash_ask.as_mut() {
                    *name = n;
                }
                Task::none()
            }
            StashMsg::CancelAsk => {
                if !self.branch_busy {
                    self.stash_ask = None;
                }
                Task::none()
            }
            StashMsg::ConfirmAsk => self.stash_confirm(),
            StashMsg::Restore(path) => {
                if self.locally_changed(&path) {
                    self.stash_ask = Some(StashAsk::Restore(path));
                    Task::none()
                } else {
                    self.stash_restore(path)
                }
            }
            StashMsg::Undo(oid, message) => {
                if self.stash_blocked().is_some() {
                    return Task::none();
                }
                self.run_stash(StashOp::Store, move |w| {
                    stash::store(w, oid, &message).map(|()| StashOutcome::Done)
                })
            }
            StashMsg::RowHover(oid, on) => {
                if on {
                    self.stash_hover = Some(oid);
                } else if self.stash_hover == Some(oid) {
                    self.stash_hover = None;
                }
                Task::none()
            }
            StashMsg::Done(asked, op, result) => self.stash_done(&asked, op, result),
            StashMsg::AndSwitch => self.stash_and_switch(),
        }
    }

    fn stash_push(&mut self) -> Task<Message> {
        let Some(form) = self.stash_form.as_ref() else {
            return Task::none();
        };
        if self.stash_blocked().is_some() {
            return Task::none();
        }
        let opts = push_opts(form, &self.stash_files());
        self.run_stash(StashOp::Push, move |w| {
            stash::push(w, &opts).map(StashOutcome::Pushed)
        })
    }

    fn stash_apply(&mut self, oid: Oid, pop: bool) -> Task<Message> {
        if let Some(reason) = self.stash_blocked() {
            self.remote_notice = Some((false, reason));
            self.notice_action = None;
            return self.arm_notice();
        }
        let op = if pop { StashOp::Pop } else { StashOp::Apply };
        self.stash_target = Some(oid);
        self.run_stash(op, move |w| {
            stash::apply(w, oid, pop).map(StashOutcome::Applied)
        })
    }

    fn stash_restore(&mut self, path: String) -> Task<Message> {
        let Some(view) = self.stash_view.as_ref() else {
            return Task::none();
        };
        if self.stash_blocked().is_some() {
            return Task::none();
        }
        let oid = view.oid;
        let untracked = view.untracked.contains(&path);
        self.stash_target = Some(oid);
        let p = path.clone();
        self.run_stash(StashOp::Restore(path), move |w| {
            stash::restore_file(w, oid, &p, untracked).map(|()| StashOutcome::Done)
        })
    }

    fn stash_confirm(&mut self) -> Task<Message> {
        if self.stash_blocked().is_some() {
            return Task::none();
        }
        match self.stash_ask.clone() {
            Some(StashAsk::Drop(oid)) => {
                let Some(info) = self.stash_info(oid) else {
                    self.stash_ask = None;
                    return Task::none();
                };
                let message = stash::split_message(&info.message);
                // `git stash store` takes the message as written in the list.
                let message = match message.0 {
                    Some(b) if info.message.starts_with("WIP on ") => {
                        format!("WIP on {b}: {}", message.1)
                    }
                    Some(b) => format!("On {b}: {}", message.1),
                    None => info.message.clone(),
                };
                self.stash_target = Some(oid);
                self.run_stash(StashOp::Drop { message }, move |w| {
                    stash::drop_stash(w, oid).map(|()| StashOutcome::Done)
                })
            }
            Some(StashAsk::Restore(path)) => {
                self.stash_ask = None;
                self.stash_restore(path)
            }
            Some(StashAsk::Clear) => {
                let all: Vec<Oid> = self
                    .loaded()
                    .map(|l| l.data.stashes.iter().map(|s| s.oid).collect())
                    .unwrap_or_default();
                let n = all.len();
                self.run_stash(StashOp::Clear(n), move |w| {
                    stash::clear(w, &all).map(|()| StashOutcome::Done)
                })
            }
            Some(StashAsk::Branch { oid, name }) => {
                let name = name.trim().to_string();
                if name.is_empty() || branch::name_problem(&name).is_some() {
                    return Task::none();
                }
                if self.loaded().is_some_and(|l| {
                    l.data
                        .refs
                        .iter()
                        .any(|r| r.kind == crate::repo::RefKind::Local && r.name == name)
                }) {
                    return Task::none();
                }
                self.stash_target = Some(oid);
                let n = name.clone();
                self.run_stash(StashOp::Branch(name), move |w| {
                    stash::branch(w, oid, &n).map(StashOutcome::Applied)
                })
            }
            None => Task::none(),
        }
    }

    /// Runs `work` in the background (one stash action at a time).
    fn run_stash(
        &mut self,
        op: StashOp,
        work: impl FnOnce(&std::path::Path) -> Result<StashOutcome, String> + Send + 'static,
    ) -> Task<Message> {
        self.branch_busy = true;
        self.hold_notice(running_label(&op));
        let path = self.path.clone();
        let asked = path.clone();
        Task::perform(background(move || work(&path)), move |r| {
            Message::Stash(StashMsg::Done(
                asked.clone(),
                op.clone(),
                r.unwrap_or_else(|| Err(interrupted())),
            ))
        })
    }

    fn stash_done(
        &mut self,
        asked: &std::path::Path,
        op: StashOp,
        result: Result<StashOutcome, String>,
    ) -> Task<Message> {
        if asked != self.path {
            return Task::none();
        }
        self.branch_busy = false;
        let target = self.stash_target.take();
        let label = target
            .and_then(|o| self.stash_info(o))
            .map(stash_ref)
            .unwrap_or_else(|| "stash".to_string());
        let fr = i18n::is_fr();
        self.notice_action = None;
        let reload = Task::batch([self.reload(), self.refresh_changes()]);
        let text = match (&op, result) {
            (_, Err(e)) => {
                self.remote_notice = Some((false, failure(&op, &label, &e)));
                // A refused apply: the changes in the way are in Changes.
                if matches!(op, StashOp::Apply | StashOp::Pop | StashOp::Branch(_))
                    && e.contains("would be overwritten")
                {
                    self.notice_action = Some(NoticeAction::OpenChanges);
                }
                return Task::batch([reload, self.arm_notice()]);
            }
            (StashOp::Push, Ok(StashOutcome::Pushed(None))) => {
                self.remote_notice = Some((
                    false,
                    i18n::tr(
                        "Nothing to stash: no change matches the options",
                        "Rien à stasher\u{a0}: aucune modification ne correspond aux options",
                    )
                    .to_string(),
                ));
                return Task::batch([reload, self.arm_notice()]);
            }
            (StashOp::Push, Ok(outcome)) => {
                let in_changes = self.stash_form.take().is_some_and(|f| f.in_changes);
                if !in_changes && self.stash_selected.is_none() && !self.wip_selected {
                    self.detail_open = false;
                }
                // The way back, as "Restore" after a deletion.
                if let StashOutcome::Pushed(Some(oid)) = outcome {
                    self.notice_action = Some(NoticeAction::PopStash(oid, "stash@{0}".into()));
                }
                i18n::tr(
                    "Changes stashed in stash@{0} (listed under STASHES)",
                    "Modifications stashées dans stash@{0} (section STASHES)",
                )
                .to_string()
            }
            (StashOp::Apply | StashOp::Pop | StashOp::Branch(_), Ok(StashOutcome::Applied(a)))
                if !a.conflicts.is_empty() =>
            {
                let n = a.conflicts.len();
                let files = plural(n, "file", "files", "fichier", "fichiers");
                let list = super::switch::file_list(&a.conflicts);
                let text = if fr {
                    format!(
                        "Conflits dans {files} en appliquant {label}\u{a0}: le stash est conservé\n{list}\n\
                         Corrigez-les dans votre éditeur, marquez-les résolus dans Modifications, \
                         puis supprimez le stash."
                    )
                } else {
                    format!(
                        "Conflicts in {files} while applying {label}: the stash was kept\n{list}\n\
                         Fix them in your editor, mark them resolved in Changes, then drop the stash."
                    )
                };
                self.remote_notice = Some((false, text));
                self.notice_action = Some(NoticeAction::OpenChanges);
                self.stash_ask = None;
                return reload;
            }
            (StashOp::Apply | StashOp::Pop, Ok(outcome)) => {
                let mut text = match (&op, fr) {
                    (StashOp::Apply, true) => format!("{label} appliqué (gardé dans la liste)"),
                    (StashOp::Apply, false) => format!("Applied {label} (kept in the list)"),
                    (_, true) => format!("{label} réappliqué et retiré de la liste"),
                    (_, false) => format!("Popped {label}: changes back, stash removed"),
                };
                if matches!(outcome, StashOutcome::Applied(a) if a.index_lost) {
                    text.push('\n');
                    text.push_str(i18n::tr(
                        "What was staged could not be staged again: all is unstaged.",
                        "Ce qui était stagé n'a pas pu être restagé\u{a0}: tout est unstagé.",
                    ));
                }
                text
            }
            (StashOp::Drop { message }, Ok(_)) => {
                self.stash_ask = None;
                if let Some(oid) = target {
                    self.notice_action = Some(NoticeAction::RestoreStash(oid, message.clone()));
                }
                if fr {
                    format!("{label} supprimé")
                } else {
                    format!("Dropped {label}")
                }
            }
            (StashOp::Clear(n), Ok(_)) => {
                self.stash_ask = None;
                let stashes = plural(*n, "stash", "stashes", "stash", "stashes");
                if fr {
                    format!("{stashes} supprimés")
                } else {
                    format!("Dropped {stashes}")
                }
            }
            (StashOp::Branch(name), Ok(_)) => {
                self.stash_ask = None;
                self.select_head_on_load = true;
                self.leave_amend();
                if fr {
                    format!("Branche {name} créée depuis {label}, modifications réappliquées")
                } else {
                    format!("Created {name} from {label} and popped the changes on it")
                }
            }
            (StashOp::Restore(path), Ok(_)) => {
                if fr {
                    format!("{path} restauré depuis {label} (le stash ne change pas)")
                } else {
                    format!("Restored {path} from {label} (the stash is unchanged)")
                }
            }
            (StashOp::Store, Ok(_)) => i18n::tr(
                "Stash put back (now stash@{0})",
                "Stash remis (maintenant stash@{0})",
            )
            .to_string(),
        };
        self.remote_notice = Some((true, text));
        Task::batch([reload, self.arm_notice()])
    }

    /// "Stash and switch": the changes saved aside (untracked ones too),
    /// then the switch asked; if git then refuses the switch, the stash is
    /// popped back at once.
    fn stash_and_switch(&mut self) -> Task<Message> {
        let Some(c) = self.branch_confirm.as_ref().filter(|c| !c.running) else {
            return Task::none();
        };
        let BranchTarget::Switch(ask) = &c.target else {
            return Task::none();
        };
        let target = ask.target.clone();
        if self.switch_refused(&target).is_some() {
            return Task::none();
        }
        if let Some(c) = self.branch_confirm.as_mut() {
            c.running = true;
        }
        let prev = self.loaded().and_then(|l| match &l.data.head {
            HeadState::Branch { name, .. } => Some(name.clone()),
            _ => None,
        });
        self.branch_busy = true;
        self.switching = true;
        self.switch_name = Some(target.local().to_string());
        self.stash_switched = true;
        self.hold_notice(if i18n::is_fr() {
            format!("Stash et switch vers {}…", target.local())
        } else {
            format!("Stashing and switching to {}…", target.local())
        });
        let path = self.path.clone();
        let asked = path.clone();
        let name = target.local().to_string();
        Task::perform(
            background(move || {
                let opts = PushOpts {
                    message: format!("{}{}", stash::AUTO_PREFIX, target.local()),
                    untracked: true,
                    ..PushOpts::default()
                };
                let saved = stash::push(&path, &opts).map_err(SwitchError::Other)?;
                match branch::switch(&path, &target) {
                    Ok(s) => Ok(s),
                    Err(e) => {
                        // Back as before: the changes return.
                        if let Some(oid) = saved {
                            let _ = stash::apply(&path, oid, true);
                        }
                        Err(e)
                    }
                }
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

    /// After a switch to `name`: the stash made when leaving it, offered
    /// back ("Pop stash@{n}"); `None` when there is none.
    pub(super) fn auto_stash_for(&self, name: &str) -> Option<(Oid, String)> {
        self.loaded()?
            .data
            .stashes
            .iter()
            .find(|s| {
                stash::split_message(&s.message).0 == Some(name)
                    && stash::auto_target(&s.message).is_some()
            })
            .map(|s| (s.oid, stash_ref(s)))
    }
}

pub const STASH_MESSAGE_ID: &str = "stash-message";
pub const STASH_BRANCH_ID: &str = "stash-branch";

/// A branch name from a stash's words ("WIP: fix the parser" → "fix-the-parser").
fn suggested_branch(words: &str) -> String {
    let mut out = String::new();
    for c in words.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    // At most 32 characters, cut between words.
    let mut out = out.trim_matches('-');
    if out.len() > 32 {
        let cut = &out[..=32];
        out = cut.rfind('-').map_or(&out[..32], |i| &cut[..i]);
    }
    let out = out.trim_matches('-');
    if out.is_empty() {
        "stash-branch".to_string()
    } else {
        format!("stash/{out}")
    }
}

/// What the held notice says while `op` runs.
fn running_label(op: &StashOp) -> String {
    let fr = i18n::is_fr();
    match op {
        StashOp::Push => i18n::tr("Stashing…", "Stash…").to_string(),
        StashOp::Apply => i18n::tr("Applying the stash…", "Application du stash…").to_string(),
        StashOp::Pop => i18n::tr("Popping the stash…", "Pop du stash…").to_string(),
        StashOp::Drop { .. } => {
            i18n::tr("Dropping the stash…", "Suppression du stash…").to_string()
        }
        StashOp::Clear(_) => {
            i18n::tr("Dropping the stashes…", "Suppression des stashes…").to_string()
        }
        StashOp::Branch(n) if fr => format!("Création de {n}…"),
        StashOp::Branch(n) => format!("Creating {n}…"),
        StashOp::Restore(p) if fr => format!("Restauration de {p}…"),
        StashOp::Restore(p) => format!("Restoring {p}…"),
        StashOp::Store => i18n::tr("Putting the stash back…", "Remise du stash…").to_string(),
    }
}

/// Notice of a failed `op` on `label`, git's words below.
fn failure(op: &StashOp, label: &str, e: &str) -> String {
    let fr = i18n::is_fr();
    let head = match op {
        StashOp::Push => i18n::tr("Could not stash", "Stash impossible").to_string(),
        StashOp::Apply | StashOp::Pop if e.contains("would be overwritten") => {
            if fr {
                format!(
                    "{label} non appliqué\u{a0}: vos modifications locales seraient écrasées. \
                     Commitez-les ou stashez-les d'abord."
                )
            } else {
                format!(
                    "{label} not applied: your local changes would be overwritten. \
                     Commit or stash them first."
                )
            }
        }
        StashOp::Apply | StashOp::Pop if fr => format!("{label} non appliqué"),
        StashOp::Apply | StashOp::Pop => format!("Could not apply {label}"),
        StashOp::Drop { .. } if fr => format!("Suppression de {label} impossible"),
        StashOp::Drop { .. } => format!("Could not drop {label}"),
        StashOp::Clear(_) => i18n::tr(
            "Could not drop the stashes",
            "Suppression des stashes impossible",
        )
        .to_string(),
        StashOp::Branch(n) if fr => format!("Branche {n} depuis {label} impossible"),
        StashOp::Branch(n) => format!("Could not create {n} from {label}"),
        StashOp::Restore(p) if fr => format!("Restauration de {p} impossible"),
        StashOp::Restore(p) => format!("Could not restore {p}"),
        StashOp::Store => {
            i18n::tr("Could not put the stash back", "Remise du stash impossible").to_string()
        }
    };
    if e.is_empty() || head.contains(e) {
        head
    } else {
        format!("{head}\n{e}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files() -> Vec<(String, bool)> {
        vec![
            ("a".to_string(), false),
            ("b".to_string(), false),
            ("new".to_string(), true),
        ]
    }

    #[test]
    fn all_ticked_means_no_pathspec() {
        let f = StashForm::default();
        assert!(push_opts(&f, &files()).paths.is_empty());
        // Untracked off: still all of what is saved.
        let f = StashForm {
            untracked: false,
            ..StashForm::default()
        };
        assert!(push_opts(&f, &files()).paths.is_empty());
    }

    #[test]
    fn unticked_files_are_left_out() {
        let mut f = StashForm::default();
        f.excluded.insert("b".into());
        assert_eq!(push_opts(&f, &files()).paths, ["a", "new"]);
        f.untracked = false;
        assert_eq!(push_opts(&f, &files()).paths, ["a"]);
    }

    #[test]
    fn branch_names_from_messages() {
        assert_eq!(
            suggested_branch("WIP: fix the parser"),
            "stash/wip-fix-the-parser"
        );
        assert_eq!(suggested_branch("!!"), "stash-branch");
        assert_eq!(
            suggested_branch("WIP: stripping backslashes in sibling path"),
            "stash/wip-stripping-backslashes-in"
        );
    }
}
