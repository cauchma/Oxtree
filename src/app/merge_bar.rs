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
pub const NAME_CHARS: usize = 24;

/// What the merge bar runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Running {
    Switching,
    Merging,
}

/// What the main button does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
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
pub struct MergeBar {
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
}

impl MergeBar {
    /// A switch started by "Switch and merge" is running.
    pub fn waits_for_switch(&self) -> bool {
        self.pending.is_some() && self.running == Some(Running::Switching)
    }

    /// The source is a local branch (it can receive the swapped merge).
    pub fn can_swap(&self) -> bool {
        self.source.starts_with("refs/heads/") && self.target.is_some() && self.running.is_none()
    }
}

/// An entry of the source or target menu.
#[derive(Debug, Clone, Eq)]
pub struct RefChoice {
    pub full: String,
    pub name: String,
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
        f.write_str(&ellipsize(&self.name, NAME_CHARS))?;
        if let Some(n) = &self.note {
            write!(f, " {n}")?;
        }
        Ok(())
    }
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
    Done(PathBuf, Option<String>, Result<Outcome, String>),
}

/// Colour of the state label.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Badge {
    Green,
    Yellow,
    Red,
    Neutral,
}

/// Everything the bar shows below its first line, computed from the state
/// (no I/O).
#[derive(Debug, Clone, Default)]
pub struct BarView {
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
}

/// "feat" from "refs/heads/feat", "origin/x" from "refs/remotes/origin/x".
pub fn short_ref(full: &str) -> &str {
    ["refs/heads/", "refs/remotes/", "refs/tags/"]
        .iter()
        .find_map(|p| full.strip_prefix(p))
        .unwrap_or(full)
}

pub fn full_ref(r: &RefInfo) -> String {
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
    pub fn merge_target_tip(&self) -> Option<usize> {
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
    pub fn merge_source_choices(&self) -> Vec<RefChoice> {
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
                    note: None,
                });
            }
        }
        out
    }

    /// Target menu: local branches, the source aside.
    pub fn merge_target_choices(&self) -> Vec<RefChoice> {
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
            MergeBarMsg::Done(asked, prev, result) => self.merge_done(&asked, prev, result),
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
        self.merge_bar = Some(MergeBar {
            source,
            target: None,
            preview: None,
            generation: 0,
            slow: false,
            no_ff: false,
            no_ff_set: false,
            running: None,
            pending: None,
        });
        self.choose_target()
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
        let Some(target) = bar.target.clone() else {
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
        if self.ref_index_of(&source).is_none() {
            self.merge_bar = None;
            return Task::none();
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
    pub fn merge_bar_view(&self) -> Option<BarView> {
        let bar = self.merge_bar.as_ref()?;
        let fr = i18n::is_fr();
        let s = cut(short_ref(&bar.source));
        let cur = self.head_branch();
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
        if self.merge.is_some() && bar.running.is_none() {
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
            return Some(v);
        }
        let (orphans, hash) = self.detached_orphans();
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
            return Some(v);
        };
        let t = cut(target);
        if let Some(path) = self.other_worktree_of(target) {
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
            return Some(v);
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
                v.details = vec![(
                    i18n::tr(
                        "The merge is still possible; git will report conflicts.",
                        "La fusion reste possible\u{a0}; git signalera les conflits.",
                    )
                    .to_string(),
                    false,
                )];
                if current {
                    v.go = Some(Action::Merge(MergeMode::Default));
                } else {
                    v.hint = Some(
                        i18n::tr(
                            "No preview: Oxtree does not switch branches blind",
                            "Sans aperçu, Oxtree ne bascule pas à l'aveugle",
                        )
                        .to_string(),
                    );
                }
            }
            Some(Ok(p)) => self.preview_view(&mut v, bar, p, &s, &t, current, &cur_label),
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
            let reason = if self.branch_busy || self.remote_busy.is_some() || self.switching {
                Some(op_running())
            } else if self.branch_confirm.is_some() {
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
        Some(v)
    }

    #[allow(clippy::too_many_arguments)] // Names already cut, passed along.
    #[allow(clippy::too_many_lines)] // The states of a ready preview.
    fn preview_view(
        &self,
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
            v.hint = Some(i18n::tr("Nothing to merge", "Rien à fusionner").to_string());
            if p.reverse > 0 {
                let n = commits(p.reverse);
                v.details = vec![(
                    if fr {
                        format!("L'inverse apporte {n}.")
                    } else {
                        format!("The other way round brings {n}.")
                    },
                    false,
                )];
                if bar.can_swap() {
                    v.link = Some((
                        i18n::tr("Swap", "Inverser").to_string(),
                        Message::MergeBar(MergeBarMsg::Swap),
                    ));
                }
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
                v.hint = Some(phrase.clone());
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
                                "{} de {s} entrent dans {t} · message\u{a0}: ",
                                commits(p.incoming)
                            )
                        } else {
                            format!("{} of {s} enter {t} · message: ", commits(p.incoming))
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
                        "{} entrent dans {t} · bascule d'abord sur {t} (vous êtes sur {cur_label})",
                        commits(p.incoming)
                    )
                } else {
                    format!(
                        "{} enter {t} · switches to {t} first (you are on {cur_label})",
                        commits(p.incoming)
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
                            r.unwrap_or_else(|| Err(interrupted())),
                        ))
                    },
                )
            }
            Action::Merge(mode) => {
                self.leave_amend();
                self.merging(&source, &target);
                self.start_task(source, mode, expected, None)
            }
            Action::SwitchThenMerge(mode) => {
                if let Some(bar) = self.merge_bar.as_mut() {
                    bar.pending = Some(Pending { mode, expected });
                    bar.running = Some(Running::Switching);
                }
                self.run_switch(SwitchTarget::Local { name: target })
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
        mode: MergeMode,
        expected: Option<Expected>,
        prev: Option<String>,
    ) -> Task<Message> {
        let path = self.path.clone();
        let asked = path.clone();
        Task::perform(
            background(move || {
                merge::start(&path, &source, mode, expected)
                    .map(Outcome::Started)
                    .map_err(|e| e.to_string())
            }),
            move |r| {
                Message::MergeBar(MergeBarMsg::Done(
                    asked.clone(),
                    prev.clone(),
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
        self.start_task(source, pending.mode, pending.expected, prev)
    }

    fn merge_done(
        &mut self,
        asked: &Path,
        prev: Option<String>,
        result: Result<Outcome, String>,
    ) -> Task<Message> {
        if asked != self.path {
            return Task::none();
        }
        self.branch_busy = false;
        let Some(bar) = self.merge_bar.as_mut() else {
            return self.reload();
        };
        bar.running = None;
        let s = short_ref(&bar.source).to_string();
        let t = bar.target.clone().unwrap_or_default();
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
                            format!("{s} fusionnée dans {t} ({short})")
                        } else {
                            format!("{s} merged into {t} ({short})")
                        });
                        if switched.is_some() {
                            lines.push(now_on());
                        }
                        self.select_on_load = Some(oid);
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
