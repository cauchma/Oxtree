//! User settings kept between sessions, in a small `key = value` file of the
//! user's configuration folder (never in the repository):
//! - Windows: `%APPDATA%\Oxtree\settings.ini`;
//! - Linux: `$XDG_CONFIG_HOME/oxtree/settings.ini`, else `~/.config/oxtree/settings.ini`.
//!
//! A missing or unreadable file gives the defaults; unknown keys are ignored.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, PoisonError};

use iced::Size;

use crate::commit_rules::Level;
use crate::editor;
use crate::i18n::{self, Lang};
use crate::sizes::Sizes;
use crate::theme::ThemeName;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Settings {
    /// Interface language (English by default).
    pub lang: Lang,
    /// Graph: only the commits that impact the current branch.
    pub only_current: bool,
    /// Modifications screen: files as a folder tree rather than a list.
    pub changes_tree: bool,
    /// Colour theme.
    pub theme: ThemeName,
    /// Diffs side by side rather than unified (full-window and Modifications).
    pub diff_split: bool,
    /// Conflict screen in three columns rather than one card per conflict.
    pub conflicts_columns: bool,
    /// Branch pane shown.
    pub sidebar: bool,
    /// Git console open when the app starts (setting; closed by default).
    pub console_at_launch: bool,
    /// Git console: no completion list while typing (Tab still completes).
    pub console_quiet: bool,
    /// Branch pane: "Sur origin seulement".
    pub only_origin: bool,
    /// Panels and columns: only the sizes set by hand differ from the default.
    pub sizes: Sizes,
    /// Window size when last closed in a normal state (logical px).
    pub window: Option<Size>,
    /// The window was maximized when last closed.
    pub maximized: bool,
    /// Repositories opened, most recent first ("Projets" screen). The first
    /// is reopened when Oxtree starts outside a repository (Start menu).
    pub projects: Vec<PathBuf>,
    /// Commit rules: enforcement chosen on this computer for a project,
    /// over the one of its `.oxtree/commit-rules` (absent: the file's).
    pub commit_enforcement: Vec<(PathBuf, Level)>,
    /// "Open files with": Automatic, the system, a custom command or an editor.
    pub editor: editor::Choice,
    /// The custom command (`{file}`, `{line}`), kept when another choice is made.
    pub editor_command: String,
}

/// Enforcement chosen on this computer for the project `path`, in the
/// `commit_enforcement` list of the settings.
pub fn enforcement_for(list: &[(PathBuf, Level)], path: &Path) -> Option<Level> {
    list.iter()
        .find(|(p, _)| crate::format::same_path(p, path))
        .map(|(_, l)| *l)
}

/// Location of the settings file, if the configuration folder is known.
pub fn path() -> Option<PathBuf> {
    // Unit tests drive `App`, whose saves run for real: never on the
    // user's own file.
    if cfg!(test) {
        return None;
    }
    let var = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty());
    let dir = if cfg!(windows) {
        var("APPDATA").map(|d| PathBuf::from(d).join("Oxtree"))
    } else {
        var("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| var("HOME").map(|h| PathBuf::from(h).join(".config")))
            .map(|d| d.join("oxtree"))
    };
    dir.map(|d| d.join("settings.ini"))
}

/// Settings of this user (defaults when there is no file yet).
pub fn load() -> Settings {
    path().map_or_else(Settings::default, |p| load_from(&p))
}

static NEXT_TICKET: AtomicU64 = AtomicU64::new(1);
/// Ticket of the last save written.
static WRITTEN: Mutex<u64> = Mutex::new(0);

/// Order of a save, taken when it is asked (on the UI thread).
pub fn ticket() -> u64 {
    NEXT_TICKET.fetch_add(1, Ordering::Relaxed)
}

/// Whether `ticket` is the last save asked (an older one says nothing about
/// the file any more).
pub(crate) fn is_latest(ticket: u64) -> bool {
    NEXT_TICKET.load(Ordering::Relaxed) == ticket + 1
}

/// Creates the settings folder if needed (outside any repository; on an
/// explicit click, "Open folder") and gives its path.
pub(crate) fn create_dir() -> Result<PathBuf, String> {
    let sep = if i18n::is_fr() { "\u{a0}: " } else { ": " };
    let dir = path()
        .and_then(|p| p.parent().map(Path::to_path_buf))
        .ok_or_else(|| {
            i18n::tr("no configuration folder", "pas de dossier de configuration").to_string()
        })?;
    fs::create_dir_all(&dir).map_err(|e| format!("{}{sep}{e}", dir.display()))?;
    Ok(dir)
}

/// Writes the settings of this user. Saves run on background threads: one
/// at a time, and an older one (smaller `ticket`) never overwrites a newer.
pub fn save(settings: &Settings, ticket: u64) -> Result<(), String> {
    let p = path().ok_or_else(|| {
        i18n::tr(
            "configuration folder not found (APPDATA / HOME)",
            "dossier de configuration introuvable (APPDATA / HOME)",
        )
        .to_string()
    })?;
    let mut written = WRITTEN.lock().unwrap_or_else(PoisonError::into_inner);
    if ticket < *written {
        return Ok(());
    }
    save_to(&p, settings)?;
    *written = ticket;
    Ok(())
}

pub fn load_from(path: &Path) -> Settings {
    fs::read_to_string(path).map_or_else(|_| Settings::default(), |t| parse(&t))
}

/// Writes next to the file, then renames: a crash never leaves half a file.
pub fn save_to(path: &Path, settings: &Settings) -> Result<(), String> {
    let err = |e: std::io::Error| format!("{} : {e}", path.display());
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(err)?;
    }
    let tmp = path.with_extension("ini.tmp");
    fs::write(&tmp, render(settings)).map_err(err)?;
    fs::rename(&tmp, path).map_err(err)
}

fn parse(text: &str) -> Settings {
    let mut s = Settings::default();
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let value = value.trim();
        match key.trim() {
            "lang" => s.lang = Lang::from_key(value).unwrap_or_default(),
            "only_current_branch" => s.only_current = flag(value),
            "changes_view" => s.changes_tree = value == "tree",
            "diff_layout" => s.diff_split = value == "split",
            "conflicts_view" => s.conflicts_columns = value == "columns",
            "sidebar" => s.sidebar = value == "shown",
            "console_at_launch" => s.console_at_launch = value == "open",
            "console_suggestions" => s.console_quiet = value == "off",
            "only_origin_branches" => s.only_origin = flag(value),
            "window" => s.window = parse_window(value),
            "window_maximized" => s.maximized = flag(value),
            // An unknown name (a newer version's theme): the default.
            "theme" => s.theme = ThemeName::from_key(value).unwrap_or_default(),
            // An unknown editor (a newer version's): Automatic.
            "editor" => s.editor = editor::Choice::from_key(value),
            "editor_command" => s.editor_command = value.to_string(),
            // "last_repo": written by the version before the project list.
            "project" | "last_repo" if !value.is_empty() => {
                // libgit2 wrote "C:/dir/repo/": same project as "C:\dir\repo".
                let p = crate::format::native_path(Path::new(value));
                if !s.projects.iter().any(|q| crate::format::same_path(q, &p)) {
                    s.projects.push(p);
                }
            }
            // "warning /path/to/repo": the level has no space, the path may.
            "commit_enforcement" => {
                if let Some((level, p)) = value.split_once(' ')
                    && let Some(level) = Level::from_key(level)
                    && !p.trim().is_empty()
                {
                    let p = crate::format::native_path(Path::new(p.trim()));
                    s.commit_enforcement
                        .retain(|(q, _)| !crate::format::same_path(q, &p));
                    s.commit_enforcement.push((p, level));
                }
            }
            other => {
                if let Some(name) = other.strip_prefix("size.") {
                    set_size(&mut s.sizes, name, value);
                }
            }
        }
    }
    s
}

fn flag(value: &str) -> bool {
    matches!(value, "true" | "1" | "yes")
}

/// A length in logical px, if sane (the file may have been edited by hand).
fn length(value: &str) -> Option<f32> {
    value
        .trim()
        .parse::<f32>()
        .ok()
        .filter(|v| v.is_finite() && *v > 0.0 && *v < 20_000.0)
}

/// "1400x900".
fn parse_window(value: &str) -> Option<Size> {
    let (w, h) = value.split_once('x')?;
    Some(Size::new(length(w)?, length(h)?))
}

fn set_size(sizes: &mut Sizes, name: &str, value: &str) {
    let Some(v) = length(value) else {
        return;
    };
    match name {
        "sidebar" => sizes.sidebar = Some(v),
        "detail" => sizes.detail = Some(v),
        "detail_top" => sizes.detail_top = Some(v),
        "graph" => sizes.graph = Some(v),
        "diff_files" => sizes.diff_files = v,
        "author" => sizes.author = v,
        "commit" => sizes.commit = v,
        "date" => sizes.date = v,
        "console" => sizes.console = v,
        _ => {}
    }
}

fn render(s: &Settings) -> String {
    let mut out = format!(
        "# Oxtree settings (managed by the application)\nlang = {}\nonly_current_branch = {}\n\
         changes_view = {}\ntheme = {}\ndiff_layout = {}\nconflicts_view = {}\n\
         sidebar = {}\nonly_origin_branches = {}\nwindow_maximized = {}\n",
        s.lang.key(),
        s.only_current,
        if s.changes_tree { "tree" } else { "list" },
        s.theme.key(),
        if s.diff_split { "split" } else { "unified" },
        if s.conflicts_columns {
            "columns"
        } else {
            "cards"
        },
        if s.sidebar { "shown" } else { "hidden" },
        s.only_origin,
        s.maximized,
    );
    out.push_str(&format!("editor = {}\n", s.editor.key()));
    out.push_str(&format!(
        "console_at_launch = {}\n",
        if s.console_at_launch {
            "open"
        } else {
            "closed"
        }
    ));
    out.push_str(&format!(
        "console_suggestions = {}
",
        if s.console_quiet { "off" } else { "on" }
    ));
    // One line per key: a pasted line break would cut the command.
    let command = s.editor_command.replace(['\n', '\r'], " ");
    if !command.trim().is_empty() {
        out.push_str(&format!("editor_command = {}\n", command.trim()));
    }
    if let Some(w) = s.window {
        out.push_str(&format!("window = {}x{}\n", w.width, w.height));
    }
    // Only the sizes set by hand: the others follow the window.
    let (z, d) = (&s.sizes, Sizes::default());
    let set = |v: f32, default: f32| (v != default).then_some(v);
    for (name, v) in [
        ("sidebar", z.sidebar),
        ("detail", z.detail),
        ("detail_top", z.detail_top),
        ("graph", z.graph),
        ("diff_files", set(z.diff_files, d.diff_files)),
        ("author", set(z.author, d.author)),
        ("commit", set(z.commit, d.commit)),
        ("date", set(z.date, d.date)),
        ("console", set(z.console, d.console)),
    ] {
        if let Some(v) = v {
            out.push_str(&format!("size.{name} = {v}\n"));
        }
    }
    for p in &s.projects {
        out.push_str(&format!("project = {}\n", p.display()));
    }
    for (p, level) in &s.commit_enforcement {
        out.push_str(&format!(
            "commit_enforcement = {} {}\n",
            level.key(),
            p.display()
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_and_render() {
        assert_eq!(parse(""), Settings::default());
        assert!(parse("only_current_branch = true").only_current);
        assert!(!parse("# x\nonly_current_branch=false\nunknown = 3").only_current);
        assert!(parse("project = ").projects.is_empty());
        assert_eq!(parse("theme = light").theme, ThemeName::Light);
        assert_eq!(parse("theme = sépia").theme, ThemeName::Classic);
        assert_eq!(parse("lang = fr").lang, Lang::Fr);
        assert_eq!(parse("lang = en").lang, Lang::En);
        assert_eq!(parse("lang = unknown").lang, Lang::En);
        assert_eq!(parse("window = 10x").window, None);
        assert_eq!(parse("window = 0x500").window, None);
        assert_eq!(parse("size.detail = -3").sizes, Sizes::default());
        assert_eq!(parse("size.detail = NaN").sizes, Sizes::default());
        assert_eq!(parse("size.nothing = 30").sizes, Sizes::default());
        for t in ThemeName::ALL {
            assert_eq!(ThemeName::from_key(t.key()), Some(t));
        }
        assert_eq!(
            parse("last_repo = /a/\nproject = /b\nproject = /a").projects,
            vec![PathBuf::from("/a"), PathBuf::from("/b")],
            "old key read, duplicates dropped"
        );
        let full = Settings {
            lang: Lang::Fr,
            only_current: true,
            changes_tree: true,
            theme: ThemeName::HighContrast,
            diff_split: true,
            conflicts_columns: true,
            sidebar: true,
            console_at_launch: true,
            console_quiet: true,
            only_origin: true,
            sizes: Sizes {
                sidebar: Some(251.5),
                graph: Some(90.0),
                author: 141.25,
                ..Sizes::default()
            },
            window: Some(Size::new(1400.0, 900.5)),
            maximized: true,
            projects: vec![
                PathBuf::from("C:\\Projets\\a=b dépôt"),
                PathBuf::from("/home/moi/oxtree"),
            ],
            commit_enforcement: vec![
                (PathBuf::from("/home/moi/oxtree"), Level::Off),
                (PathBuf::from("C:\\Projets\\a b"), Level::Warning),
            ],
            editor: editor::Choice::Editor(editor::Known::RustRover),
            editor_command: r#"'C:\Tools\my ed.exe' -n{line} "{file}" = x"#.to_string(),
        };
        assert_eq!(parse(&render(&full)), full);
        assert_eq!(parse(&render(&Settings::default())), Settings::default());
        let s = parse(
            "commit_enforcement = maybe /a\ncommit_enforcement = off\ncommit_enforcement = warning /a\ncommit_enforcement = off /a/",
        );
        assert_eq!(
            s.commit_enforcement.len(),
            1,
            "unknown level and no path ignored, same project once"
        );
        assert_eq!(
            enforcement_for(&s.commit_enforcement, Path::new("/a")),
            Some(Level::Off),
            "last one wins"
        );
        assert_eq!(
            enforcement_for(&s.commit_enforcement, Path::new("/b")),
            None
        );
    }

    #[test]
    fn editor_setting() {
        assert_eq!(parse("").editor, editor::Choice::Auto);
        assert_eq!(
            parse("editor = zed").editor,
            editor::Choice::Editor(editor::Known::Zed)
        );
        assert_eq!(parse("editor = custom").editor, editor::Choice::Custom);
        assert_eq!(parse("editor = system").editor, editor::Choice::System);
        assert_eq!(
            parse("editor = vim-9000").editor,
            editor::Choice::Auto,
            "unknown: auto"
        );
        let s = Settings {
            editor_command: "kitty nvim\n+{line} {file}".to_string(),
            ..Settings::default()
        };
        assert_eq!(
            parse(&render(&s)).editor_command,
            "kitty nvim +{line} {file}"
        );
    }

    #[test]
    fn save_then_load() {
        let dir = std::env::temp_dir().join(format!("oxtree-settings-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let file = dir.join("sub").join("settings.ini");
        assert_eq!(load_from(&file), Settings::default(), "no file yet");
        let on = Settings {
            only_current: true,
            changes_tree: true,
            theme: ThemeName::Monokai,
            diff_split: true,
            sizes: Sizes {
                detail: Some(500.0),
                ..Sizes::default()
            },
            window: Some(Size::new(1500.0, 1000.0)),
            projects: vec![dir.clone()],
            ..Settings::default()
        };
        save_to(&file, &on).expect("save");
        assert_eq!(load_from(&file), on);
        save_to(&file, &Settings::default()).expect("save again");
        assert_eq!(load_from(&file), Settings::default());
        let _ = fs::remove_dir_all(&dir);
    }
}
