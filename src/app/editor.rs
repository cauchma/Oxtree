//! The editor that opens files: the "Open files with" setting, the editors
//! detected for it (in the background), opening a file at a line, and the
//! notice when it fails.

use std::collections::HashMap;

use iced::Task;

use super::{App, Message, NoticeAction, background};
use crate::changes;
use crate::editor::{self, Choice, Detected, OpenError};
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
    Failed(OpenError),
    /// Editors found, and git's editor program.
    Detected(Vec<Detected>, Option<String>),
    Choose(Choice),
    CommandChanged(String),
    /// A diff's file is (or is not) in the working tree.
    Presence(String, bool),
    /// "Open Settings" of the notice of a failure.
    OpenSettings,
}

impl From<EditorMsg> for Message {
    fn from(m: EditorMsg) -> Self {
        Message::Editor(m)
    }
}

impl App {
    pub(super) fn editor_update(&mut self, msg: EditorMsg) -> Task<Message> {
        match msg {
            EditorMsg::Open(path, line) => {
                let dir = self.path.clone();
                let choice = self.editor.choice;
                let command = self.editor.command.clone();
                Task::perform(
                    background(move || {
                        let file = changes::file_on_disk(&dir, &path)
                            .map_err(|e| OpenError::Other(e.to_string()))?;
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
            EditorMsg::Failed(e) => {
                self.notice_action = e.needs_settings().then_some(NoticeAction::EditorSettings);
                self.remote_notice = Some((false, e.to_string()));
                self.arm_notice()
            }
            EditorMsg::Detected(found, auto) => {
                self.editor.detected = Some(found);
                self.editor.auto = auto;
                Task::none()
            }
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
            EditorMsg::Presence(path, there) => {
                self.editor.present.insert(path, there);
                Task::none()
            }
            EditorMsg::OpenSettings => {
                self.remote_notice = None;
                self.notice_action = None;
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

    /// Checks, in the background, that the file of a diff is still in the
    /// working tree (its "open" button).
    pub(super) fn editor_check(&self, path: &str) -> Task<Message> {
        let dir = self.path.clone();
        let path = path.to_string();
        Task::perform(
            background(move || {
                let there = changes::file_on_disk(&dir, &path).is_ok_and(|f| f.is_file());
                (path, there)
            }),
            |r| match r {
                Some((path, there)) => EditorMsg::Presence(path, there).into(),
                None => Message::Noop,
            },
        )
    }
}
