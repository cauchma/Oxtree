//! Commit message rules of a project, read from `.oxtree/commit-rules` at
//! the root of its working tree (versioned: the whole team shares them).
//!
//! Same `key = value` format as the settings file; `#` starts a comment line;
//! unknown keys are ignored (a newer version's rule). A key left out checks
//! nothing: only the rules written in the file apply.
//!
//! Patterns use a small regular expression engine (no dependency allowed
//! besides iced and git2, see DECISIONS): `^ $ . * + ? {n,m} [a-z] [^…]
//! \d \w \s ( ) (?: ) |`. A pattern too costly to run on a message never
//! blocks a commit.
//!
//! Everything here is pure (text in, verdicts out), so it is tested without
//! a repository or a window; only `load` reads a file.

use std::cell::Cell;
use std::fmt;
use std::path::Path;

use crate::i18n;

/// The rules file, relative to the working tree root.
pub const FILE: &str = ".oxtree/commit-rules";

/// Subject length shown by the counter when the rules set none.
pub const SUBJECT_MAX_DEFAULT: usize = 72;

/// Types of the Conventional Commits specification, when `types` is not set.
const DEFAULT_TYPES: [&str; 11] = [
    "feat", "fix", "docs", "style", "refactor", "perf", "test", "build", "ci", "chore", "revert",
];

/// What a broken rule does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Level {
    /// The commit is refused until the message follows the rules.
    #[default]
    Error,
    /// The problems are shown; committing stays possible.
    Warning,
    /// The rules are not checked.
    Off,
}

impl Level {
    pub const ALL: [Level; 3] = [Level::Error, Level::Warning, Level::Off];

    pub fn key(self) -> &'static str {
        match self {
            Level::Error => "error",
            Level::Warning => "warning",
            Level::Off => "off",
        }
    }

    pub fn from_key(key: &str) -> Option<Level> {
        Level::ALL.into_iter().find(|l| l.key() == key)
    }
}

/// The rules of a project. `Default` checks nothing (and blocks).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct CommitRules {
    pub enforcement: Level,
    /// Subject as `type(scope)!: description`.
    pub conventional: bool,
    /// Allowed types (empty: those of the specification).
    pub types: Vec<String>,
    /// Allowed scopes (empty: any).
    pub scopes: Vec<String>,
    pub scope_required: bool,
    pub subject_max: Option<usize>,
    pub subject_no_period: bool,
    pub body_line_max: Option<usize>,
    /// A line of the description must match it (e.g. `^Refs T-\d+$`).
    pub trailer: Option<Regex>,
    /// Finds the ticket in the branch name (group 1, else the whole match).
    pub ticket_from_branch: Option<Regex>,
    /// The subject must match it.
    pub subject_pattern: Option<Regex>,
    /// Description pre-filled in an empty form; `{ticket}` is replaced.
    pub template: Option<String>,
}

/// What `load` found in a working tree.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum Loaded {
    /// No rules file: nothing is checked (behaviour before the rules).
    #[default]
    Absent,
    Rules(Box<CommitRules>),
    /// The file cannot be used: rules off until it is fixed (a typo in a
    /// pattern must never block every commit of the team).
    Invalid(RuleError),
}

impl Loaded {
    /// The rules in force, if any.
    pub fn rules(&self) -> Option<&CommitRules> {
        match self {
            Loaded::Rules(r) => Some(r),
            _ => None,
        }
    }
}

/// A line of the rules file that cannot be used.
#[derive(Debug, Clone, PartialEq)]
pub struct RuleError {
    /// 1-based; 0 when the file itself cannot be read.
    pub line: usize,
    pub key: String,
    pub kind: ErrorKind,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ErrorKind {
    /// The value does not fit the key (expected values given).
    BadValue(&'static str),
    Pattern(PatternError),
    Unreadable(String),
}

impl RuleError {
    /// What is wrong with the value, without the file and line (shown under
    /// the field of the rules editor).
    pub fn reason(&self) -> String {
        match &self.kind {
            ErrorKind::BadValue(expected) => {
                format!(
                    "{}{} {expected}",
                    i18n::tr("Expected", "Valeur attendue"),
                    i18n::tr(":", "\u{a0}:")
                )
            }
            ErrorKind::Pattern(e) => {
                let s = e.to_string();
                let mut c = s.chars();
                c.next()
                    .map(|f| f.to_uppercase().chain(c).collect())
                    .unwrap_or_default()
            }
            ErrorKind::Unreadable(e) => e.clone(),
        }
    }
}

impl fmt::Display for RuleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let colon = i18n::tr(":", "\u{a0}:");
        let what = match &self.kind {
            ErrorKind::BadValue(expected) => {
                format!(
                    "{}{colon} {expected}",
                    i18n::tr("expected", "valeur attendue")
                )
            }
            ErrorKind::Pattern(e) => e.to_string(),
            ErrorKind::Unreadable(e) => return write!(f, "{FILE}{colon} {e}"),
        };
        let line = i18n::tr("line", "ligne");
        write!(
            f,
            "{FILE}, {line} {}{colon} {} — {what}",
            self.line, self.key
        )
    }
}

/// Reads the rules of the working tree `workdir`.
pub fn load(workdir: &Path) -> Loaded {
    let unreadable = |e: String| {
        Loaded::Invalid(RuleError {
            line: 0,
            key: String::new(),
            kind: ErrorKind::Unreadable(e),
        })
    };
    match read_bounded(&workdir.join(FILE)) {
        Ok(Some(text)) => parse(&text).map_or_else(Loaded::Invalid, |r| Loaded::Rules(Box::new(r))),
        Ok(None) => Loaded::Absent,
        Err(e) => unreadable(e),
    }
}

/// Largest rules file read (bytes): a few lines are expected.
const FILE_MAX: u64 = 64 * 1024;

/// The file's text if it is there. Only a regular file is read, and at most
/// `FILE_MAX` bytes: the file comes with the repository (a clone), and a
/// link to a device or a pipe must neither fill the memory nor block.
pub(crate) fn read_bounded(path: &Path) -> Result<Option<String>, String> {
    use std::io::Read;
    let meta = match std::fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.to_string()),
    };
    if !meta.file_type().is_file() {
        return Err(i18n::tr("not a regular file", "pas un fichier ordinaire").to_string());
    }
    if meta.len() > FILE_MAX {
        return Err(i18n::tr(
            "file too large (64 KB at most)",
            "fichier trop gros (64 Ko au plus)",
        )
        .to_string());
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .and_then(|f| f.take(FILE_MAX).read_to_end(&mut bytes))
        .map_err(|e| e.to_string())?;
    String::from_utf8(bytes)
        .map(Some)
        .map_err(|_| i18n::tr("not UTF-8 text", "pas du texte UTF-8").to_string())
}

/// Reads a rules file; the first line that cannot be used is the error.
pub fn parse(text: &str) -> Result<CommitRules, RuleError> {
    let mut r = CommitRules::default();
    // A byte order mark (Windows editors) would hide the first key.
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    for (n, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let (key, value) = (key.trim(), value.trim());
        let err = |kind| RuleError {
            line: n + 1,
            key: key.to_string(),
            kind,
        };
        let bad = |expected| err(ErrorKind::BadValue(expected));
        let flag = || flag(value).ok_or_else(|| bad("true | false"));
        let count = || count(value).ok_or_else(|| bad("1, 2, 3…"));
        let pattern = || {
            (!value.is_empty())
                .then(|| Regex::new(value).map_err(|e| err(ErrorKind::Pattern(e))))
                .transpose()
        };
        match key {
            "enforcement" => {
                r.enforcement =
                    Level::from_key(value).ok_or_else(|| bad("error | warning | off"))?;
            }
            "conventional" => r.conventional = flag()?,
            "types" => r.types = list(value),
            "scopes" => r.scopes = list(value),
            "scope_required" => r.scope_required = flag()?,
            "subject_max" => r.subject_max = count()?,
            "subject_no_period" => r.subject_no_period = flag()?,
            "body_line_max" => r.body_line_max = count()?,
            "trailer_pattern" => r.trailer = pattern()?,
            "ticket_from_branch" => r.ticket_from_branch = pattern()?,
            "subject_pattern" => r.subject_pattern = pattern()?,
            "template" => r.template = (!value.is_empty()).then(|| unescape(value)),
            _ => {}
        }
    }
    Ok(r)
}

pub(crate) fn flag(value: &str) -> Option<bool> {
    match value {
        "true" | "yes" | "1" => Some(true),
        "false" | "no" | "0" => Some(false),
        _ => None,
    }
}

/// A positive number; empty means "no limit".
fn count(value: &str) -> Option<Option<usize>> {
    if value.is_empty() {
        return Some(None);
    }
    value.parse::<usize>().ok().filter(|n| *n > 0).map(Some)
}

fn list(value: &str) -> Vec<String> {
    value
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

/// `\n` is a line break, `\\` a backslash (the file has one line per key).
fn unescape(value: &str) -> String {
    let mut out = String::new();
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some(o) => out.push(o),
            None => out.push('\\'),
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Checking a message

/// A rule the message breaks. The text is built when shown (language).
#[derive(Debug, Clone, PartialEq)]
pub enum Violation {
    /// No `type:` at the start of the subject, or one not allowed.
    Type {
        found: Option<String>,
        types: Vec<String>,
    },
    /// Scope missing (required) or not allowed.
    Scope {
        found: Option<String>,
        scopes: Vec<String>,
    },
    /// Nothing after `type: `.
    Description,
    Period,
    SubjectLength {
        len: usize,
        max: usize,
    },
    SubjectPattern(String),
    /// First line of the description over the limit (1-based).
    BodyLine {
        line: usize,
        len: usize,
        max: usize,
    },
    /// No line of the description matches the pattern.
    Trailer(String),
}

impl Violation {
    /// Short sentence for the line next to the Commit button.
    pub fn text(&self) -> String {
        let fr = i18n::is_fr();
        match self {
            Violation::Type { found: None, types } => {
                if fr {
                    format!("Type manquant\u{a0}: {}", some(types))
                } else {
                    format!("Missing type: {}", some(types))
                }
            }
            Violation::Type {
                found: Some(t),
                types,
            } => {
                if fr {
                    format!("Type «\u{a0}{t}\u{a0}» non autorisé\u{a0}: {}", some(types))
                } else {
                    format!("Type \"{t}\" not allowed: {}", some(types))
                }
            }
            Violation::Scope { found: None, .. } => i18n::tr(
                "Missing scope: type(scope):",
                "Portée manquante\u{a0}: type(portée)\u{a0}:",
            )
            .to_string(),
            Violation::Scope {
                found: Some(s),
                scopes,
            } => {
                if fr {
                    format!(
                        "Portée «\u{a0}{s}\u{a0}» non autorisée\u{a0}: {}",
                        some(scopes)
                    )
                } else {
                    format!("Scope \"{s}\" not allowed: {}", some(scopes))
                }
            }
            Violation::Description => i18n::tr(
                "Missing description after \"type:\"",
                "Description manquante après «\u{a0}type\u{a0}:\u{a0}»",
            )
            .to_string(),
            Violation::Period => i18n::tr("No final period", "Pas de point final").to_string(),
            Violation::SubjectLength { len, max } => {
                if fr {
                    format!("Sujet trop long ({len}/{max})")
                } else {
                    format!("Subject too long ({len}/{max})")
                }
            }
            Violation::SubjectPattern(_) => i18n::tr(
                "Subject not in the expected format",
                "Sujet hors du format attendu",
            )
            .to_string(),
            Violation::BodyLine { line, len, max } => {
                if fr {
                    format!("Description, ligne {line}\u{a0}: {len}/{max}")
                } else {
                    format!("Description, line {line}: {len}/{max}")
                }
            }
            Violation::Trailer(_) => {
                i18n::tr("Missing ticket line", "Ligne de ticket manquante").to_string()
            }
        }
    }

    /// What the short text leaves out, for the tooltip: every allowed value,
    /// or the pattern to follow.
    pub fn detail(&self) -> Option<String> {
        let expected = |p: &str| {
            if i18n::is_fr() {
                format!("attendu\u{a0}: {p}")
            } else {
                format!("expected: {p}")
            }
        };
        match self {
            Violation::Type { types: v, .. } | Violation::Scope { scopes: v, .. }
                if v.len() > LIST_SHOWN =>
            {
                Some(v.join(", "))
            }
            Violation::SubjectPattern(p) | Violation::Trailer(p) => Some(expected(p)),
            _ => None,
        }
    }
}

/// Allowed values written in a problem's text; the others in a tooltip.
const LIST_SHOWN: usize = 3;

/// "feat, fix, refactor…": the first allowed values.
fn some(values: &[String]) -> String {
    let shown = values
        .iter()
        .take(LIST_SHOWN)
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join(", ");
    if values.len() > LIST_SHOWN {
        format!("{shown}…")
    } else {
        shown
    }
}

/// Rules the message (subject, description) breaks, subject first. An empty
/// subject breaks none: the form says what is missing.
pub fn check(rules: &CommitRules, subject: &str, body: &str) -> Vec<Violation> {
    let subject = subject.trim();
    let mut out = Vec::new();
    if subject.is_empty() {
        return out;
    }
    // One budget for all the searches of this check (it runs on each key).
    let budget = Budget::new();
    if rules.conventional {
        let types = types(rules);
        match conventional(subject) {
            None => out.push(Violation::Type { found: None, types }),
            Some(c) if !types.iter().any(|t| t == c.kind) => out.push(Violation::Type {
                found: Some(c.kind.to_string()),
                types,
            }),
            Some(c) => {
                let scope_ok = match c.scope {
                    None => !rules.scope_required,
                    Some(s) => rules.scopes.is_empty() || rules.scopes.iter().any(|x| x == s),
                };
                if !scope_ok {
                    out.push(Violation::Scope {
                        found: c.scope.map(str::to_string),
                        scopes: rules.scopes.clone(),
                    });
                }
                if c.description.is_empty() {
                    out.push(Violation::Description);
                }
            }
        }
    }
    if rules.subject_no_period && subject.ends_with('.') {
        out.push(Violation::Period);
    }
    let len = subject.chars().count();
    if let Some(max) = rules.subject_max.filter(|m| len > *m) {
        out.push(Violation::SubjectLength { len, max });
    }
    if let Some(p) = rules
        .subject_pattern
        .as_ref()
        .filter(|p| !p.is_match_in(subject, &budget))
    {
        out.push(Violation::SubjectPattern(p.source().to_string()));
    }
    if let Some(max) = rules.body_line_max {
        let long = body.lines().enumerate().find_map(|(i, l)| {
            let len = l.trim_end().chars().count();
            (len > max).then_some(Violation::BodyLine {
                line: i + 1,
                len,
                max,
            })
        });
        out.extend(long);
    }
    if let Some(p) = &rules.trailer
        && !body.lines().any(|l| p.is_match_in(l.trim(), &budget))
    {
        out.push(Violation::Trailer(p.source().to_string()));
    }
    out
}

/// A subject read as `type(scope)!: description`.
struct Conventional<'a> {
    kind: &'a str,
    scope: Option<&'a str>,
    description: &'a str,
}

fn conventional(subject: &str) -> Option<Conventional<'_>> {
    let colon = subject.find(':')?;
    let head = subject[..colon]
        .strip_suffix('!')
        .unwrap_or(&subject[..colon]);
    let (kind, scope) = match head.strip_suffix(')') {
        Some(h) => {
            let (k, s) = h.split_once('(')?;
            (k, Some(s.trim()))
        }
        None => (head, None),
    };
    let word = |s: &str| {
        !s.is_empty()
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    };
    if !word(kind) {
        return None;
    }
    Some(Conventional {
        kind,
        scope: scope.filter(|s| !s.is_empty()),
        description: subject[colon + 1..].trim(),
    })
}

/// Ticket found in the branch name (e.g. `T-042` in `worktree-T-042`).
pub fn ticket(rules: &CommitRules, branch: Option<&str>) -> Option<String> {
    let re = rules.ticket_from_branch.as_ref()?;
    re.group(branch?, 1).filter(|t| !t.is_empty())
}

/// The template filled for the branch: lines needing a ticket are left out
/// when there is none, and the text starts on the first line of the
/// description (no empty lines before it). `None` when nothing is left.
pub fn prefill(rules: &CommitRules, branch: Option<&str>) -> Option<String> {
    let template = rules.template.as_ref()?;
    let ticket = ticket(rules, branch);
    let lines: Vec<String> = template
        .split('\n')
        .filter_map(|l| match (&ticket, l.contains("{ticket}")) {
            (_, false) => Some(l.to_string()),
            (Some(t), true) => Some(l.replace("{ticket}", t)),
            (None, true) => None,
        })
        .collect();
    let text = lines.join("\n");
    let text = text.trim_start_matches(['\n', '\r']);
    (!text.trim().is_empty()).then(|| text.to_string())
}

/// What Tab adds at the end of `subject` (Conventional Commits): the rest of
/// the first allowed type it starts, then `: ` (`(` when a scope is
/// required); after `type(`, the rest of the first allowed scope, then
/// `): `. `None` when nothing fits: Tab then does nothing special.
pub fn completion(rules: &CommitRules, subject: &str) -> Option<String> {
    if !rules.conventional || subject.is_empty() || subject.contains([':', ' ', '!', ')']) {
        return None;
    }
    let first_after = |items: &[String], typed: &str| -> Option<String> {
        let exact = items.iter().find(|i| *i == typed);
        let hit = exact.or_else(|| items.iter().find(|i| i.starts_with(typed)))?;
        Some(hit[typed.len()..].to_string())
    };
    if let Some((kind, scope)) = subject.split_once('(') {
        if rules.scopes.is_empty() || !types(rules).iter().any(|t| t == kind) {
            return None;
        }
        return first_after(&rules.scopes, scope).map(|rest| format!("{rest}): "));
    }
    let rest = first_after(&types(rules), subject)?;
    let open = if rules.scope_required { "(" } else { ": " };
    Some(format!("{rest}{open}"))
}

/// The allowed types: those of the file, else the specification's.
fn types(rules: &CommitRules) -> Vec<String> {
    if rules.types.is_empty() {
        DEFAULT_TYPES.iter().map(|t| (*t).to_string()).collect()
    } else {
        rules.types.clone()
    }
}

// ---------------------------------------------------------------------------
// Regular expressions (a small backtracking engine)

/// Why a pattern of the rules file cannot be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PatternError {
    UnclosedGroup,
    UnmatchedParen,
    UnclosedClass,
    BadRange,
    NothingToRepeat,
    BadRepeat,
    TrailingBackslash,
    TooLong,
    TooDeep,
}

impl fmt::Display for PatternError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            PatternError::UnclosedGroup => i18n::tr("unclosed (", "( non fermée"),
            PatternError::UnmatchedParen => i18n::tr(") without (", ") sans ("),
            PatternError::UnclosedClass => i18n::tr("unclosed [", "[ non fermé"),
            PatternError::BadRange => {
                i18n::tr("range out of order in [ ]", "plage inversée dans [ ]")
            }
            PatternError::NothingToRepeat => i18n::tr(
                "* + ? or { } with nothing before",
                "* + ? ou { } sans rien avant",
            ),
            PatternError::BadRepeat => i18n::tr("{n,m} with m < n", "{n,m} avec m < n"),
            PatternError::TrailingBackslash => i18n::tr("\\ at the end", "\\ à la fin"),
            PatternError::TooLong => i18n::tr(
                "pattern too long (200 characters at most)",
                "motif trop long (200 caractères au plus)",
            ),
            PatternError::TooDeep => i18n::tr(
                "too many nested ( ) (8 at most)",
                "trop de ( ) imbriquées (8 au plus)",
            ),
        })
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Node {
    Char(char),
    Any,
    Class {
        negated: bool,
        items: Vec<Item>,
    },
    Start,
    End,
    /// Alternatives; capture index (1-based) unless `(?:`.
    Group(Vec<Vec<Node>>, Option<usize>),
    Repeat(Box<Node>, usize, Option<usize>),
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Item {
    Range(char, char),
    Digit(bool),
    Word(bool),
    Space(bool),
}

impl Item {
    fn matches(self, c: char) -> bool {
        match self {
            Item::Range(lo, hi) => (lo..=hi).contains(&c),
            Item::Digit(yes) => c.is_ascii_digit() == yes,
            Item::Word(yes) => (c.is_alphanumeric() || c == '_') == yes,
            Item::Space(yes) => c.is_whitespace() == yes,
        }
    }
}

/// A compiled pattern; compares by its text.
#[derive(Debug, Clone)]
pub struct Regex {
    source: String,
    /// The whole pattern as one group (alternatives at the top level).
    top: Vec<Node>,
    groups: usize,
}

impl PartialEq for Regex {
    fn eq(&self, other: &Self) -> bool {
        self.source == other.source
    }
}

/// Longest pattern accepted (characters): rules are short, and the parser
/// and the matcher stay small.
const PATTERN_MAX: usize = 200;
/// Deepest nesting of groups accepted.
const NEST_MAX: usize = 8;
/// Work allowed for one check of a message (all its searches together):
/// past it, the remaining searches are "too costly".
const STEP_BUDGET: u32 = 200_000;
/// Deepest recursion of the matcher: it bounds the stack (each character
/// matched goes one level deeper). Past it, the search is "too costly".
const DEPTH_MAX: u32 = 200;
/// Longer texts are not searched (same outcome as a costly pattern).
const TEXT_MAX: usize = 1_000;

type Caps = Vec<Option<(usize, usize)>>;

/// Steps left for the searches of one check (shared between them).
pub struct Budget(Cell<u32>);

impl Budget {
    pub fn new() -> Budget {
        Budget(Cell::new(STEP_BUDGET))
    }

    fn spent(&self) -> bool {
        self.0.get() == 0
    }
}

impl Default for Budget {
    fn default() -> Self {
        Budget::new()
    }
}

impl Regex {
    pub fn new(source: &str) -> Result<Regex, PatternError> {
        let chars: Vec<char> = source.chars().collect();
        if chars.len() > PATTERN_MAX {
            return Err(PatternError::TooLong);
        }
        let mut p = Parser {
            chars,
            at: 0,
            groups: 0,
        };
        let alternatives = p.alternatives(0)?;
        Ok(Regex {
            source: source.to_string(),
            top: vec![Node::Group(alternatives, None)],
            groups: p.groups,
        })
    }

    pub fn source(&self) -> &str {
        &self.source
    }

    /// The pattern is found in `text`. A search too costly counts as found:
    /// a rule must never block because of the engine.
    pub fn is_match(&self, text: &str) -> bool {
        self.is_match_in(text, &Budget::new())
    }

    /// `is_match`, drawing on a budget shared with other searches.
    pub fn is_match_in(&self, text: &str, budget: &Budget) -> bool {
        let chars: Vec<char> = text.chars().collect();
        self.search(&chars, budget)
            .is_none_or(|caps| caps.is_some())
    }

    /// Text of group `n` of the first match (the whole match if the pattern
    /// has fewer groups). `None` if not found or too costly.
    pub fn group(&self, text: &str, n: usize) -> Option<String> {
        let chars: Vec<char> = text.chars().collect();
        let caps = self.search(&chars, &Budget::new())??;
        let n = if n > self.groups { 0 } else { n };
        let (a, b) = caps.get(n).copied().flatten()?;
        Some(chars[a..b].iter().collect())
    }

    /// `None`: too costly; `Some(None)`: not found.
    fn search(&self, chars: &[char], budget: &Budget) -> Option<Option<Caps>> {
        if chars.len() > TEXT_MAX || budget.spent() {
            return None;
        }
        let m = Matcher {
            text: chars,
            budget,
            depth: Cell::new(0),
            too_deep: Cell::new(false),
        };
        for start in 0..=chars.len() {
            let mut caps: Caps = vec![None; self.groups + 1];
            let mut end = None;
            let found = m.seq(&self.top, start, &mut caps, &mut |p, _| {
                end = Some(p);
                true
            });
            if budget.spent() || m.too_deep.get() {
                return None;
            }
            if found {
                caps[0] = end.map(|e| (start, e));
                return Some(Some(caps));
            }
        }
        Some(None)
    }
}

struct Parser {
    chars: Vec<char>,
    at: usize,
    groups: usize,
}

impl Parser {
    fn peek(&self) -> Option<char> {
        self.chars.get(self.at).copied()
    }

    fn next(&mut self) -> Option<char> {
        let c = self.peek();
        self.at += 1;
        c
    }

    /// `a|b|…` up to the end (depth 0) or a `)` left for the caller.
    fn alternatives(&mut self, depth: usize) -> Result<Vec<Vec<Node>>, PatternError> {
        if depth > NEST_MAX {
            return Err(PatternError::TooDeep);
        }
        let mut alts = vec![Vec::new()];
        loop {
            let Some(c) = self.peek() else {
                return if depth > 0 {
                    Err(PatternError::UnclosedGroup)
                } else {
                    Ok(alts)
                };
            };
            let seq = alts.last_mut().ok_or(PatternError::UnclosedGroup)?;
            match c {
                ')' if depth == 0 => return Err(PatternError::UnmatchedParen),
                ')' => return Ok(alts),
                '|' => {
                    self.at += 1;
                    alts.push(Vec::new());
                }
                '*' | '+' | '?' | '{' => {
                    let Some((min, max)) = self.quantifier()? else {
                        // A "{" that opens no {n,m}: the character itself.
                        self.at += 1;
                        seq.push(Node::Char('{'));
                        continue;
                    };
                    match seq.pop() {
                        Some(
                            n @ (Node::Char(_) | Node::Any | Node::Class { .. } | Node::Group(..)),
                        ) => {
                            seq.push(Node::Repeat(Box::new(n), min, max));
                        }
                        _ => return Err(PatternError::NothingToRepeat),
                    }
                }
                _ => {
                    let atom = self.atom(depth)?;
                    seq.push(atom);
                }
            }
        }
    }

    /// `*`, `+`, `?`, `{n}`, `{n,}`, `{n,m}`; `None` for a plain `{`.
    fn quantifier(&mut self) -> Result<Option<(usize, Option<usize>)>, PatternError> {
        let q = match self.peek() {
            Some('*') => (0, None),
            Some('+') => (1, None),
            Some('?') => (0, Some(1)),
            _ => {
                let rest = &self.chars[self.at..];
                let Some(close) = rest.iter().position(|c| *c == '}') else {
                    return Ok(None);
                };
                let inner: String = rest[1..close].iter().collect();
                let num = |s: &str| s.trim().parse::<usize>().ok();
                let (min, max) = match inner.split_once(',') {
                    None => match num(&inner) {
                        Some(n) => (n, Some(n)),
                        None => return Ok(None),
                    },
                    Some((a, b)) => match (num(a), b.trim().is_empty(), num(b)) {
                        (Some(a), true, _) => (a, None),
                        (Some(a), false, Some(b)) => (a, Some(b)),
                        _ => return Ok(None),
                    },
                };
                if max.is_some_and(|m| m < min) {
                    return Err(PatternError::BadRepeat);
                }
                self.at += close + 1;
                return Ok(Some((min, max)));
            }
        };
        self.at += 1;
        Ok(Some(q))
    }

    fn atom(&mut self, depth: usize) -> Result<Node, PatternError> {
        let Some(c) = self.next() else {
            return Err(PatternError::UnclosedGroup);
        };
        Ok(match c {
            '(' => {
                let capture = if self.chars[self.at..].starts_with(&['?', ':']) {
                    self.at += 2;
                    None
                } else {
                    self.groups += 1;
                    Some(self.groups)
                };
                let inner = self.alternatives(depth + 1)?;
                if self.next() != Some(')') {
                    return Err(PatternError::UnclosedGroup);
                }
                Node::Group(inner, capture)
            }
            '[' => self.class()?,
            '.' => Node::Any,
            '^' => Node::Start,
            '$' => Node::End,
            '\\' => match self.escape()? {
                Ok(item) => Node::Class {
                    negated: false,
                    items: vec![item],
                },
                Err(c) => Node::Char(c),
            },
            c => Node::Char(c),
        })
    }

    /// After `\`: a class (`\d`…) or a plain character.
    fn escape(&mut self) -> Result<Result<Item, char>, PatternError> {
        let c = self.next().ok_or(PatternError::TrailingBackslash)?;
        Ok(match c {
            'd' => Ok(Item::Digit(true)),
            'D' => Ok(Item::Digit(false)),
            'w' => Ok(Item::Word(true)),
            'W' => Ok(Item::Word(false)),
            's' => Ok(Item::Space(true)),
            'S' => Ok(Item::Space(false)),
            'n' => Err('\n'),
            't' => Err('\t'),
            c => Err(c),
        })
    }

    /// After `[`: up to the closing `]` (a `]` first is the character).
    fn class(&mut self) -> Result<Node, PatternError> {
        let negated = self.peek() == Some('^');
        if negated {
            self.at += 1;
        }
        let mut items = Vec::new();
        let mut first = true;
        loop {
            let c = self.next().ok_or(PatternError::UnclosedClass)?;
            if c == ']' && !first {
                break;
            }
            first = false;
            let lo = if c == '\\' {
                match self.escape().map_err(|_| PatternError::UnclosedClass)? {
                    Ok(item) => {
                        items.push(item);
                        continue;
                    }
                    Err(c) => c,
                }
            } else {
                c
            };
            let range =
                self.peek() == Some('-') && self.chars.get(self.at + 1).is_some_and(|c| *c != ']');
            if range {
                self.at += 1;
                let mut hi = self.next().ok_or(PatternError::UnclosedClass)?;
                if hi == '\\' {
                    hi = self.next().ok_or(PatternError::UnclosedClass)?;
                }
                if hi < lo {
                    return Err(PatternError::BadRange);
                }
                items.push(Item::Range(lo, hi));
            } else {
                items.push(Item::Range(lo, lo));
            }
        }
        Ok(Node::Class { negated, items })
    }
}

struct Matcher<'t> {
    text: &'t [char],
    budget: &'t Budget,
    /// Nested `seq` calls now, and whether `DEPTH_MAX` was reached.
    depth: Cell<u32>,
    too_deep: Cell<bool>,
}

impl Matcher<'_> {
    /// Matches `nodes` from `pos`, then asks `k` (the rest of the pattern)
    /// whether the end position suits it: backtracking by continuations.
    fn seq(
        &self,
        nodes: &[Node],
        pos: usize,
        caps: &mut Caps,
        k: &mut dyn FnMut(usize, &mut Caps) -> bool,
    ) -> bool {
        let left = self.budget.0.get();
        let depth = self.depth.get();
        if left == 0 || self.too_deep.get() {
            return false;
        }
        if depth >= DEPTH_MAX {
            self.too_deep.set(true);
            return false;
        }
        self.budget.0.set(left - 1);
        self.depth.set(depth + 1);
        let found = self.step(nodes, pos, caps, k);
        self.depth.set(depth);
        found
    }

    /// One node of `seq` (see there), once the budget and depth are counted.
    fn step(
        &self,
        nodes: &[Node],
        pos: usize,
        caps: &mut Caps,
        k: &mut dyn FnMut(usize, &mut Caps) -> bool,
    ) -> bool {
        let Some((first, rest)) = nodes.split_first() else {
            return k(pos, caps);
        };
        match first {
            Node::Start => pos == 0 && self.seq(rest, pos, caps, k),
            Node::End => pos == self.text.len() && self.seq(rest, pos, caps, k),
            Node::Group(alts, capture) => alts.iter().any(|alt| {
                self.seq(alt, pos, caps, &mut |p, caps: &mut Caps| {
                    let Some(i) = *capture else {
                        return self.seq(rest, p, caps, &mut *k);
                    };
                    let before = caps[i];
                    caps[i] = Some((pos, p));
                    if self.seq(rest, p, caps, &mut *k) {
                        return true;
                    }
                    caps[i] = before;
                    false
                })
            }),
            Node::Repeat(node, min, max) => self.repeat(node, *min, *max, 0, rest, pos, caps, k),
            single => {
                pos < self.text.len()
                    && Self::one(single, self.text[pos])
                    && self.seq(rest, pos + 1, caps, k)
            }
        }
    }

    /// Greedy: one more `node` first, then the rest.
    #[allow(clippy::too_many_arguments)] // the state of one repetition, passed down
    fn repeat(
        &self,
        node: &Node,
        min: usize,
        max: Option<usize>,
        count: usize,
        rest: &[Node],
        pos: usize,
        caps: &mut Caps,
        k: &mut dyn FnMut(usize, &mut Caps) -> bool,
    ) -> bool {
        if Self::single(node) {
            // One character per turn (`.*`, `\d+`, `[A-Z]+`, `(?:a|b)*`):
            // the run is measured in a loop, then the rest is tried from the
            // longest run down. No recursion per character: the stack stays
            // flat. The characters read are taken from the budget.
            let room = max.map_or(usize::MAX, |m| m.saturating_sub(count));
            let run = self.text[pos..]
                .iter()
                .take(room)
                .take_while(|c| Self::one(node, **c))
                .count();
            let left = self.budget.0.get();
            self.budget
                .0
                .set(left.saturating_sub(u32::try_from(run).unwrap_or(u32::MAX)));
            if self.budget.spent() {
                return false;
            }
            let least = min.saturating_sub(count);
            return (least..=run)
                .rev()
                .any(|n| self.seq(rest, pos + n, caps, &mut *k));
        }
        if max.is_none_or(|m| count < m) {
            let more = self.seq(
                std::slice::from_ref(node),
                pos,
                caps,
                &mut |p, caps: &mut Caps| {
                    if p == pos {
                        // An empty turn would repeat forever: what follows decides.
                        self.seq(rest, p, caps, &mut *k)
                    } else {
                        self.repeat(node, min, max, count + 1, rest, p, caps, &mut *k)
                    }
                },
            );
            if more {
                return true;
            }
        }
        count >= min && self.seq(rest, pos, caps, k)
    }

    /// Matches exactly one character: a character, `.`, a class, or a
    /// non-capturing group of such alternatives (`(?:[a-z]| )`).
    fn single(node: &Node) -> bool {
        match node {
            Node::Char(_) | Node::Any | Node::Class { .. } => true,
            Node::Group(alts, None) => alts
                .iter()
                .all(|a| matches!(a.as_slice(), [n] if Self::single(n))),
            _ => false,
        }
    }

    fn one(node: &Node, c: char) -> bool {
        match node {
            Node::Char(x) => *x == c,
            Node::Any => c != '\n',
            Node::Class { negated, items } => items.iter().any(|i| i.matches(c)) != *negated,
            Node::Group(alts, None) => alts
                .iter()
                .any(|a| a.first().is_some_and(|n| Self::one(n, c))),
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn re(p: &str) -> Regex {
        Regex::new(p).expect("valid pattern")
    }

    #[test]
    fn regex_basics() {
        assert!(re("^Refs [A-Z]+-\\d+$").is_match("Refs T-042"));
        assert!(!re("^Refs [A-Z]+-\\d+$").is_match("Refs t-042"));
        assert!(!re("^Refs [A-Z]+-\\d+$").is_match("See Refs T-042"));
        assert!(re("T-\\d{3}").is_match("fix: x (T-042)"));
        assert!(!re("^T-\\d{3}$").is_match("T-42"));
        assert!(re("^a{2,}$").is_match("aaaa"));
        assert!(re("^(feat|fix)(\\(\\w+\\))?: .+").is_match("fix(ui): x"));
        assert!(!re("^(feat|fix)(\\(\\w+\\))?: .+").is_match("chore: x"));
        assert!(re("^(?:a|b)c$").is_match("bc"));
        assert!(re("[^ ]").is_match(" x "));
        assert!(!re("^[^ ]+$").is_match("a b"));
        assert!(
            re("^[a-c-]+$").is_match("a-b"),
            "- at the end is a character"
        );
        assert!(re("^[]x]+$").is_match("]x"), "] first is a character");
        assert!(re("^a.c$").is_match("abc"));
        assert!(re("^\\.$").is_match("."));
        assert!(!re("^\\.$").is_match("a"));
        assert!(re("{").is_match("a{b"), "a lone {{ is the character");
        assert!(re("^x?y*$").is_match(""));
        assert!(re("").is_match("anything"));
        assert!(re("^é+$").is_match("éé"), "characters, not bytes");
    }

    #[test]
    fn regex_groups() {
        let r = re("^worktree-([A-Z]+-\\d+)$");
        assert_eq!(r.group("worktree-T-042", 1).as_deref(), Some("T-042"));
        assert_eq!(r.group("main", 1), None);
        assert_eq!(
            re("[A-Z]+-\\d+").group("feat/ABC-12-x", 1).as_deref(),
            Some("ABC-12")
        );
        assert_eq!(re("(a)|(b)").group("b", 2).as_deref(), Some("b"));
        assert_eq!(re("(a)|(b)").group("b", 1), None, "group not taken");
    }

    #[test]
    fn regex_errors() {
        assert_eq!(Regex::new("(a"), Err(PatternError::UnclosedGroup));
        assert_eq!(Regex::new("a)"), Err(PatternError::UnmatchedParen));
        assert_eq!(Regex::new("[a"), Err(PatternError::UnclosedClass));
        assert_eq!(Regex::new("[z-a]"), Err(PatternError::BadRange));
        assert_eq!(Regex::new("*a"), Err(PatternError::NothingToRepeat));
        assert_eq!(Regex::new("^*"), Err(PatternError::NothingToRepeat));
        assert_eq!(Regex::new("a**"), Err(PatternError::NothingToRepeat));
        assert_eq!(Regex::new("a{3,1}"), Err(PatternError::BadRepeat));
        assert_eq!(Regex::new("a\\"), Err(PatternError::TrailingBackslash));
    }

    #[test]
    fn regex_costly_never_blocks() {
        let r = re("^(a*)*b$");
        let text = "a".repeat(40);
        assert!(r.is_match(&text), "too costly counts as found");
        assert_eq!(r.group(&text, 1), None);
        assert!(r.is_match(&"x".repeat(TEXT_MAX + 1)));
        assert!((a_star_plus()).is_match(""), "empty turns end");
    }

    fn a_star_plus() -> Regex {
        re("^(a*)+$")
    }

    const SAMPLE: &str = "# rules\n\
        enforcement = error\n\
        conventional = true\n\
        types = feat, fix, docs\n\
        subject_max = 30\n\
        subject_no_period = true\n\
        body_line_max = 20\n\
        trailer_pattern = ^Refs T-\\d+$\n\
        ticket_from_branch = ^worktree-(T-\\d+)$\n\
        template = \\n\\nRefs {ticket}\n\
        some_future_key = 3\n";

    #[test]
    fn parse_file() {
        let r = parse(SAMPLE).expect("valid");
        assert_eq!(r.enforcement, Level::Error);
        assert!(r.conventional && r.subject_no_period);
        assert_eq!(r.types, ["feat", "fix", "docs"]);
        assert_eq!(r.subject_max, Some(30));
        assert_eq!(r.body_line_max, Some(20));
        assert_eq!(r.template.as_deref(), Some("\n\nRefs {ticket}"));
        assert_eq!(parse("").expect("empty"), CommitRules::default());
        assert_eq!(parse("subject_max =").expect("no limit").subject_max, None);
        assert_eq!(
            parse("enforcement = warning").expect("ok").enforcement,
            Level::Warning
        );
    }

    #[test]
    fn parse_errors_name_the_line() {
        let e = parse("# x\nconventional = maybe").expect_err("bad flag");
        assert_eq!((e.line, e.key.as_str()), (2, "conventional"));
        let e = parse("\n\ntrailer_pattern = [A-Z").expect_err("bad pattern");
        assert_eq!(e.line, 3);
        assert_eq!(e.kind, ErrorKind::Pattern(PatternError::UnclosedClass));
        assert!(parse("subject_max = 0").is_err());
        assert!(parse("subject_max = -3").is_err());
        assert!(parse("enforcement = block").is_err());
    }

    #[test]
    fn load_from_disk() {
        let dir = std::env::temp_dir().join(format!("oxtree-rules-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".oxtree")).expect("dir");
        assert_eq!(load(&dir), Loaded::Absent);
        std::fs::write(dir.join(FILE), "conventional = true").expect("write");
        assert!(load(&dir).rules().is_some_and(|r| r.conventional));
        std::fs::write(dir.join(FILE), "subject_pattern = (").expect("write");
        assert!(matches!(load(&dir), Loaded::Invalid(_)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn check_rules() {
        let r = parse(SAMPLE).expect("valid");
        let types = vec!["feat".to_string(), "fix".into(), "docs".into()];
        assert!(check(&r, "  ", "").is_empty(), "empty subject: nothing yet");
        assert_eq!(
            check(&r, "Added the new stuff.", ""),
            vec![
                Violation::Type {
                    found: None,
                    types: types.clone()
                },
                Violation::Period,
                Violation::Trailer("^Refs T-\\d+$".into()),
            ]
        );
        assert_eq!(check(&r, "feat(ui): add x", "Refs T-042"), vec![]);
        assert_eq!(check(&r, "feat!: add x", "\nRefs T-1\n"), vec![]);
        assert_eq!(
            check(&r, "chore: x", "Refs T-1")[0],
            Violation::Type {
                found: Some("chore".into()),
                types
            }
        );
        assert_eq!(check(&r, "fix:", "Refs T-1"), vec![Violation::Description]);
        assert_eq!(
            check(&r, "feat: a subject far too long here", "Refs T-1"),
            vec![Violation::SubjectLength { len: 33, max: 30 }]
        );
        assert_eq!(
            check(&r, "fix: x", "short\nthis line is much too long\nRefs T-1"),
            vec![Violation::BodyLine {
                line: 2,
                len: 26,
                max: 20
            }]
        );
    }

    #[test]
    fn check_scopes_and_pattern() {
        let r = parse("conventional = true\nscopes = ui, git\nscope_required = true\nsubject_pattern = [a-z]$")
            .expect("valid");
        assert_eq!(
            check(&r, "fix: x", ""),
            vec![Violation::Scope {
                found: None,
                scopes: vec!["ui".into(), "git".into()]
            }]
        );
        assert!(matches!(
            check(&r, "fix(db): x", "")[0],
            Violation::Scope { found: Some(_), .. }
        ));
        assert_eq!(check(&r, "fix(git): x", ""), vec![]);
        assert_eq!(
            check(&r, "fix(git): X", ""),
            vec![Violation::SubjectPattern("[a-z]$".into())]
        );
        let free = parse("conventional = true").expect("valid");
        assert_eq!(
            check(&free, "perf(any): x", ""),
            vec![],
            "default types, any scope"
        );
        assert_eq!(check(&free, "Note: hello world", "").len(), 1);
    }

    #[test]
    fn tab_completion() {
        let r = parse(SAMPLE).expect("valid");
        let c = |s: &str| completion(&r, s);
        assert_eq!(
            c("f").as_deref(),
            Some("eat: "),
            "first type in the file's order"
        );
        assert_eq!(c("fi").as_deref(), Some("x: "));
        assert_eq!(c("fix").as_deref(), Some(": "), "a whole type: the colon");
        assert_eq!(c("d").as_deref(), Some("ocs: "));
        for none in [
            "",
            "x",
            "feat: a",
            "feat:",
            "Fix",
            "fix the bug",
            "feat(ui)",
        ] {
            assert_eq!(c(none), None, "{none:?}");
        }
        assert_eq!(c("feat("), None, "no scope list: free scope");

        let scoped =
            parse("conventional = true\nscopes = ui, git\nscope_required = true").expect("valid");
        assert_eq!(
            completion(&scoped, "re").as_deref(),
            Some("factor("),
            "spec types, scope required"
        );
        assert_eq!(completion(&scoped, "feat(").as_deref(), Some("ui): "));
        assert_eq!(completion(&scoped, "feat(g").as_deref(), Some("it): "));
        assert_eq!(completion(&scoped, "wip(g"), None, "not an allowed type");
        assert_eq!(
            completion(&parse("types = feat").expect("valid"), "f"),
            None,
            "not conventional"
        );
    }

    #[test]
    fn ticket_prefill_and_texts() {
        let r = parse(SAMPLE).expect("valid");
        let branch = Some("worktree-T-042");
        assert_eq!(ticket(&r, branch).as_deref(), Some("T-042"));
        assert_eq!(ticket(&r, Some("main")), None);
        assert_eq!(ticket(&r, None), None);
        assert_eq!(
            prefill(&r, branch).as_deref(),
            Some("Refs T-042"),
            "on the first line, the empty lines of the template dropped"
        );
        assert_eq!(
            prefill(&r, Some("main")),
            None,
            "nothing left without a ticket"
        );

        let v = check(&r, "x.", "");
        assert!(v.contains(&Violation::Period));
        let trailer = v
            .iter()
            .find(|v| matches!(v, Violation::Trailer(_)))
            .expect("ticket line");
        assert!(
            trailer.detail().is_some_and(|d| d.contains("Refs")),
            "pattern in the tooltip"
        );
        assert!(matches!(v[0], Violation::Type { .. }), "subject first");
        // The text names the first types; the tooltip has them all.
        let many = parse("conventional = true").expect("valid");
        let v = &check(&many, "x", "")[0];
        assert!(v.text().ends_with("feat, fix, docs…"), "{}", v.text());
        assert_eq!(
            v.detail().as_deref(),
            Some(DEFAULT_TYPES.join(", ").as_str())
        );
        assert_eq!(
            check(&r, "x", "Refs T-1")[0].detail(),
            None,
            "3 types: all shown"
        );
    }

    #[test]
    fn hostile_patterns_are_refused() {
        assert_eq!(Regex::new(&"(".repeat(20_000)), Err(PatternError::TooLong));
        let nested = format!("{}a{}", "(".repeat(9), ")".repeat(9));
        assert_eq!(Regex::new(&nested), Err(PatternError::TooDeep));
        let ok = format!("{}a{}", "(".repeat(8), ")".repeat(8));
        assert!(Regex::new(&ok).is_ok());
        assert_eq!(
            Regex::new(&"{".repeat(PATTERN_MAX + 1)),
            Err(PatternError::TooLong)
        );
        assert!(re(&"{".repeat(PATTERN_MAX)).is_match(&"{".repeat(PATTERN_MAX)));
    }

    /// The worst searches fit in a small stack (256 KiB, in debug): the main
    /// thread has 1 MiB on Windows and runs `check` on each key.
    #[test]
    fn deep_searches_fit_a_small_stack() {
        let run = || {
            let long = "a".repeat(TEXT_MAX);
            for p in [
                "^(.)*$",
                "^.*x$",
                "^(a|b)*c$",
                "^(((((((a*)*)*)*)*)*)*)*b$",
                &"^".repeat(PATTERN_MAX),
                &"a?".repeat(PATTERN_MAX / 2),
            ] {
                let r = re(p);
                let _ = r.is_match(&long);
                let _ = r.group(&long, 1);
            }
            let rules =
                parse("subject_pattern = ^(.)*$\ntrailer_pattern = ^(a*)*b$\nbody_line_max = 10")
                    .expect("valid");
            let body = format!("{long}\n").repeat(1_000);
            check(&rules, &long, &body)
        };
        let v = std::thread::Builder::new()
            .stack_size(256 * 1024)
            .spawn(run)
            .expect("thread")
            .join()
            .expect("no stack overflow");
        assert!(
            !v.iter()
                .any(|v| matches!(v, Violation::Trailer(_) | Violation::SubjectPattern(_))),
            "too costly never blocks"
        );
    }

    #[test]
    fn single_character_groups_stay_checked_on_long_text() {
        let r = re("^(?:[a-z]| )+$");
        let good = "a lower case subject that is long enough to pass the limit ok";
        assert!(good.len() > 60);
        assert!(r.is_match(good));
        assert!(
            !r.is_match(&format!("{good} X")),
            "still checked, not too costly"
        );
        assert!(
            re("^(?:ab|c)+$").is_match("abcab"),
            "longer alternatives: recursion"
        );
        assert!(!re("^(?:ab|c)+$").is_match("abd"));
    }

    #[test]
    fn one_budget_per_check() {
        let rules = parse("trailer_pattern = ^(a*)*b$").expect("valid");
        let body = format!("{}\n", "a".repeat(30)).repeat(1_000);
        let t = std::time::Instant::now();
        assert!(check(&rules, "x", &body).is_empty(), "too costly: allowed");
        assert!(
            t.elapsed() < std::time::Duration::from_secs(2),
            "1 000 costly lines share one budget"
        );
    }

    #[test]
    fn file_guards() {
        let dir = std::env::temp_dir().join(format!("oxtree-rules-guard-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".oxtree")).expect("dir");
        let file = dir.join(FILE);
        std::fs::write(&file, "\u{feff}conventional = true").expect("write");
        assert!(
            load(&dir).rules().is_some_and(|r| r.conventional),
            "byte order mark skipped"
        );
        std::fs::write(&file, "x".repeat(FILE_MAX as usize + 1)).expect("write");
        assert!(matches!(load(&dir), Loaded::Invalid(_)), "too large");
        std::fs::write(&file, [0xFF, 0xFE, 0x00]).expect("write");
        assert!(matches!(load(&dir), Loaded::Invalid(_)), "not UTF-8");
        std::fs::remove_file(&file).expect("remove");
        std::fs::create_dir(&file).expect("a folder in its place");
        assert!(matches!(load(&dir), Loaded::Invalid(_)), "not a file");
        std::fs::remove_dir(&file).expect("remove");
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("/dev/zero", &file).expect("link");
            assert!(matches!(load(&dir), Loaded::Invalid(_)), "link to a device");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn oxtree_own_rules() {
        let r = parse(include_str!("../.oxtree/commit-rules")).expect("Oxtree's rules are valid");
        let branch = Some("worktree-T-017");
        assert_eq!(prefill(&r, branch).as_deref(), Some("Refs T-017"));
        assert_eq!(prefill(&r, Some("main")), None);
        let body = "Lists the broken rules under the subject.\n\nRefs T-017";
        assert_eq!(
            check(&r, "feat(ui): show commit rule violations", body),
            vec![]
        );
        assert_eq!(
            check(&r, "chore(release): bump version to 0.1.3", "Refs T-016"),
            vec![]
        );
        assert_eq!(check(&r, "wip", "").len(), 2, "no type, no ticket line");
    }

    #[test]
    fn levels() {
        for l in Level::ALL {
            assert_eq!(Level::from_key(l.key()), Some(l));
        }
        assert_eq!(Level::from_key("repo"), None);
    }
}
