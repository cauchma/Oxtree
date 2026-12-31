//! Captures deterministic `1440×900` screenshots of Oxtree views using
//! `iced::window::screenshot`.
//!
//! Usage:
//! ```text
//! XDG_CONFIG_HOME=/tmp/oxtree-shot-config \
//! cargo run --release --example capture_screenshots -- /tmp/oxtree-demo /tmp/oxtree-shots
//! ```
//!
//! Each shot is written as `<name>.rgba` (little-endian `u32` width, `u32`
//! height, then raw sRGB RGBA8 bytes) so it can be encoded to WebP / PNG
//! without adding extra Rust dependencies.

use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;

use iced::window::Screenshot;
use iced::{Element, Size, Subscription, Task, window};

use oxtree::app::{App, LoadState, Message};
use oxtree::repo::{LineKind, RefKind};
use oxtree::settings::Settings;
use oxtree::theme;

const WIDTH: f32 = 1440.0;
const HEIGHT: f32 = 900.0;
const SETTLE_FRAMES: u8 = 4;

fn main() -> ExitCode {
    let mut args = std::env::args_os().skip(1);
    let repo = args
        .next()
        .map_or_else(|| PathBuf::from("/tmp/oxtree-demo"), PathBuf::from);
    let out_dir = args
        .next()
        .map_or_else(|| PathBuf::from("/tmp/oxtree-shots"), PathBuf::from);

    if let Err(err) = fs::create_dir_all(&out_dir) {
        eprintln!("capture_screenshots: {}: {err}", out_dir.display());
        return ExitCode::FAILURE;
    }

    let settings = Settings {
        window: Some(Size::new(WIDTH, HEIGHT)),
        changes_tree: true,
        ..Settings::default()
    };

    let win = window::Settings {
        size: Size::new(WIDTH, HEIGHT),
        resizable: false,
        decorations: false,
        exit_on_close_request: true,
        ..window::Settings::default()
    };

    let mut app = iced::application(
        move || CaptureApp::boot(repo.clone(), out_dir.clone(), settings.clone()),
        CaptureApp::update,
        CaptureApp::view,
    )
    .settings(iced::Settings {
        default_text_size: theme::TEXT_DEFAULT.into(),
        ..iced::Settings::default()
    })
    .title(CaptureApp::title)
    .theme(CaptureApp::theme)
    .subscription(CaptureApp::subscription)
    .default_font(theme::SANS)
    .window(win);

    for font in theme::FONT_FILES {
        app = app.font(font);
    }

    match app.run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("capture_screenshots: {err}");
            ExitCode::FAILURE
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shot {
    GraphMain,
    CommitDetail,
    BranchesSidebar,
    SearchFilters,
    ChangesStaging,
    GitConsole,
}

impl Shot {
    fn filename(self) -> &'static str {
        match self {
            Shot::GraphMain => "graph-main.rgba",
            Shot::CommitDetail => "commit-detail.rgba",
            Shot::BranchesSidebar => "branches-sidebar.rgba",
            Shot::SearchFilters => "search-filters.rgba",
            Shot::ChangesStaging => "changes-staging.rgba",
            Shot::GitConsole => "git-console.rgba",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    WaitingReady,
    Settling(Shot, u8),
    Capturing(Shot),
    WaitingDetail,
    WaitingBranches,
    WaitingSearch,
    WaitingChanges,
    WaitingChangeDiff,
    WaitingConsoleRun,
    WaitingConsoleSuggest(u8),
    Done,
}

#[derive(Debug, Clone)]
#[allow(
    clippy::large_enum_variant,
    reason = "a few messages in a developer tool"
)]
enum Event {
    Inner(Message),
    Frame,
    Captured(Shot, Screenshot),
}

struct CaptureApp {
    inner: App,
    out_dir: PathBuf,
    phase: Phase,
    ticks: u32,
}

impl CaptureApp {
    fn boot(repo: PathBuf, out_dir: PathBuf, settings: Settings) -> (Self, Task<Event>) {
        let (inner, task) = App::boot(Some(repo), settings);
        (
            Self {
                inner,
                out_dir,
                phase: Phase::WaitingReady,
                ticks: 0,
            },
            task.map(Event::Inner),
        )
    }

    fn title(&self) -> String {
        self.inner.title()
    }

    fn theme(&self) -> iced::Theme {
        self.inner.theme()
    }

    fn subscription(&self) -> Subscription<Event> {
        Subscription::batch([
            self.inner.subscription().map(Event::Inner),
            window::frames().map(|_| Event::Frame),
        ])
    }

    fn view(&self) -> Element<'_, Event> {
        self.inner.view().map(Event::Inner)
    }

    fn dispatch(&mut self, msg: Message) -> Task<Event> {
        self.inner.update(msg).map(Event::Inner)
    }

    fn take_shot(shot: Shot) -> Task<Event> {
        window::oldest().then(move |id| match id {
            Some(win_id) => window::screenshot(win_id).map(move |s| Event::Captured(shot, s)),
            None => Task::none(),
        })
    }

    fn update(&mut self, event: Event) -> Task<Event> {
        match event {
            Event::Inner(msg) => self.dispatch(msg),
            Event::Frame => self.on_frame(),
            Event::Captured(shot, screenshot) => self.on_captured(shot, screenshot),
        }
    }

    fn on_frame(&mut self) -> Task<Event> {
        self.ticks = self.ticks.saturating_add(1);
        if self.ticks > 600 {
            eprintln!("capture_screenshots: timed out in phase {:?}", self.phase);
            return iced::exit();
        }

        match self.phase {
            Phase::WaitingReady => {
                if matches!(self.inner.state, LoadState::Ready(_)) && self.inner.changes.is_some() {
                    self.phase = Phase::Settling(Shot::GraphMain, SETTLE_FRAMES);
                } else if let LoadState::Failed(err) = &self.inner.state {
                    eprintln!("capture_screenshots: failed to open repo: {err}");
                    return iced::exit();
                }
                Task::none()
            }
            Phase::WaitingDetail => {
                if self.inner.detail.is_some() && self.inner.file_diff.is_some() {
                    self.phase = Phase::Settling(Shot::CommitDetail, SETTLE_FRAMES);
                }
                Task::none()
            }
            Phase::WaitingBranches => {
                if self.inner.detail.is_some() && self.inner.file_diff.is_some() {
                    self.phase = Phase::Settling(Shot::BranchesSidebar, SETTLE_FRAMES);
                }
                Task::none()
            }
            Phase::WaitingSearch => {
                let ready = !self.inner.search.busy
                    && self
                        .inner
                        .search
                        .results
                        .as_ref()
                        .is_some_and(|r| !r.is_empty());
                if ready {
                    self.phase = Phase::Settling(Shot::SearchFilters, SETTLE_FRAMES);
                }
                Task::none()
            }
            Phase::WaitingChanges => {
                if self.inner.changes_open && self.inner.changes.is_some() {
                    self.phase = Phase::WaitingChangeDiff;
                    return self.dispatch(Message::ChangeSelect(
                        "src/engine/parser.rs".to_string(),
                        false,
                    ));
                }
                Task::none()
            }
            Phase::WaitingChangeDiff => {
                if let Some(Ok(diff)) = &self.inner.change_diff {
                    // Pick a few added lines so the partial-staging controls are visible.
                    let pick_indices: Vec<usize> = diff
                        .lines
                        .iter()
                        .enumerate()
                        .filter(|(_, line)| matches!(line.kind, LineKind::Added))
                        .map(|(i, _)| i)
                        .take(3)
                        .collect();
                    let mut tasks = Vec::new();
                    for idx in pick_indices {
                        tasks.push(self.dispatch(Message::PickLine(idx)));
                    }
                    self.phase = Phase::Settling(Shot::ChangesStaging, SETTLE_FRAMES);
                    return Task::batch(tasks);
                }
                Task::none()
            }
            Phase::WaitingConsoleRun => {
                if self.inner.console.open
                    && self.inner.console.running.is_none()
                    && self.inner.console.ctx.is_some()
                {
                    self.phase = Phase::WaitingConsoleSuggest(SETTLE_FRAMES);
                    return self.dispatch(Message::ConsoleInput("git switch f".to_string()));
                }
                Task::none()
            }
            Phase::WaitingConsoleSuggest(0) => {
                self.phase = Phase::Settling(Shot::GitConsole, SETTLE_FRAMES);
                Task::none()
            }
            Phase::WaitingConsoleSuggest(left) => {
                self.phase = Phase::WaitingConsoleSuggest(left - 1);
                Task::none()
            }
            Phase::Settling(shot, 0) => {
                self.phase = Phase::Capturing(shot);
                Self::take_shot(shot)
            }
            Phase::Settling(shot, left) => {
                self.phase = Phase::Settling(shot, left - 1);
                Task::none()
            }
            Phase::Capturing(_) | Phase::Done => Task::none(),
        }
    }

    fn on_captured(&mut self, shot: Shot, screenshot: Screenshot) -> Task<Event> {
        let dest = self.out_dir.join(shot.filename());
        if let Err(err) = write_rgba(&dest, &screenshot) {
            eprintln!("capture_screenshots: {}: {err}", dest.display());
            return iced::exit();
        }
        println!(
            "captured {} ({}x{}, scale {:.2})",
            dest.display(),
            screenshot.size.width,
            screenshot.size.height,
            screenshot.scale_factor
        );

        match shot {
            Shot::GraphMain => {
                // Select a feature or merge commit with a clear diff preview.
                let row = self.pick_detail_row();
                self.phase = Phase::WaitingDetail;
                self.dispatch(Message::SelectRow(row))
            }
            Shot::CommitDetail => {
                let mut tasks = vec![
                    self.dispatch(Message::CloseDetail),
                    self.dispatch(Message::ToggleSidebar),
                ];
                if let Some(ref_idx) = self.find_branch_ref("feat/worktree-panel") {
                    tasks.push(self.dispatch(Message::RefClicked(ref_idx)));
                }
                self.phase = Phase::WaitingBranches;
                Task::batch(tasks)
            }
            Shot::BranchesSidebar => {
                self.phase = Phase::WaitingSearch;
                Task::batch([
                    self.dispatch(Message::ClearHighlight),
                    self.dispatch(Message::ToggleSidebar),
                    self.dispatch(Message::OpenSearch),
                    self.dispatch(Message::QueryChanged("graph".to_string())),
                ])
            }
            Shot::SearchFilters => {
                self.phase = Phase::WaitingChanges;
                Task::batch([
                    self.dispatch(Message::CloseSearch),
                    self.dispatch(Message::OpenChanges),
                ])
            }
            Shot::ChangesStaging => {
                self.phase = Phase::WaitingConsoleRun;
                Task::batch([
                    self.dispatch(Message::CloseChanges),
                    self.dispatch(Message::CloseDetail),
                    self.dispatch(Message::ToggleConsole),
                    self.dispatch(Message::ConsoleInput("git status -sb".to_string())),
                    self.dispatch(Message::ConsoleSubmit),
                ])
            }
            Shot::GitConsole => {
                self.phase = Phase::Done;
                iced::exit()
            }
        }
    }

    fn pick_detail_row(&self) -> usize {
        if let LoadState::Ready(loaded) = &self.inner.state {
            for (row, commit) in loaded.data.commits.iter().enumerate() {
                if commit.summary.starts_with("search: add incremental filter") {
                    return row;
                }
            }
            for (row, commit) in loaded.data.commits.iter().enumerate() {
                if commit.summary.starts_with("Merge branch") {
                    return row;
                }
            }
        }
        1
    }

    fn find_branch_ref(&self, name: &str) -> Option<usize> {
        let LoadState::Ready(loaded) = &self.inner.state else {
            return None;
        };
        loaded
            .data
            .refs
            .iter()
            .position(|r| r.kind == RefKind::Local && r.name == name)
    }
}

fn write_rgba(path: &PathBuf, shot: &Screenshot) -> std::io::Result<()> {
    let mut out = Vec::with_capacity(8 + shot.rgba.len());
    out.extend_from_slice(&shot.size.width.to_le_bytes());
    out.extend_from_slice(&shot.size.height.to_le_bytes());
    out.extend_from_slice(&shot.rgba);
    fs::write(path, out)
}
