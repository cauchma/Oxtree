//! Merge bar (T-014): "Merge…" of the highlight bar opens it in its place.
//! The highlighted branch is the source; a local branch is the target. The
//! preview runs in the background; the button says what the click does.

use std::path::{Path, PathBuf};
use std::time::Duration;

use git2::Oid;
use iced::Task;

use super::switch::{busy_reason, modified_files, worktree_reason};
use super::{App, Message, NoticeAction, background};
use crate::branch::{self, SwitchError, SwitchTarget, Switched};
use crate::format::{ellipsize, plural};
use crate::i18n;
use crate::merge::{self, Expected, MergeMode, Started};
use crate::repo::{self, HeadState, MergeKind, MergePreview, RefInfo, RefKind};

/// Names are cut to this many characters (pills and sentences).
pub(crate) const NAME_CHARS: usize = 24;

/// What the merge bar runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Running {
    Switching,
    Merging,
}

/// What the main button does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Action {
    /// Fast-forward of a branch checked out nowhere: its ref moves.
    MoveRef,
    /// `git merge` into the checked-out branch.
    Merge(MergeMode),
    /// Switch to the target, then merge.
    SwitchThenMerge(MergeMode),
}

/// The merge to start once the switch is done.
#[derive(Debug, Clone, Copy)]
struct Pending {
    mode: MergeMode,
    expected: Option<Expected>,
}

/// State of the open merge bar.
#[derive(Debug)]
pub(crate) struct MergeBar {
    /// Full ref name of the source ("refs/heads/x", "refs/remotes/o/x", "refs/tags/v").
    pub source: String,
    /// Local branch receiving the merge (`None`: "Choose…").
    pub target: Option<String>,
    /// `None` while the preview runs.
    pub preview: Option<Result<MergePreview, String>>,
    generation: u64,
    /// The preview has been running for a while: "Analysing…" shows.
    pub slow: bool,
    /// "Create a merge commit anyway (--no-ff)".
    pub no_ff: bool,
    /// Ticked or unticked by hand: `merge.ff` no longer sets it.
    no_ff_set: bool,
    pub running: Option<Running>,
    pending: Option<Pending>,
    /// Commits of a detached HEAD on no branch and its short hash, read
    /// from the graph when the bar opens and on each load.
    pub orphans: (usize, Option<String>),
}

impl MergeBar {
    /// A switch started by "Switch and merge" is running.
    pub(crate) fn waits_for_switch(&self) -> bool {
        self.pending.is_some() && self.running == Some(Running::Switching)
    }

    /// The source is a local branch (it can receive the swapped merge).
    pub(crate) fn can_swap(&self) -> bool {
        self.source.starts_with("refs/heads/") && self.target.is_some() && self.running.is_none()
    }
}

/// An entry of the source or target menu.
#[derive(Debug, Clone, Eq)]
pub struct RefChoice {
    pub full: String,
    pub name: String,
    /// Characters shown of the name (shorter in a narrow bar).
    pub chars: usize,
    /// "— checked out", "— other worktree".
    pub note: Option<String>,
}

impl PartialEq for RefChoice {
    fn eq(&self, other: &Self) -> bool {
        self.full == other.full
    }
}

impl std::fmt::Display for RefChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&ellipsize(&self.name, self.chars))?;
        if let Some(n) = &self.note {
            write!(f, " {n}")?;
        }
        Ok(())
    }
}

/// What `bar_view` reads besides the bar (a pure function of it).
#[derive(Debug)]
pub(crate) struct Ctx<'a> {
    pub bar: &'a MergeBar,
    pub merge_in_progress: bool,
    /// Checked-out branch (`None`: detached or no repository).
    pub head: Option<String>,
    /// Other worktree where the target is checked out.
    pub other_worktree: Option<PathBuf>,
    /// A remote operation, a branch operation or a switch runs.
    pub busy: bool,
    pub confirm_open: bool,
    /// Changed files (the "Changes" badge).
    pub changed_files: usize,
}

/// What the merge did, as told by the notice.
#[derive(Debug, Clone)]
pub enum Outcome {
    Started(Started),
    /// The ref of a branch checked out nowhere moved forward.
    Moved {
        commits: usize,
        oid: Oid,
    },
}

#[derive(Debug, Clone)]
pub enum MergeBarMsg {
    /// "Merge…" of the highlight bar (ref index).
    Open(usize),
    Close,
    SetSource(RefChoice),
    SetTarget(RefChoice),
    Swap,
    ToggleNoFf(bool),
    /// The preview of that generation is still running.
    Slow(u64),
    /// (generation, result).
    Previewed(u64, Result<MergePreview, String>),
    /// Default branch read for that generation.
    DefaultTarget(u64, Option<String>),
    Run,
    /// (working tree, branch left by the switch, result).
    /// (working tree, branch left by the switch, source, target, result).
    Done(
        PathBuf,
        Option<String>,
        String,
        String,
        Result<Outcome, String>,
    ),
}

/// Colour of the state label.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Badge {
    Green,
    Yellow,
    Red,
    Neutral,
}

/// Everything the bar shows below its first line, computed from the state
/// (no I/O).
#[derive(Debug, Clone, Default)]
pub(crate) struct BarView {
    pub badge: Option<(Badge, String)>,
    pub phrase: String,
    pub button: String,
    /// What the click does (`None`: disabled).
    pub go: Option<Action>,
    /// Tooltip of the button (the reason when disabled).
    pub hint: Option<String>,
    /// Third line: (text, monospace?).
    pub details: Vec<(String, bool)>,
    pub details_tip: Option<String>,
    pub link: Option<(String, Message)>,
    /// The "--no-ff" box, ticked?
    pub no_ff: Option<bool>,
    /// ⇄ is the action to take (up to date, the reverse brings commits).
    pub swap_primary: bool,
}

/// "feat" from "refs/heads/feat", "origin/x" from "refs/remotes/origin/x".
pub(crate) fn short_ref(full: &str) -> &str {
    ["refs/heads/", "refs/remotes/", "refs/tags/"]
        .iter()
        .find_map(|p| full.strip_prefix(p))
        .unwrap_or(full)
}

pub(crate) fn full_ref(r: &RefInfo) -> String {
    match r.kind {
        RefKind::Local => format!("refs/heads/{}", r.name),
        RefKind::Remote => format!("refs/remotes/{}", r.name),
        RefKind::Tag => format!("refs/tags/{}", r.name),
    }
}

fn cut(s: &str) -> String {
    ellipsize(s, NAME_CHARS).into_owned()
}

fn files_in_conflict(n: usize) -> String {
    plural(
        n,
        "conflicted file",
        "conflicted files",
        "fichier en conflit",
        "fichiers en conflit",
    )
}

fn commits(n: usize) -> String {
    plural(n, "commit", "commits", "commit", "commits")
}

fn op_running() -> String {
    i18n::tr(
        "An operation is already in progress…",
        "Une opération est déjà en cours…",
    )
    .to_string()
}

/// Why nothing can be done with no source.
pub(crate) fn no_source() -> &'static str {
    i18n::tr("Choose a source first", "Choisissez d'abord une source")
}

/// Source and target of a bar opened from the top bar: the highlighted
/// branch (`highlighted`, a full ref) unless it is the checked-out one
/// (`head`) or a tag, else no source and the checked-out branch as target.
/// `None` target with a source: the default one is looked for.
pub(crate) fn opening_choice(
    highlighted: Option<(&str, RefKind)>,
    head: Option<&str>,
) -> (String, Option<String>) {
    match highlighted {
        Some((full, kind))
            if kind != RefKind::Tag && head.is_none_or(|h| full != format!("refs/heads/{h}")) =>
        {
            (full.to_string(), None)
        }
        _ => (String::new(), head.map(str::to_string)),
    }
}

/// Paths joined for the third line.
fn paths_line(paths: &[String]) -> String {
    paths.join(" · ")
}

impl App {
    fn head_branch(&self) -> Option<String> {
        match &self.loaded()?.data.head {
            HeadState::Branch { name, .. } => Some(name.clone()),
            _ => None,
        }
    }

    /// Commit of the target's tip: not dimmed while the bar is open.
    pub(crate) fn merge_target_tip(&self) -> Option<usize> {
        let t = self.merge_bar.as_ref()?.target.as_deref()?;
        self.loaded()?
            .data
            .refs
            .iter()
            .find(|r| r.kind == RefKind::Local && r.name == t)
            .map(|r| r.target)
    }

    fn ref_index_of(&self, full: &str) -> Option<usize> {
        self.loaded()?
            .data
            .refs
            .iter()
            .position(|r| full_ref(r) == full)
    }

    fn other_worktree_of(&self, branch: &str) -> Option<PathBuf> {
        self.worktrees
            .as_ref()?
            .as_ref()
            .ok()?
            .iter()
            .find(|w| !w.current && w.head == branch)
            .map(|w| w.path.clone())
    }

    /// Source menu: local branches, remote ones, then tags; the target aside.
    pub(crate) fn merge_source_choices(&self) -> Vec<RefChoice> {
        let Some(l) = self.loaded() else {
            return Vec::new();
        };
        let target = self.merge_bar.as_ref().and_then(|b| b.target.as_deref());
        let mut out = Vec::new();
        for kind in [RefKind::Local, RefKind::Remote, RefKind::Tag] {
            for r in l.data.refs.iter().filter(|r| r.kind == kind) {
                if kind == RefKind::Local && Some(r.name.as_str()) == target {
                    continue;
                }
                out.push(RefChoice {
                    full: full_ref(r),
                    name: r.name.clone(),
                    chars: NAME_CHARS,
                    note: None,
                });
            }
        }
        out
    }

    /// Target menu: local branches, the source aside.
    pub(crate) fn merge_target_choices(&self) -> Vec<RefChoice> {
        let Some(l) = self.loaded() else {
            return Vec::new();
        };
        let source = self.merge_bar.as_ref().map(|b| b.source.as_str());
        let head = self.head_branch();
        l.data
            .refs
            .iter()
            .filter(|r| r.kind == RefKind::Local && Some(full_ref(r).as_str()) != source)
            .map(|r| RefChoice {
                full: full_ref(r),
                name: r.name.clone(),
                chars: NAME_CHARS,
                note: if head.as_deref() == Some(r.name.as_str()) {
                    Some(i18n::tr("— checked out", "— extraite").to_string())
                } else if self.other_worktree_of(&r.name).is_some() {
                    Some(i18n::tr("— other worktree", "— autre worktree").to_string())
                } else {
                    None
                },
            })
            .collect()
    }

    pub(super) fn merge_bar_update(&mut self, msg: MergeBarMsg) -> Task<Message> {
        match msg {
            MergeBarMsg::Open(i) => self.open_merge_bar(i),
            MergeBarMsg::Close => {
                if self.merge_bar.as_ref().is_some_and(|b| b.running.is_none()) {
                    self.merge_bar = None;
                }
                Task::none()
            }
            MergeBarMsg::SetSource(c) => self.set_merge_source(c.full),
            MergeBarMsg::SetTarget(c) => {
                let Some(bar) = self.merge_bar.as_mut().filter(|b| b.running.is_none()) else {
                    return Task::none();
                };
                bar.target = Some(c.name);
                self.start_preview()
            }
            MergeBarMsg::Swap => {
                let Some(bar) = self.merge_bar.as_mut().filter(|b| b.can_swap()) else {
                    return Task::none();
                };
                let Some(target) = bar.target.take() else {
                    return Task::none();
                };
                bar.target = Some(short_ref(&bar.source).to_string());
                bar.source = format!("refs/heads/{target}");
                self.follow_source();
                self.start_preview()
            }
            MergeBarMsg::ToggleNoFf(on) => {
                if let Some(bar) = self.merge_bar.as_mut().filter(|b| b.running.is_none()) {
                    bar.no_ff = on;
                    bar.no_ff_set = true;
                }
                Task::none()
            }
            MergeBarMsg::Slow(g) => {
                if let Some(bar) = self.merge_bar.as_mut().filter(|b| b.generation == g) {
                    bar.slow = true;
                }
                Task::none()
            }
            MergeBarMsg::Previewed(g, result) => {
                if let Some(bar) = self.merge_bar.as_mut().filter(|b| b.generation == g) {
                    if let Ok(p) = &result
                        && !bar.no_ff_set
                    {
                        bar.no_ff = p.no_ff;
                    }
                    bar.preview = Some(result);
                }
                Task::none()
            }
            MergeBarMsg::DefaultTarget(g, name) => {
                let Some(bar) = self
                    .merge_bar
                    .as_mut()
                    .filter(|b| b.generation == g && b.target.is_none())
                else {
                    return Task::none();
                };
                bar.target = name.filter(|n| bar.source != format!("refs/heads/{n}"));
                if bar.target.is_some() {
                    self.start_preview()
                } else {
                    Task::none()
                }
            }
            MergeBarMsg::Run => self.run_merge(),
            MergeBarMsg::Done(asked, prev, source, target, result) => {
                self.merge_done(&asked, prev, &source, &target, result)
            }
        }
    }

    fn open_merge_bar(&mut self, index: usize) -> Task<Message> {
        if self.merge.is_some() {
            return Task::none();
        }
        let Some(r) = self.loaded().and_then(|l| l.data.refs.get(index)) else {
            return Task::none();
        };
        let source = full_ref(r);
        self.open_bar(source, None)
    }

    /// Opens the bar on `source` (empty: to choose) and `target` (`None`:
    /// the default one, when there is a source).
    fn open_bar(&mut self, source: String, target: Option<String>) -> Task<Message> {
        let has_target = target.is_some();
        self.merge_bar = Some(MergeBar {
            source,
            target,
            preview: None,
            generation: 0,
            slow: false,
            no_ff: false,
            no_ff_set: false,
            running: None,
            pending: None,
            orphans: self.detached_orphans(),
        });
        // The highlight follows the source (none while it is to choose).
        self.follow_source();
        if has_target {
            self.start_preview()
        } else {
            self.choose_target()
        }
    }

    /// "Merge…" of the top bar (Ctrl+Shift+M): opens the bar, or closes it.
    pub(super) fn toggle_merge_bar(&mut self) -> Task<Message> {
        if self.merge_bar_blocked().is_some() || self.loaded().is_none() {
            return Task::none();
        }
        if self.merge_bar_covered() {
            // Hidden under another screen: back to it.
            return self.back_to_graph();
        }
        if self.merge_bar.is_some() {
            self.merge_bar = None;
            return Task::none();
        }
        let back = self.back_to_graph();
        let (source, target) = self.merge_opening();
        Task::batch([back, self.open_bar(source, target)])
    }

    /// Another screen covers the graph (and the bar).
    fn merge_bar_covered(&self) -> bool {
        self.changes_open || self.pr_open || self.settings_open || self.projects_open
    }

    /// Closes the screens over the graph; the list, rebuilt, goes back where
    /// it was (as "Close settings" / "Close projects" do).
    fn back_to_graph(&mut self) -> Task<Message> {
        let rebuilt = self.settings_open || self.projects_open;
        self.changes_open = false;
        self.pr_open = false;
        self.settings_open = false;
        self.projects_open = false;
        self.projects_error = None;
        if rebuilt {
            iced::widget::operation::scroll_to(
                iced::widget::Id::new(super::LIST_ID),
                iced::widget::scrollable::AbsoluteOffset {
                    x: None,
                    y: Some(self.scroll_y),
                },
            )
        } else {
            Task::none()
        }
    }

    /// Source and target the top bar's "Merge…" would open with.
    pub(crate) fn merge_opening(&self) -> (String, Option<String>) {
        let highlighted = self.highlight.as_ref().and_then(|h| {
            self.loaded()
                .and_then(|l| l.data.refs.get(h.ref_index))
                .map(|r| (full_ref(r), r.kind))
        });
        let head = self.head_branch();
        opening_choice(
            highlighted.as_ref().map(|(f, k)| (f.as_str(), *k)),
            head.as_deref(),
        )
    }

    /// Why "Merge…" (top bar or highlight bar) cannot be used now.
    pub(crate) fn merge_bar_blocked(&self) -> Option<String> {
        if let Some(b) = &self.merge_bar {
            // Open: it closes, unless its merge runs in sight.
            return (b.running.is_some() && !self.merge_bar_covered()).then(|| {
                i18n::tr(
                    "Wait for the merge to finish",
                    "Attendez la fin de la fusion",
                )
                .to_string()
            });
        }
        if self.merge.is_some() {
            return Some(busy_reason("merge"));
        }
        if self.branch_busy || self.remote_busy.is_some() || self.switching {
            return Some(op_running());
        }
        None
    }

    /// Default target: the checked-out branch unless it is the source, else
    /// the default branch (read in the background).
    fn choose_target(&mut self) -> Task<Message> {
        let head = self.head_branch();
        let Some(bar) = self.merge_bar.as_mut() else {
            return Task::none();
        };
        if let Some(h) = head.filter(|h| bar.source != format!("refs/heads/{h}")) {
            bar.target = Some(h);
            return self.start_preview();
        }
        bar.generation += 1;
        bar.preview = None;
        let g = bar.generation;
        let path = self.path.clone();
        Task::perform(background(move || repo::default_branch(&path)), move |r| {
            Message::MergeBar(MergeBarMsg::DefaultTarget(g, r.flatten()))
        })
    }

    fn set_merge_source(&mut self, full: String) -> Task<Message> {
        let Some(bar) = self.merge_bar.as_mut().filter(|b| b.running.is_none()) else {
            return Task::none();
        };
        if bar.source == full {
            return Task::none();
        }
        bar.source = full;
        let clash = bar
            .target
            .as_ref()
            .is_some_and(|t| bar.source == format!("refs/heads/{t}"));
        if clash {
            bar.target = None;
        }
        self.follow_source();
        if self.merge_bar.as_ref().is_some_and(|b| b.target.is_none()) {
            self.choose_target()
        } else {
            self.start_preview()
        }
    }

    /// The highlight follows the source (none for a tag).
    fn follow_source(&mut self) {
        let Some(full) = self.merge_bar.as_ref().map(|b| b.source.clone()) else {
            return;
        };
        self.highlight = self.ref_index_of(&full).and_then(|i| self.highlight_of(i));
    }

    /// Click on a sidebar row while the bar is open: the source changes;
    /// the source's own row closes the bar (and its highlight).
    pub(super) fn merge_bar_ref_clicked(&mut self, i: usize) -> Task<Message> {
        let Some(full) = self.loaded().and_then(|l| l.data.refs.get(i)).map(full_ref) else {
            return Task::none();
        };
        let running = self.merge_bar.as_ref().is_some_and(|b| b.running.is_some());
        if running {
            return Task::none();
        }
        if self.merge_bar.as_ref().is_some_and(|b| b.source == full) {
            self.merge_bar = None;
            self.highlight = None;
            return Task::none();
        }
        let click = self.click_ref(i);
        Task::batch([click, self.set_merge_source(full)])
    }

    /// Runs the preview again (new generation): a late result of the
    /// previous pair is dropped.
    fn start_preview(&mut self) -> Task<Message> {
        let Some(bar) = self.merge_bar.as_mut().filter(|b| b.running.is_none()) else {
            return Task::none();
        };
        bar.generation += 1;
        bar.preview = None;
        bar.slow = false;
        let g = bar.generation;
        let Some(target) = bar.target.clone().filter(|_| !bar.source.is_empty()) else {
            return Task::none();
        };
        let source = bar.source.clone();
        let path = self.path.clone();
        let preview = Task::perform(
            background(move || {
                repo::merge_preview(&path, &source, &target).map_err(|e| e.to_string())
            }),
            move |r| {
                Message::MergeBar(MergeBarMsg::Previewed(
                    g,
                    r.unwrap_or_else(|| Err(i18n::tr("interrupted", "interrompu").to_string())),
                ))
            },
        );
        let slow = Task::perform(
            background(|| std::thread::sleep(Duration::from_millis(300))),
            move |_| Message::MergeBar(MergeBarMsg::Slow(g)),
        );
        Task::batch([preview, slow])
    }

    /// The graph was read again: highlight and preview follow.
    pub(super) fn merge_bar_reloaded(&mut self) -> Task<Message> {
        let Some(bar) = self.merge_bar.as_ref() else {
            return Task::none();
        };
        if bar.running.is_some() {
            return Task::none();
        }
        let source = bar.source.clone();
        let target = bar.target.clone();
        if !source.is_empty() && self.ref_index_of(&source).is_none() {
            self.merge_bar = None;
            return Task::none();
        }
        let orphans = self.detached_orphans();
        if let Some(b) = self.merge_bar.as_mut() {
            b.orphans = orphans;
        }
        let target_gone =
            target.is_some_and(|t| self.ref_index_of(&format!("refs/heads/{t}")).is_none());
        self.follow_source();
        if target_gone {
            if let Some(b) = self.merge_bar.as_mut() {
                b.target = None;
            }
            return self.choose_target();
        }
        self.start_preview()
    }

    /// Back to the window: the repository may have changed outside.
    pub(super) fn merge_bar_refresh(&mut self) -> Task<Message> {
        if self.merge_bar.as_ref().is_some_and(|b| b.target.is_some()) {
            self.start_preview()
        } else {
            Task::none()
        }
    }

    /// What the bar shows, from the state only.
    #[allow(clippy::too_many_lines)] // One state after the other, as in the spec.
    /// What the bar shows (`bar_view` on the state; no I/O, no graph walk).
    pub(crate) fn merge_bar_view(&self) -> Option<BarView> {
        let bar = self.merge_bar.as_ref()?;
        Some(Self::bar_view(&Ctx {
            bar,
            merge_in_progress: self.merge.is_some(),
            head: self.head_branch(),
            other_worktree: bar
                .target
                .as_deref()
                .and_then(|t| self.other_worktree_of(t)),
            busy: self.branch_busy || self.remote_busy.is_some() || self.switching,
            confirm_open: self.branch_confirm.is_some(),
            changed_files: self.change_count.map_or(0, |c| c.tracked),
        }))
    }

    pub(crate) fn bar_view(c: &Ctx<'_>) -> BarView {
        let bar = c.bar;
        let fr = i18n::is_fr();
        let s = cut(short_ref(&bar.source));
        let cur = c.head.clone();
        let cur_label = cur.as_deref().map_or_else(
            || i18n::tr("a detached HEAD", "une HEAD détachée").to_string(),
            cut,
        );
        let mut v = BarView {
            button: i18n::tr("Merge", "Fusionner").to_string(),
            ..BarView::default()
        };
        let blocked = |v: &mut BarView, phrase: String| {
            v.badge = Some((Badge::Red, i18n::tr("BLOCKED", "BLOQUÉ").to_string()));
            v.hint = Some(phrase.clone());
            v.phrase = phrase;
        };
        if c.merge_in_progress && bar.running.is_none() {
            v.badge = Some((
                Badge::Yellow,
                i18n::tr("MERGE IN PROGRESS", "FUSION EN COURS").to_string(),
            ));
            v.phrase = i18n::tr(
                "A merge is already in progress: finish or abort it first.",
                "Une fusion est déjà en cours\u{a0}: terminez-la ou annulez-la d'abord.",
            )
            .to_string();
            v.hint = Some(busy_reason("merge"));
            v.link = Some((
                i18n::tr("Resolve conflicts", "Résoudre les conflits").to_string(),
                Message::OpenConflicts,
            ));
            return v;
        }
        let (orphans, hash) = bar.orphans.clone();
        let orphans_block = |v: &mut BarView| {
            let hash = hash.clone().unwrap_or_default();
            let n = commits(orphans);
            blocked(
                v,
                if fr {
                    format!("HEAD détachée\u{a0}: {n} ({hash}) ne sont sur aucune branche.")
                } else {
                    format!("Detached HEAD: {n} ({hash}) are on no branch.")
                },
            );
            v.details = vec![(
                i18n::tr(
                    "Switch to a branch first (Switch button).",
                    "Basculez d'abord sur une branche (bouton Basculer).",
                )
                .to_string(),
                false,
            )];
        };
        if bar.source.is_empty() {
            // Opened from the top bar with nothing highlighted.
            v.hint = Some(no_source().to_string());
            v.phrase = match (bar.target.as_deref(), fr) {
                (Some(t), true) => format!("Choisissez la branche à fusionner dans {}.", cut(t)),
                (Some(t), false) => format!("Choose the branch to merge into {}.", cut(t)),
                (None, _) => i18n::tr(
                    "Choose the branch to merge.",
                    "Choisissez la branche à fusionner.",
                )
                .to_string(),
            };
            v.details = vec![(
                i18n::tr(
                    "Source: pick it in the menu or click a branch on the left (local, remote \
                     or tag).",
                    "Source\u{a0}: choisissez-la dans le menu ou cliquez sur une branche à gauche \
                     (locale, distante ou tag).",
                )
                .to_string(),
                false,
            )];
            return v;
        }
        let Some(target) = bar.target.as_deref() else {
            if orphans > 0 {
                orphans_block(&mut v);
            } else {
                v.badge = Some((
                    Badge::Neutral,
                    i18n::tr("TARGET?", "CIBLE\u{a0}?").to_string(),
                ));
                v.phrase = i18n::tr(
                    "Choose the branch that receives the merge.",
                    "Choisissez la branche qui reçoit la fusion.",
                )
                .to_string();
                v.hint = Some(v.phrase.clone());
            }
            return v;
        };
        let t = cut(target);
        if let Some(path) = c.other_worktree.clone() {
            blocked(
                &mut v,
                if fr {
                    format!("{t} est extraite dans un autre worktree.")
                } else {
                    format!("{t} is checked out in another worktree.")
                },
            );
            v.hint = Some(worktree_reason(target, &path));
            v.details = vec![(path.display().to_string(), true)];
            v.link = Some((
                i18n::tr("Open this worktree", "Ouvrir ce worktree").to_string(),
                Message::OpenProject(path),
            ));
            return v;
        }
        let current = cur.as_deref() == Some(target);
        let preview = bar.preview.as_ref().filter(|p| {
            p.as_ref().is_err()
                || p.as_ref()
                    .is_ok_and(|p| p.source == bar.source && p.target == target)
        });
        match preview {
            None => {
                if bar.slow {
                    v.badge = Some((Badge::Neutral, "…".to_string()));
                    v.phrase =
                        i18n::tr("Analysing the merge…", "Analyse de la fusion…").to_string();
                }
                v.hint = Some(
                    i18n::tr(
                        "Wait for the analysis to finish",
                        "Attendez la fin de l'analyse",
                    )
                    .to_string(),
                );
            }
            Some(Err(reason)) => {
                v.badge = Some((
                    Badge::Neutral,
                    i18n::tr("NO PREVIEW", "SANS APERÇU").to_string(),
                ));
                v.phrase = if fr {
                    format!("Aperçu indisponible ({reason}).")
                } else {
                    format!("Preview unavailable ({reason}).")
                };
                if !current {
                    // Never a blind switch.
                    v.button = i18n::tr("Switch and merge", "Basculer et fusionner").to_string();
                    let line = if fr {
                        format!(
                            "Basculez d'abord sur {t} (bouton Basculer) pour fusionner sans aperçu."
                        )
                    } else {
                        format!("Switch to {t} first (Switch button) to merge without a preview.")
                    };
                    v.hint = Some(line.clone());
                    v.details = vec![(line, false)];
                } else if c.changed_files > 0 {
                    // Aborting a blind merge could lose them.
                    v.hint = Some(
                        i18n::tr(
                            "Uncommitted changes: without a preview, aborting the merge could \
                             lose them. Commit them first.",
                            "Modifications non commitées\u{a0}: sans aperçu, annuler la fusion \
                             pourrait les perdre. Commitez-les d'abord.",
                        )
                        .to_string(),
                    );
                    v.details = vec![(
                        format!(
                            "{} · {}",
                            modified_files(c.changed_files),
                            i18n::tr("commit them first.", "commitez-les d'abord.")
                        ),
                        false,
                    )];
                    v.link = Some((
                        i18n::tr("View changes", "Voir les modifications").to_string(),
                        Message::OpenChanges,
                    ));
                } else {
                    v.details = vec![(
                        i18n::tr(
                            "The merge is still possible; git will report conflicts.",
                            "La fusion reste possible\u{a0}; git signalera les conflits.",
                        )
                        .to_string(),
                        false,
                    )];
                    v.go = Some(Action::Merge(MergeMode::Default));
                }
            }
            Some(Ok(p)) => Self::preview_view(&mut v, bar, p, &s, &t, p.target_is_head, &cur_label),
        }
        if orphans > 0 && matches!(v.go, Some(Action::SwitchThenMerge(_))) {
            let button = v.button.clone();
            v = BarView {
                button,
                ..BarView::default()
            };
            orphans_block(&mut v);
        }
        if let Some(r) = bar.running {
            v.go = None;
            v.hint = None;
            v.button = match r {
                Running::Switching => i18n::tr("Switching…", "Bascule…"),
                Running::Merging => i18n::tr("Merging…", "Fusion…"),
            }
            .to_string();
        } else if v.go.is_some() {
            let reason = if c.busy {
                Some(op_running())
            } else if c.confirm_open {
                Some(
                    i18n::tr(
                        "A confirmation is already open",
                        "Une confirmation est déjà ouverte",
                    )
                    .to_string(),
                )
            } else {
                None
            };
            if let Some(reason) = reason {
                v.go = None;
                v.hint = Some(reason.clone());
                v.details = vec![(reason, false)];
                v.details_tip = None;
                v.link = None;
            }
        }
        v
    }

    #[allow(clippy::too_many_arguments)] // Names already cut, passed along.
    #[allow(clippy::too_many_lines)] // The states of a ready preview.
    fn preview_view(
        v: &mut BarView,
        bar: &MergeBar,
        p: &MergePreview,
        s: &str,
        t: &str,
        current: bool,
        cur_label: &str,
    ) {
        let fr = i18n::is_fr();
        if p.kind == MergeKind::UpToDate {
            v.badge = Some((Badge::Neutral, i18n::tr("UP TO DATE", "À JOUR").to_string()));
            v.phrase = if fr {
                format!("{t} contient déjà {s}\u{a0}: rien à fusionner.")
            } else {
                format!("{t} already contains {s}: nothing to merge.")
            };
            v.hint = Some(if fr {
                format!("Rien à fusionner\u{a0}: {t} contient déjà {s}")
            } else {
                format!("Nothing to merge: {t} already contains {s}")
            });
            if p.reverse > 0 {
                let n = commits(p.reverse);
                // ⇄ is then the only useful action: drawn as the main one.
                v.swap_primary = bar.can_swap();
                v.details = vec![(
                    match (fr, v.swap_primary) {
                        (true, true) => format!(
                            "L'inverse apporte {n} à {s}\u{a0}: cliquez sur ⇄ pour inverser."
                        ),
                        (true, false) => format!("L'inverse apporte {n} à {s}."),
                        (false, true) => format!("The reverse brings {n} to {s}: click ⇄ to swap."),
                        (false, false) => format!("The reverse brings {n} to {s}."),
                    },
                    false,
                )];
            }
            return;
        }
        let ff = p.kind == MergeKind::FastForward && !bar.no_ff;
        if p.kind == MergeKind::FastForward {
            v.no_ff = Some(bar.no_ff);
        }
        let mode = if ff {
            MergeMode::FastForwardOnly
        } else {
            MergeMode::MergeCommit
        };
        let conflicts = !p.conflicts.is_empty();
        let n_conf = p.conflicts.len();
        // Label and sentence.
        if ff {
            v.badge = Some((
                Badge::Green,
                i18n::tr("FAST-FORWARD", "AVANCE RAPIDE").to_string(),
            ));
            v.phrase = match (current, fr) {
                (true, true) => format!("{t} avance jusqu'à {s}, sans commit de fusion."),
                (true, false) => format!("{t} moves forward to {s}, without a merge commit."),
                (false, true) => format!("{t} avance jusqu'à {s}, sans bascule."),
                (false, false) => format!("{t} moves forward to {s}, without switching."),
            };
            v.button = i18n::tr("Fast-forward", "Avance rapide").to_string();
        } else if conflicts {
            v.badge = Some((Badge::Yellow, i18n::tr("CONFLICTS", "CONFLITS").to_string()));
            let files = files_in_conflict(n_conf);
            v.phrase = match (current, fr, n_conf > 1) {
                (true, true, true) => format!("{files} prévus\u{a0}: à résoudre avant de valider."),
                (true, true, false) => format!("{files} prévu\u{a0}: à résoudre avant de valider."),
                (false, true, true) => format!("{files} prévus, à résoudre ensuite."),
                (false, true, false) => format!("{files} prévu, à résoudre ensuite."),
                (true, false, _) => format!("{files} expected: to resolve before committing."),
                (false, false, _) => format!("{files} expected, to resolve afterwards."),
            };
            v.button = i18n::tr("Merge and resolve", "Fusionner et résoudre").to_string();
        } else {
            v.badge = Some((Badge::Green, i18n::tr("MERGE", "FUSION").to_string()));
            v.phrase = if fr {
                format!("Un commit de fusion sera créé sur {t}.")
            } else {
                format!("A merge commit will be created on {t}.")
            };
        }
        let paths = paths_line(&p.conflicts);
        if conflicts {
            v.details_tip = Some(p.conflicts.join("\n"));
        }
        let open_changes = || {
            (
                i18n::tr("View changes", "Voir les modifications").to_string(),
                Message::OpenChanges,
            )
        };
        if current {
            if !p.overlap.is_empty() {
                let phrase = i18n::tr(
                    "Uncommitted changes touch files of the merge.",
                    "Des modifications non commitées touchent des fichiers de la fusion.",
                )
                .to_string();
                v.badge = Some((Badge::Red, i18n::tr("BLOCKED", "BLOQUÉ").to_string()));
                v.hint = Some(format!(
                    "{phrase}\n{}",
                    i18n::tr(
                        "— commit or discard them first.",
                        "— commitez-les ou abandonnez-les d'abord.",
                    )
                ));
                v.phrase = phrase;
                v.details = vec![
                    (paths_line(&p.overlap), true),
                    (
                        i18n::tr(
                            " — commit or discard them first.",
                            " — commitez-les ou abandonnez-les d'abord.",
                        )
                        .to_string(),
                        false,
                    ),
                ];
                v.details_tip = Some(p.overlap.join("\n"));
                v.link = Some(open_changes());
                return;
            }
            if conflicts && !p.dirty.is_empty() {
                let phrase = i18n::tr(
                    "Uncommitted changes and expected conflicts.",
                    "Modifications non commitées et conflits prévus.",
                )
                .to_string();
                v.badge = Some((Badge::Red, i18n::tr("BLOCKED", "BLOQUÉ").to_string()));
                v.hint = Some(phrase.clone());
                v.phrase = phrase;
                v.details = vec![(
                    i18n::tr(
                        "Aborting the merge could lose them: commit them first.",
                        "Annuler la fusion pourrait les perdre\u{a0}: commitez-les d'abord.",
                    )
                    .to_string(),
                    false,
                )];
                v.details_tip = None;
                v.link = Some(open_changes());
                return;
            }
            v.go = Some(Action::Merge(mode));
            v.details = if ff {
                vec![(added(p.incoming), false)]
            } else if conflicts {
                vec![(paths, true)]
            } else {
                vec![
                    (
                        if fr {
                            format!(
                                "{} de {s} {} dans {t} · message\u{a0}: ",
                                commits(p.incoming),
                                if p.incoming > 1 { "entrent" } else { "entre" }
                            )
                        } else {
                            format!(
                                "{} of {s} {} {t} · message: ",
                                commits(p.incoming),
                                if p.incoming > 1 { "enter" } else { "enters" }
                            )
                        },
                        false,
                    ),
                    (git_message(&bar.source), true),
                ]
            };
            return;
        }
        if ff {
            v.go = Some(Action::MoveRef);
            v.details = vec![(
                if fr {
                    format!("{} · vous restez sur {cur_label}", added(p.incoming))
                } else {
                    format!("{} · you stay on {cur_label}", added(p.incoming))
                },
                false,
            )];
            return;
        }
        // A switch is needed: only from a clean working tree.
        v.button = i18n::tr("Switch and merge", "Basculer et fusionner").to_string();
        if !p.dirty.is_empty() {
            v.badge = Some((Badge::Red, i18n::tr("BLOCKED", "BLOQUÉ").to_string()));
            v.phrase = i18n::tr(
                "Uncommitted changes: cannot switch.",
                "Modifications non commitées\u{a0}: impossible de basculer.",
            )
            .to_string();
            v.hint = Some(if fr {
                format!(
                    "Modifications non commitées\u{a0}: basculer sur {t} demande un dépôt propre. \
                     Commitez-les d'abord."
                )
            } else {
                format!(
                    "Uncommitted changes: switching to {t} needs a clean working tree. \
                     Commit them first."
                )
            });
            v.details = vec![(
                if fr {
                    format!("{} · commitez-les d'abord.", modified_files(p.dirty.len()))
                } else {
                    format!("{} · commit them first.", modified_files(p.dirty.len()))
                },
                false,
            )];
            v.details_tip = Some(p.dirty.join("\n"));
            v.link = Some(open_changes());
            return;
        }
        v.go = Some(Action::SwitchThenMerge(mode));
        v.hint = Some(if fr {
            format!(
                "Basculer sur {t}, puis y fusionner {s}. «\u{a0}Revenir sur {cur_label}\u{a0}» \
                 sera proposé ensuite."
            )
        } else {
            format!(
                "Switch to {t}, then merge {s} into it. \u{201c}Back to {cur_label}\u{201d} \
                 is offered afterwards."
            )
        });
        v.details = if conflicts {
            vec![
                (
                    if fr {
                        format!("Bascule d'abord sur {t} (vous êtes sur {cur_label}) · ")
                    } else {
                        format!("Switches to {t} first (you are on {cur_label}) · ")
                    },
                    false,
                ),
                (paths, true),
            ]
        } else {
            vec![(
                if fr {
                    format!(
                        "{} {} dans {t} · bascule d'abord sur {t} (vous êtes sur {cur_label})",
                        commits(p.incoming),
                        if p.incoming > 1 { "entrent" } else { "entre" }
                    )
                } else {
                    format!(
                        "{} {} {t} · switches to {t} first (you are on {cur_label})",
                        commits(p.incoming),
                        if p.incoming > 1 { "enter" } else { "enters" }
                    )
                },
                false,
            )]
        };
    }

    fn run_merge(&mut self) -> Task<Message> {
        let Some(go) = self.merge_bar_view().and_then(|v| v.go) else {
            return Task::none();
        };
        let Some(bar) = self.merge_bar.as_ref() else {
            return Task::none();
        };
        let Some(target) = bar.target.clone() else {
            return Task::none();
        };
        let source = bar.source.clone();
        let preview = bar.preview.as_ref().and_then(|p| p.as_ref().ok()).cloned();
        let expected = preview.as_ref().map(|p| Expected {
            source: p.source_oid,
            target: p.target_oid,
        });
        match go {
            Action::MoveRef => {
                let Some(p) = preview else {
                    return Task::none();
                };
                self.merging(&source, &target);
                let path = self.path.clone();
                let asked = path.clone();
                let short = short_ref(&source).to_string();
                let names = (source.clone(), target.clone());
                Task::perform(
                    background(move || {
                        branch::fast_forward(&path, &target, &short, p.target_oid, p.source_oid)
                            .map(|commits| Outcome::Moved {
                                commits,
                                oid: p.source_oid,
                            })
                            .map_err(|e| e.to_string())
                    }),
                    move |r| {
                        Message::MergeBar(MergeBarMsg::Done(
                            asked.clone(),
                            None,
                            names.0.clone(),
                            names.1.clone(),
                            r.unwrap_or_else(|| Err(interrupted())),
                        ))
                    },
                )
            }
            Action::Merge(mode) => {
                self.leave_amend();
                self.merging(&source, &target);
                self.start_task(source, target, mode, expected, None)
            }
            Action::SwitchThenMerge(mode) => {
                if let Some(bar) = self.merge_bar.as_mut() {
                    bar.pending = Some(Pending { mode, expected });
                    bar.running = Some(Running::Switching);
                }
                self.run_switch(SwitchTarget::Local { name: target }, true)
            }
        }
    }

    /// The merge itself runs: busy, held notice.
    fn merging(&mut self, source: &str, target: &str) {
        self.branch_busy = true;
        if let Some(bar) = self.merge_bar.as_mut() {
            bar.running = Some(Running::Merging);
        }
        let s = short_ref(source);
        self.hold_notice(if i18n::is_fr() {
            format!("Fusion de {s} dans {target}…")
        } else {
            format!("Merging {s} into {target}…")
        });
    }

    fn start_task(
        &self,
        source: String,
        target: String,
        mode: MergeMode,
        expected: Option<Expected>,
        prev: Option<String>,
    ) -> Task<Message> {
        let path = self.path.clone();
        let asked = path.clone();
        let names = (source.clone(), target.clone());
        Task::perform(
            background(move || {
                // The rules on local changes, checked again right before git.
                recheck_changes(&path, &source, &target, mode)?;
                merge::start(&path, &source, &target, mode, expected)
                    .map(Outcome::Started)
                    .map_err(|e| e.to_string())
            }),
            move |r| {
                Message::MergeBar(MergeBarMsg::Done(
                    asked.clone(),
                    prev.clone(),
                    names.0.clone(),
                    names.1.clone(),
                    r.unwrap_or_else(|| Err(interrupted())),
                ))
            },
        )
    }

    /// The switch of "Switch and merge" ended: the merge starts, or the bar
    /// stays open with the switch's refusal.
    pub(super) fn switched_for_merge(
        &mut self,
        asked: &Path,
        name: &str,
        prev: Option<String>,
        result: Result<Switched, SwitchError>,
    ) -> Task<Message> {
        if asked != self.path {
            return Task::none();
        }
        let pending = self.merge_bar.as_mut().and_then(|b| {
            b.running = None;
            b.pending.take()
        });
        let Some(pending) = pending.filter(|_| result.is_ok()) else {
            let notice = self.branch_switched(asked, name, prev, result);
            return Task::batch([notice, self.start_preview()]);
        };
        self.switching = false;
        self.switch_name = None;
        self.branch_confirm = None;
        self.leave_amend();
        let Some(source) = self.merge_bar.as_ref().map(|b| b.source.clone()) else {
            self.branch_busy = false;
            return Task::none();
        };
        self.merging(&source, name);
        self.start_task(
            source,
            name.to_string(),
            pending.mode,
            pending.expected,
            prev,
        )
    }

    fn merge_done(
        &mut self,
        asked: &Path,
        prev: Option<String>,
        source: &str,
        target: &str,
        result: Result<Outcome, String>,
    ) -> Task<Message> {
        if asked != self.path {
            return Task::none();
        }
        self.branch_busy = false;
        // The bar may have gone meanwhile: the names come with the result.
        if let Some(bar) = self.merge_bar.as_mut() {
            bar.running = None;
        }
        let tag = source.starts_with("refs/tags/");
        let s = short_ref(source).to_string();
        let t = target.to_string();
        let fr = i18n::is_fr();
        let switched = prev.clone().filter(|p| *p != t);
        let now_on = || {
            if fr {
                format!("Vous êtes maintenant sur {t}")
            } else {
                format!("You are now on {t}")
            }
        };
        let moved = |n: usize| {
            if fr {
                format!("{t} a avancé jusqu'à {s} ({})", commits(n))
            } else {
                format!("{t} moved forward to {s} ({})", commits(n))
            }
        };
        match result {
            Ok(outcome) => {
                self.merge_bar = None;
                self.highlight = None;
                self.notice_action = switched.clone().map(NoticeAction::SwitchBack);
                let mut lines = Vec::new();
                match outcome {
                    Outcome::Moved { commits, oid } => {
                        lines.push(moved(commits));
                        let cur = self.head_branch().unwrap_or_else(|| "HEAD".to_string());
                        lines.push(if fr {
                            format!("Vous restez sur {cur}")
                        } else {
                            format!("You stay on {cur}")
                        });
                        self.select_on_load = Some(oid);
                    }
                    Outcome::Started(Started::FastForward { commits, oid }) => {
                        lines.push(moved(commits));
                        if switched.is_some() {
                            lines.push(now_on());
                        }
                        self.select_on_load = Some(oid);
                    }
                    Outcome::Started(Started::Merged(oid)) => {
                        let short: String = oid.to_string().chars().take(7).collect();
                        lines.push(if fr {
                            let e = if tag { "" } else { "e" };
                            format!("{s} fusionné{e} dans {t} ({short})")
                        } else {
                            format!("{s} merged into {t} ({short})")
                        });
                        if switched.is_some() {
                            lines.push(now_on());
                        }
                        self.select_on_load = Some(oid);
                    }
                    Outcome::Started(Started::Stopped(text)) => {
                        // A merge in progress, nothing to resolve: the
                        // conflicts screen commits or aborts it.
                        lines.push(
                            i18n::tr(
                                "Merge not committed: git stopped before the commit. Commit or abort it.",
                                "Fusion non validée\u{a0}: git s'est arrêté avant le commit. \
                                 Validez-la ou annulez-la.",
                            )
                            .to_string(),
                        );
                        if !text.is_empty() {
                            lines.push(text);
                        }
                        // The hook's output, to fix it.
                        self.notice_action = Some(NoticeAction::CopyMessage);
                        self.merge_return = switched;
                        self.conflicts_on_load = true;
                        self.select_head_on_load = true;
                        self.remote_notice = Some((false, lines.join("\n")));
                        self.notice_id += 1;
                        return self.reload();
                    }
                    Outcome::Started(Started::Conflicts(paths)) => {
                        let files = files_in_conflict(paths.len());
                        lines.push(if fr {
                            format!("Fusion démarrée\u{a0}: {files} à résoudre")
                        } else {
                            format!("Merge started: {files} to resolve")
                        });
                        // "Back to" once the merge is committed or aborted.
                        self.notice_action = None;
                        self.merge_return = switched;
                        self.conflicts_on_load = true;
                        self.select_head_on_load = true;
                    }
                }
                self.remote_notice = Some((true, lines.join("\n")));
                let expire = self.arm_notice();
                Task::batch([self.reload(), expire])
            }
            Err(text) => {
                let head = if let Some(p) = &switched {
                    self.notice_action = Some(NoticeAction::SwitchBack(p.clone()));
                    if fr {
                        format!("Basculé sur {t}, fusion non démarrée")
                    } else {
                        format!("Switched to {t}, merge not started")
                    }
                } else {
                    self.notice_action = Some(NoticeAction::CopyMessage);
                    i18n::tr(
                        "Merge not started: nothing was changed",
                        "Fusion non démarrée\u{a0}: rien n'a été modifié",
                    )
                    .to_string()
                };
                self.remote_notice = Some((false, format!("{head}\n{text}")));
                self.notice_id += 1;
                // The graph (and the preview, on load) follow.
                self.reload()
            }
        }
    }

    /// A merge stopped on conflicts was committed or aborted: "Back to x"
    /// if it followed a switch.
    pub(super) fn merge_ended(&mut self) -> Task<Message> {
        let Some(prev) = self.merge_return.take() else {
            return Task::none();
        };
        let head = if self.merge_ending_commit {
            i18n::tr("Merge committed", "Fusion validée")
        } else {
            i18n::tr("Merge aborted", "Fusion annulée")
        };
        self.remote_notice = Some((true, head.to_string()));
        self.notice_action = Some(NoticeAction::SwitchBack(prev));
        self.arm_notice()
    }
}

/// Refusal of a "Switch and merge" whose working tree is no longer clean.
pub(super) fn dirty_switch(target: &str) -> String {
    if i18n::is_fr() {
        format!(
            "Modifications non commitées\u{a0}: basculer sur {target} demande un dépôt propre. \
             Commitez-les d'abord."
        )
    } else {
        format!(
            "Uncommitted changes: switching to {target} needs a clean working tree. \
             Commit them first."
        )
    }
}

/// The rules on local changes, read again right before the merge (they may
/// have changed since the preview): never a merge mixed with changes it
/// touches, nor conflicts with changes an abort would lose; without a
/// preview, a clean working tree only.
fn recheck_changes(path: &Path, source: &str, target: &str, mode: MergeMode) -> Result<(), String> {
    if mode == MergeMode::Default {
        let dirty = repo::tracked_changes_at(path).map_err(|e| e.to_string())?;
        if !dirty.is_empty() {
            return Err(i18n::tr(
                "Uncommitted changes: without a preview, aborting the merge could lose them. \
                 Commit them first.",
                "Modifications non commitées\u{a0}: sans aperçu, annuler la fusion pourrait \
                 les perdre. Commitez-les d'abord.",
            )
            .to_string());
        }
        return Ok(());
    }
    let p = repo::merge_preview(path, source, target).map_err(|e| e.to_string())?;
    if !p.overlap.is_empty() {
        return Err(format!(
            "{}\n{}",
            i18n::tr(
                "Uncommitted changes touch files of the merge: commit or discard them first.",
                "Des modifications non commitées touchent des fichiers de la fusion\u{a0}: \
                 commitez-les ou abandonnez-les d'abord.",
            ),
            paths_line(&p.overlap)
        ));
    }
    if !p.conflicts.is_empty() && !p.dirty.is_empty() {
        return Err(i18n::tr(
            "Uncommitted changes and expected conflicts: aborting the merge could lose them. \
             Commit them first.",
            "Modifications non commitées et conflits prévus\u{a0}: annuler la fusion pourrait \
             les perdre. Commitez-les d'abord.",
        )
        .to_string());
    }
    Ok(())
}

/// git's message for that source (`fmt-merge-msg`'s first words).
fn git_message(full: &str) -> String {
    let name = short_ref(full);
    if full.starts_with("refs/remotes/") {
        format!("Merge remote-tracking branch '{name}'")
    } else if full.starts_with("refs/tags/") {
        format!("Merge tag '{name}'")
    } else {
        format!("Merge branch '{name}'")
    }
}

fn added(n: usize) -> String {
    plural(
        n,
        "commit added",
        "commits added",
        "commit ajouté",
        "commits ajoutés",
    )
}

fn interrupted() -> String {
    i18n::tr("operation interrupted", "opération interrompue").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bar(target: &str, preview: Option<Result<MergePreview, String>>) -> MergeBar {
        MergeBar {
            source: "refs/heads/feat".to_string(),
            target: Some(target.to_string()),
            preview,
            generation: 1,
            slow: false,
            no_ff: false,
            no_ff_set: false,
            running: None,
            pending: None,
            orphans: (0, None),
        }
    }

    fn pv(
        kind: MergeKind,
        head: bool,
        conflicts: &[&str],
        dirty: &[&str],
        overlap: &[&str],
    ) -> MergePreview {
        let v = |l: &[&str]| l.iter().map(ToString::to_string).collect();
        MergePreview {
            source: "refs/heads/feat".to_string(),
            target: "main".to_string(),
            source_oid: Oid::ZERO_SHA1,
            target_oid: Oid::ZERO_SHA1,
            kind,
            incoming: 1,
            reverse: 1,
            conflicts: v(conflicts),
            target_is_head: head,
            dirty: v(dirty),
            overlap: v(overlap),
            no_ff: false,
        }
    }

    fn ctx<'a>(bar: &'a MergeBar, head: &str) -> Ctx<'a> {
        Ctx {
            bar,
            merge_in_progress: false,
            head: Some(head.to_string()),
            other_worktree: None,
            busy: false,
            confirm_open: false,
            changed_files: 0,
        }
    }

    fn go(b: &MergeBar, head: &str) -> Option<Action> {
        App::bar_view(&ctx(b, head)).go
    }

    fn red(b: &MergeBar, head: &str) -> bool {
        App::bar_view(&ctx(b, head))
            .badge
            .is_some_and(|(k, _)| k == Badge::Red)
    }

    #[test]
    fn local_changes_block() {
        use MergeKind::Merge;
        // 8a: changes on a file of the merge.
        let b = bar("main", Some(Ok(pv(Merge, true, &[], &["f"], &["f"]))));
        assert_eq!(go(&b, "main"), None);
        assert!(red(&b, "main"));
        // Unrelated changes, no conflict: allowed.
        let b = bar("main", Some(Ok(pv(Merge, true, &[], &["f"], &[]))));
        assert_eq!(go(&b, "main"), Some(Action::Merge(MergeMode::MergeCommit)));
        // 8b: conflicts expected and changes.
        let b = bar("main", Some(Ok(pv(Merge, true, &["g"], &["f"], &[]))));
        assert_eq!(go(&b, "main"), None);
        assert!(red(&b, "main"));
        // 8c: a switch is needed and the tree is not clean.
        let b = bar("main", Some(Ok(pv(Merge, false, &[], &["f"], &[]))));
        assert_eq!(go(&b, "feat"), None);
        assert!(red(&b, "feat"));
        let b = bar("main", Some(Ok(pv(Merge, false, &[], &[], &[]))));
        assert_eq!(
            go(&b, "feat"),
            Some(Action::SwitchThenMerge(MergeMode::MergeCommit))
        );
    }

    #[test]
    fn fast_forward_moves_the_ref_or_merges() {
        use MergeKind::FastForward;
        let b = bar("main", Some(Ok(pv(FastForward, true, &[], &[], &[]))));
        assert_eq!(
            go(&b, "main"),
            Some(Action::Merge(MergeMode::FastForwardOnly))
        );
        // Not checked out: the ref moves, local changes do not matter.
        let mut b = bar("main", Some(Ok(pv(FastForward, false, &[], &["f"], &[]))));
        assert_eq!(go(&b, "feat"), Some(Action::MoveRef));
        // --no-ff: a merge commit, hence a switch (blocked: changes).
        b.no_ff = true;
        assert_eq!(go(&b, "feat"), None);
        let mut b = bar("main", Some(Ok(pv(FastForward, false, &[], &[], &[]))));
        b.no_ff = true;
        assert_eq!(
            go(&b, "feat"),
            Some(Action::SwitchThenMerge(MergeMode::MergeCommit))
        );
    }

    #[test]
    fn no_preview_never_switches_blind() {
        let b = bar("main", Some(Err("x".to_string())));
        assert_eq!(go(&b, "feat"), None);
        assert_eq!(go(&b, "main"), Some(Action::Merge(MergeMode::Default)));
        let mut c = ctx(&b, "main");
        c.changed_files = 2;
        assert_eq!(App::bar_view(&c).go, None);
        // Still analysing: nothing.
        let b = bar("main", None);
        assert_eq!(go(&b, "main"), None);
    }

    #[test]
    fn nothing_starts_while_busy() {
        let b = bar("main", Some(Ok(pv(MergeKind::Merge, true, &[], &[], &[]))));
        let mut c = ctx(&b, "main");
        c.busy = true;
        assert_eq!(App::bar_view(&c).go, None);
        let mut c = ctx(&b, "main");
        c.confirm_open = true;
        assert_eq!(App::bar_view(&c).go, None);
        let mut c = ctx(&b, "main");
        c.merge_in_progress = true;
        assert_eq!(App::bar_view(&c).go, None);
        let mut b2 = bar("main", Some(Ok(pv(MergeKind::Merge, true, &[], &[], &[]))));
        b2.running = Some(Running::Merging);
        assert_eq!(go(&b2, "main"), None);
    }

    #[test]
    fn top_bar_opening() {
        let local = Some(("refs/heads/feat", RefKind::Local));
        // Another branch highlighted: it is the source, target by default.
        assert_eq!(
            opening_choice(local, Some("main")),
            ("refs/heads/feat".to_string(), None)
        );
        let remote = Some(("refs/remotes/origin/x", RefKind::Remote));
        assert_eq!(
            opening_choice(remote, Some("main")).0,
            "refs/remotes/origin/x"
        );
        // The current branch, a tag or nothing: source to choose, target
        // the current branch (none when detached).
        let current = Some(("refs/heads/main", RefKind::Local));
        assert_eq!(
            opening_choice(current, Some("main")),
            (String::new(), Some("main".to_string()))
        );
        let tag = Some(("refs/tags/v1", RefKind::Tag));
        assert_eq!(opening_choice(tag, Some("main")).0, "");
        assert_eq!(
            opening_choice(None, Some("main")),
            (String::new(), Some("main".to_string()))
        );
        assert_eq!(opening_choice(None, None), (String::new(), None));
        // Detached HEAD with a branch highlighted: that branch.
        assert_eq!(opening_choice(local, None).0, "refs/heads/feat");
    }

    #[test]
    fn no_source_blocks_without_badge() {
        let mut b = bar("main", None);
        b.source = String::new();
        let v = App::bar_view(&ctx(&b, "main"));
        assert_eq!(v.go, None);
        assert!(v.badge.is_none());
        assert!(v.hint.is_some());
        assert!(!b.can_swap());
    }

    #[test]
    fn up_to_date_with_commits_the_other_way_highlights_swap() {
        let b = bar(
            "main",
            Some(Ok(pv(MergeKind::UpToDate, true, &[], &[], &[]))),
        );
        let v = App::bar_view(&ctx(&b, "main"));
        assert_eq!(v.go, None);
        assert!(v.swap_primary);
        assert!(v.link.is_none());
    }

    #[test]
    fn ref_names() {
        assert_eq!(short_ref("refs/heads/feat/x"), "feat/x");
        assert_eq!(short_ref("refs/remotes/origin/x"), "origin/x");
        assert_eq!(short_ref("refs/tags/v1"), "v1");
        assert_eq!(git_message("refs/heads/a"), "Merge branch 'a'");
        assert_eq!(
            git_message("refs/remotes/origin/a"),
            "Merge remote-tracking branch 'origin/a'"
        );
    }
}
