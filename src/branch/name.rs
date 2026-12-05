//! Branch name rules (`git check-ref-format --branch`), with the reason in
//! plain words. Pure: the selector and the creation form share them.

use crate::i18n;

/// Why a name cannot be a branch name: the first rule broken.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NameProblem {
    /// A control character (below space, or DEL).
    Control,
    /// One of `~ ^ : ? * [ \` or a space.
    Forbidden(char),
    DoubleDot,
    AtBrace,
    /// `HEAD` or `@`.
    Reserved,
    LeadingDash,
    /// Starts with `/`, or has `//`.
    Slash,
    LeadingDot,
    /// A `.` just after a `/`.
    DotAfterSlash,
    LockEnd,
    /// `.lock` just before a `/`.
    LockBeforeSlash,
    /// Ends with `/` or `.`: typing on may fix it.
    End(char),
}

/// "« x »" in French (no-break spaces inside), "“x”" in English.
fn quoted(x: &str) -> String {
    if i18n::is_fr() {
        format!("«\u{a0}{x}\u{a0}»")
    } else {
        format!("“{x}”")
    }
}

impl NameProblem {
    /// Typing on may make the name valid: shown discreetly while typing.
    #[allow(dead_code)] // wired in the next commit (creation form)
    pub(crate) fn soft(self) -> bool {
        matches!(self, NameProblem::End(_))
    }

    /// The rule broken, in plain words (`name`: the name checked).
    pub(crate) fn message(self, name: &str) -> String {
        let fr = i18n::is_fr();
        match self {
            NameProblem::Control => i18n::tr(
                "Control character not allowed",
                "Caractère de contrôle interdit",
            )
            .to_string(),
            NameProblem::Forbidden(c) => {
                let c = quoted(&c.to_string());
                if fr {
                    format!("{c} est interdit dans un nom de branche")
                } else {
                    format!("{c} is not allowed in a branch name")
                }
            }
            NameProblem::DoubleDot | NameProblem::AtBrace => {
                let what = quoted(if self == NameProblem::DoubleDot {
                    ".."
                } else {
                    "@{"
                });
                if fr {
                    format!("{what} est interdit")
                } else {
                    format!("{what} is not allowed")
                }
            }
            NameProblem::Reserved => {
                if fr {
                    format!("{} est réservé par git", quoted(name))
                } else {
                    format!("{} is reserved by git", quoted(name))
                }
            }
            NameProblem::LeadingDash | NameProblem::LeadingDot => {
                let c = quoted(if self == NameProblem::LeadingDash {
                    "-"
                } else {
                    "."
                });
                if fr {
                    format!("Ne peut pas commencer par {c}")
                } else {
                    format!("Cannot start with {c}")
                }
            }
            NameProblem::Slash => {
                if fr {
                    format!(
                        "{} ne peut pas commencer le nom ni être doublé",
                        quoted("/")
                    )
                } else {
                    format!("{} cannot start the name or be doubled", quoted("/"))
                }
            }
            NameProblem::DotAfterSlash => {
                if fr {
                    format!(
                        "Après {}, le nom ne peut pas commencer par {}",
                        quoted("/"),
                        quoted(".")
                    )
                } else {
                    format!(
                        "After {}, the name cannot start with {}",
                        quoted("/"),
                        quoted(".")
                    )
                }
            }
            NameProblem::LockEnd => {
                if fr {
                    format!("Ne peut pas finir par {}", quoted(".lock"))
                } else {
                    format!("Cannot end with {}", quoted(".lock"))
                }
            }
            NameProblem::LockBeforeSlash => {
                if fr {
                    format!(
                        "Avant {}, le nom ne peut pas finir par {}",
                        quoted("/"),
                        quoted(".lock")
                    )
                } else {
                    format!(
                        "Before {}, the name cannot end with {}",
                        quoted("/"),
                        quoted(".lock")
                    )
                }
            }
            NameProblem::End(c) => {
                let c = quoted(&c.to_string());
                if fr {
                    format!("Ne peut pas finir par {c}")
                } else {
                    format!("Cannot end with {c}")
                }
            }
        }
    }
}

/// The first rule of `git check-ref-format --branch` that `name` breaks;
/// `None` for a valid name, and for an empty one (nothing to say yet).
pub(crate) fn name_problem(name: &str) -> Option<NameProblem> {
    if name.is_empty() {
        return None;
    }
    if name.chars().any(|c| c.is_ascii_control()) {
        return Some(NameProblem::Control);
    }
    if let Some(c) = name
        .chars()
        .find(|c| matches!(c, '~' | '^' | ':' | '?' | '*' | '[' | '\\' | ' '))
    {
        return Some(NameProblem::Forbidden(c));
    }
    if name.contains("..") {
        return Some(NameProblem::DoubleDot);
    }
    if name.contains("@{") {
        return Some(NameProblem::AtBrace);
    }
    if name == "HEAD" || name == "@" {
        return Some(NameProblem::Reserved);
    }
    if name.starts_with('-') {
        return Some(NameProblem::LeadingDash);
    }
    if name.starts_with('/') || name.contains("//") {
        return Some(NameProblem::Slash);
    }
    if name.starts_with('.') {
        return Some(NameProblem::LeadingDot);
    }
    if name.contains("/.") {
        return Some(NameProblem::DotAfterSlash);
    }
    if name.ends_with(".lock") {
        return Some(NameProblem::LockEnd);
    }
    if name.contains(".lock/") {
        return Some(NameProblem::LockBeforeSlash);
    }
    match name.chars().last() {
        Some(c @ ('/' | '.')) => Some(NameProblem::End(c)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every case agrees with libgit2's own check (git's rules).
    #[test]
    fn rules_match_libgit2() {
        let cases: &[(&str, Option<NameProblem>)] = &[
            ("main", None),
            ("feature/police", None),
            ("hotfix/1.4.1", None),
            ("a.b", None),
            ("a-", None),
            ("a@b", None),
            ("café/été", None),
            ("x/HEAD", None),
            ("a./b", None),
            ("a\u{1}", Some(NameProblem::Control)),
            ("a\u{7f}", Some(NameProblem::Control)),
            ("fix-bug?", Some(NameProblem::Forbidden('?'))),
            ("a b", Some(NameProblem::Forbidden(' '))),
            ("a~1", Some(NameProblem::Forbidden('~'))),
            ("a^", Some(NameProblem::Forbidden('^'))),
            ("a:b", Some(NameProblem::Forbidden(':'))),
            ("a*", Some(NameProblem::Forbidden('*'))),
            ("a[", Some(NameProblem::Forbidden('['))),
            ("a\\b", Some(NameProblem::Forbidden('\\'))),
            ("a..b", Some(NameProblem::DoubleDot)),
            ("a@{1}", Some(NameProblem::AtBrace)),
            ("HEAD", Some(NameProblem::Reserved)),
            ("@", Some(NameProblem::Reserved)),
            ("-f", Some(NameProblem::LeadingDash)),
            ("/a", Some(NameProblem::Slash)),
            ("a//b", Some(NameProblem::Slash)),
            (".a", Some(NameProblem::LeadingDot)),
            ("a/.b", Some(NameProblem::DotAfterSlash)),
            ("a.lock", Some(NameProblem::LockEnd)),
            ("a.lock/b", Some(NameProblem::LockBeforeSlash)),
            ("feature/", Some(NameProblem::End('/'))),
            ("a.", Some(NameProblem::End('.'))),
        ];
        for (name, expected) in cases {
            assert_eq!(name_problem(name), *expected, "{name:?}");
            // libgit2 takes "@", which git reads as HEAD on every command
            // line: refused here, stricter on purpose.
            if *name == "@" {
                continue;
            }
            let valid = git2::Branch::name_is_valid(name).expect("check");
            assert_eq!(valid, expected.is_none(), "libgit2 on {name:?}");
        }
        assert_eq!(name_problem(""), None);
        assert!(!git2::Branch::name_is_valid("").expect("check"));
    }

    #[test]
    fn only_endings_are_soft() {
        assert!(NameProblem::End('/').soft());
        assert!(!NameProblem::Forbidden('?').soft());
    }
}
