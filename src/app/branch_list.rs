//! The selector of the branch popup (T-021): its rows (computed when it
//! opens, when the filter changes and on each load, never in `view`), the
//! active row, what Enter does, and its keys.

use std::path::PathBuf;

use iced::Task;
use iced::widget::{Id, operation, scrollable};

use super::branch_popup::{BranchPopup, NAME_ID, NameCheck, NewFrom, PopupMode, check_name};
use super::{App, Message};
use crate::branch::{NameProblem, SwitchTarget};
use crate::format;
use crate::i18n;
use crate::repo::{RefInfo, RefKind};

/// The scrolled list of the selector.
pub(crate) const LIST_ID: &str = "branch-popup-list";
/// At most this many branch rows, then "… and n more".
pub(crate) const MAX_ROWS: usize = 200;
/// RECENT shows beyond this many local branches, with at most `RECENT_MAX`.
const RECENT_BEYOND: usize = 5;
const RECENT_MAX: usize = 3;
/// Heights of a section header and of a row.
pub(crate) const HEADER_H: f32 = 24.0;
pub(crate) const ROW_H: f32 = 28.0;
/// Rows jumped by Page Up / Page Down.
const PAGE: usize = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    Recent,
    Local,
    /// Remote branches with no local branch of the same name.
    Remote,
}

/// A branch row of the selector: its section and its ref.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ListRow {
    pub section: Section,
    pub ref_index: usize,
}

/// The row Enter acts on: the pinned create row, or a branch row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Active {
    Create,
    Row(usize),
}

#[derive(Debug, Clone)]
pub struct BranchList {
    pub filter: String,
    pub rows: Vec<ListRow>,
    /// Relative date of the last commit of each row.
    pub dates: Vec<String>,
    /// Rows left out beyond `MAX_ROWS`.
    pub more: usize,
    pub active: Active,
    /// Name of each row's branch, to find the active one again after a
    /// load (the ref indices change).
    pub names: Vec<String>,
    /// Scroll offset and height of the list (from its viewport).
    pub scroll: (f32, f32),
}

/// "x" of the remote branch "origin/x" (its remote known).
pub(crate) fn remote_branch(r: &RefInfo) -> Option<&str> {
    if r.kind != RefKind::Remote {
        return None;
    }
    r.name.strip_prefix(r.remote.as_deref()?)?.strip_prefix('/')
}

/// The rows for `filter` (case-insensitive substring): RECENT (empty filter,
/// beyond 5 local branches), LOCAL, then the remote branches with no local
/// branch of that name; no tags. At most `MAX_ROWS`, and the number left out.
pub(crate) fn list_rows(
    refs: &[RefInfo],
    recent: &[String],
    filter: &str,
) -> (Vec<ListRow>, usize) {
    let keep = |name: &str| filter.is_empty() || format::find_ci(name, filter).is_some();
    let locals: Vec<(usize, &RefInfo)> = refs
        .iter()
        .enumerate()
        .filter(|(_, r)| r.kind == RefKind::Local)
        .collect();
    let mut rows = Vec::new();
    if filter.is_empty() && locals.len() > RECENT_BEYOND {
        for name in recent {
            if rows.len() == RECENT_MAX {
                break;
            }
            let found = locals.iter().find(|(_, r)| &r.name == name && !r.is_head);
            if let Some((i, _)) = found
                && !rows.iter().any(|row: &ListRow| row.ref_index == *i)
            {
                rows.push(ListRow {
                    section: Section::Recent,
                    ref_index: *i,
                });
            }
        }
    }
    rows.extend(
        locals
            .iter()
            .filter(|(_, r)| keep(&r.name))
            .map(|(i, _)| ListRow {
                section: Section::Local,
                ref_index: *i,
            }),
    );
    rows.extend(
        refs.iter()
            .enumerate()
            .filter(|(_, r)| {
                keep(&r.name)
                    && remote_branch(r)
                        .is_some_and(|b| b != "HEAD" && !locals.iter().any(|(_, l)| l.name == b))
            })
            .map(|(i, _)| ListRow {
                section: Section::Remote,
                ref_index: i,
            }),
    );
    let more = rows.len().saturating_sub(MAX_ROWS);
    rows.truncate(MAX_ROWS);
    (rows, more)
}

/// The row of the branch that was active (`before`: its section and name)
/// in new rows: same section first (a LOCAL row does not jump to its
/// RECENT twin), else the same name.
pub(crate) fn kept_row(
    before: Option<(Section, &str)>,
    rows: &[ListRow],
    refs: &[RefInfo],
) -> Option<usize> {
    let (section, name) = before?;
    let named = |row: &ListRow| refs.get(row.ref_index).is_some_and(|r| r.name == name);
    rows.iter()
        .position(|row| row.section == section && named(row))
        .or_else(|| rows.iter().position(named))
}

/// Enter confirms the question: never once it runs, never for a switch
/// that loses commits (a click only).
pub(crate) fn enter_confirms(c: &super::BranchConfirm) -> bool {
    let refused = matches!(&c.target, super::BranchTarget::Switch(a) if !a.refused.is_empty());
    !c.running && c.lost == 0 && !refused
}

/// The row active when the rows change. Empty filter: the first RECENT
/// (Enter = back to the previous branch), else the first local branch but
/// the current one, else the create row. A filter: the exact name (local,
/// or remote without its remote's prefix), else the first row, else the
/// create row. `create`: the create row can be used.
pub(crate) fn first_active(
    rows: &[ListRow],
    refs: &[RefInfo],
    filter: &str,
    create: bool,
) -> Active {
    let pos = |f: &dyn Fn(&ListRow, &RefInfo) -> bool| {
        rows.iter()
            .position(|row| refs.get(row.ref_index).is_some_and(|r| f(row, r)))
    };
    let found = if filter.is_empty() {
        pos(&|row, _| row.section == Section::Recent)
            .or_else(|| pos(&|row, r| row.section == Section::Local && !r.is_head))
    } else {
        pos(&|_, r| {
            (r.kind == RefKind::Local && r.name == filter) || remote_branch(r) == Some(filter)
        })
        .or((!rows.is_empty()).then_some(0))
    };
    match found {
        Some(i) => Active::Row(i),
        None if create || rows.is_empty() => Active::Create,
        None => Active::Row(0),
    }
}

/// ↑ ↓ Page Up / Down: `delta` rows, the create row first when it can be
/// used; no wrapping.
pub(crate) fn step(active: Active, len: usize, create: bool, up: bool, by: usize) -> Active {
    // Positions: 0 = the create row, i + 1 = row i.
    let cur = match active {
        Active::Create => 0,
        Active::Row(i) => i + 1,
    };
    let min = usize::from(!create);
    if len < min {
        return active;
    }
    let next = if up {
        cur.saturating_sub(by)
    } else {
        cur.saturating_add(by)
    }
    .clamp(min, len);
    if next == 0 {
        Active::Create
    } else {
        Active::Row(next - 1)
    }
}

/// Height the list may take: the window under the popup's top, minus a
/// 40 px margin and the field, create row and footer; 3 rows at least.
pub(crate) fn list_max_h(window_h: f32) -> f32 {
    (window_h - super::branch_popup::POPUP_TOP - 40.0 - 140.0).max(3.0 * ROW_H)
}

/// Top of row `i` in the scrolled list (a header before each section).
pub(crate) fn row_top(rows: &[ListRow], i: usize) -> f32 {
    let headers = rows
        .iter()
        .take(i + 1)
        .enumerate()
        .filter(|(k, row)| *k == 0 || rows[k - 1].section != row.section)
        .count();
    #[allow(clippy::cast_precision_loss)] // A few hundred rows at most.
    let y = headers as f32 * HEADER_H + i as f32 * ROW_H;
    y
}

/// Why the create row cannot create now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Blocker {
    NoCommit,
    Merge,
    Busy,
}

/// The pinned create row, always from HEAD.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CreateRow {
    /// Empty filter: "New branch…", which opens the form.
    pub new: bool,
    pub enabled: bool,
    /// "Options…": the form, prefilled (create without switching).
    pub options: bool,
    /// On the right when greyed: "already exists", a short reason.
    pub note: Option<String>,
    /// A red mark before the note (a name git refuses).
    pub mark: bool,
    /// A name typing on may fix ("feature/"): no note, a muted footer.
    pub soft: bool,
    /// Why nothing happens (footer, tooltip).
    pub reason: Option<String>,
}

fn blocker_reason(b: Blocker) -> String {
    match b {
        Blocker::NoCommit => i18n::tr(
            "No commit yet: make a first commit",
            "Pas encore de commit\u{a0}: faites d'abord un premier commit",
        )
        .to_string(),
        Blocker::Merge => super::switch::busy_reason("merge"),
        Blocker::Busy => i18n::tr(
            "An operation is already in progress…",
            "Une opération est déjà en cours…",
        )
        .to_string(),
    }
}

/// The create row for `filter`, as `check` (of `check_name`) says.
pub(crate) fn create_row(
    filter: &str,
    check: &NameCheck,
    refs: &[RefInfo],
    blocker: Option<Blocker>,
) -> CreateRow {
    let mut row = CreateRow {
        new: filter.is_empty(),
        enabled: false,
        options: false,
        note: None,
        mark: false,
        soft: false,
        reason: None,
    };
    let full = || super::check_message(check, filter, refs, true).map(|(_, m)| m);
    match check {
        NameCheck::Empty => {
            row.enabled = blocker != Some(Blocker::NoCommit);
            row.reason = (!row.enabled).then(|| blocker_reason(Blocker::NoCommit));
        }
        NameCheck::Invalid(p) => {
            row.mark = !p.soft();
            row.soft = p.soft();
            row.note = (!p.soft()).then(|| match p {
                NameProblem::Forbidden(c) => {
                    if i18n::is_fr() {
                        format!("«\u{a0}{c}\u{a0}» interdit")
                    } else {
                        format!("\u{201c}{c}\u{201d} not allowed")
                    }
                }
                _ => i18n::tr("invalid name", "nom invalide").to_string(),
            });
            row.reason = full();
        }
        NameCheck::Exists { .. } => {
            row.note = Some(i18n::tr("already exists", "existe déjà").to_string());
            row.reason = full();
        }
        NameCheck::Case { .. } => {
            row.mark = true;
            row.note = Some(i18n::tr("already exists", "existe déjà").to_string());
            row.reason = full();
        }
        NameCheck::Folder { other } => {
            row.mark = true;
            let y = format::ellipsize(other, 16);
            row.note = Some(if i18n::is_fr() {
                format!("conflit avec {y}")
            } else {
                format!("clashes with {y}")
            });
            row.reason = full();
        }
        NameCheck::Valid { .. } => {
            row.enabled = blocker.is_none();
            row.options = blocker != Some(Blocker::NoCommit);
            if blocker == Some(Blocker::Merge) {
                row.note = Some(i18n::tr("merge in progress", "merge en cours").to_string());
            }
            row.reason = blocker.map(blocker_reason);
        }
    }
    row
}

/// What Enter does on the active row (said by the footer).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum EnterAction {
    GoHead,
    Switch(String),
    /// Create the local branch tracking the remote one, and switch.
    Track(String),
    /// Open the worktree where the branch is checked out (its path).
    Worktree(String),
    NameNew,
    Create(String),
    /// The question is open; `lost`: commits would be lost (a click only).
    Question {
        lost: bool,
    },
    /// Nothing: why, and how the footer marks it.
    Blocked(String, FooterLevel),
}

/// How the footer marks a reason.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FooterLevel {
    /// ⚠ (an operation or a merge in progress, no commit yet).
    Warning,
    /// The red mark of the create row (a name git refuses).
    Error,
    /// Muted, no mark (a name typing on may fix).
    Soft,
}

/// The footer's text for `a`, and how it is marked (`None`: plain).
pub(crate) fn footer_text(a: &EnterAction) -> (String, Option<FooterLevel>) {
    let fr = i18n::is_fr();
    let nb = '\u{a0}';
    let text = match a {
        EnterAction::GoHead => {
            i18n::tr("Enter: go to HEAD", "Entrée\u{a0}: aller à HEAD").to_string()
        }
        EnterAction::Switch(x) if fr => format!("Entrée{nb}: switcher vers {x}"),
        EnterAction::Switch(x) => format!("Enter: switch to {x}"),
        EnterAction::Track(x) if fr => {
            format!("Entrée{nb}: créer {x}, qui la suit, et switcher dessus")
        }
        EnterAction::Track(x) => format!("Enter: create {x} tracking it and switch to it"),
        EnterAction::Worktree(p) if fr => format!("Entrée{nb}: ouvrir le worktree {p}"),
        EnterAction::Worktree(p) => format!("Enter: open worktree {p}"),
        EnterAction::NameNew => i18n::tr(
            "Enter: name the new branch",
            "Entrée\u{a0}: nommer la nouvelle branche",
        )
        .to_string(),
        EnterAction::Create(x) if fr => {
            format!("Entrée{nb}: créer {x} et switcher dessus · Maj+Entrée{nb}: options")
        }
        EnterAction::Create(x) => {
            format!("Enter: create {x} and switch to it · Shift+Enter: options")
        }
        EnterAction::Question { lost: false } => i18n::tr(
            "Enter: switch, keep changes",
            "Entrée\u{a0}: switcher en les emportant",
        )
        .to_string(),
        EnterAction::Question { lost: true } => i18n::tr(
            "Enter disabled: confirm with the mouse",
            "Entrée inactive\u{a0}: confirmez à la souris",
        )
        .to_string(),
        EnterAction::Blocked(reason, level) => return (reason.clone(), Some(*level)),
    };
    (text, None)
}

impl App {
    /// The selector, when the popup shows it.
    pub(crate) fn branch_list(&self) -> Option<&BranchList> {
        match &self.branch_popup {
            Some(BranchPopup {
                mode: PopupMode::List(l),
            }) => Some(l),
            _ => None,
        }
    }

    fn branch_list_mut(&mut self) -> Option<&mut BranchList> {
        match &mut self.branch_popup {
            Some(BranchPopup {
                mode: PopupMode::List(l),
            }) => Some(l),
            _ => None,
        }
    }

    /// The question of a switch asked from the selector, not confirmed yet.
    pub(super) fn popup_question(&self) -> bool {
        self.branch_confirm
            .as_ref()
            .is_some_and(|c| c.popup && !c.running)
    }

    /// Closes the popup, and the question it asked.
    pub(super) fn close_branch_popup(&mut self) {
        self.branch_popup = None;
        if self.popup_question() {
            self.branch_confirm = None;
        }
    }

    /// The create row of the selector.
    pub(crate) fn list_create(&self) -> Option<CreateRow> {
        let list = self.branch_list()?;
        let data = &self.loaded()?.data;
        let check = check_name(&list.filter, &data.refs, cfg!(windows));
        let blocker = if data.head.target().is_none() {
            Some(Blocker::NoCommit)
        } else if self.merge.is_some() {
            Some(Blocker::Merge)
        } else if self.branch_busy || self.remote_busy.is_some() || self.wt_busy || self.committing
        {
            Some(Blocker::Busy)
        } else {
            None
        };
        Some(create_row(&list.filter, &check, &data.refs, blocker))
    }

    /// The other worktree where branch `name` is checked out.
    pub(crate) fn worktree_of(&self, name: &str) -> Option<PathBuf> {
        let list = self.worktrees.as_ref()?.as_ref().ok()?;
        list.iter()
            .find(|w| !w.current && w.head == name)
            .map(|w| w.path.clone())
    }

    /// What Enter does now in the selector (`None`: nothing to say).
    pub(crate) fn list_enter(&self) -> Option<EnterAction> {
        let list = self.branch_list()?;
        if let Some(c) = self.branch_confirm.as_ref().filter(|c| c.popup) {
            if matches!(&c.target, super::BranchTarget::Switch(a) if !a.refused.is_empty()) {
                return Some(EnterAction::Blocked(
                    i18n::tr(
                        "Enter disabled: git would refuse the switch",
                        "Entrée inactive\u{a0}: git refuserait le switch",
                    )
                    .to_string(),
                    FooterLevel::Error,
                ));
            }
            return Some(EnterAction::Question { lost: c.lost > 0 });
        }
        match list.active {
            Active::Create => {
                let c = self.list_create()?;
                Some(match (c.new, c.enabled) {
                    (true, true) => EnterAction::NameNew,
                    (false, true) => EnterAction::Create(list.filter.clone()),
                    _ => {
                        let level = if c.mark {
                            FooterLevel::Error
                        } else if c.soft {
                            FooterLevel::Soft
                        } else {
                            FooterLevel::Warning
                        };
                        EnterAction::Blocked(c.reason?, level)
                    }
                })
            }
            Active::Row(i) => {
                let plan = self.switch_plan(list.rows.get(i)?.ref_index)?;
                if plan.current {
                    return Some(EnterAction::GoHead);
                }
                if let Some(p) = self.worktree_of(plan.target.local()) {
                    return Some(EnterAction::Worktree(p.display().to_string()));
                }
                if let Some(reason) = self.switch_refused(&plan.target) {
                    return Some(EnterAction::Blocked(reason, FooterLevel::Warning));
                }
                Some(match plan.target {
                    SwitchTarget::Track { local, .. } => EnterAction::Track(local),
                    t => EnterAction::Switch(t.local().to_string()),
                })
            }
        }
    }

    /// Rebuilds the rows (filter changed, new load); the active row stays
    /// on the same branch when it is still listed.
    pub(super) fn refresh_list(&mut self) {
        let Some(list) = self.branch_list() else {
            return;
        };
        let Some(loaded) = self.loaded() else {
            return;
        };
        let data = &loaded.data;
        let filter = list.filter.clone();
        let before = match list.active {
            Active::Row(i) => list
                .rows
                .get(i)
                .map(|row| row.section)
                .zip(list.names.get(i)),
            Active::Create => None,
        }
        .map(|(s, n)| (s, n.clone()));
        let (rows, more) = list_rows(&data.refs, &data.recent, &filter);
        let now = format::now_secs();
        let dates = rows
            .iter()
            .map(|row| {
                data.refs
                    .get(row.ref_index)
                    .and_then(|r| data.commits.get(r.target))
                    .map(|c| format::relative_date(c.time, c.offset_minutes, now))
                    .unwrap_or_default()
            })
            .collect();
        let kept = kept_row(
            before.as_ref().map(|(s, n)| (*s, n.as_str())),
            &rows,
            &data.refs,
        );
        let names = rows
            .iter()
            .map(|row| {
                data.refs
                    .get(row.ref_index)
                    .map(|r| r.name.clone())
                    .unwrap_or_default()
            })
            .collect();
        let create = self.list_create().is_some_and(|c| c.enabled);
        let active = kept.map_or_else(
            || first_active(&rows, &data.refs, &filter, create),
            Active::Row,
        );
        if let Some(list) = self.branch_list_mut() {
            list.rows = rows;
            list.dates = dates;
            list.names = names;
            list.more = more;
            list.active = active;
        }
    }

    /// Opens the selector with `filter` (Ctrl+Shift+B, the branch button,
    /// back from the form).
    pub(super) fn open_branch_list(&mut self, filter: String) -> Task<Message> {
        // The Conflicts screen has no branch button to anchor to.
        if (self.conflicts_open && self.merge.is_some())
            || (self.pr_open && self.remote_busy.is_some())
            || self.loaded().is_none()
        {
            return Task::none();
        }
        self.theme_menu = false;
        self.branch_popup = Some(BranchPopup {
            mode: PopupMode::List(BranchList {
                filter,
                rows: Vec::new(),
                dates: Vec::new(),
                more: 0,
                active: Active::Create,
                names: Vec::new(),
                scroll: (0.0, 0.0),
            }),
        });
        self.refresh_list();
        let changes = self.changes_open;
        let back = if self.pr_open || self.settings_open || self.projects_open {
            self.back_to_graph()
        } else {
            Task::none()
        };
        self.changes_open = changes;
        Task::batch([
            back,
            operation::focus(Id::new(NAME_ID)),
            self.scroll_to_active(true),
        ])
    }

    /// Ctrl+Shift+B and the branch button: opens or closes the selector.
    pub(super) fn toggle_branch_list(&mut self) -> Task<Message> {
        if self.branch_popup.is_some() {
            self.close_branch_popup();
            Task::none()
        } else {
            self.open_branch_list(String::new())
        }
    }

    /// Text typed in the field: it filters, and cancels the question.
    pub(super) fn list_filter(&mut self, text: &str) -> Task<Message> {
        if self.popup_question() {
            self.branch_confirm = None;
        }
        let Some(list) = self.branch_list_mut() else {
            return Task::none();
        };
        // Branch names have no spaces: one typed becomes "-".
        list.filter = text.trim_start().replace(' ', "-");
        // A new list: its active row is found again.
        list.active = Active::Create;
        self.refresh_list();
        self.scroll_to_active(true)
    }

    /// Keeps the active row in sight (`top`: the list starts over).
    fn scroll_to_active(&self, top: bool) -> Task<Message> {
        let Some(list) = self.branch_list() else {
            return Task::none();
        };
        // Its viewport is only reported on a scroll: until then, the
        // height the view gives it (`scroll_to` stops at the content's end).
        let (offset, seen) = list.scroll;
        let height = if seen > 0.0 {
            seen
        } else {
            list_max_h(self.window.height)
        };
        let y = match list.active {
            Active::Row(i) => Some(row_top(&list.rows, i)),
            Active::Create => None,
        };
        let to = match y {
            None => 0.0,
            Some(y) if top => (y + ROW_H - height).max(0.0),
            Some(y) if y < offset => y,
            Some(y) if y + ROW_H > offset + height => y + ROW_H - height,
            Some(_) => return Task::none(),
        };
        operation::scroll_to(
            Id::new(LIST_ID),
            scrollable::AbsoluteOffset {
                x: None,
                y: Some(to.max(0.0)),
            },
        )
    }

    pub(super) fn list_scrolled(&mut self, offset: f32, height: f32) {
        if let Some(list) = self.branch_list_mut() {
            list.scroll = (offset, height);
        }
    }

    /// ↑ ↓ Page Up / Page Down (frozen while the question is open).
    pub(super) fn list_move(&mut self, up: bool, by: usize) -> Task<Message> {
        if self.popup_question() {
            return Task::none();
        }
        let create = self.list_create().is_some_and(|c| c.enabled);
        let Some(list) = self.branch_list_mut() else {
            return Task::none();
        };
        list.active = step(list.active, list.rows.len(), create, up, by);
        self.scroll_to_active(false)
    }

    /// A key of the selector (the field did not take it).
    pub(super) fn list_key(&mut self, key: &iced::keyboard::Key) -> Task<Message> {
        use iced::keyboard::{Key, key::Named};
        match key {
            Key::Named(Named::ArrowUp) => self.list_move(true, 1),
            Key::Named(Named::ArrowDown) => self.list_move(false, 1),
            Key::Named(Named::PageUp) => self.list_move(true, PAGE),
            Key::Named(Named::PageDown) => self.list_move(false, PAGE),
            Key::Named(Named::Enter) => self.list_submit(self.shift),
            _ => Task::none(),
        }
    }

    /// Esc in the selector with the question open: it is cancelled, the
    /// field focused again. `false`: no question.
    pub(super) fn list_escape(&mut self) -> Option<Task<Message>> {
        if self.popup_question() {
            self.branch_confirm = None;
            return Some(operation::focus(Id::new(NAME_ID)));
        }
        None
    }

    /// Click on a branch row.
    pub(super) fn list_pick(&mut self, i: usize) -> Task<Message> {
        if self.popup_question() {
            self.branch_confirm = None;
        }
        if let Some(list) = self.branch_list_mut() {
            list.active = Active::Row(i);
        }
        self.list_submit(false)
    }

    /// Click on the create row.
    pub(super) fn list_pick_create(&mut self) -> Task<Message> {
        if self.popup_question() {
            self.branch_confirm = None;
        }
        if let Some(list) = self.branch_list_mut() {
            list.active = Active::Create;
        }
        self.list_submit(false)
    }

    /// "Options…" (Shift+Enter): the form, its name the filter.
    pub(super) fn list_options(&mut self) -> Task<Message> {
        let Some(list) = self.branch_list() else {
            return Task::none();
        };
        let filter = list.filter.clone();
        if !self.list_create().is_some_and(|c| c.options || c.new) {
            return Task::none();
        }
        self.list_to_form(filter.clone(), filter)
    }

    /// The form from the selector (‹ and Esc come back with `filter`).
    fn list_to_form(&mut self, name: String, filter: String) -> Task<Message> {
        let task = self.open_new_branch(NewFrom::Head);
        if let Some(f) = self.new_branch_mut() {
            f.name = name;
            f.from_list = Some(filter);
        }
        self.refresh_new_branch_lost();
        task
    }

    /// Enter (`shift`: Shift+Enter) or a click on the active row.
    pub(super) fn list_submit(&mut self, shift: bool) -> Task<Message> {
        let Some(list) = self.branch_list() else {
            return Task::none();
        };
        if let Some(c) = self.branch_confirm.as_ref().filter(|c| c.popup) {
            // Never Enter for a switch that loses commits.
            return if enter_confirms(c) {
                self.update(Message::ConfirmSwitch)
            } else {
                Task::none()
            };
        }
        let filter = list.filter.clone();
        match list.active {
            Active::Create => {
                let Some(c) = self.list_create() else {
                    return Task::none();
                };
                if c.new {
                    if c.enabled {
                        return self.list_to_form(String::new(), filter);
                    }
                    Task::none()
                } else if shift {
                    self.list_options()
                } else if c.enabled {
                    self.list_create_switch(filter)
                } else {
                    Task::none()
                }
            }
            Active::Row(i) => {
                let Some(index) = list.rows.get(i).map(|row| row.ref_index) else {
                    return Task::none();
                };
                if shift {
                    // Shift+Enter means the create row's options only.
                    return Task::none();
                }
                self.list_switch(index)
            }
        }
    }

    /// Enter on a branch row: as T-016, the question under the row.
    fn list_switch(&mut self, index: usize) -> Task<Message> {
        let Some(plan) = self.switch_plan(index) else {
            return Task::none();
        };
        if plan.current {
            self.close_branch_popup();
            return match self.loaded().and_then(|l| l.data.head.target()) {
                Some(t) => self.update(Message::SelectCommit(t)),
                None => Task::none(),
            };
        }
        if let Some(path) = self.worktree_of(plan.target.local()) {
            self.close_branch_popup();
            return self.update(Message::OpenProject(path));
        }
        if self.switch_refused(&plan.target).is_some() {
            // The footer says why.
            return Task::none();
        }
        let task = self.ask_switch_in(index, true);
        if !self.branch_confirm.as_ref().is_some_and(|c| c.popup) {
            // Switched at once (a clean working tree).
            self.close_branch_popup();
            return task;
        }
        // The row at the top: the question under it in sight.
        let y = match self.branch_list() {
            Some(BranchList {
                active: Active::Row(i),
                rows,
                ..
            }) => row_top(rows, *i) - HEADER_H,
            _ => return task,
        };
        Task::batch([
            task,
            operation::scroll_to(
                Id::new(LIST_ID),
                scrollable::AbsoluteOffset {
                    x: None,
                    y: Some(y.max(0.0)),
                },
            ),
        ])
    }

    /// A new name + Enter: created from HEAD and switched to at once (HEAD
    /// does not move: nothing to ask, git cannot refuse).
    fn list_create_switch(&mut self, name: String) -> Task<Message> {
        let at = self.loaded().and_then(|l| {
            l.data
                .head
                .target()
                .and_then(|t| l.data.commits.get(t))
                .map(|c| c.short.clone())
        });
        self.new_branch_at = at;
        self.new_branch_then = None;
        self.close_branch_popup();
        self.run_switch(
            SwitchTarget::New {
                local: name,
                start: None,
            },
            false,
        )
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
            is_head: name == "feature/police",
            remote: remote.map(str::to_string),
        }
    }

    fn refs(locals: &[&str]) -> Vec<RefInfo> {
        let mut v: Vec<RefInfo> = locals.iter().map(|n| r(n, RefKind::Local, None)).collect();
        for n in [
            "origin/HEAD",
            "origin/docs/api",
            "origin/fix/login",
            "origin/release/1.4",
        ] {
            v.push(r(n, RefKind::Remote, Some("origin")));
        }
        v.push(r("v1.0", RefKind::Tag, None));
        v
    }

    const SIX: [&str; 6] = [
        "chore/deps",
        "docs/readme",
        "feature/couleurs",
        "feature/police",
        "fix/login",
        "main",
    ];

    fn names(refs: &[RefInfo], rows: &[ListRow]) -> Vec<(Section, String)> {
        rows.iter()
            .map(|row| (row.section, refs[row.ref_index].name.clone()))
            .collect()
    }

    #[test]
    fn sections_recent_local_then_remotes_not_local_yet() {
        let refs = refs(&SIX);
        let recent =
            ["feature/police", "main", "gone", "fix/login", "docs/readme"].map(str::to_string);
        let (rows, more) = list_rows(&refs, &recent, "");
        assert_eq!(more, 0);
        let got = names(&refs, &rows);
        // The current branch and a deleted one are no RECENT; 3 at most.
        assert_eq!(
            got[..3],
            [
                (Section::Recent, "main".to_string()),
                (Section::Recent, "fix/login".to_string()),
                (Section::Recent, "docs/readme".to_string()),
            ]
        );
        assert_eq!(got.iter().filter(|(s, _)| *s == Section::Local).count(), 6);
        // No origin/HEAD, no origin/fix/login (a local "fix/login"), no tag.
        let remotes: Vec<_> = got
            .iter()
            .filter(|(s, _)| *s == Section::Remote)
            .map(|(_, n)| n.as_str())
            .collect();
        assert_eq!(remotes, ["origin/docs/api", "origin/release/1.4"]);
        // Enter at opening: back to the previous branch.
        assert_eq!(first_active(&rows, &refs, "", true), Active::Row(0));
    }

    #[test]
    fn recent_only_beyond_five_local_branches() {
        let refs = refs(&SIX[..5]);
        let recent = ["main".to_string()];
        let (rows, _) = list_rows(&refs, &recent, "");
        assert!(rows.iter().all(|row| row.section != Section::Recent));
        // The first local branch but the current one.
        let active = first_active(&rows, &refs, "", true);
        assert_eq!(active, Active::Row(0));
    }

    #[test]
    fn filter_keeps_sections_and_finds_the_exact_name() {
        let refs = refs(&SIX);
        let recent = ["main".to_string()];
        let (rows, _) = list_rows(&refs, &recent, "LOG");
        assert_eq!(
            names(&refs, &rows),
            [(Section::Local, "fix/login".to_string())]
        );
        let (rows, _) = list_rows(&refs, &recent, "release/1.4");
        assert_eq!(
            first_active(&rows, &refs, "release/1.4", true),
            Active::Row(0)
        );
        let (rows, _) = list_rows(&refs, &recent, "i");
        let exact = first_active(&rows, &refs, "main", true);
        assert_eq!(
            exact,
            Active::Row(
                rows.iter()
                    .position(|row| refs[row.ref_index].name == "main")
                    .unwrap_or(99)
            )
        );
        let (rows, _) = list_rows(&refs, &recent, "dark-mode");
        assert!(rows.is_empty());
        assert_eq!(
            first_active(&rows, &refs, "dark-mode", true),
            Active::Create
        );
    }

    #[test]
    fn at_most_two_hundred_rows() {
        let many: Vec<String> = (0..250).map(|i| format!("b{i:03}")).collect();
        let many: Vec<&str> = many.iter().map(String::as_str).collect();
        let refs = refs(&many);
        let (rows, more) = list_rows(&refs, &[], "b");
        assert_eq!(rows.len(), MAX_ROWS);
        assert_eq!(more, 50);
    }

    #[test]
    fn arrows_skip_a_greyed_create_row_and_do_not_wrap() {
        assert_eq!(step(Active::Row(0), 3, true, true, 1), Active::Create);
        assert_eq!(step(Active::Row(0), 3, false, true, 1), Active::Row(0));
        assert_eq!(step(Active::Create, 3, true, true, 1), Active::Create);
        assert_eq!(step(Active::Row(2), 3, true, false, 1), Active::Row(2));
        assert_eq!(step(Active::Create, 3, true, false, 10), Active::Row(2));
        assert_eq!(step(Active::Create, 0, false, false, 1), Active::Create);
    }

    #[test]
    fn row_tops_count_the_headers() {
        let row = |section| ListRow {
            section,
            ref_index: 0,
        };
        let rows = [
            row(Section::Recent),
            row(Section::Local),
            row(Section::Local),
        ];
        assert!((row_top(&rows, 0) - HEADER_H).abs() < f32::EPSILON);
        assert!((row_top(&rows, 2) - (2.0 * HEADER_H + 2.0 * ROW_H)).abs() < f32::EPSILON);
    }

    #[test]
    fn the_active_branch_is_found_again_by_name_after_a_load() {
        let before = refs(&SIX);
        let recent = ["main".to_string()];
        let (rows, _) = list_rows(&before, &recent, "");
        // "main" active in LOCAL (not its RECENT twin).
        let i = rows
            .iter()
            .position(|r| r.section == Section::Local && before[r.ref_index].name == "main")
            .unwrap_or(99);
        let key = (rows[i].section, before[rows[i].ref_index].name.as_str());
        // A new branch "a" shifts every ref index by one.
        let mut names = vec!["a"];
        names.extend(SIX);
        let after = refs(&names);
        let (new_rows, _) = list_rows(&after, &recent, "");
        let k = kept_row(Some(key), &new_rows, &after).unwrap_or(99);
        assert_eq!(new_rows[k].section, Section::Local);
        assert_eq!(after[new_rows[k].ref_index].name, "main");
        // Gone from RECENT: the same name elsewhere.
        let k = kept_row(Some((Section::Recent, "main")), &new_rows[1..], &after);
        assert!(k.is_some());
        assert_eq!(
            kept_row(Some((Section::Local, "gone")), &new_rows, &after),
            None
        );
    }

    #[test]
    fn enter_never_confirms_a_switch_that_loses_commits() {
        let mut c = crate::app::BranchConfirm {
            ref_index: 0,
            name: "main".to_string(),
            oid: git2::Oid::ZERO_SHA1,
            hash: String::new(),
            lost: 0,
            target: crate::app::BranchTarget::Local { upstream: None },
            running: false,
            popup: true,
        };
        assert!(enter_confirms(&c));
        c.lost = 2;
        assert!(!enter_confirms(&c));
        c.lost = 0;
        c.running = true;
        assert!(!enter_confirms(&c));
        c.running = false;
        c.target = crate::app::BranchTarget::Switch(crate::app::SwitchAsk {
            target: crate::branch::SwitchTarget::Local {
                name: "main".to_string(),
            },
            homonym: None,
            carried: 1,
            refused: vec!["config.txt".to_string()],
        });
        assert!(!enter_confirms(&c));
    }

    #[test]
    fn create_row_states() {
        let refs = refs(&SIX);
        let row = |f: &str, b| create_row(f, &check_name(f, &refs, false), &refs, b);
        let new = row("", None);
        assert!(new.new && new.enabled);
        assert!(!row("", Some(Blocker::NoCommit)).enabled);
        let ok = row("dark-mode", None);
        assert!(ok.enabled && ok.options && ok.note.is_none());
        let exists = row("main", None);
        assert!(!exists.enabled && !exists.mark && exists.note.is_some());
        let bad = row("fix-bug?", None);
        assert!(!bad.enabled && bad.mark && bad.reason.is_some());
        let soft = row("fix/", None);
        assert!(!soft.enabled && !soft.mark && soft.soft && soft.note.is_none());
        let folder = row("feature", None);
        assert!(folder.mark && folder.note.is_some_and(|n| n.contains("feature/")));
        let merge = row("hot", Some(Blocker::Merge));
        assert!(!merge.enabled && merge.options && merge.note.is_some());
        assert!(row("", Some(Blocker::Merge)).enabled);
    }

    #[test]
    fn footer_says_what_enter_does() {
        if i18n::is_fr() {
            return;
        }
        let text = |a: EnterAction| footer_text(&a);
        assert_eq!(
            text(EnterAction::Switch("main".into())),
            ("Enter: switch to main".to_string(), None)
        );
        assert_eq!(
            text(EnterAction::Track("release/1.4".into())).0,
            "Enter: create release/1.4 tracking it and switch to it"
        );
        assert_eq!(
            text(EnterAction::Worktree("/p/wt".into())).0,
            "Enter: open worktree /p/wt"
        );
        assert_eq!(
            text(EnterAction::Question { lost: true }).0,
            "Enter disabled: confirm with the mouse"
        );
        assert_eq!(
            text(EnterAction::Blocked("busy".into(), FooterLevel::Warning)),
            ("busy".to_string(), Some(FooterLevel::Warning))
        );
    }
}
