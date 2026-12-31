//! Characterization tests of `App` (docs/REFACTOR-PLAN.md, step 0.1): they
//! pin down what Escape and the screen messages do today, so that moving
//! the screens to `Nav` and the features to components keeps it.
//!
//! The harness builds an `App` on a temporary repository with one commit,
//! delivers the history as the background read would, then drives messages
//! and drops the tasks they return. Background reads still start (status,
//! editors): harmless; settings are never written (`settings::path` is
//! `None` under test). No assertion reads a translated text.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use git2::{Repository, Signature};

use super::*;
use crate::rules_draft::Draft;

/// A repository with one commit, in a folder of its own: process id, a
/// counter and the time, so that a folder left by an earlier run (git's
/// read-only objects resist removal on Windows) is never reused.
fn repo(name: &str) -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.subsec_nanos());
    let dir = std::env::temp_dir().join(format!(
        "oxtree-app-{name}-{}-{}-{nanos}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&dir).expect("mkdir");
    let repo = Repository::init(&dir).expect("init");
    crate::changes::git_cmd::isolate(&repo);
    std::fs::write(dir.join("a.txt"), "a\n").expect("write");
    let mut index = repo.index().expect("index");
    index.add_path(Path::new("a.txt")).expect("add");
    index.write().expect("index write");
    let tree = repo
        .find_tree(index.write_tree().expect("tree"))
        .expect("find tree");
    let sig = Signature::now("T", "t@t").expect("sig");
    repo.commit(Some("HEAD"), &sig, &sig, "first", &tree, &[])
        .expect("commit");
    dir
}

/// An `App` with `dir`'s history loaded, on the graph.
fn app(name: &str) -> App {
    let dir = repo(name);
    let mut app = App::new(Some(dir.clone()), Settings::default());
    let loaded = load_all(dir.clone()).expect("load");
    drive(&mut app, [Message::Loaded(dir, Arc::new(Ok(loaded)))]);
    assert!(app.loaded().is_some());
    assert!(app.graph_shown());
    app
}

fn drive(app: &mut App, messages: impl IntoIterator<Item = Message>) {
    for m in messages {
        let _ = app.update(m);
    }
}

fn escape(app: &mut App) {
    drive(app, [Message::Escape]);
}

/// The screen flags, in one value to compare.
#[derive(Debug, PartialEq, Eq)]
struct Screens {
    projects: bool,
    settings: bool,
    changes: bool,
    pr: bool,
    diff_full: bool,
    detail: bool,
}

fn screens(app: &App) -> Screens {
    Screens {
        projects: app.projects_open,
        settings: app.settings_open,
        changes: app.changes_open,
        pr: app.pr_open,
        diff_full: app.diff_full,
        detail: app.detail_open,
    }
}

const GRAPH: Screens = Screens {
    projects: false,
    settings: false,
    changes: false,
    pr: false,
    diff_full: false,
    detail: false,
};

fn dirty_rules(app: &mut App, from_settings: bool) {
    app.rules_editor = Some(RulesEditor {
        from_settings,
        dir: app.path.clone(),
        loaded: true,
        draft: Some(Draft::new_file()),
        ..RulesEditor::default()
    });
    assert!(app.rules_editor.as_ref().is_some_and(RulesEditor::dirty));
}

// --- Escape: one link of the chain at a time, in today's order ------------

#[test]
fn escape_docks_a_full_console_before_anything() {
    let mut app = app("esc-console");
    app.console.open = true;
    app.console.full = true;
    app.theme_menu = true;
    dirty_rules(&mut app, false);
    app.rules_editor.as_mut().expect("editor").confirm_leave = true;
    escape(&mut app);
    assert!(app.console.open && !app.console.full);
    assert!(app.theme_menu);
    assert!(app.rules_editor.as_ref().is_some_and(|r| r.confirm_leave));
}

#[test]
fn escape_closes_the_theme_menu_before_anything() {
    let mut app = app("esc-theme");
    app.changes_open = true;
    app.remote_notice = Some((true, "x".into()));
    app.theme_menu = true;
    escape(&mut app);
    assert!(!app.theme_menu);
    assert!(app.changes_open && app.remote_notice.is_some());
}

#[test]
fn escape_answers_the_rules_question_first_and_stays() {
    let mut app = app("esc-rules-ask");
    dirty_rules(&mut app, false);
    app.rules_editor.as_mut().expect("editor").confirm_leave = true;
    app.remote_notice = Some((true, "x".into()));
    escape(&mut app);
    let ed = app.rules_editor.as_ref().expect("still open");
    assert!(!ed.confirm_leave);
    assert!(app.remote_notice.is_some());
}

#[test]
fn escape_drops_the_merge_confirmation_before_the_notice() {
    let mut app = app("esc-confirm");
    app.confirm = Some(Confirm::Commit);
    app.remote_notice = Some((true, "x".into()));
    escape(&mut app);
    assert!(app.confirm.is_none());
    assert!(app.remote_notice.is_some());
}

#[test]
fn escape_closes_the_graph_stash_form_only_on_the_graph() {
    let mut app = app("esc-stash-form");
    app.stash_form = Some(StashForm::default());
    escape(&mut app);
    assert!(app.stash_form.is_none());

    // Behind Settings: Settings closes, the form stays.
    app.stash_form = Some(StashForm::default());
    app.settings_open = true;
    escape(&mut app);
    assert!(!app.settings_open);
    assert!(app.stash_form.is_some());
}

#[test]
fn escape_on_projects_drops_the_worktree_question_then_the_screen() {
    let mut app = app("esc-worktree");
    drive(&mut app, [Message::OpenProjects]);
    assert!(app.projects_open);
    drive(
        &mut app,
        [Message::Worktrees(worktrees::Msg::AskRemove("wt".into()))],
    );
    assert!(app.worktrees.confirming().is_some());
    escape(&mut app);
    assert!(app.worktrees.confirming().is_none());
    assert!(app.projects_open);
    escape(&mut app);
    assert!(!app.projects_open);
}

#[test]
fn escape_is_used_up_by_a_stash_question_while_a_branch_op_runs() {
    let mut app = app("esc-stash-busy");
    app.stash_ask = Some(StashAsk::Clear);
    app.branch_busy = true;
    app.remote_notice = Some((true, "x".into()));
    escape(&mut app);
    assert!(app.stash_ask.is_some() && app.remote_notice.is_some());
    // Off the graph, the question is not the one shown: the notice goes.
    app.changes_open = true;
    escape(&mut app);
    assert!(app.stash_ask.is_some() && app.remote_notice.is_none());
}

#[test]
fn escape_on_projects_drops_the_merge_error_after_the_worktree_question() {
    let mut app = app("esc-projects-error");
    drive(&mut app, [Message::OpenProjects]);
    app.merge_error = Some("x".into());
    drive(
        &mut app,
        [Message::Worktrees(worktrees::Msg::AskRemove("wt".into()))],
    );
    escape(&mut app);
    assert!(app.worktrees.confirming().is_none() && app.merge_error.is_some());
    escape(&mut app);
    assert!(app.merge_error.is_none() && app.projects_open);
    escape(&mut app);
    assert!(!app.projects_open);
}

#[test]
fn the_open_worktree_row_goes_back_to_the_graph() {
    let mut app = app("wt-back");
    drive(&mut app, [Message::OpenProjects]);
    assert!(app.projects_open);
    drive(&mut app, [Message::Worktrees(worktrees::Msg::BackToGraph)]);
    assert!(!app.projects_open);
}

#[test]
fn escape_closes_settings_before_the_merge_error_under_it() {
    let mut app = app("esc-merge-error");
    app.merge_error = Some("x".into());
    app.settings_open = true;
    escape(&mut app);
    assert!(!app.settings_open);
    assert!(app.merge_error.is_some());
    escape(&mut app);
    assert!(app.merge_error.is_none());
}

#[test]
fn escape_drops_the_notice_before_the_screen() {
    let mut app = app("esc-notice");
    app.changes_open = true;
    app.remote_notice = Some((false, "x".into()));
    escape(&mut app);
    assert!(app.remote_notice.is_none());
    assert!(app.changes_open);
    escape(&mut app);
    assert!(!app.changes_open);
}

#[test]
fn escape_closes_a_clean_rules_editor_before_settings() {
    let mut app = app("esc-rules");
    app.settings_open = true;
    app.rules_editor = Some(RulesEditor {
        from_settings: true,
        ..RulesEditor::default()
    });
    escape(&mut app);
    assert!(app.rules_editor.is_none());
    assert!(app.settings_open);
    escape(&mut app);
    assert!(!app.settings_open);
}

#[test]
fn escape_keeps_the_pr_form_while_the_request_runs() {
    let mut app = app("esc-pr");
    app.pr_open = true;
    app.detail_open = true;
    app.remote_busy = Some(RemoteOp::PullRequest);
    escape(&mut app);
    assert!(app.pr_open);
    // TO DECIDE (plan §3): today Escape falls through to the last link and
    // closes the graph's detail panel, hidden behind the form. Nav may fix
    // it on purpose: then change this test, do not copy the behavior.
    assert!(!app.detail_open);
    app.detail_open = true;
    app.remote_busy = None;
    escape(&mut app);
    assert!(!app.pr_open);
    assert!(app.detail_open);
}

#[test]
fn escape_on_changes_unwinds_its_questions_then_closes() {
    let mut app = app("esc-changes");
    app.changes_open = true;
    app.changes_error = Some("x".into());
    app.discard_confirm = Some(("a.txt".into(), vec!["a.txt".into()]));
    app.mark_confirm = Some("a.txt".into());
    app.stash_form = Some(StashForm {
        in_changes: true,
        ..StashForm::default()
    });
    app.line_pick.insert(0);

    escape(&mut app);
    assert!(app.changes_error.is_none() && app.discard_confirm.is_some());
    escape(&mut app);
    assert!(app.discard_confirm.is_none() && app.mark_confirm.is_some());
    escape(&mut app);
    assert!(app.mark_confirm.is_none() && app.stash_form.is_some());
    escape(&mut app);
    assert!(app.stash_form.is_none() && !app.line_pick.is_empty());
    escape(&mut app);
    assert!(app.line_pick.is_empty() && app.changes_open);
    escape(&mut app);
    assert!(!app.changes_open);
}

#[test]
fn escape_on_the_graph_unwinds_diff_search_highlight_detail() {
    let mut app = app("esc-graph");
    app.detail_open = true;
    app.diff_full = true;
    app.search.open = true;
    app.search.query = "first".into();
    app.highlight = Some(Highlight {
        ref_index: 0,
        chain: HashSet::new(),
        fork: None,
        own_commits: 0,
        merged: true,
    });
    app.list_focus = ListFocus::Sidebar;

    escape(&mut app);
    assert!(!app.diff_full && app.search.open);
    escape(&mut app);
    assert!(app.search.open && app.search.query.is_empty());
    escape(&mut app);
    assert!(!app.search.open && app.highlight.is_some());
    escape(&mut app);
    assert!(app.highlight.is_none() && app.list_focus == ListFocus::Graph);
    assert!(app.detail_open);
    escape(&mut app);
    assert_eq!(screens(&app), GRAPH);
}

// --- Screen transitions ----------------------------------------------------

#[test]
fn opening_a_screen_from_settings_leaves_settings() {
    let mut app = app("nav-from-settings");
    drive(&mut app, [Message::ToggleSettings, Message::OpenChanges]);
    assert_eq!(
        screens(&app),
        Screens {
            changes: true,
            ..GRAPH
        }
    );
    drive(&mut app, [Message::ToggleSettings, Message::OpenPr]);
    assert_eq!(screens(&app), Screens { pr: true, ..GRAPH });
    drive(&mut app, [Message::ToggleSettings, Message::OpenProjects]);
    assert_eq!(
        screens(&app),
        Screens {
            projects: true,
            pr: true,
            ..GRAPH
        },
        "Projets goes over the PR form, which stays set below it"
    );
}

#[test]
fn settings_goes_over_the_screen_and_back_to_it() {
    let mut app = app("nav-settings-over");
    drive(&mut app, [Message::OpenChanges, Message::ToggleSettings]);
    assert!(app.settings_open && app.changes_open);
    drive(&mut app, [Message::ToggleSettings]);
    assert_eq!(
        screens(&app),
        Screens {
            changes: true,
            ..GRAPH
        }
    );
}

#[test]
fn toggle_changes_closes_it_unless_settings_is_over_it() {
    let mut app = app("nav-toggle-changes");
    drive(&mut app, [Message::ToggleChanges]);
    assert!(app.changes_open);
    drive(&mut app, [Message::ToggleSettings, Message::ToggleChanges]);
    // Under Settings, the shortcut brings Changes up instead.
    assert!(app.changes_open && !app.settings_open);
    drive(&mut app, [Message::ToggleChanges]);
    assert!(!app.changes_open);
}

#[test]
fn toggle_changes_is_ignored_behind_a_merge_confirmation() {
    let mut app = app("nav-changes-confirm");
    app.confirm = Some(Confirm::Abort);
    drive(&mut app, [Message::ToggleChanges]);
    assert!(!app.changes_open);
}

#[test]
fn sidebar_toggle_goes_back_to_the_graph_except_under_settings() {
    let mut app = app("nav-sidebar");
    let open = app.sidebar_open;
    drive(&mut app, [Message::OpenChanges, Message::ToggleSidebar]);
    assert!(!app.changes_open);
    assert_ne!(app.sidebar_open, open);
    drive(
        &mut app,
        [
            Message::OpenChanges,
            Message::ToggleSettings,
            Message::ToggleSidebar,
        ],
    );
    assert!(app.changes_open && app.settings_open);
    assert_eq!(app.sidebar_open, open);
}

#[test]
fn conflicts_need_a_merge() {
    let mut app = app("nav-conflicts");
    app.changes_open = true;
    app.settings_open = true;
    drive(&mut app, [Message::OpenConflicts]);
    assert!(!app.conflicts_open);
    // Settings closes all the same; Changes, not left, stays.
    assert!(!app.settings_open && app.changes_open);
}

#[test]
fn select_commit_leaves_projects_and_settings_only() {
    let mut app = app("nav-select");
    app.projects_open = true;
    app.settings_open = true;
    app.pr_open = true;
    drive(&mut app, [Message::SelectCommit(0)]);
    assert!(!app.projects_open && !app.settings_open);
    assert!(app.pr_open);
}

fn branch_confirm(app: &App) -> BranchConfirm {
    let data = &app.loaded().expect("loaded").data;
    let (i, r) = data.refs.iter().enumerate().next().expect("a ref");
    BranchConfirm {
        ref_index: i,
        name: r.name.clone(),
        oid: data.commits[r.target].oid,
        hash: String::new(),
        lost: 0,
        target: BranchTarget::Local { upstream: None },
        running: false,
        popup: false,
    }
}

#[test]
fn a_branch_question_goes_when_another_screen_opens() {
    let mut app = app("nav-branch-confirm");
    app.branch_confirm = Some(branch_confirm(&app));
    drive(&mut app, [Message::OpenPr]);
    assert!(app.branch_confirm.is_none());
    drive(&mut app, [Message::ClosePr]);
    app.branch_confirm = Some(branch_confirm(&app));
    drive(&mut app, [Message::OpenChanges]);
    assert!(app.branch_confirm.is_none());
}

#[test]
fn escape_drops_the_branch_question_on_the_graph_unless_it_runs() {
    let mut app = app("esc-branch-confirm");
    app.remote_notice = Some((true, "x".into()));
    let running = BranchConfirm {
        running: true,
        ..branch_confirm(&app)
    };
    app.branch_confirm = Some(running);
    escape(&mut app);
    // Running: kept, and Escape is used up by it.
    assert!(app.branch_confirm.is_some() && app.remote_notice.is_some());
    app.branch_confirm = Some(branch_confirm(&app));
    escape(&mut app);
    assert!(app.branch_confirm.is_none() && app.remote_notice.is_some());
}

// --- The rules editor's "Leave without saving?" guard ----------------------

#[test]
fn leaving_dirty_rules_asks_then_replays_the_screen() {
    let mut app = app("rules-leave");
    dirty_rules(&mut app, false);
    drive(&mut app, [Message::OpenProjects]);
    let ed = app.rules_editor.as_ref().expect("still open");
    assert!(ed.confirm_leave);
    assert!(!app.projects_open);

    // While asked: shortcuts and screens do nothing, and the screen first
    // asked for is the one kept.
    drive(&mut app, [Message::ToggleSettings, Message::OpenChanges]);
    assert!(!app.settings_open && !app.changes_open);
    let then = app.rules_editor.as_ref().and_then(|r| r.then.as_deref());
    assert!(matches!(then, Some(Message::OpenProjects)));

    drive(&mut app, [Message::RulesLeave(true)]);
    assert!(app.rules_editor.is_none());
    assert!(app.projects_open, "the screen asked for is opened");
}

#[test]
fn staying_in_dirty_rules_forgets_the_screen_asked() {
    let mut app = app("rules-stay");
    dirty_rules(&mut app, false);
    drive(&mut app, [Message::OpenChanges, Message::RulesLeave(false)]);
    let ed = app.rules_editor.as_ref().expect("still open");
    assert!(!ed.confirm_leave && ed.then.is_none());
    assert!(!app.changes_open);
}

#[test]
fn clean_rules_close_without_asking() {
    let mut app = app("rules-clean");
    app.rules_editor = Some(RulesEditor::default());
    drive(&mut app, [Message::OpenChanges]);
    assert!(app.rules_editor.is_none());
    assert!(app.changes_open);
}

#[test]
fn closing_settings_under_rules_opened_from_it_asks_first() {
    let mut app = app("rules-settings");
    dirty_rules(&mut app, true);
    app.settings_open = true;
    assert!(app.rules_shown());
    drive(&mut app, [Message::CloseSettings]);
    assert!(app.settings_open);
    assert!(app.rules_editor.as_ref().is_some_and(|r| r.confirm_leave));
}

#[test]
fn the_settings_gear_under_rules_from_settings_asks_then_closes_both() {
    let mut app = app("rules-gear");
    dirty_rules(&mut app, true);
    app.settings_open = true;
    drive(&mut app, [Message::ToggleSettings]);
    assert!(app.settings_open);
    let then = app.rules_editor.as_ref().and_then(|r| r.then.as_deref());
    assert!(matches!(then, Some(Message::CloseSettings)));
    drive(&mut app, [Message::RulesLeave(true)]);
    assert!(app.rules_editor.is_none() && !app.settings_open);
}

#[test]
fn settings_over_rules_from_the_form_closes_alone() {
    let mut app = app("rules-form-settings");
    dirty_rules(&mut app, false);
    app.settings_open = true;
    assert!(!app.rules_shown());
    escape(&mut app);
    assert!(!app.settings_open);
    let ed = app.rules_editor.as_ref().expect("still open");
    assert!(!ed.confirm_leave);
}

#[test]
fn escape_on_dirty_rules_asks_and_leaving_opens_nothing() {
    let mut app = app("rules-escape");
    dirty_rules(&mut app, false);
    escape(&mut app);
    let ed = app.rules_editor.as_ref().expect("still open");
    assert!(ed.confirm_leave && ed.then.is_none());
    drive(&mut app, [Message::RulesLeave(true)]);
    assert!(app.rules_editor.is_none());
    assert_eq!(screens(&app), GRAPH);
}

#[test]
fn stale_change_diff_loaded_cannot_overwrite_fresher_diff() {
    let mut app = app("stale-diff");
    drive(&mut app, [Message::ChangeSelect("new.md".into(), false)]);
    let stale_req = app.change_diff_req;
    drive(&mut app, [Message::ChangeSelect("new.md".into(), false)]);
    let fresh_req = app.change_diff_req;
    assert_ne!(stale_req, fresh_req);

    let fresh = FileDiff {
        oid: git2::Oid::ZERO_SHA1,
        path: "new.md".into(),
        binary: false,
        lines: vec![crate::repo::DiffLine {
            kind: crate::repo::LineKind::Added,
            old_no: None,
            new_no: Some(1),
            text: "hello".into(),
        }],
        truncated: false,
    };
    let stale = FileDiff {
        oid: git2::Oid::ZERO_SHA1,
        path: "new.md".into(),
        binary: false,
        lines: Vec::new(),
        truncated: false,
    };

    drive(
        &mut app,
        [
            Message::ChangeDiffLoaded(fresh_req, "new.md".into(), false, Arc::new(Ok(fresh))),
            Message::ChangeDiffLoaded(stale_req, "new.md".into(), false, Arc::new(Ok(stale))),
        ],
    );

    let shown = app
        .change_diff
        .as_ref()
        .and_then(|r| r.as_ref().ok())
        .expect("fresh diff kept");
    assert_eq!(shown.lines.len(), 1);
    assert_eq!(shown.lines[0].text, "hello");
}

#[test]
fn a_long_remote_operation_shows_its_bar_and_is_cancelled() {
    let mut app = app("cancel-remote");
    let _ = app.start_remote(RemoteOp::Push, "x".into());
    // Quick operations: no bar.
    assert!(app.running_shown().is_none());
    let old = Duration::from_secs(10);
    app.remote_run.as_mut().expect("run").age(old);
    assert!(app.running_shown().is_some_and(|(_, r)| !r.stopping()));
    drive(&mut app, [Message::Run(RunMsg::CancelRemote)]);
    assert!(
        app.running_shown()
            .is_some_and(|(_, r)| r.stopping() && !r.stuck())
    );
    // Git still there long after: said, and "Try again" asks once more.
    app.remote_run.as_mut().expect("run").age(old);
    assert!(app.running_shown().is_some_and(|(_, r)| r.stuck()));
    drive(&mut app, [Message::Run(RunMsg::CancelRemote)]);
    assert!(app.running_shown().is_some_and(|(_, r)| !r.stuck()));
    let cancelled = remote::Failure::Cancelled { moved: false };
    drive(
        &mut app,
        [Message::RemoteDone(RemoteOp::Push, Err(cancelled))],
    );
    assert!(app.remote_busy.is_none() && app.running_shown().is_none());
    assert!(matches!(
        app.notice_action,
        Some(NoticeAction::Cancelled(RemoteOp::Push, _))
    ));
}

#[test]
fn a_running_operation_takes_the_place_of_the_notice_shown() {
    let mut app = app("cancel-held");
    app.remote_notice = Some((true, "x".into()));
    let _ = app.start_remote(RemoteOp::Fetch, "y".into());
    assert!(app.running_shown().is_some());
    // Escape closes the notice, never the operation.
    escape(&mut app);
    assert!(app.remote_notice.is_none());
    assert!(app.remote_run.as_ref().is_some_and(|r| !r.stopping()));
}

#[test]
fn a_long_console_command_replaces_the_prompt() {
    let mut app = app("console-run");
    app.console.run = Some(Running::new("git fetch".into()));
    assert!(app.console.run_shown().is_none());
    let run = app.console.run.as_mut().expect("run");
    run.age(Duration::from_secs(1));
    assert!(app.console.run_shown().is_some_and(|r| !r.stopping()));
    drive(&mut app, [Message::Run(RunMsg::CancelConsole)]);
    assert!(app.console.run_shown().is_some_and(Running::stopping));
    app.console.output(&console::Output {
        ok: false,
        stdout: String::new(),
        stderr: String::new(),
        cancelled: true,
    });
    assert!(app.console.run_shown().is_none());
}
