//! Application state, messages and update logic (iced architecture).

use std::collections::{BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use git2::Oid;
use iced::keyboard::{self, Key, Modifiers, key::Named};
use iced::widget::{Id, operation, scrollable, text_editor};
use iced::{Element, Point, Size, Subscription, Task, event, mouse, window};

use crate::branch;
use crate::changes::{self, ChangeCount, Changes};
use crate::commit_rules::{self, Level, RuleError, Violation};
use crate::console::{self, Console};
use crate::format;
use crate::graph::{self, Graph};
use crate::i18n::{self, Lang};
use crate::merge::{self, MergeError, MergeState, Side};
use crate::picker;
use crate::remote::{self, RemoteOp};
use crate::repo::{self, CommitDetail, FileDiff, HeadState, RefKind, RepoData, RepoError};
use crate::rules_draft::{self, Draft};
use crate::settings::{self, Settings};
use crate::sizes::{self, Divider, Drag, Sizes};
use crate::theme;
use crate::ui;
use crate::worktree::{self, WorktreeInfo};

mod branch_list;
mod branch_popup;
mod branches;
mod editor;
mod merge_bar;
mod stash;
mod switch;
pub(crate) use branch_list::{
    Active, BranchList, EnterAction, FooterLevel, HEADER_H, LIST_ID as BRANCH_LIST_ID, ROW_H,
    Section, footer_text, list_max_h,
};
pub(crate) use branch_popup::{
    Base, BranchPopup, MsgLevel, NAME_ID, NameCheck, NewBranch, NewFrom, POPUP_TOP, POPUP_W,
    PopupMode, PopupMsg, check_message,
};
pub use branches::{BranchConfirm, BranchTarget};
pub use editor::{EditorMsg, EditorState};
pub(crate) use merge_bar::{Badge, MergeBar, no_source, short_ref};
pub use merge_bar::{MergeBarMsg, Outcome, RefChoice};
pub use stash::{STASH_BRANCH_ID, STASH_MESSAGE_ID, StashAsk, StashForm, StashMsg, StashView};
pub(crate) use stash::{push_opts, stash_ref};
pub use switch::{SwitchAsk, SwitchPlan};
pub(crate) use switch::{busy_reason, modified_files};

pub const LIST_ID: &str = "commit-list";
pub const SEARCH_ID: &str = "search-input";
pub const DIFF_ID: &str = "diff";
pub const DIFF_FILES_ID: &str = "diff-files";
/// Scroll of the diff of the Modifications screen.
pub const CHANGE_DIFF_ID: &str = "change-diff";
pub const CONFLICT_ID: &str = "conflict-body";
pub const COMMIT_ID: &str = "commit-subject";
pub const PR_TITLE_ID: &str = "pr-title";
pub const OPEN_ID: &str = "open-repo";
/// Scroll of the branches sidebar.
pub const SIDEBAR_ID: &str = "sidebar";
pub const THEME_MENU_ID: &str = "theme-menu";
pub const CHANGES_LIST_ID: &str = "changes-list";
pub const WIP_LIST_ID: &str = "wip-list";
pub const CONSOLE_ID: &str = "console-input";
pub const CONSOLE_OUT_ID: &str = "console-output";
fn busy_switch() -> &'static str {
    i18n::tr(
        "A network operation is in progress: wait for it to finish before switching projects.",
        "Une opération réseau est en cours : attendez sa fin pour changer de projet.",
    )
}
/// Two clicks on the same commit row within this delay: a double-click.
const DOUBLE_CLICK: Duration = Duration::from_millis(500);

/// Smallest window (logical px).
const MIN_WINDOW: Size = Size::new(1060.0, 520.0);

/// `path`: the folder given on the command line, if any.
pub fn run(path: Option<PathBuf>) -> iced::Result {
    let saved = settings::load();
    #[cfg(target_os = "linux")]
    let platform_specific = iced::window::settings::PlatformSpecific {
        application_id: "oxtree".to_string(),
        ..iced::window::settings::PlatformSpecific::default()
    };
    #[cfg(not(target_os = "linux"))]
    let platform_specific = iced::window::settings::PlatformSpecific::default();

    let window = iced::window::Settings {
        // As the window was when last closed.
        size: saved
            .window
            .map_or(Size::new(1280.0, 800.0), |s| s.max(MIN_WINDOW)),
        maximized: saved.maximized,
        min_size: Some(MIN_WINDOW),
        icon: iced::window::icon::from_rgba(crate::logo::rgba(64), 64, 64).ok(),
        // Closing first writes the window size (`Message::CloseRequested`).
        exit_on_close_request: false,
        platform_specific,
        ..iced::window::Settings::default()
    };
    let mut app = iced::application(
        move || App::boot(path.clone(), saved.clone()),
        App::update,
        App::view,
    )
    // First: `settings` replaces the default font and the fonts set below.
    .settings(iced::Settings {
        default_text_size: theme::TEXT_DEFAULT.into(),
        ..iced::Settings::default()
    })
    .title(App::title)
    .theme(App::theme)
    .subscription(App::subscription)
    .default_font(theme::SANS)
    .window(window);
    for font in theme::FONT_FILES {
        app = app.font(font);
    }
    app.run()
}

/// Everything computed once the repository is loaded.
pub struct Loaded {
    pub data: Arc<RepoData>,
    pub graph: Graph,
    pub head_ancestors: HashSet<usize>,
    /// First-parent chain of HEAD (the mainline).
    pub head_chain: HashSet<usize>,
    /// Children of each commit (inverse of `parents`).
    pub children: Vec<Vec<usize>>,
    /// Repository folder name and its shortened parent ("~/Projets/").
    pub repo_name: String,
    pub repo_parent: String,
    /// Merge in progress (conflict screen), read with the history.
    pub merge: Option<MergeState>,
    /// "Branche courante seule" view: commits that impact HEAD's branch.
    pub focus: Focus,
}

/// Commits that impact the current branch: its history (branches merged into
/// it included) and its upstream's (what a pull would bring), with their own
/// graph layout so that the lines stay right.
pub struct Focus {
    /// Sorted commit indices.
    pub rows: Vec<usize>,
    pub graph: Graph,
}

impl Focus {
    pub fn contains(&self, commit: usize) -> bool {
        self.rows.binary_search(&commit).is_ok()
    }
}

pub enum LoadState {
    Loading,
    Failed(String),
    Ready(Box<Loaded>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Period {
    All,
    Week,
    Month,
    Quarter,
    Year,
}

impl Period {
    pub const ALL: [Period; 5] = [
        Period::All,
        Period::Week,
        Period::Month,
        Period::Quarter,
        Period::Year,
    ];

    pub fn days(self) -> Option<i64> {
        match self {
            Period::All => None,
            Period::Week => Some(7),
            Period::Month => Some(30),
            Period::Quarter => Some(90),
            Period::Year => Some(365),
        }
    }
}

impl std::fmt::Display for Period {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Period::All => i18n::tr("since: anytime", "depuis : toujours"),
            Period::Week => i18n::tr("since: 7 days", "depuis : 7 jours"),
            Period::Month => i18n::tr("since: 30 days", "depuis : 30 jours"),
            Period::Quarter => i18n::tr("since: 90 days", "depuis : 90 jours"),
            Period::Year => i18n::tr("since: 1 year", "depuis : 1 an"),
        })
    }
}

/// The list ↑/↓ move in: the last one clicked (the graph by default).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ListFocus {
    #[default]
    Graph,
    /// Branches, tags of the left pane.
    Sidebar,
    /// Files of the selected commit's detail.
    DetailFiles,
    /// Files of the Modifications screen.
    Changes,
    /// Files of the "Uncommitted changes" panel.
    WipFiles,
    /// Themes of the Settings screen.
    Themes,
}

/// Lists whose scroll is followed, so that ↑/↓ keep the row reached in
/// sight without moving the list at each step.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScrollList {
    ThemeMenu,
    Sidebar,
    Changes,
    /// The files above the diff of the "Uncommitted changes" panel.
    Wip,
}

impl ScrollList {
    fn id(self) -> &'static str {
        match self {
            ScrollList::ThemeMenu => THEME_MENU_ID,
            ScrollList::Sidebar => SIDEBAR_ID,
            ScrollList::Changes => CHANGES_LIST_ID,
            ScrollList::Wip => WIP_LIST_ID,
        }
    }
}

/// Offset to scroll to so that the row at `y` (height `h`) shows in a
/// viewport at `offset` of height `seen`; `None` when it already shows.
fn keep_in_view(y: f32, h: f32, offset: f32, seen: f32) -> Option<f32> {
    if y < offset {
        Some(y)
    } else if y + h > offset + seen {
        Some((y + h - seen).max(0.0))
    } else {
        None
    }
}

/// How the full-window diff shows a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DiffLayout {
    /// Old and new lines one under the other.
    #[default]
    Unified,
    /// Old file on the left, new file on the right.
    Split,
}

/// A scrolled diff that has a minimap: a commit's (`DIFF_ID`) or the
/// Modifications screen's (`CHANGE_DIFF_ID`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffScroll {
    Commit,
    Changes,
}

impl DiffScroll {
    pub fn id(self) -> &'static str {
        match self {
            DiffScroll::Commit => DIFF_ID,
            DiffScroll::Changes => CHANGE_DIFF_ID,
        }
    }
}

/// Where a diff's scroll stands (px): offset, visible height, content height.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ScrollView {
    pub offset: f32,
    pub height: f32,
    pub content: f32,
}

impl ScrollView {
    pub fn of(v: &scrollable::Viewport) -> Self {
        ScrollView {
            offset: v.absolute_offset().y,
            height: v.bounds().height,
            content: v.content_bounds().height,
        }
    }

    /// The content is taller than the pane: it scrolls.
    pub fn scrolls(&self) -> bool {
        self.content > self.height + 1.0
    }
}

/// Layout of the conflict screen (both share the same resolution state).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ConflictsView {
    /// One card per conflict.
    #[default]
    Stacked,
    /// Whole file: mine | result | theirs.
    Columns,
}

/// Action waiting for the user's confirmation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Confirm {
    Commit,
    Abort,
}

/// Choice offered by the buttons of the stacked view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    Ours,
    Theirs,
    Both,
    Reset,
}

#[derive(Default)]
pub struct Search {
    pub open: bool,
    pub query: String,
    pub author: String,
    pub path_input: String,
    /// Applied path filter and its matching commits (None while computing).
    pub path_filter: Option<(String, Option<Arc<HashSet<usize>>>)>,
    pub period: Option<Period>,
    pub hide: bool,
    /// Matching commit indices, in row order. `None` when no search is active.
    pub results: Option<Arc<Vec<usize>>>,
    /// Position of the current result in `results`.
    pub current: Option<usize>,
    pub generation: u64,
    pub busy: bool,
}

impl Search {
    pub fn is_active(&self) -> bool {
        !self.query.trim().is_empty()
            || !self.author.trim().is_empty()
            || self.path_filter.is_some()
            || self.period.is_some_and(|p| p != Period::All)
    }
}

pub struct Highlight {
    pub ref_index: usize,
    pub chain: HashSet<usize>,
    pub fork: Option<usize>,
    /// Commits of the branch not on HEAD's mainline.
    pub own_commits: usize,
    /// Branch tip already reachable from HEAD.
    pub merged: bool,
}

pub struct App {
    pub path: PathBuf,
    /// Started without a folder and nothing opened yet: the failure screen
    /// is a welcome screen ("Ouvrir un dépôt git").
    pub implicit: bool,
    /// Repositories opened, most recent first (saved, "Projets" screen).
    pub projects: Vec<PathBuf>,
    /// "Projets" screen open over a loaded repository.
    pub projects_open: bool,
    /// "Settings" screen open (over any screen with the top bar).
    pub(crate) settings_open: bool,
    /// Why the last save of the settings failed (shown on that screen);
    /// cleared by the next successful save.
    pub(crate) settings_error: Option<String>,
    /// Why the last project could not be opened (shown on that screen).
    pub projects_error: Option<String>,
    /// The folder just refused for not being a repository: a repository can
    /// be created in it.
    pub init_offer: Option<PathBuf>,
    /// `git init` is running.
    pub initing: bool,
    /// Projects whose folder no longer exists (checked when the screen opens).
    pub projects_missing: HashSet<PathBuf>,
    /// Folder dialog open, or a folder being checked before opening it.
    pub picking: bool,
    pub opening: bool,
    /// Folder typed on the "Projets" screen.
    pub open_input: String,
    /// Home folder, to shorten the paths shown ("~\Projets").
    pub home: Option<String>,
    pub state: LoadState,
    pub now: i64,
    pub selected: Option<usize>,
    /// The "Uncommitted changes" row is selected (T-015): `selected` is then
    /// `None`, the detail panel shows its summary.
    pub(crate) wip_selected: bool,
    /// A commit was started with that row selected: if the status comes
    /// back empty before the history, the selection waits for the history
    /// (then goes to the new commit) instead of the old HEAD.
    wip_after_commit: bool,
    /// MERGE_HEAD's commit during a merge (second parent of the next
    /// commit), found once per history read.
    pub(crate) merge_parent: Option<usize>,
    pub detail_open: bool,
    /// Full-window diff view (files on the left, diff on the right).
    pub diff_full: bool,
    pub diff_layout: DiffLayout,
    pub detail: Option<Result<CommitDetail, RepoError>>,
    /// Branches (local and remote) whose tip contains the selected commit.
    pub branches: Vec<String>,
    pub selected_file: Option<usize>,
    pub file_diff: Option<Result<FileDiff, RepoError>>,
    pub copied: bool,
    pub scroll_y: f32,
    pub viewport_h: f32,
    pub sidebar_open: bool,
    pub ref_filter: String,
    pub highlight: Option<Highlight>,
    pub search: Search,
    pub shift: bool,
    /// Window size (logical px), for the panel widths and the list columns.
    pub window: Size,
    /// Sizes changed by dragging the dividers, the drag in progress and the
    /// divider under the cursor (highlighted).
    pub sizes: Sizes,
    /// Window size to restore next time (the last normal one: not maximized).
    window_size: Option<Size>,
    window_maximized: bool,
    pub drag: Option<Drag>,
    pub hovered_divider: Option<Divider>,
    /// Last click on a row of the list (rows are buttons: no double-click event).
    pub(crate) last_click: Option<(ListRow, Instant)>,
    pub merge: Option<MergeState>,
    pub conflicts_open: bool,
    /// Kept for the whole session (not saved on disk).
    pub conflicts_view: ConflictsView,
    pub conflict_file: usize,
    /// Current conflict of the file (previous / next buttons of the columns view).
    pub conflict_cursor: usize,
    pub confirm: Option<Confirm>,
    pub merge_error: Option<String>,
    /// Fetch / pull / push running.
    pub remote_busy: Option<RemoteOp>,
    /// Result of the last remote operation (shown under the top bar).
    pub remote_notice: Option<(bool, String)>,
    /// Sidebar: only local branches that also exist on the remote.
    pub only_origin: bool,
    /// Graph: only the commits that impact the current branch (`Loaded::focus`).
    pub only_current: bool,
    /// "Modifications" screen: working tree changes and commit form.
    pub changes_open: bool,
    pub changes: Option<Changes>,
    /// Files changed and conflicted, of the last successful status read
    /// (the badge of the "Changes" button); `None` before it or after a
    /// failed read.
    pub(crate) change_count: Option<ChangeCount>,
    /// Status reads: one at a time, later requests merged.
    changes_read: Reread,
    /// Selected file (path, staged?) and its diff.
    pub change_sel: Option<(String, bool)>,
    pub change_diff: Option<Result<FileDiff, RepoError>>,
    /// Lines of that diff are being staged: it stays on screen (no flash, the
    /// scroll position is kept) until it is read again, but its lines can no
    /// longer be picked (they would be shifted).
    pub diff_stale: bool,
    /// Bumped each time that diff gets other lines: its rows are keyed by it,
    /// so that iced gives them a fresh hover state. Otherwise the line that
    /// slides under a still cursor (after a block is staged) keeps the state
    /// of the one it replaces and never reports the cursor entering it.
    pub diff_gen: u64,
    /// Scroll of the commit diff and of the Modifications diff, as last
    /// reported (their minimaps).
    pub diff_view: Option<ScrollView>,
    pub change_view: Option<ScrollView>,
    /// Conflicted file that still holds conflict markers: staging it as it is
    /// waits for a confirmation.
    pub mark_confirm: Option<String>,
    /// The conflict screen was opened from the Modifications screen: going
    /// back returns there.
    pub conflicts_from_changes: bool,
    /// The cursor is over the changed files lists: the tree shows all its
    /// guide lines (issue #12).
    pub changes_list_hover: bool,
    /// Row of the changed files lists under the cursor (staged list?, file
    /// or folder path): it shows its actions, as in VS Code.
    pub change_row_hover: Option<(bool, String)>,
    /// Unstaged row whose "discard changes" awaits a confirmation: its path
    /// (file or folder) and the files it would reset.
    pub discard_confirm: Option<(String, Vec<String>)>,
    /// Lines checked in that diff (indices in its lines), to stage part of a file.
    pub line_pick: BTreeSet<usize>,
    /// Changed line under the cursor (its whole block lights up).
    pub pick_hover: Option<usize>,
    /// Last line clicked alone: Shift+click picks the range from it.
    pub pick_anchor: Option<usize>,
    /// Changed files as a folder tree (saved in the settings).
    pub changes_tree: bool,
    /// Interface language (saved in the settings; `i18n::lang()` reads it).
    pub lang: Lang,
    /// Colour theme (saved in the settings; `theme::p()` reads it).
    pub theme_name: theme::ThemeName,
    /// The theme menu of the status bar is open.
    pub theme_menu: bool,
    /// Theme in use when the menu opened: Escape goes back to it after ↑/↓
    /// tried others.
    pub theme_before_menu: Option<theme::ThemeName>,
    /// The list ↑/↓ move in: the last one clicked.
    pub list_focus: ListFocus,
    /// Offset and visible height of the theme menu, the sidebar and the
    /// Modifications files (`ScrollList` order); 0 high until reported.
    list_scroll: [(f32, f32); 4],
    /// The branch popup (T-020, T-021), when open.
    pub branch_popup: Option<BranchPopup>,
    /// Width of the project button of the top bar, read from the layout:
    /// the branch button, and the popup under it, start after it.
    pub popup_anchor: f32,
    /// Short hash of the base of the branch being created (its notice),
    /// and the branch to offer after it ("Create a branch here first").
    new_branch_at: Option<String>,
    new_branch_then: Option<String>,
    /// Worktrees of the open repository (Projets screen), once read.
    pub worktrees: Option<Result<Vec<WorktreeInfo>, String>>,
    /// "Nouveau worktree" form: branch and folder.
    pub wt_branch: String,
    pub wt_path: String,
    /// The folder was typed: it no longer follows the branch name.
    pub wt_path_edited: bool,
    pub wt_busy: bool,
    /// Worktree whose deletion awaits a confirmation (its name).
    pub wt_confirm: Option<String>,
    /// Outcome of the last worktree action: (success?, message).
    pub wt_notice: Option<(bool, String)>,
    /// Folded folders of that tree: (staged list?, folder path).
    pub collapsed: HashSet<(bool, String)>,
    pub commit_subject: String,
    pub commit_body: text_editor::Content,
    /// Form content saved when "amend" is ticked, restored when unticked.
    pub draft_before_amend: Option<(String, String)>,
    pub amend: bool,
    pub changes_error: Option<String>,
    /// Rules of `.oxtree/commit-rules` the message breaks (kept up to date
    /// on each edit, never computed in `view`).
    pub violations: Vec<Violation>,
    /// The "Commit rules" screen (editor of `.oxtree/commit-rules`), when open.
    pub rules_editor: Option<RulesEditor>,
    /// The commit subject has the focus (as far as known: set by typing in
    /// it, cleared by a click elsewhere): its Tab completion is shown.
    pub subject_focused: bool,
    /// What Tab adds to the subject (kept with the violations).
    pub completion: Option<String>,
    /// Enforcement chosen on this computer, per project (settings).
    pub commit_enforcement: Vec<(PathBuf, Level)>,
    /// Branch the description was last pre-filled for, and the text put:
    /// cleared by hand, it is not filled again until the branch changes or a
    /// commit is made; left untouched, it follows the branch.
    prefilled_for: Option<(Option<String>, String)>,
    /// "Pull request" form.
    pub pr_open: bool,
    pub pr_title: String,
    pub pr_body: text_editor::Content,
    pub pr_base: String,
    /// Branch the PR title was filled for.
    pub pr_branch: String,
    /// What the notice offers next (open the PR, create one).
    pub notice_action: Option<NoticeAction>,
    /// Identifies the current notice (a late timer must not close a newer one).
    pub notice_id: u64,
    /// What runs, shown in place of the notice until its result replaces it
    /// ("Switching to x…"): with the `notice_id` it was set for.
    pub notice_wait: Option<(u64, String)>,
    /// Sidebar ref row under the cursor (index into `refs`): it shows its ✕.
    pub ref_row_hover: Option<usize>,
    /// Branch whose deletion awaits a confirmation (inline, under its row).
    pub branch_confirm: Option<BranchConfirm>,
    /// A local branch is being deleted, restored or switched to, or a
    /// commit runs (`committing`).
    pub branch_busy: bool,
    /// That operation is a switch (its button reads "Switching…").
    pub switching: bool,
    /// That operation is `git commit` (commit form or merge conclusion;
    /// hooks may take seconds): its button reads "Committing…".
    pub committing: bool,
    /// Local branch that switch lands on.
    pub switch_name: Option<String>,
    /// Short hash of the detached HEAD a switch leaves with commits on no
    /// branch (told in the success notice).
    switch_orphans: Option<String>,
    /// A switch succeeded: select HEAD once the graph is read again.
    select_head_on_load: bool,
    /// Last click on a ref row of the sidebar (double-click: switch).
    last_ref_click: Option<(usize, Instant)>,
    /// Ref of the sidebar ↑/↓ start from: the last one clicked or reached.
    ref_cursor: Option<usize>,
    /// Last file clicked in the "Uncommitted changes" panel (double click).
    last_wip_click: Option<((String, bool), Instant)>,
    /// Merge bar (T-014), open in place of the highlight bar.
    pub(crate) merge_bar: Option<MergeBar>,
    /// Branch checked out before a merge that stopped on conflicts: "Back
    /// to x" is offered once that merge is committed or aborted.
    merge_return: Option<String>,
    /// The merge being ended is committed (not aborted): its notice.
    merge_ending_commit: bool,
    /// A merge just made: select its commit once the graph is read again.
    select_on_load: Option<Oid>,
    /// A merge just stopped on conflicts: open their screen on load.
    conflicts_on_load: bool,
    /// "Open files with" and the editors found for it.
    pub(crate) editor: EditorState,
    /// Git console panel (Ctrl+`).
    pub console: Console,
    /// The stash shown in the detail panel (`selected` is then `None`),
    /// and its files once read.
    pub stash_selected: Option<Oid>,
    pub stash_view: Option<StashView>,
    /// The "Stash changes" form, open in the detail panel.
    pub stash_form: Option<StashForm>,
    /// A question about stashes (drop, drop all, branch name).
    pub stash_ask: Option<StashAsk>,
    /// Stash row of the sidebar under the cursor (its actions show).
    pub stash_hover: Option<Oid>,
    /// The stash a running action is about (its notice names it).
    stash_target: Option<Oid>,
    /// The switch running was "Stash and switch" (its notice says so).
    stash_switched: bool,
}

#[derive(Debug, Clone)]
pub enum NoticeAction {
    Url(String),
    CreatePr,
    /// A local branch was deleted: put it back (same tip, same upstream).
    Restore {
        name: String,
        oid: Oid,
        upstream: Option<branch::Tracking>,
    },
    /// The file did not open with the chosen editor: "Open Settings".
    EditorSettings,
    /// Commits left on no branch by a switch: "Copy hash".
    CopyHash(String),
    /// A success notice kept for its detail (git's warning): "Copy message".
    CopyMessage,
    /// A refused commit: "Copy output" (git's and the hooks' output).
    CopyOutput(String),
    /// After a switch: back to the branch checked out before.
    SwitchBack(String),
    /// A branch created without switching: "Switch to it".
    SwitchTo(String),
    /// A branch created first from a detached HEAD: "Switch to y", the
    /// branch asked for before.
    SwitchToThen(String),
    /// A switch refused because of local changes: "Open Changes".
    OpenChanges,
    /// A switch refused because the branch is checked out there: open
    /// that worktree as the project.
    OpenWorktree(PathBuf),
    /// A stash just dropped: "Undo" puts it back (its commit, its message).
    RestoreStash(Oid, String),
    /// Back on a branch left with "Stash and switch": "Pop stash@{n}".
    PopStash(Oid, String),
}

#[derive(Debug, Clone)]
pub enum Message {
    /// Repository asked for, and the result (a late result for another
    /// repository is dropped).
    Loaded(PathBuf, Arc<Result<Loaded, RepoError>>),
    Scrolled(scrollable::Viewport),
    /// A list ↑/↓ keep in sight scrolled: its offset and visible height.
    ListScrolled(ScrollList, f32, f32),
    SelectRow(usize),
    /// Click on the "Uncommitted changes" row (double-click: `OpenChanges`).
    SelectWip,
    /// A file of that row's summary: the Modifications screen on it.
    OpenChangesAt(String, bool),
    /// Click on a file of the "Uncommitted changes" panel: its diff below
    /// (a double click opens Modifications on it).
    WipFileClicked(String, bool),
    SelectCommit(usize),
    Key(Key, Modifiers),
    ModifiersChanged(Modifiers),
    WindowResized(Size),
    Escape,
    DetailLoaded(Arc<Result<CommitDetail, RepoError>>),
    SelectFile(usize),
    OpenDiffFull,
    SetDiffLayout(DiffLayout),
    CloseDiff,
    DragStart(Divider),
    DragMove(Point),
    DragEnd,
    ResetSize(Divider),
    DividerHover(Option<Divider>),
    FileDiffLoaded(Arc<Result<FileDiff, RepoError>>),
    CopyHash,
    CloseDetail,
    ToggleSidebar,
    RefFilterChanged(String),
    RefClicked(usize),
    ClearHighlight,
    OpenSearch,
    ToggleSearch,
    CloseSearch,
    QueryChanged(String),
    AuthorChanged(String),
    PathInputChanged(String),
    ApplyPath,
    ClearPath,
    PeriodChanged(Period),
    HideToggled(bool),
    SearchSubmit,
    NextResult,
    PrevResult,
    SearchDone(u64, Arc<Vec<usize>>),
    PathFilterDone(String, Arc<Result<HashSet<usize>, RepoError>>),
    Reload,
    OpenConflicts,
    CloseConflicts,
    SetConflictsView(ConflictsView),
    ConflictSelectFile(usize),
    ConflictChoose(usize, usize, Choice),
    ConflictSend(usize, usize, Side),
    ConflictWrite(usize),
    ConflictNav(isize),
    AskCommit,
    AskAbort,
    CancelConfirm,
    ConfirmYes,
    MergeDone(Result<(), MergeError>),
    DismissError,
    RemoteRun(RemoteOp),
    RemoteDone(RemoteOp, Result<String, String>),
    DismissRemote,
    ToggleOnlyOrigin,
    ToggleOnlyCurrent,
    /// Ticket of the save (`settings::ticket`) and its result.
    SettingsSaved(u64, Result<(), String>),
    /// Opens or closes the "Settings" screen (gear, Ctrl+,).
    ToggleSettings,
    CloseSettings,
    /// Every panel and column back to its default size.
    ResetSizes,
    /// Shows the folder of `settings.ini` in the file manager.
    OpenSettingsFolder,
    SettingsFolderFailed(String),
    OpenInputChanged(String),
    OpenRepo,
    OpenProjects,
    CloseProjects,
    PickFolder,
    FolderPicked(Result<Option<PathBuf>, String>),
    OpenProject(PathBuf),
    ProjectChecked(Result<PathBuf, (String, Option<PathBuf>)>),
    /// "Create a repository here": `git init` in the folder that has none.
    InitRepo(PathBuf),
    InitDone(Result<PathBuf, String>),
    /// "Cancel" of the offer to create a repository.
    DismissInit,
    ProjectsChecked(HashSet<PathBuf>),
    RemoveProject(PathBuf),
    OpenChanges,
    CloseChanges,
    /// Ctrl+Shift+G: opens the Modifications screen, or closes it.
    ToggleChanges,
    /// Status of the working tree (the folder it was read from).
    ChangesLoaded(PathBuf, Arc<Result<Changes, RepoError>>),
    ChangeSelect(String, bool),
    ChangeDiffLoaded(String, bool, Arc<Result<FileDiff, RepoError>>),
    Stage(Vec<String>),
    Unstage(Vec<String>),
    /// Changed files as a tree (true) or a list.
    SetChangesTree(bool),
    SetLang(Lang),
    SetTheme(theme::ThemeName),
    /// Theme menu of the status bar.
    ToggleThemeMenu,
    CloseThemeMenu,
    /// Close button of the window (or Alt+F4): the settings are written first.
    CloseRequested(window::Id),
    /// The window was maximized?: write the settings and quit.
    CloseWindow(bool),
    /// Worktrees read for this working tree.
    WorktreesLoaded(PathBuf, Result<Vec<WorktreeInfo>, String>),
    WtBranchChanged(String),
    WtPathChanged(String),
    CreateWorktree,
    /// (working tree it was asked from, result).
    WorktreeCreated(PathBuf, Result<PathBuf, String>),
    /// Ask to confirm the deletion of a worktree (its name).
    AskRemoveWorktree(String),
    CancelRemoveWorktree,
    RemoveWorktree(String),
    WorktreeRemoved(PathBuf, Result<(), String>),
    /// Fold / unfold a folder of that tree: (staged list?, folder path).
    ToggleFolder(bool, String),
    /// Pick / unpick a line of the Modifications diff (Shift: the range from
    /// the anchor line).
    PickLine(usize),
    /// The cursor enters / leaves that changed line: its block lights up and
    /// shows its "Stager ces N lignes" button.
    PickHover(usize),
    PickUnhover(usize),
    ClearPick,
    /// Stage (or unstage) the checked lines.
    ApplyPicked,
    /// Stage (or unstage) these lines (a whole block).
    ApplyLines(Vec<changes::Picked>),
    /// Mark a conflicted file resolved as it is (stage it), once checked for
    /// conflict markers left in it.
    MarkResolved(String),
    MarkChecked(String, Result<bool, String>),
    /// Markers are left: stage it all the same / do not.
    MarkResolvedAnyway(String),
    CancelMarkResolved,
    /// Open the conflict screen on this file (Modifications screen).
    ResolveConflict(String),
    /// The cursor enters / leaves the changed files lists (tree guides).
    ChangesListHover(bool),
    /// The cursor enters (`true`) / leaves a row of those lists (staged
    /// list?, file or folder path).
    ChangeRowHover(bool, String, bool),
    /// Open a changed file with the chosen editor.
    OpenChangedFile(String),
    /// Choosing and starting the editor (`app/editor.rs`).
    Editor(EditorMsg),
    /// "Discard changes" on a row (its path, the files): asks to confirm.
    AskDiscard(String, Vec<String>),
    CancelDiscard,
    ConfirmDiscard,
    /// A diff was scrolled, or its content changed size.
    DiffScrolled(DiffScroll, ScrollView),
    /// Click or drag on a minimap: scroll that diff to this offset (px).
    MinimapScroll(DiffScroll, f32),
    SubjectChanged(String),
    BodyAction(text_editor::Action),
    WindowFocused,
    /// Nothing to do (a background task with no result to show).
    Noop,
    NoticeExpired(u64),
    CopyText(String),
    OpenUrl(String),
    UrlFailed(String),
    ToggleAmend,
    DismissChangesError,
    OpenPr,
    ClosePr,
    PrTitleChanged(String),
    PrBodyAction(text_editor::Action),
    PrBaseChanged(String),
    DoCommit,
    /// Enforcement on this computer for the open project (`None`: the file's).
    SetCommitEnforcement(Option<Level>),
    /// Opens the commit rules editor (`true`: from Settings, back goes there).
    OpenRules(bool),
    /// The rules file of the project at the path (an answer for a project
    /// left since is dropped).
    RulesLoaded(PathBuf, Result<Option<String>, String>),
    /// "Add rules" of a project without a rules file.
    RulesStartNew,
    RulesEdit(rules_draft::Field),
    RulesToggleAdvanced,
    /// "Cancel": back to the values of the file.
    RulesRevert,
    SaveRules,
    /// The text and the draft written in the project at the path, or why
    /// they could not be.
    RulesSaved(PathBuf, Result<(String, Draft), String>),
    /// Back / Esc: asks first when there are unsaved changes.
    CloseRules,
    /// Answer to "Leave without saving?" (`true`: leave).
    RulesLeave(bool),
    /// Tab with no field taking it: completes the commit subject.
    TabPressed,
    /// The subject still has the focus (`TabPressed`): complete it.
    CompleteSubject(bool),
    /// A mouse button went down somewhere (the subject may lose the focus).
    MousePressed,
    SubjectFocus(bool),
    /// Result of a stage / unstage / discard.
    ChangesOpDone(Result<(), String>),
    /// Result of `git commit` from the commit form.
    /// The repository, the subject and amend of that commit come back
    /// with it: the form may have changed meanwhile.
    CommitDone(PathBuf, String, bool, Result<(), changes::CommitError>),
    /// The cursor enters (`true`) / leaves a ref row of the sidebar.
    RefRowHover(usize, bool),
    /// ✕ of a branch row (or Del on the highlighted one): asks to confirm.
    AskDeleteBranch(usize),
    CancelDeleteBranch,
    ConfirmDeleteBranch,
    /// (working tree it was asked from, branch, short hash, result).
    BranchDeleted(PathBuf, String, String, Result<branch::Deleted, String>),
    /// (remote, branch, git's output or error).
    RemoteBranchDeleted(String, String, Result<String, String>),
    /// "Restore" of the notice that follows a local deletion.
    RestoreBranch,
    BranchRestored(PathBuf, String, Result<(), String>),
    /// Switch to the branch of a ref row ("Switch", double-click).
    SwitchBranch(usize),
    /// "Switch" of the question asked before a switch.
    ConfirmSwitch,
    /// (working tree it was asked from, branch, branch left, result).
    BranchSwitched(
        PathBuf,
        String,
        Option<String>,
        Result<branch::Switched, branch::SwitchError>,
    ),
    /// "Back to x" of the notice that follows a switch.
    SwitchBack(String),
    /// Merge bar (T-014).
    MergeBar(MergeBarMsg),
    /// "Merge…" of the top bar (Ctrl+Shift+M): opens or closes the bar.
    ToggleMergeBar,
    /// The branch popup (T-020).
    BranchPopup(PopupMsg),
    /// Show / hide the git console.
    ToggleConsole,
    /// Git console: open when the app starts, or not (setting).
    ToggleConsoleAtLaunch,
    /// Git console: completion list while typing, or only on Tab.
    ToggleConsoleSuggest,
    /// Git console: full window / docked at the bottom.
    ConsoleFull,
    ConsoleInput(String),
    ConsoleSubmit,
    /// Click on an item of the completion list.
    ConsolePick(usize),
    ConsoleClear,
    /// Click in the panel: the cursor goes to the prompt.
    ConsoleFocus,
    /// Button released in the panel: the cursor goes to the prompt, unless
    /// output text was just selected.
    ConsoleRelease,
    /// Selection, scroll… in the output (it is read-only).
    ConsoleOut(text_editor::Action),
    /// Cursor moved while selecting output text (window coordinates).
    ConsoleSelectMove(Point),
    ConsoleSelectEnd,
    /// Selection held past the output's edge: scroll one step.
    ConsoleSelectTick,
    /// That step done: where the selection now ends, and whether to go on.
    ConsoleSelectStep(Option<SelectStep>),
    /// A key the console may take (Tab, ↑, ↓, Ctrl+L), and whether its input
    /// has the focus (otherwise the key goes to the screen).
    ConsoleKey(Key, Modifiers, bool),
    /// What completion knows of that working tree.
    ConsoleContext(PathBuf, Arc<Result<console::Context, String>>),
    /// A command finished in that working tree: may it have changed the
    /// repository?, its output.
    ConsoleDone(PathBuf, bool, Arc<console::Output>),
    /// Stashes: form, detail, actions.
    Stash(StashMsg),
}

impl std::fmt::Debug for Loaded {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Loaded({} commits)", self.data.commits.len())
    }
}

/// Keys the console takes when its input has the focus.
fn is_console_key(key: &Key, modifiers: Modifiers) -> bool {
    match key.as_ref() {
        Key::Named(Named::Tab | Named::ArrowUp | Named::ArrowDown) => true,
        Key::Character("l") => modifiers.command(),
        _ => false,
    }
}

/// Runs blocking work on a dedicated thread and resolves with its result.
/// One auto-scroll step of a selection held past the output's edge.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SelectStep {
    /// Where the selection now ends, in the output text's coordinates.
    pub drag: Point,
}

/// Finds the console output; if the pointer is above or below it, scrolls
/// it (faster further away) and gives where the selection ends: the edge
/// line, under the pointer's column.
struct SelectScroll {
    target: Id,
    pointer: Point,
    step: Option<SelectStep>,
}

impl iced::advanced::widget::Operation<Option<SelectStep>> for SelectScroll {
    fn traverse(
        &mut self,
        operate: &mut dyn FnMut(&mut dyn iced::advanced::widget::Operation<Option<SelectStep>>),
    ) {
        operate(self);
    }

    fn scrollable(
        &mut self,
        id: Option<&iced::advanced::widget::Id>,
        bounds: iced::Rectangle,
        content_bounds: iced::Rectangle,
        translation: iced::Vector,
        state: &mut dyn iced::advanced::widget::operation::Scrollable,
    ) {
        if id != Some(&self.target) {
            return;
        }
        let p = self.pointer;
        let bottom = bounds.y + bounds.height;
        let past = if p.y > bottom {
            p.y - bottom
        } else if p.y < bounds.y {
            p.y - bounds.y
        } else {
            0.0
        };
        if past == 0.0 {
            return;
        }
        let max_top = (content_bounds.height - bounds.height).max(0.0);
        let step = (past.abs() / 2.0).clamp(4.0, 40.0).copysign(past);
        let top = (translation.y + step).clamp(0.0, max_top);
        state.scroll_by(
            scrollable::AbsoluteOffset {
                x: 0.0,
                y: top - translation.y,
            },
            bounds,
            content_bounds,
        );
        // The editor's padding: 8 above, 16 on the left.
        self.step = Some(SelectStep {
            drag: Point::new(
                (p.x - bounds.x - 16.0).max(0.0),
                (p.y.clamp(bounds.y, bottom - 1.0) - bounds.y + top - 8.0).max(0.0),
            ),
        });
    }

    fn finish(&self) -> iced::advanced::widget::operation::Outcome<Option<SelectStep>> {
        iced::advanced::widget::operation::Outcome::Some(self.step)
    }
}

fn background<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> impl Future<Output = Option<T>> + Send {
    let (tx, rx) = iced::futures::channel::oneshot::channel();
    std::thread::spawn(move || {
        let _ = tx.send(work());
    });
    async move { rx.await.ok() }
}

/// The commit rules editor: the file as read, the form's values, and the
/// state of the screen.
#[derive(Debug, Default)]
pub struct RulesEditor {
    /// Opened from Settings › Project (else from the commit form).
    pub from_settings: bool,
    /// The project whose file is edited.
    pub dir: PathBuf,
    /// The file has been read (or could not be).
    pub loaded: bool,
    /// The file's text; `None` when the project has none.
    pub original: Option<String>,
    /// The values shown; `None` before reading, or for a project without
    /// rules until "Add rules".
    pub draft: Option<Draft>,
    /// The values of the file as last read or saved (unsaved changes:
    /// `draft != saved`).
    pub saved: Option<Draft>,
    /// The first value that cannot be used (its key names the field).
    pub problem: Option<RuleError>,
    pub advanced: bool,
    /// "Leave without saving?" is shown.
    pub confirm_leave: bool,
    /// Reading, writing or opening the file failed.
    pub error: Option<String>,
    pub saving: bool,
    /// Saved since the screen opened (the footer says the file is to commit).
    pub saved_once: bool,
    /// What was asked while "Leave without saving?" is shown (another
    /// screen, closing the window): done once the user leaves.
    pub then: Option<Box<Message>>,
}

impl RulesEditor {
    /// The text the draft is written into: the file, or a new one.
    pub fn base(&self) -> &str {
        self.original.as_deref().unwrap_or(rules_draft::NEW_FILE)
    }

    pub fn dirty(&self) -> bool {
        self.draft.is_some() && self.draft != self.saved
    }

    fn recheck(&mut self) {
        self.problem = self
            .draft
            .as_ref()
            .and_then(|d| rules_draft::check(self.base(), d).err());
    }
}

/// Status reads of the working tree: one at a time. A request that comes
/// while one runs is merged into a single read after it (no timer).
#[derive(Debug, Default, Clone, Copy)]
struct Reread {
    running: bool,
    pending: bool,
}

impl Reread {
    /// A read is asked: `true` if it must start now.
    fn request(&mut self) -> bool {
        if self.running {
            self.pending = true;
            false
        } else {
            self.running = true;
            true
        }
    }

    /// A read is running (or was just started by `finish`).
    fn is_running(self) -> bool {
        self.running
    }

    /// The running read is over: `true` if another must start now.
    fn finish(&mut self) -> bool {
        self.running = std::mem::take(&mut self.pending);
        self.running
    }
}

/// Loads `path` in the background; the result names the path asked for.
/// A row of the commit list: the "Uncommitted changes" row (T-015) or a
/// commit (its index; in `slot_of`, its place among the displayed commits).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ListRow {
    Wip,
    Commit(usize),
}

/// What list position `pos` holds: with the "Uncommitted changes" row, it
/// is first and the commits come one row lower.
fn slot_of(pos: usize, wip: bool) -> ListRow {
    match (wip, pos) {
        (true, 0) => ListRow::Wip,
        (true, p) => ListRow::Commit(p - 1),
        (false, p) => ListRow::Commit(p),
    }
}

/// Position after a move of `delta` rows from `current` (none: the first row).
fn step_position(current: Option<usize>, delta: isize, count: usize) -> usize {
    match current {
        Some(p) => (p as isize + delta).clamp(0, count as isize - 1) as usize,
        None => 0,
    }
}

/// New scroll offset when the "Uncommitted changes" row comes (`after`) or
/// goes (`before`): moved by one row so that the visible commits stay put;
/// at the top, the row coming pushes the list down (it is seen there).
fn wip_scroll(scroll_y: f32, before: bool, after: bool) -> Option<f32> {
    match (before, after) {
        (false, true) if scroll_y > 0.0 => Some(scroll_y + theme::ROW_H),
        (true, false) if scroll_y >= theme::ROW_H => Some(scroll_y - theme::ROW_H),
        _ => None,
    }
}

fn load_task(path: PathBuf) -> Task<Message> {
    let asked = path.clone();
    Task::perform(background(move || load_all(path)), move |r| {
        Message::Loaded(
            asked.clone(),
            Arc::new(r.unwrap_or_else(|| {
                Err(RepoError::Git(
                    i18n::tr("loading interrupted", "chargement interrompu").into(),
                ))
            })),
        )
    })
}

fn home_dir() -> Option<String> {
    std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .ok()
}

fn load_all(path: PathBuf) -> Result<Loaded, RepoError> {
    let start = std::time::Instant::now();
    let data = repo::load(&path)?;
    let loaded_at = start.elapsed();
    let parents: Vec<Vec<usize>> = data.commits.iter().map(|c| c.parents.clone()).collect();
    let head_chain = graph::first_parent_chain(&parents, data.head.target());
    let graph = graph::layout(&parents, &head_chain);
    let head_ancestors = data
        .head
        .target()
        .map(|h| graph::ancestors(&parents, h))
        .unwrap_or_default();
    if std::env::var_os("OXTREE_TIMING").is_some() {
        eprintln!(
            "oxtree: {} commits, {} refs, load {:?}, graph {:?}",
            data.commits.len(),
            data.refs.len(),
            loaded_at,
            start.elapsed() - loaded_at
        );
    }
    // Upstream of HEAD's branch: its commits impact the branch too.
    let upstream_tip = data
        .refs
        .iter()
        .find(|r| r.is_head && r.kind == RefKind::Local)
        .and_then(|r| r.upstream.as_deref())
        .and_then(|up| {
            data.refs
                .iter()
                .find(|r| r.kind == RefKind::Remote && r.name == up)
        })
        .map(|r| r.target);
    let mut keep = head_ancestors.clone();
    if let Some(up) = upstream_tip {
        keep.extend(graph::ancestors(&parents, up));
    }
    let mut rows: Vec<usize> = keep.into_iter().collect();
    rows.sort_unstable();
    let focus = Focus {
        graph: graph::subgraph(&parents, &rows, &head_chain),
        rows,
    };
    let mut children = vec![Vec::new(); parents.len()];
    for (child, ps) in parents.iter().enumerate() {
        for &p in ps {
            children[p].push(child);
        }
    }
    let home = home_dir();
    let repo_name = data.workdir.file_name().map_or_else(
        || data.display_path.clone(),
        |n| n.to_string_lossy().into_owned(),
    );
    let repo_parent = data
        .workdir
        .parent()
        .map(|p| format::short_parent(&p.to_string_lossy(), home.as_deref()))
        .unwrap_or_default();
    Ok(Loaded {
        data: Arc::new(data),
        graph,
        head_ancestors,
        head_chain,
        children,
        repo_name,
        repo_parent,
        merge: merge::load(&path).ok().flatten(),
        focus,
    })
}

/// Branches whose tip is the commit or one of its descendants.
fn containing_branches(loaded: &Loaded, commit: usize) -> Vec<String> {
    let descendants = graph::descendants(&loaded.children, commit);
    loaded
        .data
        .refs
        .iter()
        .filter(|r| r.kind != RefKind::Tag && descendants.contains(&r.target))
        .map(|r| r.name.clone())
        .collect()
}

impl App {
    pub fn boot(path: Option<PathBuf>, saved: Settings) -> (App, Task<Message>) {
        i18n::set_lang(saved.lang);
        theme::set_theme(saved.theme);
        let implicit = path.is_none();
        let path = path.unwrap_or_else(|| PathBuf::from("."));
        let mut app = App {
            path: path.clone(),
            implicit,
            projects: saved.projects,
            projects_open: false,
            settings_open: false,
            settings_error: None,
            projects_error: None,
            init_offer: None,
            initing: false,
            projects_missing: HashSet::new(),
            picking: false,
            opening: false,
            open_input: String::new(),
            home: home_dir(),
            state: LoadState::Loading,
            now: format::now_secs(),
            selected: None,
            wip_selected: false,
            wip_after_commit: false,
            merge_parent: None,
            detail_open: false,
            diff_full: false,
            diff_layout: if saved.diff_split {
                DiffLayout::Split
            } else {
                DiffLayout::Unified
            },
            detail: None,
            branches: Vec::new(),
            selected_file: None,
            file_diff: None,
            copied: false,
            scroll_y: 0.0,
            viewport_h: 700.0,
            sidebar_open: saved.sidebar,
            ref_filter: String::new(),
            highlight: None,
            search: Search::default(),
            shift: false,
            window: saved.window.unwrap_or(Size::new(1280.0, 800.0)),
            window_size: saved.window,
            window_maximized: saved.maximized,
            sizes: saved.sizes,
            console: Console::shown(saved.console_at_launch, saved.console_quiet),
            drag: None,
            hovered_divider: None,
            last_click: None,
            merge: None,
            conflicts_open: false,
            conflicts_view: if saved.conflicts_columns {
                ConflictsView::Columns
            } else {
                ConflictsView::Stacked
            },
            conflict_file: 0,
            conflict_cursor: 0,
            confirm: None,
            merge_error: None,
            remote_busy: None,
            remote_notice: None,
            only_origin: saved.only_origin,
            // Saved between sessions (see `settings`).
            only_current: saved.only_current,
            changes_open: false,
            changes: None,
            change_count: None,
            changes_read: Reread::default(),
            change_sel: None,
            change_diff: None,
            diff_stale: false,
            diff_gen: 0,
            diff_view: None,
            change_view: None,
            mark_confirm: None,
            conflicts_from_changes: false,
            changes_list_hover: false,
            change_row_hover: None,
            discard_confirm: None,
            line_pick: BTreeSet::new(),
            pick_hover: None,
            pick_anchor: None,
            changes_tree: saved.changes_tree,
            lang: saved.lang,
            theme_name: saved.theme,
            theme_menu: false,
            theme_before_menu: None,
            list_focus: ListFocus::Graph,
            list_scroll: [(0.0, 0.0); 4],
            branch_popup: None,
            popup_anchor: 0.0,
            new_branch_at: None,
            new_branch_then: None,
            worktrees: None,
            wt_branch: String::new(),
            wt_path: String::new(),
            wt_path_edited: false,
            wt_busy: false,
            wt_confirm: None,
            wt_notice: None,
            collapsed: HashSet::new(),
            commit_subject: String::new(),
            commit_body: text_editor::Content::new(),
            draft_before_amend: None,
            amend: false,
            changes_error: None,
            violations: Vec::new(),
            rules_editor: None,
            subject_focused: false,
            completion: None,
            commit_enforcement: saved.commit_enforcement.clone(),
            prefilled_for: None,
            pr_open: false,
            pr_title: String::new(),
            pr_body: text_editor::Content::new(),
            pr_base: String::new(),
            pr_branch: String::new(),
            notice_action: None,
            notice_id: 0,
            notice_wait: None,
            ref_row_hover: None,
            branch_confirm: None,
            branch_busy: false,
            committing: false,
            switching: false,
            switch_name: None,
            switch_orphans: None,
            select_head_on_load: false,
            last_ref_click: None,
            ref_cursor: None,
            last_wip_click: None,
            merge_bar: None,
            merge_return: None,
            merge_ending_commit: false,
            select_on_load: None,
            conflicts_on_load: false,
            editor: EditorState::new(saved.editor, saved.editor_command.clone()),
            stash_selected: None,
            stash_view: None,
            stash_form: None,
            stash_ask: None,
            stash_hover: None,
            stash_target: None,
            stash_switched: false,
        };
        // Status read with the history: the "Uncommitted changes" row comes
        // with the graph instead of pushing the list just after it.
        let task = Task::batch([load_task(path), app.refresh_changes()]);
        (app, task)
    }

    /// "projet (branche) — Oxtree": the repository first, as in the taskbar
    /// several windows differ by it.
    pub fn title(&self) -> String {
        let Some(l) = self.loaded() else {
            return "Oxtree".to_string();
        };
        let branch = match &l.data.head {
            HeadState::Branch { name, .. } | HeadState::Unborn { name } => name.as_str(),
            HeadState::Detached { .. } => i18n::tr("detached HEAD", "HEAD détachée"),
        };
        let merging = if self.merge.is_some() {
            i18n::tr(" · merge in progress", " · merge en cours")
        } else {
            ""
        };
        format!("{} ({branch}){merging} — Oxtree", l.repo_name)
    }

    pub fn theme(&self) -> iced::Theme {
        theme::app_theme()
    }

    pub fn subscription(&self) -> Subscription<Message> {
        // While a divider is dragged: every cursor move, and the release.
        let drag = if self.drag.is_some() {
            event::listen_with(|event, _status, _window: window::Id| match event {
                iced::Event::Mouse(mouse::Event::CursorMoved { position }) => {
                    Some(Message::DragMove(position))
                }
                iced::Event::Mouse(
                    mouse::Event::ButtonReleased(mouse::Button::Left) | mouse::Event::CursorLeft,
                ) => Some(Message::DragEnd),
                _ => None,
            })
        } else {
            Subscription::none()
        };
        let base = event::listen_with(|event, status, _window: window::Id| match event {
            iced::Event::Window(
                window::Event::Resized(size) | window::Event::Opened { size, .. },
            ) => Some(Message::WindowResized(size)),
            iced::Event::Window(window::Event::Focused) => Some(Message::WindowFocused),
            iced::Event::Mouse(mouse::Event::ButtonPressed(_)) => Some(Message::MousePressed),
            iced::Event::Keyboard(keyboard::Event::ModifiersChanged(m)) => {
                Some(Message::ModifiersChanged(m))
            }
            iced::Event::Keyboard(keyboard::Event::KeyPressed {
                key,
                modifiers,
                physical_key,
                ..
            }) => {
                // Ctrl+` as in VS Code: the key under Esc, whatever the
                // layout (² on AZERTY).
                if modifiers.command()
                    && (physical_key
                        == keyboard::key::Physical::Code(keyboard::key::Code::Backquote)
                        || key.as_ref() == Key::Character("`"))
                {
                    return Some(Message::ToggleConsole);
                }
                match key.as_ref() {
                    Key::Named(Named::Escape) => Some(Message::Escape),
                    Key::Character("f") if modifiers.command() => Some(Message::OpenSearch),
                    Key::Character("o") if modifiers.command() => Some(Message::OpenProjects),
                    // Before Ctrl+B; with Shift, the key may come as "B".
                    Key::Character("b" | "B") if modifiers.command() && modifiers.shift() => {
                        Some(Message::BranchPopup(PopupMsg::Toggle))
                    }
                    Key::Character("b") if modifiers.command() && !modifiers.shift() => {
                        Some(Message::ToggleSidebar)
                    }
                    Key::Character("h") if modifiers.command() => Some(Message::ToggleOnlyCurrent),
                    Key::Character("r") if modifiers.command() => Some(Message::Reload),
                    // With Shift, the key may come as "G" (VS Code's shortcut).
                    Key::Character("m" | "M") if modifiers.command() && modifiers.shift() => {
                        Some(Message::ToggleMergeBar)
                    }
                    Key::Character("g" | "G") if modifiers.command() && modifiers.shift() => {
                        Some(Message::ToggleChanges)
                    }
                    Key::Character("s" | "S") if modifiers.command() && modifiers.shift() => {
                        Some(Message::Stash(StashMsg::OpenForm))
                    }
                    // "Create a branch here": the selected commit.
                    Key::Character("n" | "N") if modifiers.command() && modifiers.shift() => {
                        Some(Message::BranchPopup(PopupMsg::OpenNew(NewFrom::Selected)))
                    }
                    Key::Named(Named::F5) => Some(Message::Reload),
                    // Only when no text field took the key (no "," typed).
                    Key::Character(",")
                        if modifiers.command() && status == event::Status::Ignored =>
                    {
                        Some(Message::ToggleSettings)
                    }
                    // Tab is no text field's: it completes the commit subject.
                    Key::Named(Named::Tab)
                        if status == event::Status::Ignored
                            && !modifiers.shift()
                            && !modifiers.command()
                            && !modifiers.alt() =>
                    {
                        Some(Message::TabPressed)
                    }
                    _ if status == event::Status::Ignored => Some(Message::Key(key, modifiers)),
                    _ => None,
                }
            }
            _ => None,
        });
        // While output text is selected with the button held: the cursor,
        // even past the panel, and the release.
        let select = if self.console.selecting {
            event::listen_with(|event, _status, _window: window::Id| match event {
                iced::Event::Mouse(mouse::Event::CursorMoved { position }) => {
                    Some(Message::ConsoleSelectMove(position))
                }
                iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                    Some(Message::ConsoleSelectEnd)
                }
                _ => None,
            })
        } else {
            Subscription::none()
        };
        Subscription::batch([
            base,
            drag,
            select,
            window::close_requests().map(Message::CloseRequested),
        ])
    }

    pub fn loaded(&self) -> Option<&Loaded> {
        match &self.state {
            LoadState::Ready(l) => Some(l),
            _ => None,
        }
    }

    /// Rows currently displayed (commit indices), `None` meaning all commits.
    pub fn display(&self) -> Option<&[usize]> {
        if self.search.hide && self.search.is_active() {
            self.search.results.as_deref().map(Vec::as_slice)
        } else if self.only_current {
            self.loaded().map(|l| l.focus.rows.as_slice())
        } else {
            None
        }
    }

    /// The displayed rows are search results, not a whole history: the graph
    /// shows the nodes only (lines between non-adjacent rows would mislead).
    pub fn nodes_only(&self) -> bool {
        self.search.hide && self.search.is_active() && self.search.results.is_some()
    }

    /// Graph layout of the displayed history.
    pub fn graph<'a>(&self, loaded: &'a Loaded) -> &'a Graph {
        if self.only_current {
            &loaded.focus.graph
        } else {
            &loaded.graph
        }
    }

    /// Lane colour of a commit (a hidden commit: its colour in the full graph).
    pub fn color_of(&self, loaded: &Loaded, commit: usize) -> usize {
        let graph = if self.only_current && loaded.focus.contains(commit) {
            &loaded.focus.graph
        } else {
            &loaded.graph
        };
        graph.rows.get(commit).map_or(0, |r| r.color)
    }

    /// A repository is shown and its last successful status read has
    /// changed files: it has an "Uncommitted changes" row (T-015).
    pub(crate) fn has_wip(&self) -> bool {
        self.loaded().is_some() && self.change_count.is_some_and(|c| c.files > 0)
    }

    /// That row is in the list: not when it only shows search results.
    pub(crate) fn wip_shown(&self) -> bool {
        self.has_wip() && !(self.search.hide && self.search.is_active())
    }

    /// Commits displayed (the "Uncommitted changes" row left out).
    fn commit_rows(&self) -> usize {
        match self.display() {
            Some(d) => d.len(),
            None => self.loaded().map_or(0, |l| l.data.commits.len()),
        }
    }

    /// Rows of the list, the "Uncommitted changes" row included.
    pub fn row_count(&self) -> usize {
        self.commit_rows() + usize::from(self.wip_shown())
    }

    /// What the row at list position `pos` shows.
    pub(crate) fn row_at(&self, pos: usize) -> Option<ListRow> {
        match slot_of(pos, self.wip_shown()) {
            ListRow::Wip => Some(ListRow::Wip),
            ListRow::Commit(i) => match self.display() {
                Some(d) => d.get(i).copied().map(ListRow::Commit),
                None => (i < self.commit_rows()).then_some(ListRow::Commit(i)),
            },
        }
    }

    pub fn commit_at(&self, pos: usize) -> Option<usize> {
        match self.row_at(pos)? {
            ListRow::Commit(c) => Some(c),
            ListRow::Wip => None,
        }
    }

    pub(crate) fn position_of(&self, commit: usize) -> Option<usize> {
        let i = match self.display() {
            Some(d) => d.binary_search(&commit).ok()?,
            None => commit,
        };
        Some(i + usize::from(self.wip_shown()))
    }

    /// List position of the selection (a commit or the "Uncommitted
    /// changes" row), if displayed.
    fn selected_position(&self) -> Option<usize> {
        if self.wip_selected {
            self.wip_shown().then_some(0)
        } else {
            self.selected.and_then(|c| self.position_of(c))
        }
    }

    /// Selects the "Uncommitted changes" row: its summary in the detail
    /// panel, read from the last status (no git read here).
    fn select_wip(&mut self) -> Task<Message> {
        self.leave_stash();
        self.wip_selected = true;
        self.selected = None;
        self.detail_open = true;
        self.diff_full = false;
        self.copied = false;
        self.detail = None;
        self.branches.clear();
        self.selected_file = None;
        self.file_diff = None;
        if self.wip_shown() {
            self.scroll_to_row(0, false)
        } else {
            Task::none()
        }
    }

    /// The "Uncommitted changes" row came or went (`before` / `after`: shown
    /// in the list; `had` / `has`: there are changes): the visible commits
    /// keep their place, and a selected row that is gone gives way to HEAD.
    fn wip_changed(&mut self, before: bool, after: bool, had: bool, has: bool) -> Task<Message> {
        let mut tasks = Vec::new();
        if let Some(y) = wip_scroll(self.scroll_y, before, after) {
            self.scroll_y = y;
            tasks.push(operation::scroll_to(
                Id::new(LIST_ID),
                scrollable::AbsoluteOffset {
                    x: None,
                    y: Some(y),
                },
            ));
        }
        // After a commit, the history decides (see `Loaded`): HEAD may still
        // be the old one here.
        if had && !has && self.wip_selected && !self.wip_after_commit {
            self.wip_selected = false;
            // Panel closed: it stays closed.
            match self.loaded().and_then(|l| l.data.head.target()) {
                Some(head) if self.detail_open => tasks.push(self.select(head, false)),
                _ => self.detail_open = false,
            }
        }
        Task::batch(tasks)
    }

    fn scroll_to_row(&mut self, pos: usize, center: bool) -> Task<Message> {
        let y = pos as f32 * theme::ROW_H;
        let target = if center {
            Some((y - self.viewport_h / 2.0 + theme::ROW_H / 2.0).max(0.0))
        } else if y < self.scroll_y {
            Some(y)
        } else if y + theme::ROW_H > self.scroll_y + self.viewport_h {
            Some(y + theme::ROW_H - self.viewport_h)
        } else {
            None
        };
        match target {
            Some(t) => {
                self.scroll_y = t;
                operation::scroll_to(
                    Id::new(LIST_ID),
                    scrollable::AbsoluteOffset {
                        x: None,
                        y: Some(t),
                    },
                )
            }
            None => Task::none(),
        }
    }

    fn select(&mut self, commit: usize, center: bool) -> Task<Message> {
        let Some(loaded) = self.loaded() else {
            return Task::none();
        };
        let Some(info) = loaded.data.commits.get(commit) else {
            return Task::none();
        };
        let oid = info.oid;
        let workdir = loaded.data.workdir.clone();
        let branches = containing_branches(loaded, commit);
        let changed = self.selected != Some(commit) || self.stash_selected.is_some();
        self.leave_stash();
        self.selected = Some(commit);
        self.wip_selected = false;
        self.detail_open = true;
        let scroll = match self.position_of(commit) {
            Some(pos) => self.scroll_to_row(pos, center),
            None => Task::none(),
        };
        if !changed && self.detail.is_some() {
            return scroll;
        }
        self.copied = false;
        self.diff_full = false;
        self.branches = branches;
        self.detail = None;
        self.selected_file = None;
        self.file_diff = None;
        let load = Task::perform(
            background(move || repo::commit_detail(&workdir, oid)),
            |r| {
                Message::DetailLoaded(Arc::new(r.unwrap_or_else(|| {
                    Err(RepoError::Git(
                        i18n::tr("computation interrupted", "calcul interrompu").into(),
                    ))
                })))
            },
        );
        Task::batch([scroll, load])
    }

    /// Records a click on `row`: whether it is the second of a double-click.
    fn click(&mut self, row: ListRow) -> bool {
        let now = Instant::now();
        let double = self
            .last_click
            .is_some_and(|(r, t)| r == row && now.duration_since(t) < DOUBLE_CLICK);
        // A third click starts a new pair.
        self.last_click = (!double).then_some((row, now));
        double
    }

    fn move_selection(&mut self, delta: isize) -> Task<Message> {
        let count = self.row_count();
        if count == 0 {
            return Task::none();
        }
        let pos = step_position(self.selected_position(), delta, count);
        match self.row_at(pos) {
            Some(ListRow::Commit(c)) => self.select(c, false),
            Some(ListRow::Wip) => self.select_wip(),
            None => Task::none(),
        }
    }

    fn load_file_diff(&mut self, file: usize) -> Task<Message> {
        if self.stash_selected.is_some() {
            return self.load_stash_file_diff(file);
        }
        let (Some(loaded), Some(Ok(detail))) = (self.loaded(), &self.detail) else {
            return Task::none();
        };
        let Some(change) = detail.files.get(file) else {
            return Task::none();
        };
        let workdir = loaded.data.workdir.clone();
        let oid = detail.oid;
        let path = change.path.clone();
        self.selected_file = Some(file);
        self.file_diff = None;
        Task::perform(
            background(move || repo::file_diff(&workdir, oid, &path)),
            |r| {
                Message::FileDiffLoaded(Arc::new(r.unwrap_or_else(|| {
                    Err(RepoError::Git(
                        i18n::tr("computation interrupted", "calcul interrompu").into(),
                    ))
                })))
            },
        )
    }

    /// Shows the diff of `file` (preview or full window), scrolled to the top.
    fn show_file(&mut self, file: usize) -> Task<Message> {
        let load = self.load_file_diff(file);
        Task::batch([
            load,
            operation::snap_to(Id::new(DIFF_ID), scrollable::RelativeOffset::START),
        ])
    }

    /// Scrolls `list` just enough for the row at `y` (height `h`) to show;
    /// `fallback` is its height until it reported one.
    fn reveal_row(&self, list: ScrollList, y: f32, h: f32, fallback: f32) -> Task<Message> {
        let (offset, seen) = self
            .list_scroll
            .get(list as usize)
            .copied()
            .unwrap_or_default();
        let seen = if seen > 0.0 { seen } else { fallback };
        match keep_in_view(y, h, offset, seen) {
            Some(to) => operation::scroll_to(
                Id::new(list.id()),
                scrollable::AbsoluteOffset {
                    x: None,
                    y: Some(to),
                },
            ),
            None => Task::none(),
        }
    }

    /// Keeps the theme shown in sight in the menu.
    fn reveal_menu_theme(&self) -> Task<Message> {
        self.reveal_row(
            ScrollList::ThemeMenu,
            crate::ui::theme_menu_y(self.theme_name),
            crate::ui::THEME_MENU_ROW_H,
            crate::ui::theme_menu_list_h(self.window.height),
        )
    }

    /// ↑/↓ in the theme menu: the theme shows at once, saved on Enter or
    /// click, dropped on Escape or a click outside.
    fn preview_theme(&mut self, delta: isize) -> Task<Message> {
        let next = self.theme_name.step(&theme::ThemeName::menu_order(), delta);
        self.theme_name = next;
        theme::set_theme(next);
        self.reveal_menu_theme()
    }

    /// Closes the theme menu: `keep` saves the theme shown, otherwise the
    /// one in use before the menu opened comes back.
    fn close_theme_menu(&mut self, keep: bool) -> Task<Message> {
        self.theme_menu = false;
        match (self.theme_before_menu.take(), keep) {
            (Some(b), false) => {
                self.theme_name = b;
                theme::set_theme(b);
                Task::none()
            }
            (Some(b), true) if b == self.theme_name => Task::none(),
            (None, false) => Task::none(),
            _ => self.save_settings(),
        }
    }

    /// ↑/↓ on the themes of Settings (after a click on one): applied and saved.
    fn step_theme(&mut self, delta: isize) -> Task<Message> {
        let next = self.theme_name.step(&theme::ThemeName::menu_order(), delta);
        if next == self.theme_name {
            return Task::none();
        }
        self.theme_name = next;
        theme::set_theme(next);
        self.save_settings()
    }

    /// ↑/↓ on the files of the Modifications screen, in their shown order.
    fn step_change(&mut self, delta: isize) -> Task<Message> {
        let files = crate::ui::changes::shown_files(self);
        if files.is_empty() {
            return Task::none();
        }
        let current = self
            .change_sel
            .as_ref()
            .and_then(|sel| files.iter().position(|(f, _)| f == sel));
        let next = step_position(current, delta, files.len());
        if Some(next) == current {
            return Task::none();
        }
        let Some(((path, staged), y)) = files.get(next).cloned() else {
            return Task::none();
        };
        let select = self.update(Message::ChangeSelect(path, staged));
        let scroll = self.reveal_row(
            ScrollList::Changes,
            y,
            theme::ITEM_H,
            self.window.height / 2.0,
        );
        Task::batch([select, scroll])
    }

    /// The "Uncommitted changes" panel is shown (its file diff is wanted).
    pub fn wip_preview_shown(&self) -> bool {
        self.wip_selected
            && self.detail_open
            && !self.changes_open
            && self.list_focus == ListFocus::WipFiles
    }

    /// ↑/↓ on the files of the "Uncommitted changes" panel (after a click
    /// on one), in its order: staged, then unstaged.
    fn step_wip_file(&mut self, delta: isize) -> Task<Message> {
        let files = crate::ui::wip_files(self);
        if files.is_empty() {
            return Task::none();
        }
        let current = self
            .change_sel
            .as_ref()
            .and_then(|sel| files.iter().position(|f| f == sel));
        let next = step_position(current, delta, files.len());
        if Some(next) == current {
            return Task::none();
        }
        let Some((path, staged)) = files.get(next).cloned() else {
            return Task::none();
        };
        let y = crate::ui::detail::wip_row_y(self, &path, staged);
        let select = self.update(Message::ChangeSelect(path, staged));
        let scroll = match y {
            Some(y) => self.reveal_row(
                ScrollList::Wip,
                y,
                theme::ITEM_H,
                crate::ui::current_size(self, crate::sizes::Divider::DetailSplit),
            ),
            None => Task::none(),
        };
        Task::batch([select, scroll])
    }

    /// ↑/↓ on the branches and tags of the left pane (after a click on one):
    /// the next one is highlighted and its commit selected.
    fn step_ref(&mut self, delta: isize) -> Task<Message> {
        let Some(loaded) = self.loaded() else {
            return Task::none();
        };
        let refs = crate::ui::sidebar::shown_refs(self, loaded);
        if refs.is_empty() {
            // Nothing listed (filter): the graph moves instead.
            return self.move_selection(delta);
        }
        let current = self
            .ref_cursor
            .and_then(|c| refs.iter().position(|i| *i == c))
            .or_else(|| {
                let sel = self.selected?;
                refs.iter()
                    .position(|i| loaded.data.refs.get(*i).is_some_and(|r| r.target == sel))
            });
        let next = step_position(current, delta, refs.len());
        if Some(next) == current {
            return Task::none();
        }
        let Some(&index) = refs.get(next) else {
            return Task::none();
        };
        let y = crate::ui::sidebar::row_y(self, loaded, index);
        self.ref_cursor = Some(index);
        // As a click (shows hidden branches first), never toggling it off.
        self.highlight = None;
        let select = self.click_ref(index);
        let scroll = match y {
            Some(y) => self.reveal_row(
                ScrollList::Sidebar,
                y,
                theme::ITEM_H,
                self.window.height - 2.0 * theme::STATUS_H,
            ),
            None => Task::none(),
        };
        Task::batch([select, scroll])
    }

    /// Previous / next file of the full-window diff (keyboard).
    fn step_file(&mut self, delta: isize) -> Task<Message> {
        let Some(Ok(detail)) = &self.detail else {
            return Task::none();
        };
        let mut n = detail.files.len();
        if !self.diff_full {
            // The detail panel lists the first files only.
            n = n.min(crate::ui::detail::MAX_FILES);
        }
        if n == 0 {
            return Task::none();
        }
        let current = self.selected_file.map_or(-1, |f| f as isize);
        let next = (current + delta).clamp(0, n as isize - 1) as usize;
        if Some(next) == self.selected_file {
            return Task::none();
        }
        // Keep the selected file around the third visible row of the list.
        let files_y = (next as f32 - 2.0).max(0.0) * theme::ITEM_H;
        Task::batch([
            self.show_file(next),
            operation::scroll_to(
                Id::new(DIFF_FILES_ID),
                scrollable::AbsoluteOffset {
                    x: None,
                    y: Some(files_y),
                },
            ),
        ])
    }

    /// Keys of the full-window diff: files with ↑/↓, the diff with the pages.
    fn diff_key(&mut self, key: &Key, modifiers: Modifiers) -> Task<Message> {
        let page = (self.window.height - 200.0).max(100.0);
        let scroll = |y: f32| {
            operation::scroll_by(Id::new(DIFF_ID), scrollable::AbsoluteOffset { x: 0.0, y })
        };
        // Letters and space only without Ctrl / Alt (those are shortcuts).
        let plain = !modifiers.command() && !modifiers.alt();
        match key.as_ref() {
            Key::Named(Named::ArrowDown) => self.step_file(1),
            Key::Named(Named::ArrowUp) => self.step_file(-1),
            Key::Character("j") if plain => self.step_file(1),
            Key::Character("k") if plain => self.step_file(-1),
            Key::Named(Named::Space) if plain && modifiers.shift() => scroll(-page),
            Key::Named(Named::Space) if plain => scroll(page),
            Key::Named(Named::PageDown) => scroll(page),
            Key::Named(Named::PageUp) => scroll(-page),
            Key::Named(Named::Home) => {
                operation::snap_to(Id::new(DIFF_ID), scrollable::RelativeOffset::START)
            }
            Key::Named(Named::End) => {
                operation::snap_to(Id::new(DIFF_ID), scrollable::RelativeOffset::END)
            }
            _ => Task::none(),
        }
    }

    fn run_search(&mut self) -> Task<Message> {
        self.search.generation += 1;
        let generation = self.search.generation;
        if !self.search.is_active() {
            self.search.results = None;
            self.search.current = None;
            self.search.busy = false;
            return Task::none();
        }
        let Some(loaded) = self.loaded() else {
            return Task::none();
        };
        let path_set = match &self.search.path_filter {
            Some((_, Some(set))) => Some(set.clone()),
            Some((_, None)) => {
                // Path filter still computing; results come when it finishes.
                self.search.busy = true;
                return Task::none();
            }
            None => None,
        };
        let data = loaded.data.clone();
        let focus = self.only_current.then(|| loaded.focus.rows.clone());
        let query = self.search.query.trim().to_lowercase();
        let author = self.search.author.trim().to_lowercase();
        let since = self
            .search
            .period
            .and_then(Period::days)
            .map(|d| self.now - d * 86_400);
        self.search.busy = true;
        Task::perform(
            background(move || {
                data.commits
                    .iter()
                    .enumerate()
                    .filter(|(i, c)| {
                        let query_ok = query.is_empty()
                            || c.oid.to_string().starts_with(&query)
                            || c.message.to_lowercase().contains(&query)
                            || c.author.to_lowercase().contains(&query)
                            || c.email.to_lowercase().contains(&query);
                        let author_ok = author.is_empty()
                            || c.author.to_lowercase().contains(&author)
                            || c.email.to_lowercase().contains(&author);
                        let since_ok = since.is_none_or(|s| c.time >= s);
                        let path_ok = path_set.as_ref().is_none_or(|set| set.contains(i));
                        let focus_ok = focus.as_ref().is_none_or(|f| f.binary_search(i).is_ok());
                        query_ok && author_ok && since_ok && path_ok && focus_ok
                    })
                    .map(|(i, _)| i)
                    .collect::<Vec<_>>()
            }),
            move |r| Message::SearchDone(generation, Arc::new(r.unwrap_or_default())),
        )
    }

    fn goto_result(&mut self, delta: isize) -> Task<Message> {
        let Some(results) = self.search.results.clone() else {
            return Task::none();
        };
        if results.is_empty() {
            return Task::none();
        }
        let n = results.len() as isize;
        let pos = match self.search.current {
            Some(c) => (c as isize + delta).rem_euclid(n) as usize,
            None => 0,
        };
        self.search.current = Some(pos);
        self.select(results[pos], true)
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        // "Leave without saving?" is up: no shortcut or screen change acts
        // behind it (closing the window asks it again).
        if self.rules_editor.as_ref().is_some_and(|r| r.confirm_leave)
            && (matches!(
                message,
                Message::ToggleSettings | Message::Key(..) | Message::OpenRules(_)
            ) || (self.leaves_rules(&message)
                && !matches!(message, Message::CloseRequested(_))))
        {
            return Task::none();
        }
        // Going to another screen (or closing the window) with the rules
        // editor open, even behind Settings: unsaved changes ask first, then
        // the action goes on.
        if self.rules_editor.is_some() && self.leaves_rules(&message) {
            if let Some(ed) = self.rules_editor.as_mut().filter(|ed| ed.dirty()) {
                ed.confirm_leave = true;
                ed.then = Some(Box::new(message));
                return Task::none();
            }
            self.rules_editor = None;
        }
        // A shortcut would act behind the theme menu: the menu closes (a
        // modifier pressed alone is not a shortcut yet).
        let shortcut = match &message {
            Message::Key(key, _) => !matches!(
                key.as_ref(),
                Key::Named(Named::Shift | Named::Control | Named::Alt | Named::Super)
            ),
            Message::OpenSearch
            | Message::OpenProjects
            | Message::ToggleSidebar
            | Message::ToggleOnlyCurrent
            | Message::ToggleChanges
            | Message::ToggleMergeBar
            | Message::ToggleSettings
            | Message::ToggleConsole
            | Message::Reload => true,
            _ => false,
        };
        if self.theme_menu {
            if let Message::Key(key, _) = &message {
                // Every key stays in the menu (none moves the screen below).
                return match key.as_ref() {
                    Key::Named(Named::ArrowDown) => self.preview_theme(1),
                    Key::Named(Named::ArrowUp) => self.preview_theme(-1),
                    Key::Named(Named::Home) => {
                        self.preview_theme(-(theme::ThemeName::ALL.len() as isize))
                    }
                    Key::Named(Named::End) => {
                        self.preview_theme(theme::ThemeName::ALL.len() as isize)
                    }
                    Key::Named(Named::Enter) => self.close_theme_menu(true),
                    _ => Task::none(),
                };
            }
            if shortcut {
                // The menu closes; the theme tried with ↑/↓ is dropped.
                let _ = self.close_theme_menu(false);
            }
        }
        // The branch popup open: every key is its own (never the graph's),
        // and a shortcut closes it, as it does the theme menu.
        if self.branch_popup.is_some() {
            if let Message::Key(key, _) = &message {
                return self.branch_popup_key(key);
            }
            // Tab completes the commit subject: not behind the popup.
            if matches!(message, Message::TabPressed) {
                return Task::none();
            }
            if shortcut {
                self.close_branch_popup();
            }
        }
        // A divider that disappears under the cursor never gets its "exit".
        if matches!(
            message,
            Message::ToggleSidebar
                | Message::CloseDetail
                | Message::OpenDiffFull
                | Message::CloseDiff
                | Message::Escape
        ) {
            self.hovered_divider = None;
        }
        // A question about a branch never stays out of sight (sidebar
        // hidden, another screen over the graph).
        if matches!(
            message,
            Message::OpenDiffFull
                | Message::ToggleSidebar
                | Message::OpenChanges
                | Message::OpenChangesAt(..)
                | Message::OpenProjects
                | Message::OpenPr
                | Message::OpenConflicts
        ) {
            self.branch_confirm = None;
        }
        // Same for a block handle that goes away under the cursor.
        if matches!(
            message,
            Message::SetDiffLayout(_)
                | Message::CloseChanges
                | Message::Escape
                | Message::ChangeSelect(..)
        ) {
            self.pick_hover = None;
        }
        match message {
            Message::Loaded(asked, _) if asked != self.path => Task::none(),
            Message::Loaded(_, result) => {
                self.editor.present.clear();
                match Arc::try_unwrap(result) {
                    Ok(Ok(mut loaded)) => {
                        let refresh = matches!(self.state, LoadState::Ready(_));
                        self.implicit = false;
                        // A repository opened (not a reload): first of the projects.
                        let workdir = &loaded.data.workdir;
                        let first = self.projects.first();
                        let save =
                            if refresh || first.is_some_and(|p| format::same_path(p, workdir)) {
                                Task::none()
                            } else {
                                self.projects.retain(|p| !format::same_path(p, workdir));
                                self.projects.insert(0, workdir.clone());
                                self.save_settings()
                            };
                        // Commit indices change on a reload: keep the selection by id.
                        let keep = self
                            .selected
                            .zip(self.loaded())
                            .filter(|_| self.detail_open)
                            .and_then(|(i, l)| l.data.commits.get(i).map(|c| c.oid));
                        let keep_wip = self.wip_selected && self.detail_open;
                        let keep_stash = self.stash_selected.filter(|_| self.detail_open);
                        // A read during the commit (window focus) does not
                        // settle it: the one after it does.
                        if !self.committing {
                            self.wip_after_commit = false;
                        }
                        self.apply_merge(loaded.merge.take(), refresh);
                        if refresh {
                            self.reset_after_reload();
                        }
                        let again = keep
                            .and_then(|oid| loaded.data.commits.iter().position(|c| c.oid == oid));
                        self.state = LoadState::Ready(Box::new(loaded));
                        self.merge_parent = self.merge.as_ref().and_then(|m| {
                            self.loaded().and_then(|l| {
                                l.data
                                    .commits
                                    .iter()
                                    .position(|c| Some(c.oid) == m.theirs_oid)
                            })
                        });
                        self.refresh_new_branch_lost();
                        self.refresh_list();
                        // The status read started with the history (open,
                        // switch, F5) is still running: no second one.
                        let count = if self.changes_read.is_running() {
                            Task::none()
                        } else {
                            self.refresh_changes()
                        };
                        if std::mem::take(&mut self.conflicts_on_load) && self.merge.is_some() {
                            self.conflicts_open = true;
                        }
                        let console_ctx = if self.console.open {
                            self.console_context()
                        } else {
                            Task::none()
                        };
                        let count = Task::batch([count, self.merge_bar_reloaded(), console_ctx]);
                        if let Some(oid) = self.select_on_load.take()
                            && let Some(i) = self
                                .loaded()
                                .and_then(|l| l.data.commits.iter().position(|c| c.oid == oid))
                        {
                            return Task::batch([self.select(i, true), count, save]);
                        }
                        // After a switch: the new HEAD, scrolled to.
                        if std::mem::take(&mut self.select_head_on_load)
                            && let Some(t) = self.loaded().and_then(|l| l.data.head.target())
                        {
                            return Task::batch([self.select(t, true), count, save]);
                        }
                        // The "Uncommitted changes" row selected: kept while
                        // it has changes, otherwise HEAD (after a commit: the
                        // new commit).
                        if keep_wip {
                            if self.has_wip() {
                                return Task::batch([self.select_wip(), count, save]);
                            }
                            if let Some(t) = self.loaded().and_then(|l| l.data.head.target()) {
                                return Task::batch([self.select(t, false), count, save]);
                            }
                        }
                        // A question about a stash gone meanwhile goes too.
                        if let Some(StashAsk::Drop(o) | StashAsk::Branch { oid: o, .. }) =
                            &self.stash_ask
                            && self.stash_info(*o).is_none()
                        {
                            self.stash_ask = None;
                        }
                        if matches!(self.stash_ask, Some(StashAsk::Clear))
                            && self.loaded().is_some_and(|l| l.data.stashes.is_empty())
                        {
                            self.stash_ask = None;
                        }
                        if let Some(t) = self.stash_reloaded(keep_stash) {
                            return Task::batch([t, count, save]);
                        }
                        if let Some(i) = again {
                            return Task::batch([self.select(i, false), count, save]);
                        }
                        return Task::batch([count, save]);
                    }
                    Ok(Err(err)) => {
                        self.select_head_on_load = false;
                        self.wip_after_commit = false;
                        self.select_on_load = None;
                        self.conflicts_on_load = false;
                        self.merge_bar = None;
                        // Started outside a repository (Start menu): the last one.
                        if let Some(last) = self
                            .projects
                            .first()
                            .cloned()
                            .filter(|l| self.implicit && !format::same_path(l, &self.path))
                        {
                            self.path = last;
                            return Task::batch([self.reload(), self.refresh_changes()]);
                        }
                        // Not a repository (and not the shortcut's "."): one can be created.
                        let welcome = self.implicit && self.path.as_os_str() == ".";
                        self.init_offer = (matches!(err, RepoError::NotARepo(_)) && !welcome)
                            .then(|| self.path.clone());
                        self.state = LoadState::Failed(err.to_string());
                        return Task::batch([
                            self.check_projects(),
                            operation::focus(Id::new(OPEN_ID)),
                        ]);
                    }
                    Err(_) => {
                        self.wip_after_commit = false;
                        self.state = LoadState::Failed(
                            i18n::tr("shared loading state", "état de chargement partagé").into(),
                        )
                    }
                }
                Task::none()
            }
            Message::ListScrolled(list, offset, height) => {
                if let Some(slot) = self.list_scroll.get_mut(list as usize) {
                    *slot = (offset, height);
                }
                Task::none()
            }
            Message::Scrolled(viewport) => {
                self.scroll_y = viewport.absolute_offset().y;
                self.viewport_h = viewport.bounds().height;
                Task::none()
            }
            Message::SelectRow(commit) => {
                self.list_focus = ListFocus::Graph;
                let double = self.click(ListRow::Commit(commit));
                let select = self.select(commit, false);
                if double {
                    Task::batch([select, self.update(Message::OpenDiffFull)])
                } else {
                    select
                }
            }
            Message::SelectWip => {
                self.list_focus = ListFocus::Graph;
                let double = self.click(ListRow::Wip);
                let select = self.select_wip();
                if double {
                    Task::batch([select, self.update(Message::OpenChanges)])
                } else {
                    select
                }
            }
            Message::OpenChangesAt(path, staged) => {
                let open = self.update(Message::OpenChanges);
                Task::batch([open, self.update(Message::ChangeSelect(path, staged))])
            }
            Message::SelectCommit(commit) => {
                // "Aller à HEAD" from another screen: back to the graph.
                self.projects_open = false;
                self.settings_open = false;
                self.select(commit, true)
            }
            Message::Key(key, modifiers)
                if self.console.open && is_console_key(&key, modifiers) =>
            {
                operation::is_focused(Id::new(CONSOLE_ID))
                    .map(move |focused| Message::ConsoleKey(key.clone(), modifiers, focused))
            }
            Message::ConsoleKey(Key::Named(Named::Tab), modifiers, false) if !modifiers.shift() => {
                self.tab_subject()
            }
            Message::Key(key, modifiers) | Message::ConsoleKey(key, modifiers, false) => {
                self.screen_key(key, modifiers)
            }
            Message::ConsoleKey(key, modifiers, true) => self.console_key(key, modifiers),
            Message::ToggleConsole
            | Message::ToggleConsoleAtLaunch
            | Message::ToggleConsoleSuggest
            | Message::ConsoleFull
            | Message::ConsoleInput(_)
            | Message::ConsoleClear
            | Message::ConsoleFocus
            | Message::ConsoleRelease
            | Message::ConsoleOut(_)
            | Message::ConsoleSelectStep(_)
            | Message::ConsoleSelectMove(_)
            | Message::ConsoleSelectEnd
            | Message::ConsoleSelectTick
            | Message::ConsolePick(_)
            | Message::ConsoleSubmit
            | Message::ConsoleDone(..)
            | Message::ConsoleContext(..) => self.console_update(message),
            Message::ModifiersChanged(m) => {
                self.shift = m.shift();
                Task::none()
            }
            Message::WindowResized(size) => {
                self.window = size;
                Task::none()
            }
            Message::Escape if self.console.open && self.console.close_popup() => {
                self.console_focus()
            }
            // Full screen: Esc docks the console again (as the full-screen diff).
            Message::Escape if self.console.open && self.console.full => {
                self.update(Message::ConsoleFull)
            }
            Message::Escape => {
                if self.theme_menu {
                    return self.close_theme_menu(false);
                } else if self.branch_popup.is_some() {
                    return self.branch_popup_escape();
                } else if self.rules_editor.as_ref().is_some_and(|r| r.confirm_leave) {
                    // The question over the whole window goes first.
                    return self.update(Message::RulesLeave(false));
                } else if self.confirm.is_some() {
                    self.confirm = None;
                } else if self.stash_ask.is_some() && self.graph_shown() {
                    if !self.branch_busy {
                        self.stash_ask = None;
                    }
                } else if self.stash_form.as_ref().is_some_and(|f| !f.in_changes)
                    && self.graph_shown()
                {
                    self.stash_form = None;
                } else if self.projects_open && !self.settings_open && self.wt_confirm.is_some() {
                    self.wt_confirm = None;
                } else if self.merge_error.is_some() && !self.settings_open {
                    self.merge_error = None;
                } else if self.branch_confirm.is_some() && self.graph_shown() {
                    self.cancel_delete_branch();
                } else if self.remote_notice.is_some() {
                    self.remote_notice = None;
                    self.notice_action = None;
                } else if self.rules_shown() {
                    return self.update(Message::CloseRules);
                } else if self.settings_open {
                    return self.update(Message::CloseSettings);
                } else if self.projects_open {
                    return self.update(Message::CloseProjects);
                } else if self.pr_open && self.remote_busy.is_none() {
                    self.pr_open = false;
                } else if self.changes_error.is_some() {
                    self.changes_error = None;
                } else if self.changes_open && self.discard_confirm.is_some() {
                    self.discard_confirm = None;
                } else if self.changes_open && self.mark_confirm.is_some() {
                    self.mark_confirm = None;
                } else if self.changes_open
                    && self.stash_form.as_ref().is_some_and(|f| f.in_changes)
                {
                    // Back to the commit form.
                    self.stash_form = None;
                } else if self.changes_open && self.subject_focused && self.completion.is_some() {
                    // The grey completion goes; the field keeps the focus.
                    self.subject_focused = false;
                } else if self.changes_open && !self.line_pick.is_empty() {
                    self.clear_pick();
                } else if self.changes_open {
                    self.changes_open = false;
                } else if self.conflicts_open && self.merge.is_some() {
                    return self.update(Message::CloseConflicts);
                } else if self.diff_full {
                    self.diff_full = false;
                } else if let Some(b) = &self.merge_bar {
                    // While it runs, Esc does nothing (the bar stays).
                    if b.running.is_none() {
                        self.merge_bar = None;
                    }
                } else if self.search.open {
                    if self.search.query.is_empty() {
                        // Closing also drops the filters: none stays active unseen.
                        return self.update(Message::CloseSearch);
                    }
                    self.search.query.clear();
                    return self.run_search();
                } else if self.highlight.is_some() {
                    self.highlight = None;
                    self.list_focus = ListFocus::Graph;
                } else {
                    self.detail_open = false;
                    self.list_focus = ListFocus::Graph;
                }
                Task::none()
            }
            Message::Reload => Task::batch([self.reload(), self.refresh_changes()]),
            // Whatever the screen: the badge of "Changes" follows edits made
            // outside Oxtree (local read only, no network).
            Message::WindowFocused if self.conflicts_open && self.merge.is_some() => {
                Task::batch([self.refresh_changes(), self.conflicts_check()])
            }
            Message::WindowFocused if self.loaded().is_some() => {
                Task::batch([self.refresh_changes(), self.merge_bar_refresh()])
            }
            Message::WindowFocused | Message::Noop => Task::none(),
            Message::NoticeExpired(id) => {
                if id == self.notice_id && self.remote_notice.as_ref().is_some_and(|(ok, _)| *ok) {
                    self.remote_notice = None;
                    self.notice_action = None;
                }
                Task::none()
            }
            Message::CopyText(t) => iced::clipboard::write(t),
            Message::OpenUrl(url) => {
                // Not a remote operation: a failure must not end one in progress.
                Task::perform(background(move || remote::open_url(&url)), |r| match r {
                    Some(Err(e)) => Message::UrlFailed(e),
                    _ => Message::Noop,
                })
            }
            Message::UrlFailed(e) => {
                self.remote_notice = Some((
                    false,
                    format!(
                        "{}\n{e}",
                        i18n::tr("Could not open link", "Impossible d'ouvrir le lien")
                    ),
                ));
                self.notice_action = None;
                self.arm_notice()
            }
            Message::OpenConflicts => {
                self.projects_open = false;
                self.settings_open = false;
                self.conflicts_open = self.merge.is_some();
                // From the Modifications screen: back there afterwards.
                if self.conflicts_open {
                    self.conflicts_from_changes = self.changes_open;
                    self.changes_open = false;
                }
                Task::none()
            }
            Message::CloseConflicts => {
                self.conflicts_open = false;
                self.confirm = None;
                if std::mem::take(&mut self.conflicts_from_changes) {
                    return self.update(Message::OpenChanges);
                }
                Task::none()
            }
            Message::SetConflictsView(view) => {
                self.conflicts_view = view;
                self.conflict_cursor = 0;
                Task::batch([
                    operation::snap_to(Id::new(CONFLICT_ID), scrollable::RelativeOffset::START),
                    self.save_settings(),
                ])
            }
            Message::ConflictSelectFile(file) => {
                self.conflict_file = file;
                self.conflict_cursor = 0;
                operation::snap_to(Id::new(CONFLICT_ID), scrollable::RelativeOffset::START)
            }
            Message::ConflictChoose(file, block, choice) => {
                if let Some(m) = self.merge.as_mut() {
                    m.set_choice(
                        file,
                        block,
                        match choice {
                            Choice::Ours => vec![Side::Ours],
                            Choice::Theirs => vec![Side::Theirs],
                            Choice::Both => vec![Side::Ours, Side::Theirs],
                            Choice::Reset => vec![],
                        },
                    );
                }
                // Stacked view: resolving the last block of a file writes it.
                let done = self
                    .merge
                    .as_ref()
                    .and_then(|m| m.files.get(file))
                    .is_some_and(|f| f.is_resolved());
                if done {
                    self.write_conflict_file(file);
                }
                Task::none()
            }
            Message::ConflictSend(file, block, side) => {
                if let Some(m) = self.merge.as_mut() {
                    m.send_side(file, block, side);
                }
                Task::none()
            }
            Message::ConflictWrite(file) => {
                self.write_conflict_file(file);
                Task::none()
            }
            Message::ConflictNav(delta) => {
                let Some(file) = self
                    .merge
                    .as_ref()
                    .and_then(|m| m.files.get(self.conflict_file))
                else {
                    return Task::none();
                };
                let count = file.block_count();
                if count == 0 {
                    return Task::none();
                }
                let next = self
                    .conflict_cursor
                    .saturating_add_signed(delta)
                    .min(count - 1);
                self.conflict_cursor = next;
                let y = ui::conflict_offset(file, next);
                operation::scroll_to(
                    Id::new(CONFLICT_ID),
                    scrollable::AbsoluteOffset { x: 0.0, y },
                )
            }
            // Not while a commit (or another write) runs.
            Message::AskCommit | Message::AskAbort if self.branch_busy => Task::none(),
            Message::AskCommit => {
                if self.merge.as_ref().is_some_and(MergeState::ready) {
                    self.confirm = Some(Confirm::Commit);
                }
                Task::none()
            }
            Message::AskAbort => {
                self.confirm = Some(Confirm::Abort);
                Task::none()
            }
            Message::CancelConfirm => {
                self.confirm = None;
                Task::none()
            }
            Message::ConfirmYes => {
                // As `can_commit`: a Pull would move HEAD under the commit.
                if self.branch_busy || self.remote_busy == Some(RemoteOp::Pull) {
                    return Task::none();
                }
                let Some(action) = self.confirm.take() else {
                    return Task::none();
                };
                self.merge_ending_commit = matches!(action, Confirm::Commit);
                if self.merge_ending_commit {
                    // `git commit`: hooks may take seconds.
                    self.committing = true;
                    self.wip_after_commit = self.wip_selected;
                    self.branch_busy = true;
                    self.merge_error = None;
                    self.hold_notice(i18n::tr("Committing…", "Commit en cours…").into());
                }
                let path = self.path.clone();
                Task::perform(
                    background(move || match action {
                        Confirm::Commit => merge::commit(&path).map(|_| ()),
                        Confirm::Abort => merge::abort(&path),
                    }),
                    |r| {
                        Message::MergeDone(r.unwrap_or_else(|| {
                            Err(MergeError::Invalid(
                                i18n::tr("operation interrupted", "opération interrompue").into(),
                            ))
                        }))
                    },
                )
            }
            Message::MergeDone(result) => {
                if self.committing {
                    self.committing = false;
                    self.branch_busy = false;
                }
                match result {
                    Ok(()) => {
                        self.merge = None;
                        self.conflicts_open = false;
                        self.conflicts_from_changes = false;
                        let notice = self.merge_ended();
                        Task::batch([self.reload(), notice])
                    }
                    // The merge stays in progress; git's output kept, copyable.
                    Err(MergeError::Refused(text)) => {
                        self.commit_refused(&text);
                        Task::batch([self.reload(), self.arm_notice()])
                    }
                    Err(e) => {
                        self.wip_after_commit = false;
                        self.merge_error = Some(e.to_string());
                        Task::none()
                    }
                }
            }
            Message::RemoteRun(op) => {
                if self.remote_busy.is_some() || self.branch_busy || self.loaded().is_none() {
                    return Task::none();
                }
                // A branch without upstream: the first push publishes it.
                let op = match (op, self.loaded()) {
                    (RemoteOp::Push, Some(l))
                        if l.data.refs.iter().any(|r| {
                            r.is_head && r.kind == RefKind::Local && r.upstream.is_none()
                        }) =>
                    {
                        RemoteOp::PushNew
                    }
                    _ => op,
                };
                self.remote_busy = Some(op);
                self.hold_notice(match (op, i18n::is_fr()) {
                    (RemoteOp::PullRequest, true) => "Création de la pull request…".into(),
                    (RemoteOp::PullRequest, false) => "Creating the pull request…".into(),
                    (_, true) => format!("{} en cours…", op.label()),
                    (_, false) => format!("{} in progress…", op.label()),
                });
                let path = self.path.clone();
                let pr = (
                    self.pr_title.trim().to_string(),
                    self.pr_body.text().trim().to_string(),
                    self.pr_base.trim().to_string(),
                );
                Task::perform(
                    background(move || match op {
                        RemoteOp::PullRequest => remote::create_pr(&path, &pr.0, &pr.1, &pr.2),
                        _ => remote::run(&path, op),
                    }),
                    move |r| {
                        Message::RemoteDone(
                            op,
                            r.unwrap_or_else(|| {
                                Err(i18n::tr("operation interrupted", "opération interrompue")
                                    .to_string())
                            }),
                        )
                    },
                )
            }
            Message::RemoteDone(op, result) => {
                self.remote_busy = None;
                match result {
                    Ok(text) => {
                        let headline = match op {
                            RemoteOp::PullRequest => {
                                self.pr_open = false;
                                self.pr_title.clear();
                                self.pr_body = text_editor::Content::new();
                                self.notice_action = remote::find_url(&text).map(NoticeAction::Url);
                                i18n::tr("Pull request created", "Pull request créée").to_string()
                            }
                            RemoteOp::Pull | RemoteOp::Fetch
                                if text.contains("Already up to date") =>
                            {
                                i18n::tr("Already up to date", "Déjà à jour").to_string()
                            }
                            RemoteOp::Push | RemoteOp::PushNew => {
                                self.notice_action = Some(NoticeAction::CreatePr);
                                i18n::tr("Push finished", "Push terminé").to_string()
                            }
                            _ => format!("{} {}", op.label(), i18n::tr("finished", "terminé")),
                        };
                        self.remote_notice = Some((true, format!("{headline}\n{text}")));
                        Task::batch([self.reload(), self.arm_notice()])
                    }
                    Err(e) => {
                        let headline = remote::explain(&e).map_or_else(
                            || format!("{} {}", op.label(), i18n::tr("failed", "a échoué")),
                            str::to_string,
                        );
                        self.remote_notice = Some((false, format!("{headline}\n{e}")));
                        self.arm_notice()
                    }
                }
            }
            Message::OpenPr => {
                self.pr_open = true;
                self.changes_open = false;
                self.projects_open = false;
                self.settings_open = false;
                let branch = match self.loaded().map(|l| &l.data.head) {
                    Some(HeadState::Branch { name, .. }) => name.clone(),
                    _ => String::new(),
                };
                // A title typed for another branch is stale.
                if self.pr_branch != branch {
                    self.pr_title.clear();
                    self.pr_branch = branch;
                }
                if self.pr_title.is_empty()
                    && let Some(l) = self.loaded()
                    && let Some(t) = l.data.head.target()
                {
                    self.pr_title = l.data.commits[t].summary.clone();
                }
                if self.pr_base.is_empty() {
                    let has = |n: &str| {
                        self.loaded().is_some_and(|l| {
                            l.data
                                .refs
                                .iter()
                                .any(|r| r.kind == RefKind::Local && r.name == n)
                        })
                    };
                    self.pr_base = if has("main") || !has("master") {
                        "main"
                    } else {
                        "master"
                    }
                    .to_string();
                }
                operation::focus(Id::new(PR_TITLE_ID))
            }
            Message::ClosePr => {
                self.pr_open = false;
                Task::none()
            }
            Message::PrTitleChanged(s) => {
                self.pr_title = s;
                Task::none()
            }
            Message::PrBodyAction(action) => {
                self.pr_body.perform(action);
                Task::none()
            }
            Message::PrBaseChanged(s) => {
                self.pr_base = s;
                Task::none()
            }
            Message::DismissRemote => {
                self.remote_notice = None;
                self.notice_action = None;
                Task::none()
            }
            Message::OpenChanges => {
                self.changes_open = true;
                self.pr_open = false;
                self.projects_open = false;
                self.settings_open = false;
                self.changes_error = None;
                Task::batch([self.refresh_changes(), operation::focus(Id::new(COMMIT_ID))])
            }
            Message::CloseChanges => {
                self.changes_open = false;
                Task::none()
            }
            // As the button of the top bar, shown once a repository is open.
            // Only where the button can be clicked: not over the conflict
            // screen, nor behind a confirmation.
            Message::ToggleChanges
                if self.loaded().is_none()
                    || (self.conflicts_open && self.merge.is_some())
                    || self.confirm.is_some() =>
            {
                Task::none()
            }
            Message::ToggleChanges if self.changes_open && !self.settings_open => {
                self.update(Message::CloseChanges)
            }
            Message::ToggleChanges => self.update(Message::OpenChanges),
            Message::ChangesLoaded(asked, result) => {
                let next = if self.changes_read.finish() {
                    self.read_changes()
                } else {
                    Task::none()
                };
                // Read from the repository left since (switch of project), or
                // already outdated: another read follows.
                if asked != self.path || self.changes_read.is_running() {
                    return next;
                }
                let shown = self.apply_changes(result);
                self.prefill();
                self.recheck();
                Task::batch([shown, next])
            }
            Message::WipFileClicked(path, staged) => {
                let now = Instant::now();
                let key = (path, staged);
                let double = self
                    .last_wip_click
                    .as_ref()
                    .is_some_and(|(k, t)| *k == key && now.duration_since(*t) < DOUBLE_CLICK);
                self.last_wip_click = (!double).then(|| (key.clone(), now));
                let (path, staged) = key;
                if double {
                    return self.update(Message::OpenChangesAt(path, staged));
                }
                self.list_focus = ListFocus::WipFiles;
                self.update(Message::ChangeSelect(path, staged))
            }
            Message::ChangeSelect(path, staged) => {
                if self.changes_open {
                    self.list_focus = ListFocus::Changes;
                }
                self.change_sel = Some((path.clone(), staged));
                self.change_diff = None;
                self.diff_stale = false;
                self.mark_confirm = None;
                self.clear_pick();
                self.load_change_diff(path, staged)
            }
            Message::ChangeDiffLoaded(path, staged, result) => {
                if self.change_sel.as_ref() == Some(&(path, staged)) {
                    let fresh = Arc::unwrap_or_clone(result);
                    // Same lines (window focus, nothing changed): the picks stay;
                    // otherwise the indices of the previous diff mean nothing.
                    let same = match (&self.change_diff, &fresh) {
                        (Some(Ok(old)), Ok(new)) => repo::same_lines(old, new),
                        _ => false,
                    };
                    if !same {
                        self.clear_pick();
                        self.diff_gen = self.diff_gen.wrapping_add(1);
                    }
                    self.change_diff = Some(fresh);
                    self.diff_stale = false;
                    if let Some((path, _)) = &self.change_sel {
                        return self.editor_check(path);
                    }
                }
                Task::none()
            }
            Message::Stage(paths) | Message::Unstage(paths) if paths.is_empty() => Task::none(),
            Message::Stage(paths) => self.change_op(move |w| changes::stage(w, &paths)),
            Message::WorktreesLoaded(asked, _) if asked != self.path => Task::none(),
            Message::WorktreesLoaded(_, result) => {
                self.worktrees = Some(result);
                self.suggest_wt_path();
                Task::none()
            }
            Message::WtBranchChanged(s) => {
                self.wt_branch = s;
                self.suggest_wt_path();
                Task::none()
            }
            Message::WtPathChanged(s) => {
                self.wt_path_edited = !s.trim().is_empty();
                self.wt_path = s;
                Task::none()
            }
            Message::CreateWorktree => {
                let branch = self.wt_branch.trim().to_string();
                // "Copy as path" in the Explorer adds quotes.
                let folder = PathBuf::from(self.wt_path.trim().trim_matches('"'));
                if self.wt_busy || branch.is_empty() || folder.as_os_str().is_empty() {
                    return Task::none();
                }
                self.wt_busy = true;
                self.wt_notice = None;
                let dir = self.path.clone();
                let asked = dir.clone();
                Task::perform(
                    background(move || {
                        worktree::create(&dir, &folder, &branch).map_err(|e| e.to_string())
                    }),
                    move |r| {
                        Message::WorktreeCreated(
                            asked.clone(),
                            r.unwrap_or_else(|| {
                                Err(i18n::tr("operation interrupted", "opération interrompue")
                                    .to_string())
                            }),
                        )
                    },
                )
            }
            Message::WorktreeCreated(asked, _) | Message::WorktreeRemoved(asked, _)
                if asked != self.path =>
            {
                Task::none()
            }
            Message::WorktreeCreated(_, result) => {
                self.wt_busy = false;
                match result {
                    Ok(path) => {
                        self.wt_notice = Some((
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
                        self.wt_branch.clear();
                        self.wt_path.clear();
                        self.wt_path_edited = false;
                        // A new branch may have been made: the graph shows it.
                        Task::batch([self.load_worktrees(), self.reload()])
                    }
                    Err(e) => {
                        self.wt_notice = Some((false, e));
                        Task::none()
                    }
                }
            }
            Message::AskRemoveWorktree(name) => {
                self.wt_confirm = Some(name);
                self.wt_notice = None;
                Task::none()
            }
            Message::CancelRemoveWorktree => {
                self.wt_confirm = None;
                Task::none()
            }
            Message::RemoveWorktree(name) => {
                self.wt_confirm = None;
                if self.wt_busy {
                    return Task::none();
                }
                self.wt_busy = true;
                self.wt_notice = None;
                let dir = self.path.clone();
                let asked = dir.clone();
                Task::perform(
                    background(move || worktree::remove(&dir, &name).map_err(|e| e.to_string())),
                    move |r| {
                        Message::WorktreeRemoved(
                            asked.clone(),
                            r.unwrap_or_else(|| {
                                Err(i18n::tr("operation interrupted", "opération interrompue")
                                    .to_string())
                            }),
                        )
                    },
                )
            }
            Message::WorktreeRemoved(_, result) => {
                self.wt_busy = false;
                self.wt_notice = Some(match result {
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
                self.load_worktrees()
            }
            Message::ToggleThemeMenu => {
                if self.theme_menu {
                    return self.close_theme_menu(false);
                }
                self.theme_menu = true;
                self.theme_before_menu = Some(self.theme_name);
                // A low window: the current theme may be below the fold.
                self.list_scroll[ScrollList::ThemeMenu as usize] = (0.0, 0.0);
                self.reveal_menu_theme()
            }
            Message::CloseThemeMenu => self.close_theme_menu(false),
            Message::CloseRequested(id) => window::is_maximized(id).map(Message::CloseWindow),
            Message::CloseWindow(maximized) => {
                self.window_maximized = maximized;
                // Maximized, or minimized (0 × 0): the size kept is the one
                // of the last close in a normal state. Fractional sizes (scaled
                // display) may fall just under the minimum: 1 px of slack.
                if !maximized
                    && self.window.width >= MIN_WINDOW.width - 1.0
                    && self.window.height >= MIN_WINDOW.height - 1.0
                {
                    self.window_size = Some(self.window);
                }
                // Written here, not in the background: the process ends now.
                // A failure cannot be shown any more; the window closes anyway.
                let _ = settings::save(&self.settings(), settings::ticket());
                iced::exit()
            }
            Message::SetLang(lang) => {
                if self.lang == lang {
                    return Task::none();
                }
                self.lang = lang;
                i18n::set_lang(lang);
                self.save_settings()
            }
            Message::SetTheme(name) => {
                if self.theme_menu {
                    self.theme_name = name;
                    theme::set_theme(name);
                    return self.close_theme_menu(true);
                }
                if self.settings_open {
                    self.list_focus = ListFocus::Themes;
                }
                if self.theme_name == name {
                    return Task::none();
                }
                self.theme_name = name;
                theme::set_theme(name);
                self.save_settings()
            }
            Message::SetChangesTree(tree) => {
                if self.changes_tree == tree {
                    return Task::none();
                }
                self.changes_tree = tree;
                self.save_settings()
            }
            Message::ToggleFolder(staged, path) => {
                let key = (staged, path);
                if !self.collapsed.remove(&key) {
                    self.collapsed.insert(key);
                }
                Task::none()
            }
            // The diff is being read again after a stage: its lines are shifted.
            Message::PickLine(_) | Message::PickHover(_) if self.diff_stale => Task::none(),
            Message::PickLine(i) => {
                let Some(Ok(fd)) = &self.change_diff else {
                    return Task::none();
                };
                match self.pick_anchor {
                    // Shift+click: every changed line between the anchor and
                    // this one takes the anchor's state; the anchor stays.
                    Some(a) if self.shift && a != i => {
                        let on = self.line_pick.contains(&a);
                        let end = i.max(a).min(fd.lines.len().saturating_sub(1));
                        for j in i.min(a)..=end {
                            if changes::picked(&fd.lines[j]).is_none() {
                                continue;
                            }
                            if on {
                                self.line_pick.insert(j);
                            } else {
                                self.line_pick.remove(&j);
                            }
                        }
                    }
                    _ => {
                        if !self.line_pick.remove(&i) {
                            self.line_pick.insert(i);
                        }
                        self.pick_anchor = Some(i);
                    }
                }
                Task::none()
            }
            Message::PickHover(i) => {
                self.pick_hover = Some(i);
                Task::none()
            }
            // Moving from one line to the next, iced may send the "enter" of
            // the new one before the "exit" of the old one.
            Message::PickUnhover(i) => {
                if self.pick_hover == Some(i) {
                    self.pick_hover = None;
                }
                Task::none()
            }
            Message::ClearPick => {
                self.clear_pick();
                Task::none()
            }
            Message::ApplyPicked => {
                let refs = match &self.change_diff {
                    Some(Ok(fd)) => self
                        .line_pick
                        .iter()
                        .filter_map(|&i| fd.lines.get(i).and_then(changes::picked))
                        .collect(),
                    _ => Vec::new(),
                };
                self.apply_lines(refs)
            }
            Message::ApplyLines(refs) => self.apply_lines(refs),
            Message::MarkResolved(path) => {
                self.mark_confirm = None;
                // Its diff is shown, so that the confirmation (if any) is seen.
                let select = if self.change_sel.as_ref() == Some(&(path.clone(), false)) {
                    Task::none()
                } else {
                    self.update(Message::ChangeSelect(path.clone(), false))
                };
                let dir = self.path.clone();
                let check = Task::perform(
                    background(move || {
                        let r =
                            changes::has_conflict_markers(&dir, &path).map_err(|e| e.to_string());
                        (path, r)
                    }),
                    |r| match r {
                        Some((path, r)) => Message::MarkChecked(path, r),
                        None => Message::MarkChecked(
                            String::new(),
                            Err(i18n::tr("check interrupted", "vérification interrompue").into()),
                        ),
                    },
                );
                Task::batch([select, check])
            }
            Message::MarkChecked(path, Ok(true)) => {
                // Asked again only if the file is still the one shown.
                if self.change_sel.as_ref() == Some(&(path.clone(), false)) {
                    self.mark_confirm = Some(path);
                }
                Task::none()
            }
            Message::MarkChecked(path, Ok(false)) | Message::MarkResolvedAnyway(path) => {
                self.mark_confirm = None;
                self.change_op(move |w| changes::stage(w, &[path]))
            }
            Message::MarkChecked(_, Err(e)) => {
                self.changes_error = Some(e);
                Task::none()
            }
            Message::CancelMarkResolved => {
                self.mark_confirm = None;
                Task::none()
            }
            Message::ResolveConflict(path) => {
                let file = self
                    .merge
                    .as_ref()
                    .and_then(|m| m.files.iter().position(|f| f.path == path));
                let select = match file {
                    Some(i) => self.update(Message::ConflictSelectFile(i)),
                    None => Task::none(),
                };
                Task::batch([select, self.update(Message::OpenConflicts)])
            }
            Message::ChangesListHover(over) => {
                self.changes_list_hover = over;
                if !over {
                    self.change_row_hover = None;
                }
                Task::none()
            }
            Message::ChangeRowHover(staged, path, true) => {
                self.change_row_hover = Some((staged, path));
                Task::none()
            }
            Message::ChangeRowHover(staged, path, false) => {
                // Leaving a row after entering the next one must not hide
                // the next one's actions.
                if self.change_row_hover.as_ref() == Some(&(staged, path)) {
                    self.change_row_hover = None;
                }
                Task::none()
            }
            Message::OpenChangedFile(path) => self.editor_update(EditorMsg::Open(path, None)),
            Message::Editor(m) => {
                // Typing in the command field: the arrows are the field's.
                if matches!(m, EditorMsg::CommandChanged(_)) {
                    self.list_focus = ListFocus::Graph;
                }
                self.editor_update(m)
            }
            Message::AskDiscard(..) if self.committing => Task::none(),
            Message::AskDiscard(row, paths) => {
                self.discard_confirm = (!paths.is_empty()).then_some((row, paths));
                Task::none()
            }
            Message::CancelDiscard => {
                self.discard_confirm = None;
                Task::none()
            }
            Message::ConfirmDiscard => match self.discard_confirm.take() {
                Some((_, paths)) => self.change_op(move |w| changes::discard(w, &paths)),
                None => Task::none(),
            },
            Message::DiffScrolled(pane, view) => {
                match pane {
                    DiffScroll::Commit => self.diff_view = Some(view),
                    DiffScroll::Changes => self.change_view = Some(view),
                }
                Task::none()
            }
            Message::MinimapScroll(pane, y) => operation::scroll_to(
                Id::new(pane.id()),
                scrollable::AbsoluteOffset {
                    x: None,
                    y: Some(y),
                },
            ),
            Message::Unstage(paths) => self.change_op(move |w| changes::unstage(w, &paths)),
            Message::SubjectChanged(s) => {
                self.commit_subject = s;
                self.subject_focused = true;
                self.recheck();
                Task::none()
            }
            Message::BodyAction(action) => {
                self.subject_focused = false;
                let edit = action.is_edit();
                // Writing at the very start of the untouched pre-filled text
                // ("Refs T-042"): the description goes on a line of its own
                // above it, rather than glued to the ticket.
                let typing = matches!(
                    action,
                    text_editor::Action::Edit(
                        text_editor::Edit::Insert(_) | text_editor::Edit::Paste(_)
                    )
                );
                let at_start = self.commit_body.cursor().position
                    == text_editor::Position { line: 0, column: 0 };
                if typing && at_start && self.prefill_untouched() {
                    self.commit_body
                        .perform(text_editor::Action::Edit(text_editor::Edit::Enter));
                    self.commit_body
                        .perform(text_editor::Action::Move(text_editor::Motion::Up));
                }
                self.commit_body.perform(action);
                if edit {
                    self.recheck();
                }
                Task::none()
            }
            Message::SetCommitEnforcement(level) => {
                let path = self.path.clone();
                self.commit_enforcement
                    .retain(|(p, _)| !format::same_path(p, &path));
                if let Some(level) = level {
                    self.commit_enforcement.push((path, level));
                }
                // Rules turned back on: an empty form gets its template now.
                self.prefill();
                self.recheck();
                self.save_settings()
            }
            Message::OpenRules(from_settings) => {
                // Changes not saved yet (editor opened from the form, then
                // again from Settings): they are kept, not read again.
                if let Some(ed) = self.rules_editor.as_mut().filter(|ed| ed.dirty()) {
                    ed.from_settings = from_settings;
                    return Task::none();
                }
                let dir = self.path.clone();
                self.rules_editor = Some(RulesEditor {
                    from_settings,
                    dir: dir.clone(),
                    ..RulesEditor::default()
                });
                Task::perform(
                    background({
                        let dir = dir.clone();
                        move || rules_draft::read(&dir)
                    }),
                    move |r| {
                        Message::RulesLoaded(
                            dir.clone(),
                            r.unwrap_or_else(|| Err("read interrupted".to_string())),
                        )
                    },
                )
            }
            Message::RulesLoaded(dir, result) => {
                if let Some(ed) = self
                    .rules_editor
                    .as_mut()
                    .filter(|ed| format::same_path(&ed.dir, &dir))
                {
                    ed.loaded = true;
                    match result {
                        Ok(Some(text)) => {
                            let d = Draft::from_text(&text);
                            ed.original = Some(text);
                            ed.saved = Some(d.clone());
                            ed.draft = Some(d);
                            ed.recheck();
                            // A wrong pattern: its field in sight.
                            ed.advanced = ed.problem.as_ref().is_some_and(|p| {
                                rules_draft::ADVANCED_KEYS.contains(&p.key.as_str())
                            });
                        }
                        Ok(None) => {}
                        Err(e) => ed.error = Some(e),
                    }
                }
                Task::none()
            }
            Message::RulesStartNew => {
                if let Some(ed) = self.rules_editor.as_mut() {
                    ed.draft = Some(Draft::new_file());
                    ed.recheck();
                }
                Task::none()
            }
            Message::RulesEdit(field) => {
                if let Some(ed) = self.rules_editor.as_mut()
                    && let Some(d) = ed.draft.as_mut()
                {
                    d.apply(field);
                    ed.recheck();
                }
                Task::none()
            }
            Message::RulesToggleAdvanced => {
                if let Some(ed) = self.rules_editor.as_mut() {
                    ed.advanced = !ed.advanced;
                }
                Task::none()
            }
            Message::RulesRevert => {
                if let Some(ed) = self.rules_editor.as_mut() {
                    ed.draft = ed.saved.clone();
                    ed.error = None;
                    ed.recheck();
                }
                Task::none()
            }
            Message::SaveRules => {
                let Some(ed) = self.rules_editor.as_mut() else {
                    return Task::none();
                };
                let Some(d) = ed
                    .draft
                    .as_ref()
                    .filter(|_| ed.problem.is_none() && !ed.saving)
                else {
                    return Task::none();
                };
                // Written on this click only (no write in the background),
                // over the file as it was read (else refused).
                let text = rules_draft::write(ed.base(), d);
                let written = d.clone();
                let expected = ed.original.clone();
                ed.saving = true;
                ed.error = None;
                let dir = ed.dir.clone();
                Task::perform(
                    background({
                        let dir = dir.clone();
                        move || {
                            rules_draft::save(&dir, expected.as_deref(), &text)
                                .map(|()| (text, written))
                        }
                    }),
                    move |r| {
                        Message::RulesSaved(
                            dir.clone(),
                            r.unwrap_or_else(|| Err("write interrupted".to_string())),
                        )
                    },
                )
            }
            Message::RulesSaved(dir, result) => {
                if let Some(ed) = self
                    .rules_editor
                    .as_mut()
                    .filter(|ed| format::same_path(&ed.dir, &dir))
                {
                    ed.saving = false;
                    match result {
                        // What was typed while saving stays unsaved.
                        Ok((text, written)) => {
                            ed.original = Some(text);
                            ed.saved = Some(written);
                            ed.saved_once = true;
                            ed.recheck();
                        }
                        Err(e) => ed.error = Some(e),
                    }
                }
                // The form checks with the new rules; the file shows as changed.
                if format::same_path(&dir, &self.path) {
                    self.refresh_changes()
                } else {
                    Task::none()
                }
            }
            Message::CloseRules => {
                if let Some(ed) = self.rules_editor.as_mut()
                    && ed.dirty()
                {
                    ed.confirm_leave = true;
                    return Task::none();
                }
                self.rules_editor = None;
                Task::none()
            }
            Message::RulesLeave(leave) => {
                if leave {
                    // The screen or window asked for while the question was up.
                    let then = self.rules_editor.take().and_then(|ed| ed.then);
                    if let Some(m) = then {
                        return self.update(*m);
                    }
                } else if let Some(ed) = self.rules_editor.as_mut() {
                    ed.confirm_leave = false;
                    ed.then = None;
                }
                Task::none()
            }
            // Tab in the console input (no field takes it): completion there.
            Message::TabPressed if self.console.open => operation::is_focused(Id::new(CONSOLE_ID))
                .map(|focused| {
                    Message::ConsoleKey(Key::Named(Named::Tab), Modifiers::default(), focused)
                }),
            Message::TabPressed => self.tab_subject(),
            Message::CompleteSubject(focused) => {
                let Some(rest) = self.completion.clone().filter(|_| focused) else {
                    return Task::none();
                };
                self.commit_subject.push_str(&rest);
                self.subject_focused = true;
                self.recheck();
                operation::move_cursor_to_end(Id::new(COMMIT_ID))
            }
            Message::MousePressed => {
                if self.subject_focused {
                    operation::is_focused(Id::new(COMMIT_ID)).map(Message::SubjectFocus)
                } else {
                    Task::none()
                }
            }
            Message::SubjectFocus(focused) => {
                self.subject_focused = focused;
                Task::none()
            }
            // The running commit's notice tells whether it amended.
            Message::ToggleAmend if self.committing => Task::none(),
            Message::ToggleAmend => {
                self.amend = !self.amend;
                if self.amend {
                    // Edit the message of HEAD; the current draft is kept aside.
                    if let Some(msg) = self.changes.as_ref().and_then(|c| c.head_message.clone()) {
                        self.draft_before_amend = Some((
                            std::mem::take(&mut self.commit_subject),
                            self.commit_body.text(),
                        ));
                        let (subject, body) = msg.split_once('\n').unwrap_or((&msg, ""));
                        self.commit_subject = subject.trim().to_string();
                        self.commit_body = text_editor::Content::with_text(body.trim());
                    }
                } else if let Some((subject, body)) = self.draft_before_amend.take() {
                    self.commit_subject = subject;
                    self.commit_body = text_editor::Content::with_text(&body);
                }
                self.recheck();
                Task::none()
            }
            Message::DismissChangesError => {
                self.changes_error = None;
                Task::none()
            }
            Message::DoCommit if !self.can_commit() => Task::none(),
            Message::DoCommit => {
                let subject = self.commit_subject.trim().to_string();
                let body = self.commit_body.text();
                let message = if body.trim().is_empty() {
                    subject.to_string()
                } else {
                    format!("{subject}\n\n{}", body.trim())
                };
                let amend = self.amend;
                self.changes_error = None;
                // `git commit` (hooks, signing) may take seconds: the button
                // reads "Committing…", the other writes wait (`branch_busy`).
                self.committing = true;
                self.wip_after_commit = self.wip_selected;
                self.branch_busy = true;
                self.hold_notice(i18n::tr("Committing…", "Commit en cours…").into());
                let path = self.path.clone();
                let asked = path.clone();
                Task::perform(
                    background(move || changes::commit(&path, &message, amend).map(|_| ())),
                    move |r| {
                        Message::CommitDone(
                            asked.clone(),
                            subject.clone(),
                            amend,
                            r.unwrap_or_else(|| {
                                Err(changes::CommitError::Invalid(
                                    i18n::tr("operation interrupted", "opération interrompue")
                                        .into(),
                                ))
                            }),
                        )
                    },
                )
            }
            // Another repository was opened meanwhile (not possible while
            // `branch_busy`, kept as a guard): its state is not touched.
            Message::CommitDone(path, ..) if path != self.path => Task::none(),
            Message::CommitDone(_, subject, amend, result) => {
                self.committing = false;
                // Nothing committed: no history read follows to place the
                // selection (see `wip_after_commit`).
                if result.is_err() {
                    self.wip_after_commit = false;
                }
                self.branch_busy = false;
                match result {
                    Ok(()) => {
                        let what = if amend {
                            i18n::tr("Commit amended", "Commit amendé")
                        } else {
                            i18n::tr("Commit created", "Commit créé")
                        };
                        self.remote_notice = Some((true, format!("{what}\n{subject}")));
                        self.notice_action = None;
                        // A message typed meanwhile is kept.
                        if self.commit_subject.trim() == subject {
                            self.commit_subject.clear();
                            self.commit_body = text_editor::Content::new();
                            self.prefilled_for = None;
                            self.violations.clear();
                        }
                        self.draft_before_amend = None;
                        self.amend = false;
                        self.recheck();
                        Task::batch([self.refresh_changes(), self.reload(), self.arm_notice()])
                    }
                    // Nothing committed: message and staging stay as they were.
                    Err(changes::CommitError::Refused(text)) => {
                        self.commit_refused(&text);
                        Task::batch([self.refresh_changes(), self.arm_notice()])
                    }
                    Err(changes::CommitError::Invalid(e)) => {
                        self.changes_error = Some(e);
                        self.refresh_changes()
                    }
                }
            }
            Message::ChangesOpDone(result) => match result {
                // During a merge, staging may resolve a conflict: the merge
                // state (banner, conflict screen) is read again too.
                Ok(()) if self.merge.is_some() => {
                    Task::batch([self.refresh_changes(), self.reload()])
                }
                Ok(()) => self.refresh_changes(),
                Err(e) => {
                    self.changes_error = Some(e);
                    // The diff may be out of date (that may be the error): read again.
                    self.refresh_changes()
                }
            },
            Message::ToggleOnlyCurrent => {
                let toggled = self.set_only_current(!self.only_current);
                Task::batch([toggled, self.save_settings()])
            }
            Message::SettingsSaved(ticket, Ok(())) => {
                // An older save may end after a newer one failed: only the
                // last one asked tells whether the settings are on disk.
                if settings::is_latest(ticket) {
                    self.settings_error = None;
                }
                Task::none()
            }
            // No top bar over the conflict screen: no way in from there.
            Message::ToggleSettings if self.settings_open => self.update(Message::CloseSettings),
            Message::ToggleSettings if self.conflicts_open && self.merge.is_some() => Task::none(),
            // Over the screen it was opened from, which stays as it is (its
            // flags kept): `view` and Escape test `settings_open` first.
            Message::ToggleSettings => {
                // Back in Settings, the arrows wait for a click on a theme.
                self.list_focus = ListFocus::Graph;
                self.settings_open = true;
                self.editor_detect()
            }
            Message::CloseSettings => {
                self.settings_open = false;
                if self.changes_open || self.pr_open || self.projects_open {
                    return Task::none();
                }
                // Back on the graph: the list is rebuilt, back where it was.
                operation::scroll_to(
                    Id::new(LIST_ID),
                    scrollable::AbsoluteOffset {
                        x: None,
                        y: Some(self.scroll_y),
                    },
                )
            }
            Message::ResetSizes => {
                self.drag = None;
                self.sizes.reset_all();
                self.save_settings()
            }
            Message::OpenSettingsFolder => {
                // Created on this click if no setting was saved yet.
                let open = || settings::create_dir().and_then(|dir| remote::open_folder(&dir));
                Task::perform(background(open), |r| match r {
                    Some(Err(e)) => Message::SettingsFolderFailed(e),
                    _ => Message::Noop,
                })
            }
            Message::SettingsFolderFailed(e) => {
                self.remote_notice = Some((
                    false,
                    format!(
                        "{}\n{e}",
                        i18n::tr("Could not open folder", "Impossible d'ouvrir le dossier")
                    ),
                ));
                self.notice_action = None;
                self.arm_notice()
            }
            Message::OpenInputChanged(s) => {
                self.open_input = s;
                Task::none()
            }
            Message::OpenRepo => {
                // "Copier en tant que chemin d'accès" adds quotes.
                let typed = self.open_input.trim().trim_matches('"').trim();
                if typed.is_empty() {
                    return Task::none();
                }
                let path = PathBuf::from(typed);
                self.open_project(path)
            }
            Message::OpenProjects => {
                let worktrees = if self.loaded().is_some() {
                    self.projects_open = true;
                    self.settings_open = false;
                    self.wt_notice = None;
                    self.wt_confirm = None;
                    self.load_worktrees()
                } else {
                    // The welcome screen is the projects list: shown again.
                    self.settings_open = false;
                    Task::none()
                };
                self.projects_error = None;
                self.init_offer = None;
                Task::batch([self.check_projects(), worktrees])
            }
            Message::ProjectsChecked(missing) => {
                self.projects_missing = missing;
                Task::none()
            }
            Message::CloseProjects => {
                self.projects_open = false;
                self.projects_error = None;
                self.init_offer = None;
                // The list is rebuilt: back where it was.
                operation::scroll_to(
                    Id::new(LIST_ID),
                    scrollable::AbsoluteOffset {
                        x: None,
                        y: Some(self.scroll_y),
                    },
                )
            }
            Message::PickFolder => {
                if self.picking || self.opening {
                    return Task::none();
                }
                self.picking = true;
                self.projects_error = None;
                self.init_offer = None;
                // Start next to the current repository: projects are often siblings.
                let start = self
                    .loaded()
                    .and_then(|l| l.data.workdir.parent().map(Path::to_path_buf))
                    .or_else(|| self.home.as_ref().map(PathBuf::from));
                let title = i18n::tr(
                    "Choose a Git repository folder",
                    "Choisir le dossier d'un dépôt git",
                );
                Task::perform(
                    background(move || picker::pick_folder(title, start.as_deref())),
                    |r| Message::FolderPicked(r.unwrap_or(Ok(None))),
                )
            }
            Message::FolderPicked(result) => {
                self.picking = false;
                match result {
                    Ok(Some(path)) => self.open_project(path),
                    Ok(None) => Task::none(),
                    Err(e) => {
                        self.projects_error = Some(e);
                        Task::none()
                    }
                }
            }
            Message::OpenProject(path) => self.open_project(path),
            Message::ProjectChecked(result) => {
                self.opening = false;
                match result {
                    // Already open: back to its graph.
                    Ok(workdir)
                        if self
                            .loaded()
                            .is_some_and(|l| format::same_path(&l.data.workdir, &workdir)) =>
                    {
                        self.update(Message::CloseProjects)
                    }
                    // A fetch started meanwhile would end on the new repository.
                    Ok(_) if self.remote_busy.is_some() || self.branch_busy => {
                        self.projects_error = Some(busy_switch().into());
                        Task::none()
                    }
                    Ok(workdir) => self.switch_to(workdir),
                    Err((e, not_a_repo)) => {
                        self.projects_error = Some(e);
                        self.init_offer = not_a_repo;
                        Task::none()
                    }
                }
            }
            Message::InitRepo(path) => {
                if self.initing {
                    return Task::none();
                }
                self.initing = true;
                Task::perform(
                    background(move || crate::init::init(&path).map_err(|e| e.to_string())),
                    |r| {
                        Message::InitDone(r.unwrap_or_else(|| {
                            Err(i18n::tr("operation interrupted", "opération interrompue").into())
                        }))
                    },
                )
            }
            Message::InitDone(result) => {
                self.initing = false;
                match result {
                    // The user went elsewhere while git ran: nothing to open.
                    Ok(_) if self.init_offer.take().is_none() => Task::none(),
                    // A fetch started meanwhile would end on the new repository.
                    Ok(_) if self.remote_busy.is_some() || self.branch_busy => {
                        self.projects_error = Some(busy_switch().into());
                        Task::none()
                    }
                    Ok(workdir) => self.switch_to(workdir),
                    Err(e) => {
                        self.projects_error = Some(e);
                        self.init_offer = None;
                        Task::none()
                    }
                }
            }
            Message::DismissInit => {
                self.init_offer = None;
                self.projects_error = None;
                self.init_offer = None;
                Task::none()
            }
            Message::RemoveProject(path) => {
                self.projects.retain(|p| *p != path);
                self.projects_missing.remove(&path);
                self.save_settings()
            }
            // Shown at the bottom of the Settings screen while it is open.
            Message::SettingsSaved(_, Err(e)) if self.settings_open => {
                self.settings_error = Some(e);
                Task::none()
            }
            Message::SettingsSaved(_, Err(e)) => {
                self.settings_error = Some(e.clone());
                self.remote_notice = Some((
                    false,
                    format!(
                        "{}\n{e}",
                        i18n::tr("Settings not saved", "Réglage non enregistré")
                    ),
                ));
                self.notice_action = None;
                self.arm_notice()
            }
            Message::ToggleOnlyOrigin => {
                self.only_origin = !self.only_origin;
                self.save_settings()
            }
            Message::DismissError => {
                self.merge_error = None;
                Task::none()
            }
            // Late detail of a commit left for the "Uncommitted changes" row.
            Message::DetailLoaded(_) if self.wip_selected || self.stash_selected.is_some() => {
                Task::none()
            }
            Message::DetailLoaded(result) => {
                let result = Arc::unwrap_or_clone(result);
                if let (Ok(d), Some(sel), Some(l)) = (&result, self.selected, self.loaded())
                    && l.data.commits.get(sel).map(|c| c.oid) != Some(d.oid)
                {
                    return Task::none();
                }
                let has_files = matches!(&result, Ok(d) if !d.files.is_empty());
                self.detail = Some(result);
                if has_files {
                    self.load_file_diff(0)
                } else {
                    // Full window asked while loading: nothing to show.
                    self.diff_full = false;
                    Task::none()
                }
            }
            Message::SelectFile(i) => {
                self.list_focus = ListFocus::DetailFiles;
                self.show_file(i)
            }
            // The full-window diff is a commit's.
            Message::OpenDiffFull if self.stash_selected.is_some() => Task::none(),
            Message::OpenDiffFull => {
                match &self.detail {
                    // No file, or the detail failed: nothing to show.
                    Some(Ok(d)) if d.files.is_empty() => Task::none(),
                    Some(Err(_)) => Task::none(),
                    // Still loading: the first file comes with the detail.
                    None => {
                        self.diff_full = self.selected.is_some();
                        Task::none()
                    }
                    Some(Ok(_)) => {
                        self.diff_full = true;
                        match self.selected_file {
                            Some(_) => Task::none(),
                            None => self.show_file(0),
                        }
                    }
                }
            }
            Message::CloseDiff => {
                self.diff_full = false;
                Task::none()
            }
            Message::SetDiffLayout(layout) => {
                self.diff_layout = layout;
                self.save_settings()
            }
            Message::DragStart(divider) => {
                self.drag = Some(Drag {
                    divider,
                    start: ui::current_size(self, divider),
                    origin: None,
                });
                Task::none()
            }
            Message::DragMove(pos) => {
                let Some(mut drag) = self.drag else {
                    return Task::none();
                };
                let origin = *drag.origin.get_or_insert(pos);
                self.drag = Some(drag);
                let bounds = ui::size_bounds(self, drag.divider);
                self.sizes
                    .set(drag.divider, sizes::dragged(&drag, origin, pos, bounds));
                Task::none()
            }
            Message::DragEnd => {
                // The size set by hand is kept for the next sessions.
                if self.drag.take().is_some() {
                    return self.save_settings();
                }
                Task::none()
            }
            Message::ResetSize(divider) => {
                self.drag = None;
                self.sizes.reset(divider);
                self.save_settings()
            }
            Message::DividerHover(divider) => {
                self.hovered_divider = divider;
                Task::none()
            }
            Message::FileDiffLoaded(result) => {
                let result = Arc::unwrap_or_clone(result);
                let current = match (&self.detail, self.selected_file) {
                    (Some(Ok(d)), Some(i)) => d.files.get(i).map(|f| (d.oid, f.path.clone())),
                    _ => None,
                };
                if let Ok(fd) = &result
                    && current
                        .as_ref()
                        .is_none_or(|(oid, path)| *oid != fd.oid || *path != fd.path)
                {
                    return Task::none();
                }
                let check = match &result {
                    Ok(fd) => self.editor_check(&fd.path),
                    Err(_) => Task::none(),
                };
                self.file_diff = Some(result);
                check
            }
            Message::CopyHash => {
                let hash = self
                    .selected
                    .and_then(|s| self.loaded().and_then(|l| l.data.commits.get(s)))
                    .map(|c| c.oid.to_string());
                match hash {
                    Some(h) => {
                        self.copied = true;
                        iced::clipboard::write(h)
                    }
                    None => Task::none(),
                }
            }
            Message::CloseDetail => {
                self.detail_open = false;
                self.diff_full = false;
                Task::none()
            }
            Message::ToggleSidebar => {
                // From Settings: the screen below is kept (back there after).
                if !self.settings_open {
                    self.changes_open = false;
                    self.pr_open = false;
                }
                self.sidebar_open = !self.sidebar_open;
                self.save_settings()
            }
            Message::RefFilterChanged(s) => {
                self.ref_filter = s;
                Task::none()
            }
            Message::RefClicked(i) => {
                self.list_focus = ListFocus::Sidebar;
                self.ref_cursor = Some(i);
                // Checked before the click toggles the highlight off.
                let now = Instant::now();
                let double = switch::is_double_click(self.last_ref_click, i, now);
                // A third click starts a new pair.
                self.last_ref_click = (!double).then_some((i, now));
                if double {
                    self.double_click_ref(i)
                } else if self.merge_bar.is_some() {
                    self.merge_bar_ref_clicked(i)
                } else {
                    self.click_ref(i)
                }
            }
            Message::SwitchBranch(i) => Task::batch([self.ask_switch(i), self.reveal_question()]),
            Message::ConfirmSwitch => {
                let popup = self.popup_question();
                let task = self.confirm_switch();
                // Confirmed in the selector: it closes, the notice follows.
                if popup && self.branch_confirm.as_ref().is_some_and(|c| c.running) {
                    self.branch_popup = None;
                }
                task
            }
            Message::BranchSwitched(asked, name, prev, result) => {
                if self
                    .merge_bar
                    .as_ref()
                    .is_some_and(MergeBar::waits_for_switch)
                {
                    return self.switched_for_merge(&asked, &name, prev, result);
                }
                if result.is_ok() && asked == self.path {
                    self.merge_bar = None;
                }
                self.branch_switched(&asked, &name, prev, result)
            }
            Message::MergeBar(m) => self.merge_bar_update(m),
            Message::ToggleMergeBar => self.toggle_merge_bar(),
            Message::BranchPopup(msg) => self.branch_popup_update(msg),
            Message::Stash(msg) => self.stash_update(msg),
            Message::SwitchBack(name) => self.switch_back(&name),
            Message::RefRowHover(i, true) => {
                self.ref_row_hover = Some(i);
                Task::none()
            }
            Message::RefRowHover(i, false) => {
                // Leaving a row after entering the next one keeps the next one's ✕.
                if self.ref_row_hover == Some(i) {
                    self.ref_row_hover = None;
                }
                Task::none()
            }
            Message::AskDeleteBranch(i) => {
                self.ask_delete_branch(i);
                Task::none()
            }
            Message::CancelDeleteBranch => {
                self.cancel_delete_branch();
                // Cancelled in the selector: back to its field.
                if self.branch_popup.is_some() {
                    return iced::widget::operation::focus(iced::widget::Id::new(NAME_ID));
                }
                Task::none()
            }
            Message::ConfirmDeleteBranch => self.confirm_delete_branch(),
            Message::BranchDeleted(asked, name, hash, result) => {
                self.branch_deleted(&asked, name, &hash, result)
            }
            Message::RemoteBranchDeleted(remote, branch, result) => {
                self.remote_branch_deleted(&remote, &branch, result)
            }
            Message::RestoreBranch => self.restore_branch(),
            Message::BranchRestored(asked, name, result) => {
                self.branch_restored(&asked, &name, result)
            }
            Message::ClearHighlight => {
                self.highlight = None;
                Task::none()
            }
            Message::ToggleSearch => {
                // Over another screen the button shows "closed": it opens.
                let covered =
                    self.changes_open || self.pr_open || self.projects_open || self.settings_open;
                if self.search.open && !covered {
                    self.update(Message::CloseSearch)
                } else {
                    self.update(Message::OpenSearch)
                }
            }
            Message::OpenSearch => {
                self.list_focus = ListFocus::Graph;
                // The search selects commits of the list: leave the diff first.
                self.diff_full = false;
                self.changes_open = false;
                self.pr_open = false;
                self.projects_open = false;
                self.settings_open = false;
                self.search.open = true;
                operation::focus(Id::new(SEARCH_ID))
            }
            Message::CloseSearch => {
                self.search = Search {
                    generation: self.search.generation + 1,
                    ..Search::default()
                };
                Task::none()
            }
            Message::QueryChanged(q) => {
                self.search.query = q;
                self.run_search()
            }
            Message::AuthorChanged(a) => {
                self.search.author = a;
                self.run_search()
            }
            Message::PathInputChanged(p) => {
                self.search.path_input = p;
                Task::none()
            }
            Message::ApplyPath => self.apply_path(),
            Message::ClearPath => {
                self.search.path_input.clear();
                self.search.path_filter = None;
                self.run_search()
            }
            Message::PeriodChanged(p) => {
                self.search.period = Some(p);
                self.run_search()
            }
            Message::HideToggled(hide) => {
                self.search.hide = hide;
                let task = self
                    .selected
                    .and_then(|c| self.position_of(c))
                    .map(|pos| self.scroll_to_row(pos, true));
                if self.selected.and_then(|c| self.position_of(c)).is_none() {
                    self.scroll_y = 0.0;
                    return operation::scroll_to(
                        Id::new(LIST_ID),
                        scrollable::AbsoluteOffset {
                            x: None,
                            y: Some(0.0),
                        },
                    );
                }
                task.unwrap_or_else(Task::none)
            }
            Message::SearchSubmit => {
                if self.shift {
                    self.goto_result(-1)
                } else {
                    self.goto_result(1)
                }
            }
            Message::NextResult => self.goto_result(1),
            Message::PrevResult => self.goto_result(-1),
            Message::SearchDone(generation, results) => {
                if generation != self.search.generation {
                    return Task::none();
                }
                self.search.busy = false;
                self.search.results = Some(results.clone());
                self.search.current = None;
                // The "Uncommitted changes" row keeps its summary.
                if results.is_empty() || self.wip_selected {
                    return Task::none();
                }
                // Start from the current selection when it matches, else the first result.
                let pos = self
                    .selected
                    .and_then(|s| results.binary_search(&s).ok())
                    .unwrap_or(0);
                self.search.current = Some(pos);
                self.select(results[pos], true)
            }
            Message::PathFilterDone(path, result) => {
                match (&self.search.path_filter, result.as_ref()) {
                    (Some((p, None)), Ok(set)) if *p == path => {
                        self.search.path_filter = Some((path, Some(Arc::new(set.clone()))));
                        self.run_search()
                    }
                    (Some((p, None)), Err(_)) if *p == path => {
                        self.search.path_filter = None;
                        self.run_search()
                    }
                    _ => Task::none(),
                }
            }
        }
    }

    fn apply_path(&mut self) -> Task<Message> {
        let path = self.search.path_input.trim().to_string();
        if path.is_empty() {
            self.search.path_filter = None;
            return self.run_search();
        }
        let Some(loaded) = self.loaded() else {
            return Task::none();
        };
        let data = loaded.data.clone();
        self.search.path_filter = Some((path.clone(), None));
        self.search.busy = true;
        let p2 = path.clone();
        Task::perform(
            background(move || {
                let oids: Vec<Oid> = data.commits.iter().map(|c| c.oid).collect();
                repo::commits_touching(&data.workdir, &oids, &p2).map(|set| {
                    data.commits
                        .iter()
                        .enumerate()
                        .filter(|(_, c)| set.contains(&c.oid))
                        .map(|(i, _)| i)
                        .collect::<HashSet<usize>>()
                })
            }),
            move |r| {
                Message::PathFilterDone(
                    path.clone(),
                    Arc::new(r.unwrap_or_else(|| {
                        Err(RepoError::Git(
                            i18n::tr("computation interrupted", "calcul interrompu").into(),
                        ))
                    })),
                )
            },
        )
    }

    /// The settings kept between sessions, as they are now.
    fn settings(&self) -> Settings {
        Settings {
            lang: self.lang,
            only_current: self.only_current,
            changes_tree: self.changes_tree,
            // A theme tried in the menu is not saved until kept.
            theme: self.theme_before_menu.unwrap_or(self.theme_name),
            diff_split: self.diff_layout == DiffLayout::Split,
            conflicts_columns: self.conflicts_view == ConflictsView::Columns,
            sidebar: self.sidebar_open,
            console_at_launch: self.console.at_launch,
            console_quiet: self.console.quiet,
            only_origin: self.only_origin,
            sizes: self.sizes,
            window: self.window_size,
            maximized: self.window_maximized,
            projects: self.projects.clone(),
            commit_enforcement: self.commit_enforcement.clone(),
            editor: self.editor.choice,
            editor_command: self.editor.command.clone(),
        }
    }

    /// Writes the settings kept between sessions, off the UI thread.
    fn save_settings(&self) -> Task<Message> {
        let s = self.settings();
        let ticket = settings::ticket();
        Task::perform(background(move || settings::save(&s, ticket)), move |r| {
            Message::SettingsSaved(
                ticket,
                r.unwrap_or_else(|| {
                    Err(i18n::tr("write interrupted", "écriture interrompue").to_string())
                }),
            )
        })
    }

    /// Shows only the commits that impact the current branch, or everything.
    /// The selection stays in view; the search is redone on the new rows.
    fn set_only_current(&mut self, on: bool) -> Task<Message> {
        if self.only_current == on {
            return Task::none();
        }
        self.only_current = on;
        let search = if self.search.is_active() {
            self.run_search()
        } else {
            Task::none()
        };
        let scroll = match self.selected.and_then(|s| self.position_of(s)) {
            Some(pos) => self.scroll_to_row(pos, true),
            None => operation::snap_to(Id::new(LIST_ID), scrollable::RelativeOffset::START),
        };
        Task::batch([search, scroll])
    }

    fn click_ref(&mut self, i: usize) -> Task<Message> {
        // A branch hidden by "Branche courante seule": show everything first.
        let hidden = self.only_current
            && self.loaded().is_some_and(|l| {
                l.data
                    .refs
                    .get(i)
                    .is_some_and(|r| !l.focus.contains(r.target))
            });
        let unhide = if hidden {
            self.set_only_current(false)
        } else {
            Task::none()
        };
        Task::batch([unhide, self.click_ref_shown(i)])
    }

    fn click_ref_shown(&mut self, i: usize) -> Task<Message> {
        let Some(loaded) = self.loaded() else {
            return Task::none();
        };
        let Some(r) = loaded.data.refs.get(i) else {
            return Task::none();
        };
        let tip = r.target;
        if r.kind == RefKind::Tag {
            self.highlight = None;
            return self.select(tip, true);
        }
        if self.highlight.as_ref().is_some_and(|h| h.ref_index == i) {
            self.highlight = None;
            return Task::none();
        }
        self.highlight = self.highlight_of(i);
        self.select(tip, true)
    }

    /// Highlight of the branch of the ref at `i` (none for a tag).
    fn highlight_of(&self, i: usize) -> Option<Highlight> {
        let loaded = self.loaded()?;
        let r = loaded.data.refs.get(i)?;
        if r.kind == RefKind::Tag {
            return None;
        }
        let tip = r.target;
        let parents: Vec<Vec<usize>> = loaded
            .data
            .commits
            .iter()
            .map(|c| c.parents.clone())
            .collect();
        let head_target = loaded.data.head.target();
        let is_head_branch = head_target == Some(tip)
            || (r.is_head && matches!(loaded.data.head, HeadState::Branch { .. }))
            || head_target.is_none();
        let (chain, fork) = graph::branch_chain(&parents, tip, &loaded.head_chain, is_head_branch);
        let own_commits = if is_head_branch { 0 } else { chain.len() };
        let merged = !is_head_branch && loaded.head_ancestors.contains(&tip);
        Some(Highlight {
            ref_index: i,
            chain,
            fork,
            own_commits,
            merged,
        })
    }

    /// Commit form is complete: message, something staged (or amending), and
    /// no merge in progress, no other write running (commit, switch, pull).
    pub fn can_commit(&self) -> bool {
        let Some(ch) = self.changes.as_ref() else {
            return false;
        };
        !ch.busy_state
            && !self.switching
            && !self.branch_busy
            && self.remote_busy != Some(RemoteOp::Pull)
            && !self.commit_subject.trim().is_empty()
            && (!ch.staged.is_empty() || self.amend)
            && !(self.commit_level() == Level::Error && !self.violations.is_empty())
    }

    /// Enforcement chosen on this computer for the open project.
    pub fn local_enforcement(&self) -> Option<Level> {
        settings::enforcement_for(&self.commit_enforcement, &self.path)
    }

    /// What the rules do now: no file or an invalid one checks nothing.
    pub fn commit_level(&self) -> Level {
        match self.changes.as_ref().map(|c| &c.rules) {
            Some(commit_rules::Loaded::Rules(r)) => {
                self.local_enforcement().unwrap_or(r.enforcement)
            }
            _ => Level::Off,
        }
    }

    /// Checks the message against the rules again (after any change of the
    /// message, of the rules or of their enforcement).
    fn recheck(&mut self) {
        let on = self.commit_level() != Level::Off;
        let ch = self.changes.as_ref();
        self.violations = match ch.and_then(|c| c.rules.rules()) {
            Some(r) if on => commit_rules::check(r, &self.commit_subject, &self.commit_body.text()),
            _ => Vec::new(),
        };
        self.completion = ch
            .and_then(|c| c.rules.rules())
            .filter(|_| on && !self.amend)
            .and_then(|r| commit_rules::completion(r, &self.commit_subject));
    }

    /// `message` takes the user away from the rules editor: another screen
    /// of the top bar or a shortcut, the window closing, or Settings closed
    /// by its gear when the editor was opened from it.
    fn leaves_rules(&self, message: &Message) -> bool {
        match message {
            Message::SelectCommit(_)
            | Message::OpenConflicts
            | Message::OpenPr
            | Message::OpenChanges
            | Message::OpenChangesAt(..)
            | Message::ToggleChanges
            | Message::ToggleMergeBar
            | Message::CloseChanges
            | Message::OpenProjects
            | Message::OpenProject(_)
            | Message::OpenSearch
            | Message::BranchPopup(PopupMsg::OpenNew(_))
            | Message::Stash(StashMsg::OpenForm)
            | Message::CloseRequested(_) => true,
            Message::BranchPopup(PopupMsg::Toggle) => self.branch_popup.is_none(),
            Message::CloseSettings => self.rules_editor.as_ref().is_some_and(|r| r.from_settings),
            // To the graph, unless Settings is up (it keeps its screen).
            Message::ToggleSidebar => !self.settings_open,
            _ => false,
        }
    }

    /// The rules editor is the screen shown (opened from the form, it gives
    /// way to Settings opened over it).
    pub fn rules_shown(&self) -> bool {
        self.rules_editor
            .as_ref()
            .is_some_and(|r| r.from_settings || !self.settings_open)
    }

    /// Fills an empty description with the template of the rules, once per
    /// branch (and again after each commit).
    fn prefill(&mut self) {
        let Some(ch) = self.changes.as_ref() else {
            return;
        };
        let Some(rules) = ch.rules.rules() else {
            return;
        };
        let branch = ch.branch.clone();
        let body = self.commit_body.text();
        // The text put for another branch, untouched: it follows the branch.
        let stale = self
            .prefilled_for
            .as_ref()
            .is_some_and(|(b, text)| *b != branch && body.trim() == text.trim());
        let empty = body.trim().is_empty() || stale;
        let done = self
            .prefilled_for
            .as_ref()
            .is_some_and(|(b, _)| *b == branch);
        if self.amend
            || !self.commit_subject.trim().is_empty()
            || !empty
            || self.commit_level() == Level::Off
            || done
        {
            return;
        }
        let text = commit_rules::prefill(rules, branch.as_deref()).unwrap_or_default();
        if stale || !text.is_empty() {
            self.commit_body = text_editor::Content::with_text(&text);
            // Cursor at the start: what is typed there goes above the ticket.
            self.commit_body.perform(text_editor::Action::Move(
                text_editor::Motion::DocumentStart,
            ));
            self.prefilled_for = Some((branch, text));
        }
    }

    /// The description is still the text the rules pre-filled.
    fn prefill_untouched(&self) -> bool {
        self.prefilled_for.as_ref().is_some_and(|(_, text)| {
            !text.is_empty() && self.commit_body.text().trim() == text.trim()
        })
    }

    /// An operation starts whose result replaces the notice: a notice shown
    /// keeps its place (and height) until then, saying what runs (`label`)
    /// instead of an old result, without its action or timer. Hidden then
    /// shown again, it moved the whole screen up and down.
    fn hold_notice(&mut self, label: String) {
        self.notice_action = None;
        self.notice_id += 1;
        self.notice_wait = self
            .remote_notice
            .is_some()
            .then_some((self.notice_id, label));
    }

    /// The text of a held notice while its operation runs (see
    /// `hold_notice`); a newer notice or the end of the operation ends it.
    pub fn notice_waiting(&self) -> Option<&str> {
        let busy = self.branch_busy || self.remote_busy.is_some();
        self.notice_wait
            .as_ref()
            .filter(|(id, _)| busy && *id == self.notice_id)
            .map(|(_, label)| label.as_str())
    }

    /// Starts the timer that closes a success notice (errors and links stay).
    fn arm_notice(&mut self) -> Task<Message> {
        self.notice_id += 1;
        let id = self.notice_id;
        let keep = matches!(
            self.notice_action,
            Some(
                NoticeAction::Url(_)
                    | NoticeAction::Restore { .. }
                    | NoticeAction::SwitchBack(_)
                    | NoticeAction::SwitchTo(_)
                    | NoticeAction::SwitchToThen(_)
                    | NoticeAction::RestoreStash(..)
                    | NoticeAction::PopStash(..)
            )
        );
        let ok = self.remote_notice.as_ref().is_some_and(|(ok, _)| *ok);
        if !ok || keep {
            return Task::none();
        }
        Task::perform(
            background(|| std::thread::sleep(Duration::from_secs(8))),
            move |_| Message::NoticeExpired(id),
        )
    }

    /// Reads the working tree status again; merged into the next read if
    /// one is running.
    fn refresh_changes(&mut self) -> Task<Message> {
        if self.changes_read.request() {
            self.read_changes()
        } else {
            Task::none()
        }
    }

    /// Status read itself (`ChangesLoaded`); see `refresh_changes`.
    fn read_changes(&self) -> Task<Message> {
        let path = self.path.clone();
        let asked = path.clone();
        Task::perform(background(move || changes::status(&path)), move |r| {
            Message::ChangesLoaded(
                asked.clone(),
                Arc::new(r.unwrap_or_else(|| {
                    Err(RepoError::Git(
                        i18n::tr("operation interrupted", "opération interrompue").into(),
                    ))
                })),
            )
        })
    }

    /// Takes a status read (see `take_changes`), then places the
    /// "Uncommitted changes" row if it came or went.
    fn apply_changes(&mut self, result: Arc<Result<Changes, RepoError>>) -> Task<Message> {
        let (before, had) = (self.wip_shown(), self.has_wip());
        let task = self.take_changes(result);
        let (after, has) = (self.wip_shown(), self.has_wip());
        Task::batch([task, self.wip_changed(before, after, had, has)])
    }

    /// Takes a status read: lists, selection, badge count, diff to read.
    fn take_changes(&mut self, result: Arc<Result<Changes, RepoError>>) -> Task<Message> {
        match Arc::unwrap_or_clone(result) {
            Ok(c) => {
                let has = |list: &[changes::Change], p: &str| list.iter().any(|x| x.path == p);
                // Keep the selection (it may have moved between lists).
                let before = self.change_sel.clone();
                self.change_sel = match self.change_sel.take() {
                    Some((p, st)) if has(if st { &c.staged } else { &c.unstaged }, &p) => {
                        Some((p, st))
                    }
                    Some((p, st)) if has(if st { &c.unstaged } else { &c.staged }, &p) => {
                        Some((p, !st))
                    }
                    _ => c
                        .unstaged
                        .first()
                        .map(|x| (x.path.clone(), false))
                        .or_else(|| c.staged.first().map(|x| (x.path.clone(), true))),
                };
                // A pending "discard" whose files changed list is no
                // longer the one the user is asked about.
                if self
                    .discard_confirm
                    .as_ref()
                    .is_some_and(|(_, ps)| ps.iter().any(|p| !has(&c.unstaged, p)))
                {
                    self.discard_confirm = None;
                }
                self.change_count = Some(c.count());
                self.changes = Some(c);
                // Another file or the other list: the diff shown is not its.
                if self.change_sel != before {
                    self.change_diff = None;
                    self.diff_stale = false;
                    self.clear_pick();
                }
                if !self.changes_open && !self.wip_preview_shown() {
                    // Screen closed: the diff is reloaded when it opens.
                    self.diff_stale = false;
                    return Task::none();
                }
                return match self.change_sel.clone() {
                    Some((p, st)) => self.load_change_diff(p, st),
                    None => {
                        self.change_diff = None;
                        self.diff_stale = false;
                        Task::none()
                    }
                };
            }
            Err(e) => {
                // The badge keeps the last count read (a passing error); it
                // stays hidden if no read ever worked (bare repository).
                // The error is only shown on the Modifications screen: read
                // from elsewhere (window focus), it would hold Esc.
                if self.changes_open {
                    self.changes_error = Some(e.to_string());
                }
                // No new diff will come: the one shown answers again.
                self.diff_stale = false;
            }
        }
        Task::none()
    }

    fn load_change_diff(&mut self, path: String, staged: bool) -> Task<Message> {
        let dir = self.path.clone();
        let p = path.clone();
        Task::perform(
            background(move || changes::diff(&dir, &p, staged)),
            move |r| {
                Message::ChangeDiffLoaded(
                    path.clone(),
                    staged,
                    Arc::new(r.unwrap_or_else(|| {
                        Err(RepoError::Git(
                            i18n::tr("operation interrupted", "opération interrompue").into(),
                        ))
                    })),
                )
            },
        )
    }

    /// Reads the worktrees of the open repository (`WorktreesLoaded`).
    fn load_worktrees(&self) -> Task<Message> {
        let dir = self.path.clone();
        let asked = dir.clone();
        Task::perform(
            background(move || worktree::list(&dir).map_err(|e| e.to_string())),
            move |r| {
                Message::WorktreesLoaded(
                    asked.clone(),
                    r.unwrap_or_else(|| {
                        Err(i18n::tr("read interrupted", "lecture interrompue").to_string())
                    }),
                )
            },
        )
    }

    /// The new worktree's folder follows the branch typed, until edited.
    fn suggest_wt_path(&mut self) {
        if self.wt_path_edited {
            return;
        }
        let main = self
            .worktrees
            .as_ref()
            .and_then(|w| w.as_ref().ok())
            .and_then(|w| w.iter().find(|i| i.name.is_none()))
            .map(|i| i.path.clone())
            .or_else(|| self.loaded().map(|l| l.data.workdir.clone()));
        self.wt_path = match main {
            Some(main) if !self.wt_branch.trim().is_empty() => {
                worktree::suggested_path(&main, self.wt_branch.trim())
                    .display()
                    .to_string()
            }
            _ => String::new(),
        };
    }

    /// Forgets the picked lines, the Shift+click anchor and the hovered handle.
    fn clear_pick(&mut self) {
        self.line_pick.clear();
        self.pick_hover = None;
        self.pick_anchor = None;
    }

    /// Stages (or unstages, in the staged diff) the given lines of the file
    /// shown in the Modifications screen.
    fn apply_lines(&mut self, refs: Vec<changes::Picked>) -> Task<Message> {
        let Some((path, staged)) = self.change_sel.clone() else {
            return Task::none();
        };
        // No diff shown, or one being read again after a stage: nothing to
        // pick from. Nothing staged while the index is being committed.
        if self.committing
            || refs.is_empty()
            || self.diff_stale
            || !matches!(self.change_diff, Some(Ok(_)))
        {
            return Task::none();
        }
        self.clear_pick();
        // Until the diff is read again, its lines are not those of the index:
        // no second pick on them (it would take shifted lines). It stays on
        // screen meanwhile, so that the page does not flash and keeps its
        // scroll position.
        self.diff_stale = true;
        self.change_op(move |w| changes::apply_lines(w, &path, staged, &refs))
    }

    /// Runs a write operation on a background thread.
    fn change_op(
        &self,
        op: impl FnOnce(&std::path::Path) -> Result<(), RepoError> + Send + 'static,
    ) -> Task<Message> {
        // The working tree is changing under a switch; the index is being
        // committed.
        if self.switching || self.committing {
            return Task::none();
        }
        let path = self.path.clone();
        Task::perform(background(move || op(&path)), move |r| {
            Message::ChangesOpDone(match r {
                Some(r) => r.map_err(|e| e.to_string()),
                None => Err(i18n::tr("operation interrupted", "opération interrompue").to_string()),
            })
        })
    }

    /// `git commit` refused (a hook, signing…): a kept notice with git's
    /// output, to copy. "fatal:" is git's own refusal; otherwise a hook
    /// said no (its output, if any).
    fn commit_refused(&mut self, output: &str) {
        let headline = if output.contains("gpg failed to sign") {
            i18n::tr(
                "GPG signing failed: use a graphical pinentry or turn off commit.gpgsign",
                "Signature GPG impossible\u{a0}: utilisez un pinentry graphique ou désactivez commit.gpgsign",
            )
        } else if output.contains("fatal:") {
            i18n::tr("Commit refused by git", "Commit refusé par git")
        } else if output.is_empty() {
            i18n::tr(
                "Commit refused by a hook (no output)",
                "Commit refusé par un hook (aucune sortie)",
            )
        } else {
            i18n::tr(
                "Commit refused by a hook:",
                "Commit refusé par un hook\u{a0}:",
            )
        };
        self.remote_notice = Some((false, format!("{headline}\n{output}").trim().to_string()));
        self.notice_action =
            (!output.is_empty()).then(|| NoticeAction::CopyOutput(output.to_string()));
    }

    /// Reloads history and merge state from disk.
    /// Messages of the git console. Kept out of `update`: its stack frame,
    /// already large in debug builds, must not grow (`update` calls itself).
    #[inline(never)]
    fn console_update(&mut self, message: Message) -> Task<Message> {
        let task = self.console_message(message);
        self.console.sync();
        task
    }

    #[inline(never)]
    fn console_message(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::ToggleConsoleAtLaunch => {
                self.console.at_launch = !self.console.at_launch;
                self.save_settings()
            }
            Message::ToggleConsole => {
                let c = &mut self.console;
                c.open = !c.open;
                c.popup = None;
                if !c.open {
                    c.full = false;
                    return self.save_settings();
                }
                c.welcome();
                Task::batch([
                    self.console_focus(),
                    self.console_context(),
                    self.save_settings(),
                ])
            }
            Message::ToggleConsoleSuggest => {
                self.console.quiet = !self.console.quiet;
                self.console.popup = None;
                self.save_settings()
            }
            Message::ConsoleFull => {
                self.console.full = !self.console.full;
                self.console_focus()
            }
            Message::ConsoleInput(value) => {
                self.console.edit(value);
                Task::none()
            }
            Message::ConsoleFocus => Task::batch([
                operation::focus(Id::new(CONSOLE_ID)),
                operation::move_cursor_to_end(Id::new(CONSOLE_ID)),
            ]),
            Message::ConsoleRelease => {
                if self.console.view.selection().is_some() {
                    return Task::none();
                }
                self.console_message(Message::ConsoleFocus)
            }
            Message::ConsoleOut(action) => match action {
                // Typing in the output goes to the prompt.
                text_editor::Action::Edit(text_editor::Edit::Insert(ch)) => {
                    let mut input = self.console.input.clone();
                    input.push(ch);
                    self.console.edit(input);
                    self.console_focus()
                }
                text_editor::Action::Edit(text_editor::Edit::Paste(pasted)) => {
                    let mut input = self.console.input.clone();
                    input.push_str(pasted.lines().next().unwrap_or_default());
                    self.console.edit(input);
                    self.console_focus()
                }
                text_editor::Action::Edit(_) => Task::none(),
                action => {
                    if matches!(action, text_editor::Action::Click(_)) {
                        self.console.selecting = true;
                    }
                    self.console.view.perform(action);
                    Task::none()
                }
            },
            Message::ConsoleSelectMove(p) => {
                self.console.pointer = Some(p);
                self.console_select_step(false)
            }
            Message::ConsoleSelectEnd => {
                self.console.selecting = false;
                self.console.pointer = None;
                Task::none()
            }
            Message::ConsoleSelectTick => self.console_select_step(true),
            Message::ConsoleSelectStep(step) => {
                let c = &mut self.console;
                let Some(step) = step.filter(|_| c.selecting) else {
                    c.ticking = false;
                    return Task::none();
                };
                c.view.perform(text_editor::Action::Drag(step.drag));
                // Back in 30 ms while the cursor stays past the edge.
                Task::perform(
                    background(|| std::thread::sleep(Duration::from_millis(30))),
                    |_| Message::ConsoleSelectTick,
                )
            }
            Message::ConsoleClear => {
                self.console.clear();
                operation::focus(Id::new(CONSOLE_ID))
            }
            Message::ConsolePick(i) => {
                self.console.select(i);
                self.console.accept();
                self.console_focus()
            }
            Message::ConsoleSubmit => {
                if let Some(l) = self.loaded() {
                    self.console.label = crate::ui::console::prompt_label(l);
                }
                self.console_submit()
            }
            _ => self.console_other(message),
        }
    }

    /// Selection held past the top or bottom of the output: one step of
    /// scrolling, done by an operation on the output (it knows where the
    /// output is and how far it is scrolled). One step at a time.
    fn console_select_step(&mut self, from_tick: bool) -> Task<Message> {
        let c = &mut self.console;
        // A step or its timer is under way: it reads the latest pointer.
        if c.ticking && !from_tick {
            return Task::none();
        }
        let (Some(pointer), true) = (c.pointer, c.selecting) else {
            c.ticking = false;
            return Task::none();
        };
        c.ticking = true;
        iced::advanced::widget::operate(SelectScroll {
            target: Id::new(CONSOLE_OUT_ID),
            pointer,
            step: None,
        })
        .map(Message::ConsoleSelectStep)
    }

    /// Runs the submitted line (or the console command it is).
    fn console_submit(&mut self) -> Task<Message> {
        match self.console.submit() {
            console::Submit::Nothing => self.console_focus(),
            console::Submit::Close => self.update(Message::ToggleConsole),
            console::Submit::Run(args) => {
                let Some(workdir) = self.loaded().map(|l| l.data.workdir.clone()) else {
                    self.console.running = None;
                    return Task::none();
                };
                let writes = console::writes(&args);
                let asked = workdir.clone();
                Task::batch([
                    self.console_focus(),
                    Task::perform(
                        background(move || console::run(&workdir, &args)),
                        move |out| {
                            Message::ConsoleDone(
                                asked.clone(),
                                writes,
                                Arc::new(out.unwrap_or_else(|| console::Output {
                                    ok: false,
                                    stdout: String::new(),
                                    stderr: "interrupted".into(),
                                })),
                            )
                        },
                    ),
                ])
            }
        }
    }

    #[inline(never)]
    fn console_other(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::ConsoleDone(workdir, writes, out) => {
                self.console.running = None;
                self.console.output(&out);
                let here = self
                    .loaded()
                    .is_some_and(|l| format::same_path(&l.data.workdir, &workdir));
                if !(writes && here) {
                    return self.console_focus();
                }
                // The graph, the branches and the changes follow what git did.
                // A failed command may still have written (a merge stopped on
                // conflicts): reloaded too, but said only after a success.
                if out.ok {
                    self.console.push(
                        console::LineKind::Hint,
                        i18n::tr(
                            "Graph, branches and changes refreshed.",
                            "Graphe, branches et modifications rafraîchis.",
                        ),
                    );
                }
                Task::batch([self.console_focus(), self.update(Message::Reload)])
            }
            Message::ConsoleContext(workdir, result) => {
                let here = self
                    .loaded()
                    .is_some_and(|l| format::same_path(&l.data.workdir, &workdir));
                if here && let Ok(ctx) = Arc::unwrap_or_clone(result) {
                    self.console.ctx = Some(ctx);
                }
                Task::none()
            }
            _ => Task::none(),
        }
    }

    /// A key for the screen (not for a field that has the focus).
    fn screen_key(&mut self, key: Key, modifiers: Modifiers) -> Task<Message> {
        match () {
            _ if self.settings_open && !self.rules_shown() => {
                match (self.list_focus, key.as_ref()) {
                    (ListFocus::Themes, Key::Named(Named::ArrowDown)) => self.step_theme(1),
                    (ListFocus::Themes, Key::Named(Named::ArrowUp)) => self.step_theme(-1),
                    _ => Task::none(),
                }
            }
            _ if self.conflicts_open && self.merge.is_some() => Task::none(),
            _ if self.changes_open
                && self.confirm.is_none()
                && !self.subject_focused
                && !self.pr_open
                && !self.projects_open
                && !self.settings_open
                && !self.rules_shown() =>
            {
                match key.as_ref() {
                    Key::Named(Named::ArrowDown) => self.step_change(1),
                    Key::Named(Named::ArrowUp) => self.step_change(-1),
                    _ => Task::none(),
                }
            }
            _ if self.changes_open
                || self.pr_open
                || self.projects_open
                || self.settings_open
                || self.rules_shown() =>
            {
                Task::none()
            }
            _ if self.diff_full => self.diff_key(&key, modifiers),
            _ => {
                let page = (self.viewport_h / theme::ROW_H).floor().max(1.0) as isize;
                // While the merge bar is open, a click on a branch picks it:
                // ↑/↓ stay on the graph rather than pick one.
                let side = self.list_focus == ListFocus::Sidebar
                    && self.sidebar_open
                    && self.merge_bar.is_none();
                let files = self.list_focus == ListFocus::DetailFiles
                    && self.detail_open
                    && self.selected.is_some();
                let wip_files = self.list_focus == ListFocus::WipFiles && self.wip_preview_shown();
                match key.as_ref() {
                    Key::Named(Named::ArrowDown) if side => self.step_ref(1),
                    Key::Named(Named::ArrowUp) if side => self.step_ref(-1),
                    Key::Named(Named::ArrowDown) if wip_files => self.step_wip_file(1),
                    Key::Named(Named::ArrowUp) if wip_files => self.step_wip_file(-1),
                    Key::Named(Named::ArrowDown) if files => self.step_file(1),
                    Key::Named(Named::ArrowUp) if files => self.step_file(-1),
                    Key::Named(Named::ArrowDown) => self.move_selection(1),
                    Key::Named(Named::ArrowUp) => self.move_selection(-1),
                    Key::Named(Named::PageDown) => self.move_selection(page),
                    Key::Named(Named::PageUp) => self.move_selection(-page),
                    Key::Named(Named::Home) if modifiers.command() || !self.search.open => {
                        self.move_selection(isize::MIN / 2)
                    }
                    Key::Named(Named::End) if modifiers.command() || !self.search.open => {
                        self.move_selection(isize::MAX / 2)
                    }
                    Key::Named(Named::F3) if modifiers.shift() => self.goto_result(-1),
                    Key::Named(Named::F3) => self.goto_result(1),
                    Key::Named(Named::Enter) if self.selected.is_some() => {
                        self.update(Message::OpenDiffFull)
                    }
                    Key::Named(Named::Enter) if self.wip_selected && self.confirm.is_none() => {
                        self.update(Message::OpenChanges)
                    }
                    // Only opens the confirmation (sidebar shown).
                    Key::Named(Named::Delete) if self.sidebar_open => self.delete_key(),
                    _ => Task::none(),
                }
            }
        }
    }

    /// Tab outside the console: completes the commit subject.
    fn tab_subject(&mut self) -> Task<Message> {
        // Only on the commit form, with something to add.
        if self.changes_open
            && !self.settings_open
            && !self.rules_shown()
            && self.completion.is_some()
        {
            operation::is_focused(Id::new(COMMIT_ID)).map(Message::CompleteSubject)
        } else {
            Task::none()
        }
    }

    /// Tab, ↑, ↓ and Ctrl+L in the console input.
    fn console_key(&mut self, key: Key, modifiers: Modifiers) -> Task<Message> {
        let c = &mut self.console;
        // The list shows only with two items or more: else ↑ / ↓ browse the history.
        let list = c.popup.as_ref().is_some_and(|p| p.items.len() > 1);
        match key.as_ref() {
            Key::Named(Named::Tab) => c.tab(modifiers.shift()),
            Key::Named(Named::ArrowUp) if list => c.move_sel(-1),
            Key::Named(Named::ArrowDown) if list => c.move_sel(1),
            Key::Named(Named::ArrowUp) => c.browse(-1),
            Key::Named(Named::ArrowDown) => c.browse(1),
            Key::Character("l") if modifiers.command() => {
                c.lines.clear();
                return Task::none();
            }
            _ => return Task::none(),
        }
        operation::move_cursor_to_end(Id::new(CONSOLE_ID))
    }

    /// Reads, in the background, what completion needs of the open repository.
    fn console_context(&self) -> Task<Message> {
        let Some(workdir) = self.loaded().map(|l| l.data.workdir.clone()) else {
            return Task::none();
        };
        let asked = workdir.clone();
        Task::perform(
            background(move || console::read_context(&workdir)),
            move |r| {
                Message::ConsoleContext(
                    asked.clone(),
                    Arc::new(r.unwrap_or_else(|| Err("interrupted".into()))),
                )
            },
        )
    }

    /// Focus on the console input, cursor at the end, output scrolled down.
    fn console_focus(&self) -> Task<Message> {
        Task::batch([
            operation::focus(Id::new(CONSOLE_ID)),
            operation::move_cursor_to_end(Id::new(CONSOLE_ID)),
            operation::snap_to_end(Id::new(CONSOLE_OUT_ID)),
        ])
    }

    fn reload(&mut self) -> Task<Message> {
        load_task(self.path.clone())
    }

    /// Checks `path` is in a repository, then opens it (`ProjectChecked`).
    fn open_project(&mut self, path: PathBuf) -> Task<Message> {
        if self.remote_busy.is_some() || self.branch_busy {
            self.projects_error = Some(busy_switch().into());
            return Task::none();
        }
        if self.opening {
            return Task::none();
        }
        self.opening = true;
        self.projects_error = None;
        self.init_offer = None;
        Task::perform(
            background(move || {
                repo::workdir_of(&path).map_err(|e| {
                    let offer = matches!(e, RepoError::NotARepo(_)).then(|| path.clone());
                    (e.to_string(), offer)
                })
            }),
            |r| {
                Message::ProjectChecked(r.unwrap_or_else(|| {
                    Err((
                        i18n::tr("check interrupted", "vérification interrompue").into(),
                        None,
                    ))
                }))
            },
        )
    }

    /// Leaves the current repository (and everything shown about it) for
    /// `workdir`.
    fn switch_to(&mut self, workdir: PathBuf) -> Task<Message> {
        self.path = workdir;
        self.worktrees = None;
        self.wt_busy = false;
        self.branch_busy = false;
        self.branch_popup = None;
        self.new_branch_at = None;
        self.new_branch_then = None;
        self.committing = false;
        self.switching = false;
        self.switch_name = None;
        self.select_head_on_load = false;
        self.wip_after_commit = false;
        self.last_click = None;
        self.last_ref_click = None;
        self.merge_bar = None;
        self.merge_return = None;
        self.select_on_load = None;
        self.conflicts_on_load = false;
        self.wt_branch.clear();
        self.wt_path.clear();
        self.wt_path_edited = false;
        self.wt_confirm = None;
        self.wt_notice = None;
        self.collapsed.clear();
        self.clear_pick();
        self.mark_confirm = None;
        self.discard_confirm = None;
        self.change_row_hover = None;
        self.conflicts_from_changes = false;
        self.implicit = false;
        self.projects_open = false;
        self.projects_error = None;
        self.init_offer = None;
        self.open_input.clear();
        self.scroll_y = 0.0;
        self.ref_filter.clear();
        self.reset_after_reload();
        self.merge = None;
        self.conflicts_open = false;
        self.confirm = None;
        self.merge_error = None;
        self.remote_notice = None;
        self.notice_action = None;
        self.changes_open = false;
        self.changes = None;
        self.change_count = None;
        self.change_sel = None;
        self.change_diff = None;
        self.diff_stale = false;
        self.changes_error = None;
        self.commit_subject.clear();
        self.commit_body = text_editor::Content::new();
        self.draft_before_amend = None;
        self.amend = false;
        self.violations.clear();
        self.completion = None;
        self.rules_editor = None;
        self.prefilled_for = None;
        self.pr_open = false;
        self.pr_title.clear();
        self.pr_body = text_editor::Content::new();
        self.pr_base.clear();
        self.pr_branch.clear();
        self.state = LoadState::Loading;
        Task::batch([self.reload(), self.refresh_changes()])
    }

    /// Projects whose folder is gone, shown "introuvable". Off the UI
    /// thread: a disconnected network drive can take seconds to answer.
    fn check_projects(&self) -> Task<Message> {
        let projects = self.projects.clone();
        Task::perform(
            background(move || {
                projects
                    .into_iter()
                    .filter(|p| !p.is_dir())
                    .collect::<HashSet<_>>()
            }),
            |r| Message::ProjectsChecked(r.unwrap_or_default()),
        )
    }

    /// Indices into the commit list are stale after a reload.
    /// A commit or the "Uncommitted changes" row takes the detail panel.
    fn leave_stash(&mut self) {
        self.stash_selected = None;
        self.stash_view = None;
        self.stash_form = None;
        if !self.branch_busy {
            self.stash_ask = self.stash_ask.take().filter(|a| *a == StashAsk::Clear);
        }
    }

    fn reset_after_reload(&mut self) {
        self.stash_selected = None;
        self.stash_view = None;
        self.stash_hover = None;
        self.list_focus = ListFocus::Graph;
        self.ref_cursor = None;
        self.selected = None;
        self.wip_selected = false;
        self.detail = None;
        self.detail_open = false;
        self.diff_full = false;
        self.selected_file = None;
        self.file_diff = None;
        self.highlight = None;
        self.branch_confirm = None;
        self.ref_row_hover = None;
        // A late result of the previous search must not match the next one.
        self.search = Search {
            generation: self.search.generation + 1,
            ..Search::default()
        };
    }

    /// Takes the merge state read from disk. On a refresh, choices already made
    /// and files already written are kept.
    fn apply_merge(&mut self, fresh: Option<MergeState>, refresh: bool) {
        let Some(mut new) = fresh else {
            self.editor.conflict_changed = None;
            self.merge = None;
            self.merge_return = None;
            self.conflicts_open = false;
            return;
        };
        // A merge found on load is not opened: the graph comes first, with
        // its "FUSION EN COURS" banner (issue #6).
        if let Some(old) = self.merge.take().filter(|_| refresh) {
            new.carry_over(old);
        }
        // The banner names a file of this merge: one edited before the
        // screen opened, else the one already shown, if still there.
        let shown = self
            .editor
            .conflict_changed
            .take()
            .filter(|p| new.files.iter().any(|f| f.path == *p));
        self.editor.conflict_changed = shown.or_else(|| {
            new.files
                .iter()
                .find(|f| f.edited && !f.reloaded)
                .map(|f| f.path.clone())
        });
        self.conflict_file = self.conflict_file.min(new.files.len().saturating_sub(1));
        self.merge = Some(new);
    }

    fn write_conflict_file(&mut self, file: usize) {
        let path = self.path.clone();
        let Some(m) = self.merge.as_mut() else {
            return;
        };
        match m.write_file(&path, file) {
            // Written: no "edited in the editor" banner left for it.
            Ok(()) => {
                let written = m.files.get(file).map(|f| f.path.as_str());
                if self.editor.conflict_changed.as_deref() == written {
                    self.editor.conflict_changed = None;
                }
            }
            Err(merge::MergeError::Changed(p)) => self.editor.conflict_changed = Some(p),
            Err(e) => self.merge_error = Some(e.to_string()),
        }
    }

    pub fn view(&self) -> Element<'_, Message> {
        ui::view(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keep_in_view_scrolls_only_when_the_row_leaves() {
        // Visible: 100..300.
        assert_eq!(keep_in_view(150.0, 24.0, 100.0, 200.0), None);
        assert_eq!(keep_in_view(80.0, 24.0, 100.0, 200.0), Some(80.0));
        assert_eq!(keep_in_view(290.0, 24.0, 100.0, 200.0), Some(114.0));
    }

    #[test]
    fn wip_row_shifts_the_commits_by_one() {
        assert_eq!(slot_of(0, true), ListRow::Wip);
        assert_eq!(slot_of(1, true), ListRow::Commit(0));
        assert_eq!(slot_of(5, true), ListRow::Commit(4));
        assert_eq!(slot_of(0, false), ListRow::Commit(0));
        assert_eq!(slot_of(5, false), ListRow::Commit(5));
    }

    #[test]
    fn arrows_go_through_the_wip_row() {
        // Row 0 is the "Uncommitted changes" row, 4 rows in all.
        assert_eq!(step_position(Some(1), -1, 4), 0);
        assert_eq!(step_position(Some(0), 1, 4), 1);
        assert_eq!(step_position(Some(0), -1, 4), 0);
        // Home, End, nothing selected.
        assert_eq!(step_position(Some(3), isize::MIN / 2, 4), 0);
        assert_eq!(step_position(Some(0), isize::MAX / 2, 4), 3);
        assert_eq!(step_position(None, 1, 4), 0);
    }

    #[test]
    fn scroll_compensates_the_wip_row() {
        let h = theme::ROW_H;
        // Comes while scrolled: the visible commits stay; at the top it pushes.
        assert_eq!(wip_scroll(100.0, false, true), Some(100.0 + h));
        assert_eq!(wip_scroll(0.0, false, true), None);
        // Goes: one row back, unless less than a row is scrolled.
        assert_eq!(wip_scroll(100.0, true, false), Some(100.0 - h));
        assert_eq!(wip_scroll(h / 2.0, true, false), None);
        // Stays (counts updated in place).
        assert_eq!(wip_scroll(100.0, true, true), None);
        assert_eq!(wip_scroll(100.0, false, false), None);
    }

    #[test]
    fn rereads_are_merged_while_one_runs() {
        let mut r = Reread::default();
        assert!(r.request());
        // Three requests during the read: one read after it.
        assert!(!r.request());
        assert!(!r.request());
        assert!(!r.request());
        assert!(r.finish());
        // The result of the first read is outdated: the second one runs.
        assert!(r.is_running());
        // That one over, nothing more.
        assert!(!r.finish());
        assert!(!r.is_running());
        // Idle again: the next request starts at once.
        assert!(r.request());
        assert!(!r.finish());
    }

    /// `update` keeps several `Message`s on its stack frame, large in debug
    /// builds: a bigger payload (`Arc` it) overflows the main thread's stack.
    /// 256 bytes: the size before the git console, which adds none.
    #[test]
    fn message_does_not_grow() {
        let size = std::mem::size_of::<Message>();
        assert!(size <= 256, "Message is {size} bytes");
    }
}
