//! Worktrees of the open repository ("Projets" screen): the list, the
//! "New worktree" form, deletion with its inline confirmation, and the
//! notice of the last action.
//!
//! First feature moved out of the flat `App` (docs/REFACTOR-PLAN.md): its
//! state is private, `App` routes `Message::Worktrees(Msg)` to `update`,
//! gives it a read-only `Ctx`, and acts on the returned `Update` (a task,
//! and an `Event` for `App`). Other features ask it questions
//! (`checked_out_elsewhere`, `is_busy`) instead of reading its fields.
//!
//! Answers of background work carry the `generation` they were asked in:
//! `reset` (another repository opened) bumps it, so that an answer from
//! before is dropped even if the same repository is open again by then.

use std::path::{Path, PathBuf};

use iced::Task;

use super::background;
use super::component;
use crate::i18n;
use crate::worktree::{self, WorktreeInfo};

/// What the feature reads from the rest of the application.
#[derive(Debug, Clone, Copy)]
pub struct Ctx<'a> {
    /// The open working tree: requests are made for it.
    pub path: &'a Path,
    /// Working directory of the loaded repository, if any: the base of the
    /// suggested folder until the list (with the main worktree) is read.
    pub workdir: Option<&'a Path>,
}

#[derive(Debug, Clone)]
pub enum Msg {
    /// Worktrees read (generation asked in, result).
    Loaded(u64, Result<Vec<WorktreeInfo>, String>),
    BranchChanged(String),
    PathChanged(String),
    Create,
    /// (generation asked in, folder created).
    Created(u64, Result<PathBuf, String>),
    /// Ask to confirm the deletion of a worktree (its name).
    AskRemove(String),
    CancelRemove,
    Remove(String),
    Removed(u64, Result<(), String>),
    /// A row clicked: open that worktree.
    Open(PathBuf),
    /// The row of the open worktree clicked: back to its graph.
    BackToGraph,
}

/// What `App` must do beyond the feature.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// Read the repository again (a branch may have been made).
    Reload,
    OpenProject(PathBuf),
    CloseProjects,
}

pub type Update = component::Update<Msg, Event>;

/// The "New worktree" form.
#[derive(Debug, Default)]
struct Form {
    branch: String,
    path: String,
    /// The folder was typed: it no longer follows the branch name.
    path_edited: bool,
}

#[derive(Debug, Default)]
pub struct Worktrees {
    /// `None` until read.
    list: Option<Result<Vec<WorktreeInfo>, String>>,
    form: Form,
    busy: bool,
    /// Worktree whose deletion awaits a confirmation (its name).
    confirm: Option<String>,
    /// Outcome of the last action: (success?, message).
    notice: Option<(bool, String)>,
    /// Bumped by `reset`: answers asked before are dropped.
    generation: u64,
}

impl Worktrees {
    // --- Read by the view and the other features ---------------------------

    pub fn list(&self) -> Option<&Result<Vec<WorktreeInfo>, String>> {
        self.list.as_ref()
    }

    pub fn branch(&self) -> &str {
        &self.form.branch
    }

    pub fn path(&self) -> &str {
        &self.form.path
    }

    pub fn is_busy(&self) -> bool {
        self.busy
    }

    pub fn confirming(&self) -> Option<&str> {
        self.confirm.as_deref()
    }

    pub fn notice(&self) -> Option<(bool, &str)> {
        self.notice.as_ref().map(|(ok, m)| (*ok, m.as_str()))
    }

    /// The form can be submitted.
    pub fn ready(&self) -> bool {
        !self.busy && !self.form.branch.trim().is_empty() && !self.form.path.trim().is_empty()
    }

    /// The other worktree where `branch` is checked out (a switch to it is
    /// refused by git).
    pub fn checked_out_elsewhere(&self, branch: &str) -> Option<&Path> {
        self.list
            .as_ref()?
            .as_ref()
            .ok()?
            .iter()
            .find(|w| !w.current && w.head == branch)
            .map(|w| w.path.as_path())
    }

    // --- Driven by App -----------------------------------------------------

    /// Another repository is open: everything is forgotten, and the work
    /// still running for the previous one will be ignored.
    pub fn reset(&mut self) {
        *self = Worktrees {
            generation: self.generation.wrapping_add(1),
            ..Default::default()
        };
    }

    /// The "Projets" screen opens: fresh notice, no pending question, and
    /// the list read again.
    pub fn open(&mut self, ctx: Ctx<'_>) -> Update {
        self.notice = None;
        self.confirm = None;
        Update::task(self.load(ctx.path))
    }

    /// Escape: drops the pending deletion question. `true`: Escape was used.
    pub fn escape(&mut self) -> bool {
        self.confirm.take().is_some()
    }

    pub fn update(&mut self, msg: Msg, ctx: Ctx<'_>) -> Update {
        match msg {
            Msg::Loaded(asked, _) | Msg::Created(asked, _) | Msg::Removed(asked, _)
                if asked != self.generation =>
            {
                Update::none()
            }
            Msg::Loaded(_, result) => {
                self.list = Some(result);
                self.suggest_path(ctx);
                Update::none()
            }
            Msg::BranchChanged(s) => {
                self.form.branch = s;
                self.suggest_path(ctx);
                Update::none()
            }
            Msg::PathChanged(s) => {
                self.form.path_edited = !s.trim().is_empty();
                self.form.path = s;
                Update::none()
            }
            Msg::Create => {
                let branch = self.form.branch.trim().to_string();
                // "Copy as path" in the Explorer adds quotes.
                let folder = PathBuf::from(self.form.path.trim().trim_matches('"'));
                if self.busy || branch.is_empty() || folder.as_os_str().is_empty() {
                    return Update::none();
                }
                self.busy = true;
                self.notice = None;
                Update::task(self.run(
                    ctx.path,
                    move |dir| worktree::create(dir, &folder, &branch),
                    Msg::Created,
                    interrupted,
                ))
            }
            Msg::Created(_, result) => {
                self.busy = false;
                match result {
                    Ok(path) => {
                        self.notice = Some((
                            true,
                            if i18n::is_fr() {
                                format!(
                                    "Worktree créé dans {} : cliquez-le pour l'ouvrir.",
                                    path.display()
                                )
                            } else {
                                format!("Worktree created in {}: click it to open.", path.display())
                            },
                        ));
                        self.form = Form::default();
                        // A new branch may have been made: the graph shows it.
                        Update {
                            task: self.load(ctx.path),
                            event: Some(Event::Reload),
                        }
                    }
                    Err(e) => {
                        self.notice = Some((false, e));
                        Update::none()
                    }
                }
            }
            Msg::AskRemove(name) => {
                self.confirm = Some(name);
                self.notice = None;
                Update::none()
            }
            Msg::CancelRemove => {
                self.confirm = None;
                Update::none()
            }
            Msg::Remove(name) => {
                self.confirm = None;
                if self.busy {
                    return Update::none();
                }
                self.busy = true;
                self.notice = None;
                Update::task(self.run(
                    ctx.path,
                    move |dir| worktree::remove(dir, &name),
                    Msg::Removed,
                    interrupted,
                ))
            }
            Msg::Open(path) => Update::event(Event::OpenProject(path)),
            Msg::BackToGraph => Update::event(Event::CloseProjects),
            Msg::Removed(_, result) => {
                self.busy = false;
                self.notice = Some(match result {
                    Ok(()) => (
                        true,
                        i18n::tr(
                            "Worktree removed (its branch is kept).",
                            "Worktree supprimé (sa branche est conservée).",
                        )
                        .to_string(),
                    ),
                    Err(e) => (false, e),
                });
                Update::task(self.load(ctx.path))
            }
        }
    }

    /// Reads the worktrees of `dir` (`Msg::Loaded`).
    fn load(&self, dir: &Path) -> Task<Msg> {
        self.run(dir, worktree::list, Msg::Loaded, || {
            i18n::tr("read interrupted", "lecture interrompue")
        })
    }

    /// Runs `op` for `dir` off the UI thread; its answer carries the current
    /// generation (see `reset`). `cut_short`: the error if the thread dies.
    fn run<T, E>(
        &self,
        dir: &Path,
        op: impl FnOnce(&Path) -> Result<T, E> + Send + 'static,
        done: fn(u64, Result<T, String>) -> Msg,
        cut_short: fn() -> &'static str,
    ) -> Task<Msg>
    where
        T: Send + 'static,
        E: std::fmt::Display,
    {
        let generation = self.generation;
        let dir = dir.to_path_buf();
        Task::perform(
            background(move || op(&dir).map_err(|e| e.to_string())),
            move |r| {
                done(
                    generation,
                    r.unwrap_or_else(|| Err(cut_short().to_string())),
                )
            },
        )
    }

    /// The new worktree's folder follows the branch typed, until edited.
    fn suggest_path(&mut self, ctx: Ctx<'_>) {
        if self.form.path_edited {
            return;
        }
        let main = self
            .list
            .as_ref()
            .and_then(|w| w.as_ref().ok())
            .and_then(|w| w.iter().find(|i| i.name.is_none()))
            .map(|i| i.path.as_path())
            .or(ctx.workdir);
        let branch = self.form.branch.trim();
        self.form.path = match main {
            Some(main) if !branch.is_empty() => {
                worktree::suggested_path(main, branch).display().to_string()
            }
            _ => String::new(),
        };
    }
}

fn interrupted() -> &'static str {
    i18n::tr("operation interrupted", "opération interrompue")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info(path: &str, name: Option<&str>, head: &str, current: bool) -> WorktreeInfo {
        WorktreeInfo {
            path: PathBuf::from(path),
            name: name.map(str::to_string),
            head: head.to_string(),
            current,
            locked: false,
            missing: false,
        }
    }

    fn ctx(path: &Path) -> Ctx<'_> {
        Ctx {
            path,
            workdir: None,
        }
    }

    fn loaded(w: &mut Worktrees, at: &Path, list: Vec<WorktreeInfo>) {
        let _ = w.update(Msg::Loaded(w.generation, Ok(list)), ctx(at));
    }

    #[test]
    fn answers_from_before_a_reset_are_dropped() {
        // A → B → A again: the work started in the first visit of A must
        // not land in the second one.
        let here = Path::new("/repo");
        let mut w = Worktrees::default();
        loaded(&mut w, here, vec![info("/repo", None, "main", true)]);
        let _ = w.update(Msg::AskRemove("wt".into()), ctx(here));
        let _ = w.update(Msg::Remove("wt".into()), ctx(here));
        let old = w.generation;
        w.reset();
        assert!(w.list().is_none() && !w.is_busy() && w.confirming().is_none());
        loaded(&mut w, here, vec![]);
        let _ = w.update(Msg::Removed(old, Ok(())), ctx(here));
        let _ = w.update(Msg::Created(old, Ok(PathBuf::from("/wt"))), ctx(here));
        let _ = w.update(Msg::Loaded(old, Err("stale".into())), ctx(here));
        assert!(w.notice().is_none());
        assert!(matches!(w.list(), Some(Ok(l)) if l.is_empty()));
    }

    #[test]
    fn open_clears_the_notice_and_the_question() {
        let here = Path::new("/repo");
        let mut w = Worktrees::default();
        let _ = w.update(Msg::AskRemove("wt".into()), ctx(here));
        let _ = w.update(Msg::Removed(w.generation, Err("nope".into())), ctx(here));
        assert_eq!(w.notice(), Some((false, "nope")));
        let _ = w.update(Msg::AskRemove("wt".into()), ctx(here));
        let _ = w.open(ctx(here));
        assert!(w.notice().is_none() && w.confirming().is_none());
    }

    #[test]
    fn folder_follows_the_branch_until_edited() {
        let here = Path::new("/p/repo");
        let mut w = Worktrees::default();
        loaded(&mut w, here, vec![info("/p/repo", None, "main", true)]);
        let _ = w.update(Msg::BranchChanged("feat/x".into()), ctx(here));
        let suggested = w.path().to_string();
        assert!(!suggested.is_empty());
        let _ = w.update(Msg::PathChanged("/elsewhere".into()), ctx(here));
        let _ = w.update(Msg::BranchChanged("feat/y".into()), ctx(here));
        assert_eq!(w.path(), "/elsewhere");
        // Cleared: follows the branch again.
        let _ = w.update(Msg::PathChanged(String::new()), ctx(here));
        let _ = w.update(Msg::BranchChanged("feat/z".into()), ctx(here));
        assert_ne!(w.path(), "/elsewhere");
        assert!(!w.path().is_empty());
    }

    #[test]
    fn suggestion_falls_back_to_the_workdir() {
        let here = Path::new("/p/repo");
        let mut w = Worktrees::default();
        let c = Ctx {
            path: here,
            workdir: Some(here),
        };
        let _ = w.update(Msg::BranchChanged("b".into()), c);
        assert!(!w.path().is_empty());
        let _ = w.update(Msg::BranchChanged("  ".into()), c);
        assert!(w.path().is_empty());
        // A list that could not be read: still the workdir.
        let _ = w.update(Msg::Loaded(w.generation, Err("x".into())), c);
        let _ = w.update(Msg::BranchChanged("b".into()), c);
        assert!(!w.path().is_empty());
    }

    #[test]
    fn create_needs_a_branch_and_a_folder_and_runs_once() {
        let here = Path::new("/repo");
        let mut w = Worktrees::default();
        assert!(w.update(Msg::Create, ctx(here)).event.is_none());
        assert!(!w.is_busy());
        let _ = w.update(Msg::BranchChanged("b".into()), ctx(here));
        let _ = w.update(Msg::PathChanged("/wt".into()), ctx(here));
        assert!(w.ready());
        assert!(w.update(Msg::Create, ctx(here)).event.is_none());
        assert!(w.is_busy() && !w.ready());
        // A second submit while busy does nothing.
        assert!(w.update(Msg::Create, ctx(here)).event.is_none());
    }

    #[test]
    fn created_resets_the_form_and_reloads() {
        let here = Path::new("/repo");
        let mut w = Worktrees::default();
        let _ = w.update(Msg::BranchChanged("b".into()), ctx(here));
        let _ = w.update(Msg::PathChanged("/wt".into()), ctx(here));
        let _ = w.update(Msg::Create, ctx(here));
        let update = w.update(
            Msg::Created(w.generation, Ok(PathBuf::from("/wt"))),
            ctx(here),
        );
        assert_eq!(update.event, Some(Event::Reload));
        assert!(!w.is_busy());
        assert_eq!((w.branch(), w.path()), ("", ""));
        assert!(matches!(w.notice(), Some((true, _))));
    }

    #[test]
    fn failed_creation_keeps_the_form() {
        let here = Path::new("/repo");
        let mut w = Worktrees::default();
        let _ = w.update(Msg::BranchChanged("b".into()), ctx(here));
        let _ = w.update(Msg::PathChanged("/wt".into()), ctx(here));
        let _ = w.update(Msg::Create, ctx(here));
        let update = w.update(Msg::Created(w.generation, Err("nope".into())), ctx(here));
        assert_eq!(update.event, None);
        assert_eq!(w.notice(), Some((false, "nope")));
        assert_eq!(w.branch(), "b");
    }

    #[test]
    fn work_from_before_reopening_the_screen_still_lands() {
        // `open` is not a reset: a creation started before still reports.
        let here = Path::new("/repo");
        let mut w = Worktrees::default();
        let _ = w.update(Msg::BranchChanged("b".into()), ctx(here));
        let _ = w.update(Msg::PathChanged("/wt".into()), ctx(here));
        let _ = w.update(Msg::Create, ctx(here));
        let _ = w.open(ctx(here));
        let update = w.update(
            Msg::Created(w.generation, Ok(PathBuf::from("/wt"))),
            ctx(here),
        );
        assert_eq!(update.event, Some(Event::Reload));
        assert!(matches!(w.notice(), Some((true, _))));
        assert!(!w.is_busy());
    }

    #[test]
    fn removal_asks_then_runs() {
        let here = Path::new("/repo");
        let mut w = Worktrees::default();
        let _ = w.update(Msg::AskRemove("wt".into()), ctx(here));
        assert_eq!(w.confirming(), Some("wt"));
        assert!(w.escape());
        assert!(!w.escape());
        let _ = w.update(Msg::AskRemove("wt".into()), ctx(here));
        let _ = w.update(Msg::Remove("wt".into()), ctx(here));
        assert!(w.confirming().is_none() && w.is_busy());
        let _ = w.update(Msg::Removed(w.generation, Ok(())), ctx(here));
        assert!(!w.is_busy());
        assert!(matches!(w.notice(), Some((true, _))));
    }

    #[test]
    fn row_clicks_are_events_for_app() {
        let here = Path::new("/repo");
        let mut w = Worktrees::default();
        let open = w.update(Msg::Open(PathBuf::from("/wt")), ctx(here));
        assert_eq!(open.event, Some(Event::OpenProject(PathBuf::from("/wt"))));
        let back = w.update(Msg::BackToGraph, ctx(here));
        assert_eq!(back.event, Some(Event::CloseProjects));
    }

    #[test]
    fn branch_checked_out_elsewhere() {
        let here = Path::new("/repo");
        let mut w = Worktrees::default();
        assert!(w.checked_out_elsewhere("main").is_none());
        loaded(
            &mut w,
            here,
            vec![
                info("/repo", None, "main", true),
                info("/wt", Some("wt"), "feat", false),
            ],
        );
        assert_eq!(w.checked_out_elsewhere("feat"), Some(Path::new("/wt")));
        // The open one does not count.
        assert!(w.checked_out_elsewhere("main").is_none());
    }
}
