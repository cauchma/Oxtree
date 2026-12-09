//! The branch popup, under the branch button of the top bar: the selector
//! (list mode, T-021, see `branch_list`) and the form that creates a branch
//! (T-020). One name check, `check_name`, serves both.

use std::path::PathBuf;

use git2::Oid;
use iced::Task;
use iced::widget::{Id, operation};

use super::{App, Message, NoticeAction, background};
use crate::branch::{self, NameProblem, SwitchError, SwitchTarget};
use crate::graph;
use crate::i18n;
use crate::repo::{HeadState, RefInfo, RefKind};

/// The field of the popup, the name or the filter (focused when it opens).
pub const NAME_ID: &str = "branch-popup-name";

/// Popup width, and its top: under the 48 px top bar, 4 px lower.
pub const POPUP_W: f32 = 440.0;
pub const POPUP_TOP: f32 = crate::theme::TOP_BAR_H + 4.0;

#[derive(Debug, Clone)]
pub struct BranchPopup {
    pub mode: PopupMode,
}

/// What the popup shows.
#[derive(Debug, Clone)]
pub enum PopupMode {
    List(super::branch_list::BranchList),
    Form(NewBranch),
}

/// Where the new branch starts: HEAD (git given no start point) or a
/// commit; the oid is the one seen when the form opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Base {
    Head { oid: Oid },
    Commit { oid: Oid },
}

impl Base {
    pub fn oid(self) -> Oid {
        match self {
            Base::Head { oid } | Base::Commit { oid } => oid,
        }
    }
}

/// What "From" shows, read once when the form opens (nothing looked up in
/// `view`).
#[derive(Debug, Clone, Default)]
pub struct BaseLabel {
    pub short: String,
    pub summary: String,
    /// HEAD's branch (base HEAD on a branch).
    pub head_branch: Option<String>,
    pub detached: bool,
    /// Refs on the base commit (base = a commit).
    pub refs: Vec<String>,
    /// The base is the tip of this remote branch, with no local branch on
    /// it: the new branch will not track it.
    pub remote_tip: Option<String>,
    /// Base = a detached HEAD: its commits on no branch, kept by the branch.
    pub keeps: usize,
}

/// The creation form.
#[derive(Debug, Clone)]
pub struct NewBranch {
    pub name: String,
    pub base: Base,
    pub label: BaseLabel,
    /// "Switch to it" ticked (the default, not remembered).
    pub switch: bool,
    pub running: bool,
    /// Enter or the button was pressed: a "soft" problem turns red.
    pub submitted: bool,
    /// Git refused: the message, and whether "View changes" helps.
    pub error: Option<(String, bool)>,
    /// Opened from the list (T-021): ‹ and Esc go back to it, with this
    /// filter.
    pub from_list: Option<String>,
    /// Commits of a detached HEAD a create-and-switch would leave on no
    /// branch (kept up to date outside `view`).
    pub lost: usize,
    /// Opened from "Leave detached HEAD?": the branch that was asked for,
    /// offered once the new one is created.
    pub then_switch: Option<String>,
}

/// Where "here" is for a new branch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NewFrom {
    Head,
    /// The selected commit (HEAD without a selection).
    Selected,
}

#[derive(Debug, Clone)]
pub enum PopupMsg {
    OpenNew(NewFrom),
    /// "Create a branch here first" of the question before switching to
    /// that branch from a detached HEAD.
    OpenNewThen(String),
    Close,
    /// Ctrl+Shift+B and the branch button: the selector opens or closes.
    Toggle,
    /// The field: the name (form) or the filter (list).
    Name(String),
    /// Click on a branch row of the list.
    Pick(usize),
    /// Click on the create row of the list.
    PickCreate,
    /// "Options…" of the create row (Shift+Enter): the form, prefilled.
    Options,
    /// ‹ of the form: back to the list.
    Back,
    /// The list scrolled: its offset and height.
    Scrolled(f32, f32),
    Switch(bool),
    /// Enter in the field.
    Submit,
    /// Click on the main button.
    Confirm,
    Created(PathBuf, String, Oid, Result<(), String>),
    /// "Switch to it" of a taken name, or "Switch to it instead" of a
    /// remote namesake: the switch of the sidebar (T-016) for that ref.
    SwitchTo(usize),
    ViewChanges,
    /// Width of the project button, read from the layout: the branch
    /// button follows it.
    Anchor(f32),
}

/// What the loaded refs say about a name typed for a new local branch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum NameCheck {
    Empty,
    Invalid(NameProblem),
    /// A local branch has that name (its ref index; the current one?).
    Exists {
        index: usize,
        current: bool,
    },
    /// `x` and `x/y` cannot both be branches.
    Folder {
        other: String,
    },
    /// Same name but for the case (Windows ignores case).
    Case {
        other: String,
    },
    /// Allowed; `remote`: ref index of a remote branch of that name
    /// ("origin/x"); `prefix`: the name starts with a remote's name.
    Valid {
        remote: Option<usize>,
        prefix: Option<String>,
    },
}

impl NameCheck {
    /// Creation impossible.
    pub fn blocks(&self) -> bool {
        !matches!(self, NameCheck::Valid { .. })
    }
}

/// Checks `name` against the rules of git and the loaded refs (one
/// function for the form and the selector). `ignore_case`: the file system
/// ignores case (Windows).
pub(crate) fn check_name(name: &str, refs: &[RefInfo], ignore_case: bool) -> NameCheck {
    if name.is_empty() {
        return NameCheck::Empty;
    }
    if let Some(p) = branch::name_problem(name) {
        return NameCheck::Invalid(p);
    }
    let locals = || {
        refs.iter()
            .enumerate()
            .filter(|(_, r)| r.kind == RefKind::Local)
    };
    if let Some((index, r)) = locals().find(|(_, r)| r.name == name) {
        return NameCheck::Exists {
            index,
            current: r.is_head,
        };
    }
    let folder = |a: &str, b: &str| {
        a.strip_prefix(b).is_some_and(|rest| rest.starts_with('/'))
            || b.strip_prefix(a).is_some_and(|rest| rest.starts_with('/'))
    };
    let lower = name.to_lowercase();
    for (_, r) in locals() {
        if folder(name, &r.name) || (ignore_case && folder(&lower, &r.name.to_lowercase())) {
            return NameCheck::Folder {
                other: r.name.clone(),
            };
        }
        if ignore_case && r.name.to_lowercase() == lower {
            return NameCheck::Case {
                other: r.name.clone(),
            };
        }
    }
    let mut remote = None;
    let mut prefix = None;
    for (i, r) in refs.iter().enumerate() {
        let Some(rm) = r.remote.as_deref().filter(|_| r.kind == RefKind::Remote) else {
            continue;
        };
        if r.name.strip_prefix(rm).and_then(|s| s.strip_prefix('/')) == Some(name) {
            remote = Some(i);
        }
        if name
            .strip_prefix(rm)
            .is_some_and(|rest| rest.starts_with('/'))
        {
            prefix = Some(rm.to_string());
        }
    }
    NameCheck::Valid { remote, prefix }
}

/// "« x »" in French, "“x”" in English.
fn quoted(x: &str) -> String {
    if i18n::is_fr() {
        format!("«\u{a0}{x}\u{a0}»")
    } else {
        format!("\u{201c}{x}\u{201d}")
    }
}

/// How a message under the name shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MsgLevel {
    /// Plain muted text (a problem typing on may fix; an information).
    Muted,
    Error,
    Warning,
    /// ✓ (commits kept).
    Good,
}

/// The message under the name: what the check says (no link: the view
/// adds them), `None` when there is nothing to say.
pub(crate) fn check_message(
    check: &NameCheck,
    name: &str,
    refs: &[RefInfo],
    submitted: bool,
) -> Option<(MsgLevel, String)> {
    let fr = i18n::is_fr();
    match check {
        NameCheck::Empty => None,
        NameCheck::Invalid(p) => Some((
            if p.soft() && !submitted {
                MsgLevel::Muted
            } else {
                MsgLevel::Error
            },
            p.message(name),
        )),
        NameCheck::Exists { .. } => Some((
            MsgLevel::Error,
            if fr {
                format!("La branche {} existe déjà", quoted(name))
            } else {
                format!("Branch {} already exists", quoted(name))
            },
        )),
        NameCheck::Folder { other } => Some((
            MsgLevel::Error,
            if fr {
                format!(
                    "Impossible à côté de {other}\u{a0}: {} serait à la fois une branche et un dossier",
                    quoted(name)
                )
            } else {
                format!(
                    "Not possible next to {other}: {} would be both a branch and a folder",
                    quoted(name)
                )
            },
        )),
        NameCheck::Case { other } => Some((
            MsgLevel::Error,
            if fr {
                format!(
                    "La branche {} existe déjà (Windows ne distingue pas les majuscules)",
                    quoted(other)
                )
            } else {
                format!(
                    "Branch {} already exists (Windows ignores case)",
                    quoted(other)
                )
            },
        )),
        NameCheck::Valid {
            remote: Some(i), ..
        } => {
            let up = refs.get(*i).map_or("", |r| r.name.as_str());
            Some((
                MsgLevel::Warning,
                if fr {
                    format!("{up} existe déjà")
                } else {
                    format!("{up} already exists")
                },
            ))
        }
        NameCheck::Valid {
            prefix: Some(rm), ..
        } => Some((
            MsgLevel::Warning,
            if fr {
                format!(
                    "Commence par {}\u{a0}: se confondra avec une branche distante",
                    quoted(&format!("{rm}/"))
                )
            } else {
                format!(
                    "Starts with {}: will look like a remote branch",
                    quoted(&format!("{rm}/"))
                )
            },
        )),
        NameCheck::Valid { .. } => None,
    }
}

/// Text of a refused creation, shown in the form; and whether "View
/// changes" helps.
fn refusal(name: &str, e: &SwitchError) -> (String, bool) {
    let fr = i18n::is_fr();
    let nb = '\u{a0}';
    match e {
        SwitchError::WouldOverwrite(files) => {
            let n = files.len();
            let list = super::switch::file_list(files);
            let tick = quoted(i18n::tr("Switch to it", "Switcher dessus"));
            (
                if fr {
                    let s = if n > 1 { "s" } else { "" };
                    format!(
                        "Switch impossible{nb}: vos modifications de {n} fichier{s} seraient \
                         écrasées. Rien n'a été créé.\n{list}\nDécochez {tick} pour créer la \
                         branche sans switcher, ou commitez d'abord."
                    )
                } else {
                    let s = if n == 1 { "" } else { "s" };
                    format!(
                        "Could not switch: your changes to {n} file{s} would be overwritten. \
                         Nothing was created.\n{list}\nUntick {tick} to create the branch \
                         without switching, or commit first."
                    )
                },
                true,
            )
        }
        SwitchError::Untracked(files) => {
            let n = files.len();
            let list = super::switch::file_list(files);
            (
                if fr {
                    let (s, ont) = if n > 1 {
                        ("s", "seraient écrasés")
                    } else {
                        ("", "serait écrasé")
                    };
                    format!(
                        "Switch impossible{nb}: {n} fichier{s} untracked {ont}. Rien n'a été \
                         créé.\n{list}\nAjoutez-les, renommez-les ou supprimez-les, puis recommencez."
                    )
                } else {
                    let s = if n == 1 { "" } else { "s" };
                    format!(
                        "Could not switch: {n} untracked file{s} would be overwritten. Nothing \
                         was created.\n{list}\nAdd, rename or delete them, then try again."
                    )
                },
                true,
            )
        }
        SwitchError::Other(text) => (failed(name, text), false),
        SwitchError::Bare => (
            if fr {
                format!(
                    "Dépôt bare{nb}: pas de working tree, switch impossible. Rien n'a été créé. \
                     Décochez {} pour créer la branche.",
                    quoted("Switcher dessus")
                )
            } else {
                format!(
                    "Bare repository: no working tree, cannot switch. Nothing was created. \
                     Untick {} to create the branch.",
                    quoted("Switch to it")
                )
            },
            false,
        ),
        e => (super::switch::refusal(name, e), false),
    }
}

/// "Could not create x" and git's message.
fn failed(name: &str, text: &str) -> String {
    if i18n::is_fr() {
        format!("Création de {name} impossible\n{text}")
    } else {
        format!("Could not create {name}\n{text}")
    }
}

impl App {
    /// The creation form, when the popup shows it.
    pub fn new_branch(&self) -> Option<&NewBranch> {
        match &self.branch_popup {
            Some(BranchPopup {
                mode: PopupMode::Form(f),
            }) => Some(f),
            _ => None,
        }
    }

    pub(super) fn new_branch_mut(&mut self) -> Option<&mut NewBranch> {
        match &mut self.branch_popup {
            Some(BranchPopup {
                mode: PopupMode::Form(f),
            }) => Some(f),
            _ => None,
        }
    }

    /// The check of the name typed in the form.
    pub(crate) fn new_branch_check(&self) -> Option<NameCheck> {
        let f = self.new_branch()?;
        let refs = &self.loaded()?.data.refs;
        Some(check_name(&f.name, refs, cfg!(windows)))
    }

    /// "Switch to it" takes effect (no merge in progress).
    pub fn new_branch_switches(&self) -> bool {
        self.new_branch().is_some_and(|f| f.switch) && self.merge.is_none()
    }

    /// Creating and switching would leave commits of a detached HEAD on no
    /// branch: their number (a red button, a click only).
    pub fn new_branch_loses(&self) -> usize {
        self.new_branch().map_or(0, |f| f.lost)
    }

    /// Recounts `NewBranch::lost` (on opening, ticking, each load, submit).
    pub(super) fn refresh_new_branch_lost(&mut self) {
        let lost = match self.new_branch() {
            Some(f) if matches!(f.base, Base::Commit { .. }) && self.new_branch_switches() => {
                self.detached_orphans().0
            }
            _ => 0,
        };
        if let Some(f) = self.new_branch_mut() {
            f.lost = lost;
        }
    }

    /// Why the main button cannot be used now (`None`: it can).
    pub fn new_branch_blocked(&self) -> Option<String> {
        let f = self.new_branch()?;
        if f.name.is_empty() {
            return Some(i18n::tr("Type a branch name", "Tapez un nom de branche").to_string());
        }
        if let Some(check) = self.new_branch_check().filter(NameCheck::blocks) {
            let refs = &self.loaded()?.data.refs;
            return check_message(&check, &f.name, refs, true).map(|(_, m)| m);
        }
        if self.branch_busy || self.remote_busy.is_some() || self.worktrees.is_busy() {
            return Some(
                i18n::tr(
                    "An operation is already in progress…",
                    "Une opération est déjà en cours…",
                )
                .to_string(),
            );
        }
        None
    }

    /// Opens the form, the base read now.
    pub(super) fn open_new_branch(&mut self, from: NewFrom) -> Task<Message> {
        // The Conflicts screen has no branch button to anchor to.
        if (self.conflicts_open && self.merge.is_some())
            || (self.pr_open && self.remote_busy.is_some())
        {
            return Task::none();
        }
        let Some(loaded) = self.loaded() else {
            return Task::none();
        };
        let data = &loaded.data;
        let Some(head) = data.head.target() else {
            // No commit yet: nothing to start from.
            return Task::none();
        };
        let at = match from {
            NewFrom::Head => head,
            NewFrom::Selected => self.selected.unwrap_or(head),
        };
        let Some(commit) = data.commits.get(at) else {
            return Task::none();
        };
        let refs_on: Vec<&RefInfo> = data
            .refs_by_commit
            .get(&at)
            .map(|v| v.iter().filter_map(|i| data.refs.get(*i)).collect())
            .unwrap_or_default();
        let mut label = BaseLabel {
            short: commit.short.clone(),
            summary: commit.summary.clone(),
            ..BaseLabel::default()
        };
        let base = if at == head {
            match &data.head {
                HeadState::Branch { name, .. } => label.head_branch = Some(name.clone()),
                HeadState::Detached { target } => {
                    label.detached = true;
                    let parents: Vec<Vec<usize>> =
                        data.commits.iter().map(|c| c.parents.clone()).collect();
                    let others: Vec<usize> = data.refs.iter().map(|r| r.target).collect();
                    label.keeps = graph::unique_commits(&parents, *target, &others);
                }
                HeadState::Unborn { .. } => {}
            }
            Base::Head { oid: commit.oid }
        } else {
            label.refs = refs_on.iter().map(|r| r.name.clone()).collect();
            Base::Commit { oid: commit.oid }
        };
        if !refs_on.iter().any(|r| r.kind == RefKind::Local) {
            label.remote_tip = refs_on
                .iter()
                .find(|r| r.kind == RefKind::Remote)
                .map(|r| r.name.clone());
        }
        self.theme_menu = false;
        // Opened again (Ctrl+Shift+N): the name typed stays, the base changes.
        let typed = self
            .new_branch()
            .filter(|f| !f.running)
            .map(|f| f.name.clone())
            .unwrap_or_default();
        self.branch_popup = Some(BranchPopup {
            mode: PopupMode::Form(NewBranch {
                name: typed,
                lost: 0,
                then_switch: None,
                base,
                label,
                switch: true,
                running: false,
                submitted: false,
                error: None,
                from_list: None,
            }),
        });
        // From a screen over the graph: back to it (Changes stays: the
        // popup opens over it).
        let changes = self.changes_open;
        let back = if self.pr_open || self.settings_open || self.projects_open {
            self.back_to_graph()
        } else {
            Task::none()
        };
        self.changes_open = changes;
        Task::batch([back, operation::focus(Id::new(NAME_ID))])
    }

    pub(super) fn branch_popup_update(&mut self, msg: PopupMsg) -> Task<Message> {
        match msg {
            PopupMsg::OpenNew(from) => {
                if self.popup_question() {
                    self.branch_confirm = None;
                }
                let task = self.open_new_branch(from);
                self.refresh_new_branch_lost();
                task
            }
            PopupMsg::OpenNewThen(then) => {
                // Asked from the selector: the form replaces the question.
                if self.popup_question() {
                    self.branch_confirm = None;
                }
                let task = self.open_new_branch(NewFrom::Head);
                if let Some(f) = self.new_branch_mut() {
                    f.then_switch = Some(then);
                }
                task
            }
            PopupMsg::Close => {
                self.close_branch_popup();
                Task::none()
            }
            PopupMsg::Toggle => self.toggle_branch_list(),
            PopupMsg::Name(text) if self.branch_list().is_some() => self.list_filter(&text),
            PopupMsg::Pick(i) => self.list_pick(i),
            PopupMsg::PickCreate => self.list_pick_create(),
            PopupMsg::Options => self.list_options(),
            PopupMsg::Back => self.branch_popup_escape(),
            PopupMsg::Scrolled(offset, height) => {
                self.list_scrolled(offset, height);
                Task::none()
            }
            PopupMsg::Name(text) => {
                if let Some(f) = self.new_branch_mut().filter(|f| !f.running) {
                    // Branch names have no spaces: one typed becomes "-".
                    f.name = text.trim_start().replace(' ', "-");
                    f.submitted = false;
                    f.error = None;
                }
                Task::none()
            }
            PopupMsg::Switch(on) => {
                if let Some(f) = self.new_branch_mut().filter(|f| !f.running) {
                    f.switch = on;
                    f.error = None;
                }
                self.refresh_new_branch_lost();
                operation::focus(Id::new(NAME_ID))
            }
            PopupMsg::Submit if self.branch_list().is_some() => self.list_submit(self.shift),
            PopupMsg::Submit => self.submit_new_branch(true),
            PopupMsg::Confirm => self.submit_new_branch(false),
            PopupMsg::Created(asked, name, oid, result) => {
                self.branch_created(&asked, &name, oid, result)
            }
            PopupMsg::SwitchTo(index) => {
                self.close_branch_popup();
                Task::batch([self.ask_switch(index), self.reveal_question()])
            }
            PopupMsg::ViewChanges => {
                self.branch_popup = None;
                self.update(Message::OpenChanges)
            }
            PopupMsg::Anchor(w) => {
                self.popup_anchor = w;
                Task::none()
            }
        }
    }

    /// Any key while the popup is open is its own: Enter submits, the rest
    /// never reaches the graph.
    pub(super) fn branch_popup_key(&mut self, key: &iced::keyboard::Key) -> Task<Message> {
        use iced::keyboard::{Key, key::Named};
        if self.branch_list().is_some() {
            return self.list_key(key);
        }
        match key {
            Key::Named(Named::Enter) => self.submit_new_branch(true),
            _ => Task::none(),
        }
    }

    /// Esc with the popup open: the question of the list is cancelled, the
    /// form opened from the list goes back to it (its filter kept), else
    /// the popup closes. The field is focused again when the popup stays.
    pub(super) fn branch_popup_escape(&mut self) -> Task<Message> {
        if let Some(task) = self.list_escape() {
            return task;
        }
        if let Some(filter) = self
            .new_branch()
            .filter(|f| !f.running)
            .and_then(|f| f.from_list.clone())
        {
            return self.open_branch_list(filter);
        }
        self.close_branch_popup();
        Task::none()
    }

    /// The main button (`enter`: from the keyboard, never for an action
    /// that loses commits).
    fn submit_new_branch(&mut self, enter: bool) -> Task<Message> {
        if let Some(f) = self.new_branch_mut() {
            if f.running {
                return Task::none();
            }
            f.submitted = true;
        }
        self.refresh_new_branch_lost();
        if self.new_branch_blocked().is_some() || (enter && self.new_branch_loses() > 0) {
            return Task::none();
        }
        let switches = self.new_branch_switches();
        let Some(f) = self.new_branch_mut() else {
            return Task::none();
        };
        f.running = true;
        f.error = None;
        let name = f.name.clone();
        let base = f.base;
        let (at, then) = (f.label.short.clone(), f.then_switch.clone());
        self.new_branch_at = Some(at);
        self.new_branch_then = then;
        if switches {
            let start = match base {
                Base::Head { .. } => None,
                Base::Commit { oid } => Some(oid),
            };
            return self.run_switch(SwitchTarget::New { local: name, start }, false);
        }
        self.branch_busy = true;
        self.hold_notice(creating(&name));
        let path = self.path.clone();
        let asked = path.clone();
        let oid = base.oid();
        let n = name.clone();
        Task::perform(
            background(move || branch::create(&path, &n, oid).map_err(|e| e.to_string())),
            move |r| {
                Message::BranchPopup(PopupMsg::Created(
                    asked.clone(),
                    name.clone(),
                    oid,
                    r.unwrap_or_else(|| Err(super::switch::interrupted())),
                ))
            },
        )
    }

    /// The form waiting for the creation of `name`, if still open.
    pub(super) fn form_running(&mut self, name: &str) -> Option<&mut NewBranch> {
        self.new_branch_mut()
            .filter(|f| f.running && f.name == name)
    }

    /// A refused creation (and switch): in the form when it is still open
    /// (the name kept), in the notice otherwise. `true` when the form took it.
    pub(super) fn creation_refused(&mut self, name: &str, e: &SwitchError) -> bool {
        match self.form_running(name) {
            Some(f) => {
                f.running = false;
                f.error = Some(refusal(name, e));
                // Bare: creating without switching is what is left.
                if *e == SwitchError::Bare {
                    f.switch = false;
                }
                true
            }
            None => false,
        }
    }

    fn branch_created(
        &mut self,
        asked: &std::path::Path,
        name: &str,
        oid: Oid,
        result: Result<(), String>,
    ) -> Task<Message> {
        if asked != self.path {
            return Task::none();
        }
        self.branch_busy = false;
        match result {
            Ok(()) => {
                if self.form_running(name).is_some() {
                    self.branch_popup = None;
                }
                // A question about leaving the detached HEAD is out of date.
                if self.branch_confirm.as_ref().is_some_and(|c| !c.running) {
                    self.branch_confirm = None;
                }
                let then = self.new_branch_then.take();
                let hash = self.new_branch_at.take().unwrap_or_else(|| {
                    let id = oid.to_string();
                    id[..id.len().min(7)].to_string()
                });
                self.remote_notice = Some((
                    true,
                    if i18n::is_fr() {
                        format!("Branche {name} créée sur {hash}")
                    } else {
                        format!("Branch {name} created at {hash}")
                    },
                ));
                self.notice_action = Some(match then {
                    Some(y) => NoticeAction::SwitchToThen(y),
                    None => NoticeAction::SwitchTo(name.to_string()),
                });
                let expire = self.arm_notice();
                Task::batch([self.reload(), expire])
            }
            Err(e) => {
                self.new_branch_at = None;
                if !self.creation_refused(name, &SwitchError::Other(e.clone())) {
                    self.remote_notice = Some((false, failed(name, &e)));
                    self.notice_action = None;
                    return self.arm_notice();
                }
                Task::none()
            }
        }
    }
}

/// The notice held while `name` is created.
pub(super) fn creating(name: &str) -> String {
    if i18n::is_fr() {
        format!("Création de {name}…")
    } else {
        format!("Creating {name}…")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(name: &str, kind: RefKind, remote: Option<&str>) -> RefInfo {
        RefInfo {
            name: name.to_string(),
            kind,
            target: 0,
            ahead_behind: None,
            upstream: None,
            is_head: name == "main",
            remote: remote.map(str::to_string),
        }
    }

    fn refs() -> Vec<RefInfo> {
        vec![
            r("main", RefKind::Local, None),
            r("feature/couleurs", RefKind::Local, None),
            r("Docs", RefKind::Local, None),
            r("origin/release/1.4", RefKind::Remote, Some("origin")),
            r("origin/main", RefKind::Remote, Some("origin")),
            r("v1.0", RefKind::Tag, None),
        ]
    }

    #[test]
    fn names_against_the_loaded_refs() {
        let refs = refs();
        let check = |n: &str| check_name(n, &refs, false);
        assert_eq!(check(""), NameCheck::Empty);
        assert_eq!(
            check("fix?"),
            NameCheck::Invalid(NameProblem::Forbidden('?'))
        );
        assert_eq!(
            check("main"),
            NameCheck::Exists {
                index: 0,
                current: true
            }
        );
        assert_eq!(
            check("feature"),
            NameCheck::Folder {
                other: "feature/couleurs".to_string()
            }
        );
        assert_eq!(
            check("main/x"),
            NameCheck::Folder {
                other: "main".to_string()
            }
        );
        // A tag of that name is no branch.
        assert_eq!(
            check("v1.0"),
            NameCheck::Valid {
                remote: None,
                prefix: None
            }
        );
        assert_eq!(
            check("release/1.4"),
            NameCheck::Valid {
                remote: Some(3),
                prefix: None
            }
        );
        assert_eq!(
            check("origin/x"),
            NameCheck::Valid {
                remote: None,
                prefix: Some("origin".to_string())
            }
        );
        assert_eq!(
            check("docs"),
            NameCheck::Valid {
                remote: None,
                prefix: None
            }
        );
        assert!(check("feature").blocks());
        assert!(!check("dark-mode").blocks());
    }

    #[test]
    fn case_matters_on_windows_only() {
        let refs = refs();
        assert_eq!(
            check_name("docs", &refs, true),
            NameCheck::Case {
                other: "Docs".to_string()
            }
        );
        assert_eq!(
            check_name("Feature", &refs, true),
            NameCheck::Folder {
                other: "feature/couleurs".to_string()
            }
        );
    }

    #[test]
    fn soft_problems_turn_red_once_submitted() {
        let refs = refs();
        let check = check_name("feature/", &refs, false);
        let muted = check_message(&check, "feature/", &refs, false).map(|(l, _)| l);
        assert_eq!(muted, Some(MsgLevel::Muted));
        let red = check_message(&check, "feature/", &refs, true).map(|(l, _)| l);
        assert_eq!(red, Some(MsgLevel::Error));
        let ok = check_name("dark-mode", &refs, false);
        assert_eq!(check_message(&ok, "dark-mode", &refs, false), None);
    }
}
