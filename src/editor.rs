//! The code editor that opens files: the editors Oxtree knows (found on the
//! PATH or in their usual folders), how each one opens a file at a line, a
//! custom command, and the system's default application. Opening a file
//! never writes in the repository and never uses the network.
//!
//! Programs are started directly (`Command::new` and arguments), never
//! through a shell: a file name cannot inject a command.

use std::ffi::{OsStr, OsString};
use std::fmt;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::i18n;
use crate::repo::{DiffLine, LineKind};

/// Editors Oxtree knows: detected, and opened at a line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Known {
    VsCode,
    Codium,
    Cursor,
    Zed,
    Sublime,
    Idea,
    PyCharm,
    WebStorm,
    RustRover,
    CLion,
    GoLand,
    Kate,
    GnomeTextEditor,
    Gedit,
    NotepadPp,
}

/// How an editor is told the line to open the file at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Syntax {
    /// `-g {file}:{line}` (VS Code and its forks).
    Goto,
    /// `{file}:{line}`.
    Colon,
    /// `--line {line} {file}` (JetBrains).
    LineFlag,
    /// `-n{line} {file}` (Notepad++).
    NFlag,
    /// `-l {line} {file}` (Kate).
    KateLine,
    /// `+{line} {file}`.
    Plus,
}

impl Known {
    pub(crate) const ALL: [Known; 15] = [
        Known::VsCode,
        Known::Codium,
        Known::Cursor,
        Known::Zed,
        Known::Sublime,
        Known::Idea,
        Known::PyCharm,
        Known::WebStorm,
        Known::RustRover,
        Known::CLion,
        Known::GoLand,
        Known::Kate,
        Known::GnomeTextEditor,
        Known::Gedit,
        Known::NotepadPp,
    ];

    /// Stable name in the settings file.
    pub(crate) fn id(self) -> &'static str {
        match self {
            Known::VsCode => "vscode",
            Known::Codium => "codium",
            Known::Cursor => "cursor",
            Known::Zed => "zed",
            Known::Sublime => "sublime",
            Known::Idea => "idea",
            Known::PyCharm => "pycharm",
            Known::WebStorm => "webstorm",
            Known::RustRover => "rustrover",
            Known::CLion => "clion",
            Known::GoLand => "goland",
            Known::Kate => "kate",
            Known::GnomeTextEditor => "gnome-text-editor",
            Known::Gedit => "gedit",
            Known::NotepadPp => "notepadpp",
        }
    }

    /// Name shown to the user.
    pub(crate) fn name(self) -> &'static str {
        match self {
            Known::VsCode => "Visual Studio Code",
            Known::Codium => "VSCodium",
            Known::Cursor => "Cursor",
            Known::Zed => "Zed",
            Known::Sublime => "Sublime Text",
            Known::Idea => "IntelliJ IDEA",
            Known::PyCharm => "PyCharm",
            Known::WebStorm => "WebStorm",
            Known::RustRover => "RustRover",
            Known::CLion => "CLion",
            Known::GoLand => "GoLand",
            Known::Kate => "Kate",
            Known::GnomeTextEditor => "GNOME Text Editor",
            Known::Gedit => "gedit",
            Known::NotepadPp => "Notepad++",
        }
    }

    /// Its command names on the PATH, the usual one first.
    pub(crate) fn programs(self) -> &'static [&'static str] {
        match self {
            Known::VsCode => &["code"],
            Known::Codium => &["codium"],
            Known::Cursor => &["cursor"],
            Known::Zed => &["zed", "zeditor"],
            Known::Sublime => &["subl"],
            Known::Idea => &["idea"],
            Known::PyCharm => &["pycharm"],
            Known::WebStorm => &["webstorm"],
            Known::RustRover => &["rustrover"],
            Known::CLion => &["clion"],
            Known::GoLand => &["goland"],
            Known::Kate => &["kate"],
            Known::GnomeTextEditor => &["gnome-text-editor"],
            Known::Gedit => &["gedit"],
            Known::NotepadPp => &["notepad++"],
        }
    }

    fn syntax(self) -> Syntax {
        match self {
            Known::VsCode | Known::Codium | Known::Cursor => Syntax::Goto,
            Known::Zed | Known::Sublime => Syntax::Colon,
            Known::Idea
            | Known::PyCharm
            | Known::WebStorm
            | Known::RustRover
            | Known::CLion
            | Known::GoLand => Syntax::LineFlag,
            Known::NotepadPp => Syntax::NFlag,
            Known::Kate => Syntax::KateLine,
            Known::GnomeTextEditor | Known::Gedit => Syntax::Plus,
        }
    }

    fn is_jetbrains(self) -> bool {
        self.syntax() == Syntax::LineFlag
    }

    pub(crate) fn from_id(id: &str) -> Option<Known> {
        Known::ALL.into_iter().find(|k| k.id() == id)
    }

    /// The editor a program is ("/usr/bin/code", "Code.exe", "subl.cmd").
    pub(crate) fn from_program(program: &str) -> Option<Known> {
        let name = program.rsplit(['/', '\\']).next()?.to_ascii_lowercase();
        let name = [".exe", ".cmd", ".bat"]
            .iter()
            .find_map(|ext| name.strip_suffix(ext))
            .unwrap_or(&name);
        let name = match name {
            "sublime_text" => "subl",
            "vscodium" => "codium",
            other => other,
        };
        Known::ALL
            .into_iter()
            .find(|k| k.programs().contains(&name))
    }

    /// Usual install places outside the PATH.
    fn places(self) -> Vec<PathBuf> {
        let mut out = Vec::new();
        if cfg!(windows) {
            let env = |v: &str| std::env::var_os(v).map(PathBuf::from);
            let local = env("LOCALAPPDATA");
            let program_files: Vec<PathBuf> = ["ProgramFiles", "ProgramFiles(x86)"]
                .iter()
                .filter_map(|v| env(v))
                .collect();
            let in_local = |rel: &str| local.iter().map(|l| l.join(rel)).collect::<Vec<_>>();
            let in_pf = |rel: &str| {
                program_files
                    .iter()
                    .map(|p| p.join(rel))
                    .collect::<Vec<_>>()
            };
            match self {
                Known::VsCode => {
                    out.extend(in_local(r"Programs\Microsoft VS Code\Code.exe"));
                    out.extend(in_pf(r"Microsoft VS Code\Code.exe"));
                }
                Known::Codium => out.extend(in_local(r"Programs\VSCodium\VSCodium.exe")),
                Known::Cursor => out.extend(in_local(r"Programs\cursor\Cursor.exe")),
                Known::Zed => out.extend(in_local(r"Programs\Zed\Zed.exe")),
                Known::Sublime => out.extend(in_pf(r"Sublime Text\subl.exe")),
                Known::NotepadPp => out.extend(in_pf(r"Notepad++\notepad++.exe")),
                k if k.is_jetbrains() => {
                    for p in k.programs() {
                        out.extend(in_local(&format!(r"JetBrains\Toolbox\scripts\{p}.cmd")));
                    }
                }
                _ => {}
            }
        } else {
            for p in self.programs() {
                out.push(Path::new("/snap/bin").join(p));
            }
            if self.is_jetbrains()
                && let Some(home) = std::env::var_os("HOME")
            {
                let scripts = PathBuf::from(home).join(".local/share/JetBrains/Toolbox/scripts");
                out.extend(self.programs().iter().map(|p| scripts.join(p)));
            }
        }
        out
    }
}

/// The editor of the "Open files with" setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Choice {
    /// Git's editor (core.editor, VISUAL, EDITOR), else the system's default.
    #[default]
    Auto,
    /// The system's default application for the file.
    System,
    /// The custom command (`{file}`, `{line}`).
    Custom,
    Editor(Known),
}

impl Choice {
    pub(crate) fn key(self) -> &'static str {
        match self {
            Choice::Auto => "auto",
            Choice::System => "system",
            Choice::Custom => "custom",
            Choice::Editor(k) => k.id(),
        }
    }

    /// An unknown value (a newer version's editor): Automatic.
    pub(crate) fn from_key(key: &str) -> Choice {
        match key {
            "system" => Choice::System,
            "custom" => Choice::Custom,
            other => Known::from_id(other).map_or(Choice::Auto, Choice::Editor),
        }
    }
}

/// An editor found on this computer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Detected {
    pub editor: Known,
    pub path: PathBuf,
}

/// The editors found on this computer (PATH and usual folders). Reads the
/// disk: never from `view`.
pub(crate) fn detect() -> Vec<Detected> {
    Known::ALL
        .into_iter()
        .filter_map(|editor| locate(editor).map(|path| Detected { editor, path }))
        .collect()
}

/// Where `editor` is installed, if it is.
pub(crate) fn locate(editor: Known) -> Option<PathBuf> {
    editor
        .programs()
        .iter()
        .find_map(|p| on_path(p))
        .or_else(|| editor.places().into_iter().find(|p| is_program(p)))
}

fn on_path(program: &str) -> Option<PathBuf> {
    let paths = std::env::var_os("PATH")?;
    // Windows: "code" is `code.cmd`.
    let exts: &[&str] = if cfg!(windows) {
        &[".exe", ".cmd", ".bat"]
    } else {
        &[""]
    };
    std::env::split_paths(&paths).find_map(|dir| {
        exts.iter()
            .map(|ext| dir.join(format!("{program}{ext}")))
            .find(|p| is_program(p))
    })
}

fn is_program(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.is_file() && meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        meta.is_file()
    }
}

/// Arguments that open `file` at `line` (just the file without a line).
fn editor_args(editor: Known, file: &Path, line: Option<u32>) -> Vec<OsString> {
    let file = file.as_os_str().to_os_string();
    let Some(line) = line else {
        return vec![file];
    };
    let at = || {
        let mut s = file.clone();
        s.push(format!(":{line}"));
        s
    };
    match editor.syntax() {
        Syntax::Goto => vec!["-g".into(), at()],
        Syntax::Colon => vec![at()],
        Syntax::LineFlag => vec!["--line".into(), line.to_string().into(), file],
        Syntax::NFlag => vec![format!("-n{line}").into(), file],
        Syntax::KateLine => vec!["-l".into(), line.to_string().into(), file],
        Syntax::Plus => vec![format!("+{line}").into(), file],
    }
}

/// Words of a command line: separated by spaces, grouped by single or double
/// quotes (no escapes: Windows paths keep their backslashes). An unclosed
/// quote runs to the end.
pub(crate) fn split_command(command: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut in_word = false;
    let mut quote: Option<char> = None;
    for c in command.chars() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => word.push(c),
            None if c == '"' || c == '\'' => {
                quote = Some(c);
                in_word = true;
            }
            None if c.is_whitespace() => {
                if in_word {
                    words.push(std::mem::take(&mut word));
                    in_word = false;
                }
            }
            None => {
                word.push(c);
                in_word = true;
            }
        }
    }
    if in_word {
        words.push(word);
    }
    words
}

/// Program and arguments of the custom command for `file` at `line`:
/// `{file}` and `{line}` replaced (line 1 without a line), the file added at
/// the end when the command has no `{file}`. `None`: an empty command.
pub(crate) fn custom_args(
    command: &str,
    file: &Path,
    line: Option<u32>,
) -> Option<(OsString, Vec<OsString>)> {
    let line = line.unwrap_or(1).to_string();
    let words = split_command(command);
    let has_file = words.iter().any(|w| w.contains("{file}"));
    let mut args: Vec<OsString> = words
        .iter()
        .map(|w| {
            let w = w.replace("{line}", &line);
            let mut out = OsString::new();
            for (i, part) in w.split("{file}").enumerate() {
                if i > 0 {
                    out.push(file.as_os_str());
                }
                out.push(part);
            }
            out
        })
        .collect();
    // No program: `'' {file}` would start the file itself.
    if args.first().is_none_or(|p| p.is_empty()) {
        return None;
    }
    if !has_file {
        args.push(file.as_os_str().to_os_string());
    }
    let program = args.remove(0);
    Some((program, args))
}

/// Editors that run in a terminal: no window to open them in.
const TERMINAL_EDITORS: &[&str] = &[
    "vi", "vim", "nvim", "nano", "emacs", "pico", "micro", "joe", "ed", "hx", "kak", "true",
];

/// The program of a git editor command line, without its options: they are
/// for editing a commit message ("code --wait", "notepad++ -multiInst
/// -nosession"), not a file of the project. `None` for a terminal editor.
pub(crate) fn editor_program(command: &str) -> Option<String> {
    let command = command.trim();
    let program = match command.strip_prefix(['"', '\'']) {
        Some(rest) => {
            let quote = command.chars().next()?;
            rest.split(quote).next()?
        }
        None => command.split_whitespace().next()?,
    };
    let name = program.rsplit(['/', '\\']).next()?.to_ascii_lowercase();
    let name = name.trim_end_matches(".exe");
    (!name.is_empty() && !TERMINAL_EDITORS.contains(&name)).then(|| program.to_string())
}

/// Extensions Windows runs on a double click (or hands to a script host).
const RUNNABLE: &[&str] = &[
    "exe",
    "com",
    "bat",
    "cmd",
    "ps1",
    "psm1",
    "vbs",
    "vbe",
    "js",
    "jse",
    "wsf",
    "wsh",
    "hta",
    "lnk",
    "url",
    "msi",
    "msp",
    "scr",
    "pif",
    "cpl",
    "reg",
    "jar",
    "msc",
    "scf",
    "inf",
    "application",
    "appref-ms",
    "desktop",
    "app",
    "command",
    "sh",
];

/// Would the system opener run this file rather than show it? A runnable
/// extension, or (Unix) the exec bit.
fn runs_when_opened(file: &Path) -> bool {
    let ext = file
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if RUNNABLE.contains(&ext.as_str()) {
        return true;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if std::fs::metadata(file).is_ok_and(|m| m.permissions().mode() & 0o111 != 0) {
            return true;
        }
    }
    false
}

/// First line of the new version a diff changes: the first added line, or
/// for a removal, the line that follows it (else the one before).
pub(crate) fn first_changed_line(lines: &[DiffLine]) -> Option<u32> {
    let i = lines
        .iter()
        .position(|l| matches!(l.kind, LineKind::Added | LineKind::Removed))?;
    lines[i..]
        .iter()
        .find_map(|l| l.new_no)
        .or_else(|| lines[..i].iter().rev().find_map(|l| l.new_no))
}

/// Line of the `n`-th conflict marker (`<<<<<<<`, from 0) of `file` on
/// disk. Reads the file: off the UI thread.
pub(crate) fn conflict_line(file: &Path, n: usize) -> Option<u32> {
    let text = std::fs::read(file).ok()?;
    let i = text
        .split(|b| *b == b'\n')
        .enumerate()
        .filter(|(_, l)| l.starts_with(b"<<<<<<<"))
        .nth(n)?
        .0;
    u32::try_from(i + 1).ok()
}

/// Why a file did not open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpenError {
    /// The file is not in the working tree.
    Missing(PathBuf),
    /// The system opener would run it (a program, a script).
    Runnable(PathBuf),
    /// The chosen editor is not installed (its name, its program).
    NotFound {
        editor: String,
        program: String,
    },
    /// The chosen editor did not start.
    Failed {
        editor: String,
        program: String,
        error: String,
    },
    /// "Custom command" with an empty command.
    NoCommand,
    /// The system's default application did not start.
    System(String),
    Other(String),
}

impl OpenError {
    /// The setting is the way out: the notice offers to open Settings.
    pub(crate) fn needs_settings(&self) -> bool {
        !matches!(self, OpenError::Missing(_) | OpenError::Other(_))
    }
}

impl fmt::Display for OpenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let fr = i18n::is_fr();
        match self {
            OpenError::Missing(p) if fr => write!(f, "Fichier introuvable\u{a0}: {}", p.display()),
            OpenError::Missing(p) => write!(f, "File not found: {}", p.display()),
            OpenError::Runnable(p) if fr => write!(
                f,
                "«\u{a0}{}\u{a0}» est un programme\u{a0}: choisissez un éditeur dans les réglages pour l'ouvrir ici.",
                p.display()
            ),
            OpenError::Runnable(p) => write!(
                f,
                "\"{}\" is a program: choose an editor in Settings to open it here.",
                p.display()
            ),
            OpenError::NotFound { editor, program } if fr => {
                write!(f, "Impossible de lancer {editor} ({program} introuvable).")
            }
            OpenError::NotFound { editor, program } => {
                write!(f, "Could not start {editor} ({program} not found).")
            }
            OpenError::Failed {
                editor,
                program,
                error,
            } if fr => write!(
                f,
                "Impossible de lancer {editor} ({program}\u{a0}: {error})."
            ),
            OpenError::Failed {
                editor,
                program,
                error,
            } => write!(f, "Could not start {editor} ({program}: {error})."),
            OpenError::NoCommand if fr => f.write_str(
                "Aucune commande personnalisée pour ouvrir les fichiers\u{a0}: écrivez-la dans les réglages.",
            ),
            OpenError::NoCommand => {
                f.write_str("No custom command to open files: write one in Settings.")
            }
            OpenError::System(e) if fr => {
                write!(f, "Impossible d'ouvrir le fichier\u{a0}: {e}")
            }
            OpenError::System(e) => write!(f, "Could not open file: {e}"),
            OpenError::Other(e) => f.write_str(e),
        }
    }
}

/// Opens `file` (a file of the working tree) at `line` with the chosen
/// editor: `command` is the custom command, `git_editor` git's editor
/// (`repo::editor`, Automatic only). Only Automatic falls back to the
/// system's default application; a chosen editor that does not start is an
/// error. Starts a program: run it off the UI thread.
pub(crate) fn open(
    choice: Choice,
    command: &str,
    git_editor: Option<&str>,
    file: &Path,
    line: Option<u32>,
) -> Result<(), OpenError> {
    if !file.is_file() {
        return Err(OpenError::Missing(file.to_path_buf()));
    }
    match choice {
        Choice::Auto => {
            if let Some(program) = git_editor.and_then(editor_program) {
                let args = match Known::from_program(&program) {
                    Some(k) => editor_args(k, file, line),
                    None => vec![file.as_os_str().to_os_string()],
                };
                if spawn(OsStr::new(&program), &args).is_ok() {
                    return Ok(());
                }
            }
            open_with_system(file)
        }
        Choice::System => open_with_system(file),
        Choice::Editor(k) => {
            let program = k.programs().first().copied().unwrap_or(k.id()).to_string();
            let not_found = || OpenError::NotFound {
                editor: k.name().to_string(),
                program: program.clone(),
            };
            let path = locate(k).ok_or_else(not_found)?;
            spawn(path.as_os_str(), &editor_args(k, file, line)).map_err(|e| {
                if e.kind() == std::io::ErrorKind::NotFound {
                    not_found()
                } else {
                    OpenError::Failed {
                        editor: k.name().to_string(),
                        program: program.clone(),
                        error: e.to_string(),
                    }
                }
            })
        }
        Choice::Custom => {
            let (program, args) = custom_args(command, file, line).ok_or(OpenError::NoCommand)?;
            spawn(&program, &args).map_err(|e| {
                let editor =
                    i18n::tr("the custom command", "la commande personnalisée").to_string();
                let program = program.to_string_lossy().into_owned();
                if e.kind() == std::io::ErrorKind::NotFound {
                    OpenError::NotFound { editor, program }
                } else {
                    OpenError::Failed {
                        editor,
                        program,
                        error: e.to_string(),
                    }
                }
            })
        }
    }
}

/// The system's default application, which would *run* a program or a
/// script: those go to Notepad on Windows, or are refused.
fn open_with_system(file: &Path) -> Result<(), OpenError> {
    if runs_when_opened(file) {
        if cfg!(windows) {
            let args = [file.as_os_str().to_os_string()];
            return spawn(OsStr::new("notepad.exe"), &args)
                .map_err(|e| OpenError::System(e.to_string()));
        }
        return Err(OpenError::Runnable(file.to_path_buf()));
    }
    system_open(file.as_os_str()).map_err(|e| OpenError::System(e.to_string()))
}

/// Starts `program` with `args`, without a shell (and without a console
/// window on Windows). Windows only finds `.exe` by itself: "code" is
/// retried as `code.cmd`.
fn spawn(program: &OsStr, args: &[OsString]) -> std::io::Result<()> {
    let run = |p: &OsStr| {
        let mut cmd = Command::new(p);
        cmd.args(args);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }
        cmd.spawn().map(|_| ())
    };
    match run(program) {
        Err(e)
            if cfg!(windows)
                && e.kind() == std::io::ErrorKind::NotFound
                && Path::new(program).extension().is_none() =>
        {
            let mut cmd = program.to_os_string();
            cmd.push(".cmd");
            run(&cmd)
        }
        r => r,
    }
}

/// Hands `target` to the system's opener (explorer, open, xdg-open).
pub(crate) fn system_open(target: &OsStr) -> std::io::Result<()> {
    let mut cmd = if cfg!(windows) {
        Command::new("explorer")
    } else if cfg!(target_os = "macos") {
        Command::new("open")
    } else {
        Command::new("xdg-open")
    };
    cmd.arg(target);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    // explorer.exe reports 1 even on success: only a failure to start counts.
    cmd.spawn().map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn os(v: &[&str]) -> Vec<OsString> {
        v.iter().map(OsString::from).collect()
    }

    #[test]
    fn split_respects_quotes_and_spaces() {
        assert_eq!(
            split_command(r#"  "C:\Program Files\Ed\ed.exe"  -n 'a b'  x"#),
            [r"C:\Program Files\Ed\ed.exe", "-n", "a b", "x"]
        );
        assert_eq!(split_command("a\"b c\"d"), ["ab cd"]);
        assert_eq!(split_command("x '' y"), ["x", "", "y"]);
        assert_eq!(split_command("'open to the end"), ["open to the end"]);
        assert!(split_command("").is_empty());
        assert!(split_command("   ").is_empty());
    }

    #[test]
    fn custom_substitutes_file_and_line() {
        let file = Path::new("/w/my dir/a.rs");
        let (p, args) = custom_args("code -g {file}:{line}", file, Some(12)).expect("cmd");
        assert_eq!(p, "code");
        assert_eq!(args, os(&["-g", "/w/my dir/a.rs:12"]));
        let (p, args) = custom_args("kitty nvim +{line} {file}", file, None).expect("cmd");
        assert_eq!(p, "kitty");
        assert_eq!(args, os(&["nvim", "+1", "/w/my dir/a.rs"]));
        assert!(custom_args("  ", file, Some(1)).is_none());
        assert!(custom_args("'' {file}", file, Some(1)).is_none());
        // A path that looks like a placeholder is not read again.
        let odd = Path::new("/w/{line}{file}.txt");
        let (_, args) = custom_args("ed +{line} {file}", odd, Some(3)).expect("cmd");
        assert_eq!(args, os(&["+3", "/w/{line}{file}.txt"]));
    }

    #[test]
    fn custom_without_file_appends_it() {
        let (p, args) =
            custom_args("'my editor' --new", Path::new("a b.txt"), Some(3)).expect("cmd");
        assert_eq!(p, "my editor");
        assert_eq!(args, os(&["--new", "a b.txt"]));
    }

    #[test]
    fn custom_is_never_interpreted_by_a_shell() {
        let file = Path::new("x; rm -rf ~.txt");
        let (p, args) = custom_args("ed {file} ; echo $(id) && true", file, None).expect("cmd");
        assert_eq!(p, "ed");
        assert_eq!(
            args,
            os(&["x; rm -rf ~.txt", ";", "echo", "$(id)", "&&", "true"])
        );
    }

    #[cfg(unix)]
    #[test]
    fn custom_keeps_non_utf8_paths() {
        use std::os::unix::ffi::OsStrExt;
        let file = Path::new(OsStr::from_bytes(b"/w/\xff.txt"));
        let (_, args) = custom_args("ed {file}", file, None).expect("cmd");
        assert_eq!(args, [file.as_os_str().to_os_string()]);
    }

    #[test]
    fn line_syntax_of_each_editor() {
        let f = Path::new("/w/a.rs");
        let at = |k| editor_args(k, f, Some(7));
        assert_eq!(at(Known::VsCode), os(&["-g", "/w/a.rs:7"]));
        assert_eq!(at(Known::Cursor), os(&["-g", "/w/a.rs:7"]));
        assert_eq!(at(Known::Zed), os(&["/w/a.rs:7"]));
        assert_eq!(at(Known::Sublime), os(&["/w/a.rs:7"]));
        assert_eq!(at(Known::RustRover), os(&["--line", "7", "/w/a.rs"]));
        assert_eq!(at(Known::NotepadPp), os(&["-n7", "/w/a.rs"]));
        assert_eq!(at(Known::Kate), os(&["-l", "7", "/w/a.rs"]));
        assert_eq!(at(Known::Gedit), os(&["+7", "/w/a.rs"]));
        assert_eq!(at(Known::GnomeTextEditor), os(&["+7", "/w/a.rs"]));
        for k in Known::ALL {
            assert_eq!(editor_args(k, f, None), os(&["/w/a.rs"]));
        }
    }

    #[test]
    fn choice_keys_round_trip() {
        for k in Known::ALL {
            assert_eq!(Choice::from_key(k.id()), Choice::Editor(k));
        }
        for c in [Choice::Auto, Choice::System, Choice::Custom] {
            assert_eq!(Choice::from_key(c.key()), c);
        }
        assert_eq!(Choice::from_key("emacs-2040"), Choice::Auto);
        assert_eq!(Choice::from_key(""), Choice::Auto);
    }

    #[test]
    fn programs_are_recognised() {
        assert_eq!(Known::from_program("/usr/bin/code"), Some(Known::VsCode));
        assert_eq!(Known::from_program(r"C:\x\Code.exe"), Some(Known::VsCode));
        assert_eq!(Known::from_program("subl.cmd"), Some(Known::Sublime));
        assert_eq!(Known::from_program("zeditor"), Some(Known::Zed));
        assert_eq!(Known::from_program("notepad"), None);
    }

    #[test]
    fn editor_program_drops_options_and_terminal_editors() {
        let np = r#""C:\Program Files\Notepad++\notepad++.exe" -multiInst -notabbar -nosession"#;
        assert_eq!(
            editor_program(np).as_deref(),
            Some(r"C:\Program Files\Notepad++\notepad++.exe")
        );
        assert_eq!(editor_program("code --wait").as_deref(), Some("code"));
        assert_eq!(
            editor_program("'/usr/bin/subl' -w").as_deref(),
            Some("/usr/bin/subl")
        );
        assert_eq!(editor_program("vim"), None);
        assert_eq!(editor_program("/usr/bin/nano -w"), None);
        assert_eq!(editor_program("  "), None);
    }

    #[test]
    fn scripts_are_never_run_by_the_system_opener() {
        assert!(runs_when_opened(Path::new("scripts/deploy.CMD")));
        assert!(runs_when_opened(Path::new("setup.exe")));
        assert!(runs_when_opened(Path::new("a/b.ps1")));
        assert!(!runs_when_opened(Path::new("src/main.rs")));
        assert!(!runs_when_opened(Path::new("README")));
    }

    #[test]
    fn first_changed_line_of_new_version() {
        let l = |kind, old_no, new_no| DiffLine {
            kind,
            old_no,
            new_no,
            text: String::new(),
        };
        let added = [
            l(LineKind::Hunk, None, None),
            l(LineKind::Context, Some(4), Some(4)),
            l(LineKind::Added, None, Some(5)),
        ];
        assert_eq!(first_changed_line(&added), Some(5));
        let removed = [
            l(LineKind::Context, Some(4), Some(4)),
            l(LineKind::Removed, Some(5), None),
            l(LineKind::Context, Some(6), Some(5)),
        ];
        assert_eq!(first_changed_line(&removed), Some(5));
        let at_end = [
            l(LineKind::Context, Some(4), Some(4)),
            l(LineKind::Removed, Some(5), None),
        ];
        assert_eq!(first_changed_line(&at_end), Some(4));
        assert_eq!(first_changed_line(&[]), None);
    }

    #[test]
    fn conflict_line_finds_the_nth_marker() {
        let dir = std::env::temp_dir().join(format!("oxtree-editor-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("mkdir");
        let f = dir.join("c.txt");
        std::fs::write(
            &f,
            "a\n<<<<<<< ours\nx\n=======\ny\n>>>>>>> t\nb\n<<<<<<< ours\n",
        )
        .expect("write");
        assert_eq!(conflict_line(&f, 0), Some(2));
        assert_eq!(conflict_line(&f, 1), Some(8));
        assert_eq!(conflict_line(&f, 2), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_file_is_reported() {
        let r = open(
            Choice::System,
            "",
            None,
            Path::new("/no/such/oxtree/file"),
            None,
        );
        assert!(matches!(r, Err(OpenError::Missing(_))));
    }
}
