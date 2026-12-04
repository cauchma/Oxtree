//! The editor that opens files: the "Open files with" setting, the editors
//! detected for it (in the background), opening a file at a line, and the
//! notice when it fails.

use std::collections::HashMap;
use std::path::PathBuf;

use iced::Task;

use super::{App, Message, NoticeAction, background};
use crate::changes;
use crate::editor::{self, Choice, Detected, OpenError};
use crate::i18n;
use crate::merge;
use crate::repo;

/// The setting, and what was found on this computer for Settings.
#[derive(Debug, Default)]
pub struct EditorState {
    pub choice: Choice,
    /// The custom command, kept when another choice is made.
    pub command: String,
    /// Editors found (PATH, usual folders). `None`: not looked for yet.
    pub detected: Option<Vec<Detected>>,
    /// Program of git's editor, used by Automatic (`None`: the system's
    /// default application). Read with `detected`.
    pub auto: Option<String>,
    /// A diff's file is in the working tree, by path (checked off `view`
    /// when the diff loads). Unknown: the button stays active.
    pub present: HashMap<String, bool>,
    /// Conflict screen: this file was edited outside since Oxtree read or
    /// wrote it (nothing written: reload it or overwrite it).
    pub conflict_changed: Option<String>,
}

impl EditorState {
    pub(crate) fn new(choice: Choice, command: String) -> Self {
        EditorState {
            choice,
            command,
            ..EditorState::default()
        }
    }

    /// The file `path` is known to be gone from the working tree.
    pub(crate) fn missing(&self, path: &str) -> bool {
        self.present.get(path) == Some(&false)
    }
}

#[derive(Debug, Clone)]
pub enum EditorMsg {
    /// Opens a file of the working tree (relative path), at a line if any.
    Open(String, Option<u32>),
    /// Opens a conflicted file at its `n`-th conflict marker on disk, else
    /// at the line given.
    OpenConflict(String, usize, Option<u32>),
    Failed(OpenError),
    /// Editors found, and git's editor program.
    Detected(Vec<Detected>, Option<String>),
    Choose(Choice),
    CommandChanged(String),
    /// A diff's file of a project is (or is not) in the working tree.
    Presence(PathBuf, String, bool),
    /// "Open Settings" of the notice of a failure.
    OpenSettings,
    /// Conflict files whose disk content changed (project, paths).
    DiskChanged(PathBuf, Vec<String>),
    /// "Reload from disk" of a conflict file edited outside.
    Reload(usize),
    /// "Overwrite with my choices" of a conflict file edited outside.
    Overwrite(usize),
}

impl From<EditorMsg> for Message {
    fn from(m: EditorMsg) -> Self {
        Message::Editor(m)
    }
}

impl App {
    pub(super) fn editor_update(&mut self, msg: EditorMsg) -> Task<Message> {
        match msg {
            EditorMsg::Open(path, line) => self.open_file(path, None, line),
            EditorMsg::OpenConflict(path, n, line) => self.open_file(path, Some(n), line),
            EditorMsg::Failed(e) => {
                // The rules editor changed: Settings could not show over it.
                let offer =
                    e.needs_settings() && !self.rules_editor.as_ref().is_some_and(|r| r.dirty());
                self.notice_action = offer.then_some(NoticeAction::EditorSettings);
                self.remote_notice = Some((false, e.to_string()));
                self.arm_notice()
            }
            EditorMsg::Detected(found, auto) => {
                self.editor.detected = Some(found);
                self.editor.auto = auto;
                Task::none()
            }
            other => self.editor_settings_update(other),
        }
    }

    /// Opens `path` at `line`, or at its `conflict`-th marker on disk.
    fn open_file(&self, path: String, conflict: Option<usize>, line: Option<u32>) -> Task<Message> {
        let dir = self.path.clone();
        let choice = self.editor.choice;
        let command = self.editor.command.clone();
        Task::perform(
            background(move || {
                let file = changes::file_on_disk(&dir, &path).map_err(|e| {
                    let lead = if i18n::is_fr() {
                        "Impossible d'ouvrir le fichier\u{a0}: "
                    } else {
                        "Could not open the file: "
                    };
                    OpenError::Other(format!("{lead}{e}"))
                })?;
                let line = conflict
                    .and_then(|n| editor::conflict_line(&file, n))
                    .or(line);
                let git = (choice == Choice::Auto)
                    .then(|| repo::editor(&dir))
                    .flatten();
                editor::open(choice, &command, git.as_deref(), &file, line)
            }),
            |r| match r {
                Some(Err(e)) => EditorMsg::Failed(e).into(),
                _ => Message::Noop,
            },
        )
    }

    fn editor_settings_update(&mut self, msg: EditorMsg) -> Task<Message> {
        match msg {
            EditorMsg::Choose(choice) => {
                if self.editor.choice == choice {
                    return Task::none();
                }
                self.editor.choice = choice;
                self.save_settings()
            }
            EditorMsg::CommandChanged(command) => {
                self.editor.command = command;
                self.save_settings()
            }
            // A late answer for a project left since: dropped.
            EditorMsg::Presence(dir, path, there) => {
                if dir == self.path {
                    self.editor.present.insert(path, there);
                }
                Task::none()
            }
            EditorMsg::DiskChanged(dir, paths) => {
                if dir != self.path {
                    return Task::none();
                }
                let Some(m) = self.merge.as_mut() else {
                    return Task::none();
                };
                // A file written then edited again: back to "to stage".
                m.mark_changed(&paths);
                // The file in view first.
                let current = m
                    .files
                    .get(self.conflict_file)
                    .map(|f| f.path.clone())
                    .filter(|p| paths.contains(p));
                if let Some(p) = current.or_else(|| paths.first().cloned()) {
                    self.editor.conflict_changed = Some(p);
                }
                Task::none()
            }
            EditorMsg::Open(..)
            | EditorMsg::OpenConflict(..)
            | EditorMsg::Failed(_)
            | EditorMsg::Detected(..) => Task::none(),
            EditorMsg::Reload(file) => {
                self.editor.conflict_changed = None;
                let dir = self.path.clone();
                if let Some(f) = self.merge.as_mut().and_then(|m| m.files.get_mut(file))
                    && let Err(e) = merge::reload_file(&dir, f)
                {
                    self.merge_error = Some(e.to_string());
                }
                Task::none()
            }
            EditorMsg::Overwrite(file) => {
                let dir = self.path.clone();
                if let Some(m) = self.merge.as_mut() {
                    match m.overwrite_file(&dir, file) {
                        // The banner goes only once the file is written: a
                        // refusal (conflicts left) keeps it in sight.
                        Ok(()) => self.editor.conflict_changed = None,
                        Err(e) => self.merge_error = Some(e.to_string()),
                    }
                }
                Task::none()
            }
            EditorMsg::OpenSettings => {
                self.remote_notice = None;
                self.notice_action = None;
                // An unchanged rules editor would hide Settings: it closes.
                if self.rules_editor.as_ref().is_some_and(|r| !r.dirty()) {
                    self.rules_editor = None;
                }
                self.settings_open = true;
                self.editor_detect()
            }
        }
    }

    /// Looks for the editors and git's editor, in the background (Settings
    /// shows them).
    pub(super) fn editor_detect(&self) -> Task<Message> {
        let dir = self.path.clone();
        Task::perform(
            background(move || {
                let auto = repo::editor(&dir)
                    .as_deref()
                    .and_then(editor::editor_program);
                (editor::detect(), auto)
            }),
            |r| match r {
                Some((found, auto)) => EditorMsg::Detected(found, auto).into(),
                None => Message::Noop,
            },
        )
    }

    /// Compares, in the background, the conflict files on disk with what
    /// Oxtree last read or wrote (window focused back from an editor).
    pub(super) fn conflicts_check(&self) -> Task<Message> {
        let Some(m) = self.merge.as_ref() else {
            return Task::none();
        };
        let files: Vec<(String, Option<Vec<u8>>)> = m
            .files
            .iter()
            .map(|f| (f.path.clone(), f.disk.clone()))
            .collect();
        let dir = self.path.clone();
        Task::perform(
            background(move || {
                let changed = merge::changed_on_disk(&dir, &files);
                (dir, changed)
            }),
            |r| match r {
                Some((dir, changed)) => EditorMsg::DiskChanged(dir, changed).into(),
                None => Message::Noop,
            },
        )
    }

    /// Checks, in the background, that the file of a diff is still in the
    /// working tree (its "open" button).
    pub(super) fn editor_check(&self, path: &str) -> Task<Message> {
        let dir = self.path.clone();
        let path = path.to_string();
        Task::perform(
            background(move || {
                let there = changes::file_on_disk(&dir, &path).is_ok_and(|f| f.is_file());
                (dir, path, there)
            }),
            |r| match r {
                Some((dir, path, there)) => EditorMsg::Presence(dir, path, there).into(),
                None => Message::Noop,
            },
        )
    }
}
