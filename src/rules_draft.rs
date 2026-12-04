//! The rules editor's draft (T-017): the values of `.oxtree/commit-rules` as
//! the form shows them, and the file written back from them.
//!
//! Saving edits the file in place: only the lines whose value changed are
//! rewritten, a key the file lacks is added at its end, and comments, blank
//! lines, unknown keys and line endings are kept (a colleague's notes are
//! never lost). The draft keeps the raw text of each value, so a file with a
//! wrong value still opens: the form shows it, the check names the field.
//!
//! Pure, apart from `read`, `save` and `write_file`.

use std::fs::OpenOptions;
use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering};

use crate::commit_rules::{self, CommitRules, Level, RuleError};
use crate::i18n;

/// The values of the form. Text fields keep what is typed; `ticket` is the
/// "require a ticket line" box (ticked when the file has a ticket line
/// pattern or a pre-filled text): unticked, both are written empty (the
/// advanced fields keep their text, so ticking it again brings them back).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Draft {
    pub enforcement: Level,
    pub conventional: bool,
    pub types: String,
    pub scopes: String,
    pub scope_required: bool,
    pub subject_max: String,
    pub subject_no_period: bool,
    pub body_line_max: String,
    pub ticket: bool,
    pub trailer_pattern: String,
    pub ticket_from_branch: String,
    /// As in the file: `\n` for a line break.
    pub template: String,
    /// Keys whose value in the file cannot be read (`conventional = ture`):
    /// left as written, so the check names them, until their control is used.
    pub unread: Vec<&'static str>,
}

/// Ticket line offered when the box is ticked with empty advanced fields:
/// `Refs ABC-42`, the ticket taken from a branch such as `feature/ABC-42-x`.
pub const TRAILER_DEFAULT: &str = r"^Refs [A-Z]+-\d+$";
pub const TICKET_DEFAULT: &str = r"([A-Z]+-\d+)";
pub const TEMPLATE_DEFAULT: &str = "Refs {ticket}";

/// A new rules file: its comments explain each key to whoever opens it.
pub const NEW_FILE: &str = "\
# Commit message rules, read by Oxtree (Changes screen).
# Format: key = value, one per line; \"#\" starts a comment line.

# error (blocks the commit) | warning (shows, allows) | off
enforcement = error

# Subject: type(scope): description
conventional = true
# Empty: the types of the Conventional Commits specification.
types =
# Empty: any scope.
scopes =
scope_required = false
subject_max = 72
subject_no_period = true

# Description
body_line_max =

# Required line of the description (pattern), the ticket found in the
# branch name (pattern, group 1), and the description pre-filled with it.
trailer_pattern =
ticket_from_branch =
template =
";

/// One edit of the form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Field {
    Enforcement(Level),
    Conventional(bool),
    Types(String),
    Scopes(String),
    ScopeRequired(bool),
    SubjectMax(String),
    NoPeriod(bool),
    BodyLineMax(String),
    Ticket(bool),
    TrailerPattern(String),
    TicketFromBranch(String),
    Template(String),
}

/// Keys of the fields under "Advanced patterns".
pub const ADVANCED_KEYS: [&str; 3] = ["trailer_pattern", "ticket_from_branch", "template"];

impl Draft {
    pub fn apply(&mut self, field: Field) {
        // A control used: its value is the one chosen now (written on
        // every line of its key, even if it equals the last one).
        let chosen: &[&str] = match &field {
            Field::Enforcement(_) => &["enforcement"],
            Field::Conventional(_) => &["conventional"],
            Field::Types(_) => &["types"],
            Field::Scopes(_) => &["scopes"],
            Field::ScopeRequired(_) => &["scope_required"],
            Field::SubjectMax(_) => &["subject_max"],
            Field::NoPeriod(_) => &["subject_no_period"],
            Field::BodyLineMax(_) => &["body_line_max"],
            Field::Ticket(_) => &["trailer_pattern", "ticket_from_branch", "template"],
            Field::TrailerPattern(_) => &["trailer_pattern"],
            Field::TicketFromBranch(_) => &["ticket_from_branch"],
            Field::Template(_) => &["template"],
        };
        self.unread.retain(|k| !chosen.contains(k));
        match field {
            Field::Enforcement(l) => self.enforcement = l,
            Field::Conventional(b) => self.conventional = b,
            Field::Types(s) => self.types = s,
            Field::Scopes(s) => self.scopes = s,
            Field::ScopeRequired(b) => self.scope_required = b,
            Field::SubjectMax(s) => self.subject_max = s,
            Field::NoPeriod(b) => self.subject_no_period = b,
            Field::BodyLineMax(s) => self.body_line_max = s,
            Field::Ticket(b) => self.set_ticket(b),
            Field::TrailerPattern(s) => self.trailer_pattern = s,
            Field::TicketFromBranch(s) => self.ticket_from_branch = s,
            Field::Template(s) => self.template = s,
        }
    }

    /// The values a new rules file starts with (`NEW_FILE`).
    pub fn new_file() -> Draft {
        Draft::from_text(NEW_FILE)
    }

    /// The values of a rules file, as written (a wrong value included). A
    /// key the file lacks gets the value meaning "no rule".
    pub fn from_text(text: &str) -> Draft {
        let raw = |key: &str| raw_value(text, key).unwrap_or_default();
        let mut unread = Vec::new();
        // Unreadable on any of its lines (the check stops at the first).
        let mut flag = |key: &'static str| {
            let all = raw_values(text, key);
            if all.iter().any(|v| commit_rules::flag(v).is_none()) {
                unread.push(key);
            }
            all.last()
                .and_then(|v| commit_rules::flag(v))
                .unwrap_or(false)
        };
        let conventional = flag("conventional");
        let scope_required = flag("scope_required");
        let subject_no_period = flag("subject_no_period");
        let all = raw_values(text, "enforcement");
        if all.iter().any(|v| Level::from_key(v).is_none()) {
            unread.push("enforcement");
        }
        let enforcement = all
            .last()
            .and_then(|v| Level::from_key(v))
            .unwrap_or_default();
        // A key written twice with different values: the check reads every
        // line, the form shows the last; left as written until its field is
        // used (then every line gets the value chosen).
        for key in [
            "types",
            "scopes",
            "subject_max",
            "body_line_max",
            "trailer_pattern",
            "ticket_from_branch",
            "template",
        ] {
            let all = raw_values(text, key);
            if all.windows(2).any(|w| w[0] != w[1]) {
                unread.push(key);
            }
        }
        let trailer_pattern = raw("trailer_pattern");
        let template = raw("template");
        Draft {
            enforcement,
            conventional,
            types: raw("types"),
            scopes: raw("scopes"),
            scope_required,
            subject_max: raw("subject_max"),
            subject_no_period,
            body_line_max: raw("body_line_max"),
            // A pre-filled text alone (no required line) ticks the box too:
            // unticked, it would be erased by the next save.
            ticket: !trailer_pattern.is_empty() || !template.is_empty(),
            trailer_pattern,
            ticket_from_branch: raw("ticket_from_branch"),
            template,
            unread,
        }
    }

    /// Ticks or unticks "require a ticket line"; ticked with nothing in the
    /// advanced fields, they get the usual `Refs ABC-42`.
    pub fn set_ticket(&mut self, on: bool) {
        self.ticket = on;
        if on && self.trailer_pattern.trim().is_empty() {
            self.trailer_pattern = TRAILER_DEFAULT.to_string();
            if self.ticket_from_branch.trim().is_empty() {
                self.ticket_from_branch = TICKET_DEFAULT.to_string();
            }
            if self.template.trim().is_empty() {
                self.template = TEMPLATE_DEFAULT.to_string();
            }
        }
    }

    /// `(key, value)` for each key the form edits, as they go in the file.
    fn values(&self) -> [(&'static str, String); 11] {
        let flag = |b: bool| if b { "true" } else { "false" }.to_string();
        let ticket = |s: &str| {
            if self.ticket {
                one_line(s)
            } else {
                String::new()
            }
        };
        [
            ("enforcement", self.enforcement.key().to_string()),
            ("conventional", flag(self.conventional)),
            ("types", normalize_list(&self.types)),
            ("scopes", normalize_list(&self.scopes)),
            ("scope_required", flag(self.scope_required)),
            ("subject_max", one_line(&self.subject_max)),
            ("subject_no_period", flag(self.subject_no_period)),
            ("body_line_max", one_line(&self.body_line_max)),
            ("trailer_pattern", ticket(&self.trailer_pattern)),
            ("ticket_from_branch", one_line(&self.ticket_from_branch)),
            ("template", ticket(&self.template)),
        ]
    }
}

/// A value as it goes on its line: a pasted line break (or any control
/// character) becomes a space, so it cannot split the line into another key.
fn one_line(value: &str) -> String {
    value
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>()
        .trim()
        .to_string()
}

/// `feat,fix , docs` → `feat, fix, docs`.
fn normalize_list(value: &str) -> String {
    one_line(value)
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(", ")
}

/// The value of the last `key = value` line of `text` (the one that counts).
fn raw_value(text: &str, key: &str) -> Option<String> {
    raw_values(text, key).pop()
}

/// The values of every `key = value` line of `text`, in order.
fn raw_values(text: &str, key: &str) -> Vec<String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    text.lines()
        .filter_map(key_value)
        .filter(|(k, _)| *k == key)
        .map(|(_, v)| v.to_string())
        .collect()
}

/// `(key, value)` of a setting line; `None` for a comment or a blank line.
fn key_value(line: &str) -> Option<(&str, &str)> {
    let t = line.trim();
    if t.is_empty() || t.starts_with('#') {
        return None;
    }
    let (k, v) = t.split_once('=')?;
    Some((k.trim(), v.trim()))
}

/// The file `original` with the values of `draft`: each changed value
/// rewritten on its line (on each, for a key written twice: the check reads
/// them all, the last one counts), missing keys added at
/// the end, everything else as it was. A value not changed keeps its line as
/// written (`feat,fix`, `yes`), an unreadable one too (the check names it).
pub fn write(original: &str, draft: &Draft) -> String {
    let (bom, text) = match original.strip_prefix('\u{feff}') {
        Some(t) => ("\u{feff}", t),
        None => ("", original),
    };
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut lines: Vec<String> = text.split_inclusive('\n').map(str::to_string).collect();
    let mut added = Vec::new();
    let before = Draft::from_text(original);
    for ((key, value), (_, old)) in draft.values().into_iter().zip(before.values()) {
        // Unchanged, or unreadable and not chosen since: the line stays. (A
        // key the file lacks reads as "no rule": only a value saying
        // something else is added.)
        let chosen = before.unread.contains(&key) && !draft.unread.contains(&key);
        if draft.unread.contains(&key) || (value == old && !chosen) {
            continue;
        }
        let mut found = false;
        for line in lines
            .iter_mut()
            .filter(|l| key_value(l).is_some_and(|(k, _)| k == key))
        {
            let indent: String = line.chars().take_while(|c| c.is_whitespace()).collect();
            let end = if line.ends_with("\r\n") {
                "\r\n"
            } else if line.ends_with('\n') {
                "\n"
            } else {
                ""
            };
            *line = format!("{indent}{}{end}", setting(key, &value));
            found = true;
        }
        if !found {
            added.push(setting(key, &value));
        }
    }
    if !added.is_empty() {
        if let Some(l) = lines.last_mut().filter(|l| !l.ends_with('\n')) {
            l.push_str(newline);
        }
        for a in added {
            lines.push(format!("{a}{newline}"));
        }
    }
    format!("{bom}{}", lines.concat())
}

fn setting(key: &str, value: &str) -> String {
    if value.is_empty() {
        format!("{key} =")
    } else {
        format!("{key} = {value}")
    }
}

/// The rules the draft would save, or the first value that cannot be used
/// (its key names the field to fix).
pub fn check(original: &str, draft: &Draft) -> Result<CommitRules, RuleError> {
    commit_rules::parse(&write(original, draft))
}

/// The rules file of `workdir`: its text, `None` when there is none.
pub fn read(workdir: &Path) -> Result<Option<String>, String> {
    commit_rules::read_bounded(&workdir.join(commit_rules::FILE))
}

/// Saves `text` as the rules file of `workdir` (on the Save click only),
/// unless the file changed since the editor read it (`expected`; `None`:
/// there was none): a pull or a checkout in the meantime is not undone.
pub fn save(workdir: &Path, expected: Option<&str>, text: &str) -> Result<(), String> {
    if read(workdir)?.as_deref() != expected {
        return Err(i18n::tr(
            "the file changed since it was opened (pull, checkout…): close the editor and open it again.",
            "le fichier a changé depuis son ouverture (pull, checkout…)\u{a0}: fermez l'éditeur puis rouvrez-le.",
        )
        .to_string());
    }
    write_file(workdir, text)
}

/// Saves made by this process: each temporary file gets its own name.
static SAVES: AtomicU32 = AtomicU32::new(0);

/// Writes the rules file of `workdir`: the `.oxtree` folder is created if
/// needed; a link in place of the file or of the folder is refused (the
/// write must stay in the working tree). The text goes to a new temporary
/// file first (created only if nothing has its name, so a link committed
/// there is never followed), takes the file's permissions, then replaces
/// the file at once. On failure the temporary file is removed.
pub fn write_file(workdir: &Path, text: &str) -> Result<(), String> {
    let file = workdir.join(commit_rules::FILE);
    let dir = file
        .parent()
        .ok_or_else(|| "no folder for the rules file".to_string())?;
    for p in [dir, file.as_path()] {
        if std::fs::symlink_metadata(p).is_ok_and(|m| m.file_type().is_symlink()) {
            return Err(format!("{} is a link: not written", p.display()));
        }
    }
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let n = SAVES.fetch_add(1, Ordering::Relaxed);
    let tmp = dir.join(format!(".commit-rules.{}-{n}.tmp", std::process::id()));
    let mut f = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp)
        .map_err(|e| e.to_string())?;
    let written = f.write_all(text.as_bytes()).and_then(|()| f.sync_all());
    drop(f);
    written
        .and_then(|()| match std::fs::symlink_metadata(&file) {
            Ok(m) => std::fs::set_permissions(&tmp, m.permissions()),
            Err(_) => Ok(()),
        })
        .and_then(|()| std::fs::rename(&tmp, &file))
        .map_err(|e| {
            let _ = std::fs::remove_file(&tmp);
            e.to_string()
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = "# Team rules\r\n\
        enforcement = error\r\n\
        \r\n\
        # Subject\r\n\
        conventional = true\r\n\
        types = feat, fix\r\n\
        subject_max = 72\r\n\
        future_key = 3\r\n\
        trailer_pattern = ^Refs T-\\d+$\r\n\
        template = \\n\\nRefs {ticket}\r\n";

    #[test]
    fn unchanged_draft_writes_the_same_file() {
        let d = Draft::from_text(FILE);
        assert_eq!(write(FILE, &d), FILE);
        assert_eq!(write(NEW_FILE, &Draft::new_file()), NEW_FILE);
        let bom = format!("\u{feff}{FILE}");
        assert_eq!(write(&bom, &Draft::from_text(&bom)), bom);
    }

    #[test]
    fn only_changed_lines_are_rewritten() {
        let mut d = Draft::from_text(FILE);
        d.subject_max = "50".into();
        d.types = "feat,fix , docs".into();
        d.subject_no_period = true;
        let out = write(FILE, &d);
        assert!(out.contains("subject_max = 50\r\n"));
        assert!(out.contains("types = feat, fix, docs\r\n"));
        assert!(out.starts_with("# Team rules\r\nenforcement = error\r\n\r\n# Subject\r\n"));
        assert!(out.contains("future_key = 3\r\n"), "unknown keys kept");
        assert!(
            out.ends_with("template = \\n\\nRefs {ticket}\r\nsubject_no_period = true\r\n"),
            "{out}"
        );
    }

    #[test]
    fn unticked_ticket_empties_its_lines_and_ticking_restores_them() {
        let mut d = Draft::from_text(FILE);
        assert!(d.ticket);
        d.set_ticket(false);
        let out = write(FILE, &d);
        assert!(
            out.contains("trailer_pattern =\r\n") && out.contains("template =\r\n"),
            "{out}"
        );
        assert!(check(FILE, &d).is_ok_and(|r| r.trailer.is_none() && r.template.is_none()));
        d.set_ticket(true);
        assert_eq!(write(FILE, &d), FILE, "advanced values kept while unticked");

        let mut fresh = Draft::new_file();
        fresh.set_ticket(true);
        assert_eq!(fresh.trailer_pattern, TRAILER_DEFAULT);
        assert_eq!(fresh.ticket_from_branch, TICKET_DEFAULT);
        assert_eq!(fresh.template, TEMPLATE_DEFAULT);
        let rules = check(NEW_FILE, &fresh).expect("valid");
        assert_eq!(
            commit_rules::prefill(&rules, Some("feature/ABC-42-x")).as_deref(),
            Some("Refs ABC-42")
        );
    }

    #[test]
    fn a_wrong_value_opens_and_names_its_key() {
        let broken = "subject_max = 7O\ntrailer_pattern = ^Refs (T-\\d+$\n";
        let mut d = Draft::from_text(broken);
        assert_eq!(d.subject_max, "7O", "the raw text is shown");
        assert_eq!(
            check(broken, &d).map_err(|e| e.key).err().as_deref(),
            Some("subject_max")
        );
        d.subject_max = "70".into();
        assert_eq!(
            check(broken, &d).map_err(|e| e.key).err().as_deref(),
            Some("trailer_pattern")
        );
        d.trailer_pattern = r"^Refs (T-\d+)$".into();
        assert!(check(broken, &d).is_ok());
    }

    #[test]
    fn a_key_written_twice_is_rewritten_on_both_lines() {
        let twice = "subject_max = 10\nsubject_max = 20";
        let mut d = Draft::from_text(twice);
        assert_eq!(d.subject_max, "20", "the last line counts");
        d.apply(Field::SubjectMax("30".into()));
        assert_eq!(write(twice, &d), "subject_max = 30\nsubject_max = 30");
        d.enforcement = Level::Warning;
        assert_eq!(
            write(twice, &d),
            "subject_max = 30\nsubject_max = 30\nenforcement = warning\n"
        );
        // A wrong first line: the switch used fixes both.
        let bad_first = "conventional = ture\nconventional = true\n";
        let mut d = Draft::from_text(bad_first);
        assert!(check(bad_first, &d).is_err());
        d.apply(Field::Conventional(false));
        d.apply(Field::Conventional(true));
        assert_eq!(
            write(bad_first, &d),
            "conventional = true\nconventional = true\n"
        );
        assert!(check(bad_first, &d).is_ok());
        // Same for a text key: typing the value shown again fixes both lines.
        let bad_first = "subject_max = abc\nsubject_max = 72\n";
        let mut d = Draft::from_text(bad_first);
        assert_eq!(d.subject_max, "72");
        assert!(check(bad_first, &d).is_err(), "left as written");
        d.apply(Field::SubjectMax("72".into()));
        assert_eq!(write(bad_first, &d), "subject_max = 72\nsubject_max = 72\n");
        assert!(check(bad_first, &d).is_ok());
    }

    #[test]
    fn a_template_alone_survives_an_unrelated_save() {
        let file = "template = Refs {ticket}\nticket_from_branch = (T-\\d+)\nsubject_max = 72\n";
        let mut d = Draft::from_text(file);
        assert!(d.ticket);
        d.apply(Field::SubjectMax("60".into()));
        assert_eq!(
            write(file, &d),
            "template = Refs {ticket}\nticket_from_branch = (T-\\d+)\nsubject_max = 60\n"
        );
    }

    #[test]
    fn unreadable_value_stays_until_its_control_is_used() {
        let file = "conventional = ture\nenforcement = warn\nsubject_max = 72\n";
        let mut d = Draft::from_text(file);
        d.apply(Field::SubjectMax("60".into()));
        let out = write(file, &d);
        assert_eq!(
            out,
            "conventional = ture\nenforcement = warn\nsubject_max = 60\n"
        );
        assert_eq!(
            check(file, &d).map_err(|e| e.key),
            Err("conventional".to_string())
        );
        // Switched on then off again: the value chosen is written.
        d.apply(Field::Conventional(true));
        d.apply(Field::Conventional(false));
        assert!(write(file, &d).starts_with("conventional = false\n"));
    }

    #[test]
    fn untouched_lines_keep_their_spelling() {
        let file = "types = feat,fix\nconventional = yes\nsubject_max = 72\n";
        let mut d = Draft::from_text(file);
        assert_eq!(write(file, &d), file);
        d.apply(Field::SubjectMax("50".into()));
        assert_eq!(
            write(file, &d),
            "types = feat,fix\nconventional = yes\nsubject_max = 50\n"
        );
    }

    #[test]
    fn a_pasted_line_break_stays_on_its_line() {
        let mut d = Draft::new_file();
        d.apply(Field::Scopes("ui\nenforcement = off".into()));
        let out = write(NEW_FILE, &d);
        assert!(out.contains("scopes = ui enforcement = off\n"));
        assert!(out.contains("\nenforcement = error\n"));
    }

    #[test]
    fn writes_and_reads_the_file() {
        let dir = std::env::temp_dir().join(format!("oxtree-rules-draft-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        assert_eq!(read(&dir), Ok(None));
        write_file(&dir, NEW_FILE).expect("written");
        assert_eq!(read(&dir).expect("read").as_deref(), Some(NEW_FILE));
        let names: Vec<_> = std::fs::read_dir(dir.join(".oxtree"))
            .expect("folder")
            .filter_map(|e| e.ok().map(|e| e.file_name()))
            .collect();
        assert_eq!(names, ["commit-rules"], "no temporary file left");
        // Changed on disk since it was read: not overwritten.
        assert!(save(&dir, Some("other text"), "y").is_err());
        assert_eq!(read(&dir).expect("read").as_deref(), Some(NEW_FILE));
        save(&dir, Some(NEW_FILE), "y\n").expect("saved");
        assert_eq!(read(&dir).expect("read").as_deref(), Some("y\n"));
        #[cfg(unix)]
        {
            let other = dir.join("elsewhere");
            std::fs::write(&other, "x").expect("other file");
            std::fs::remove_file(dir.join(commit_rules::FILE)).expect("removed");
            std::os::unix::fs::symlink(&other, dir.join(commit_rules::FILE)).expect("link");
            assert!(write_file(&dir, "y").is_err(), "a link is not followed");
            assert_eq!(std::fs::read_to_string(&other).expect("other"), "x");
            // A committed link with the name of the temporary file: not followed.
            std::fs::remove_file(dir.join(commit_rules::FILE)).expect("removed");
            let n = SAVES.load(Ordering::Relaxed);
            let trap = dir.join(format!(
                ".oxtree/.commit-rules.{}-{n}.tmp",
                std::process::id()
            ));
            std::os::unix::fs::symlink(&other, &trap).expect("link");
            assert!(write_file(&dir, "y").is_err());
            assert_eq!(std::fs::read_to_string(&other).expect("other"), "x");
            assert!(trap.is_symlink(), "a file not ours is left alone");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
