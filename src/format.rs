//! Hand-written formatting helpers: localized dates, initials, case-insensitive search.

use crate::i18n::{self, Lang};

const MONTHS_EN: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

const MONTHS_FR: [&str; 12] = [
    "janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.", "oct.", "nov.",
    "déc.",
];

/// Count and noun in the active language: "1 file" / "2 files", "1 fichier"
/// / "2 fichiers" (French singular up to 1).
pub fn plural(n: usize, en_s: &str, en_p: &str, fr_s: &str, fr_p: &str) -> String {
    if i18n::is_fr() {
        format!("{n} {}", if n > 1 { fr_p } else { fr_s })
    } else {
        format!("{n} {}", if n == 1 { en_s } else { en_p })
    }
}

/// Text of a count badge: the number, "99+" past 99, after a "!" when it
/// calls for attention (conflicts: not told by the colour alone).
pub(crate) fn badge_count(n: usize, alert: bool) -> String {
    let mark = if alert { "!" } else { "" };
    if n > 99 {
        format!("{mark}99+")
    } else {
        format!("{mark}{n}")
    }
}

/// Civil date (year, month 1-12, day 1-31) from days since 1970-01-01.
/// Algorithm by Howard Hinnant (public domain).
pub fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// Localized full date ("Nov 30, 2026" / "30 nov. 2026") in the commit's own time zone.
pub fn full_date_in(time: i64, offset_minutes: i32, lang: Lang) -> String {
    let local = time + i64::from(offset_minutes) * 60;
    let (y, m, d) = civil_from_days(local.div_euclid(86_400));
    let idx = (m as usize).saturating_sub(1).min(11);
    match lang {
        Lang::En => format!("{} {d}, {y}", MONTHS_EN[idx]),
        Lang::Fr => format!("{d} {} {y}", MONTHS_FR[idx]),
    }
}

/// Localized full date & time ("Nov 30, 2026, 15:02" / "30 nov. 2026, 15:02").
pub fn full_datetime(time: i64, offset_minutes: i32) -> String {
    full_datetime_in(time, offset_minutes, i18n::lang())
}

pub fn full_datetime_in(time: i64, offset_minutes: i32, lang: Lang) -> String {
    let local = time + i64::from(offset_minutes) * 60;
    let secs = local.rem_euclid(86_400);
    format!(
        "{}, {:02}:{:02}",
        full_date_in(time, offset_minutes, lang),
        secs / 3600,
        (secs % 3600) / 60
    )
}

/// Relative date in the active language ("12 min ago" / "il y a 12 min", ...).
pub fn relative_date(time: i64, offset_minutes: i32, now: i64) -> String {
    relative_date_in(time, offset_minutes, now, i18n::lang())
}

pub fn relative_date_in(time: i64, offset_minutes: i32, now: i64, lang: Lang) -> String {
    let delta = now - time;
    if delta < 60 {
        return match lang {
            Lang::En => "just now",
            Lang::Fr => "à l'instant",
        }
        .to_string();
    }
    let minutes = delta / 60;
    if minutes < 60 {
        return match lang {
            Lang::En => format!("{minutes} min ago"),
            Lang::Fr => format!("il y a {minutes} min"),
        };
    }
    let hours = minutes / 60;
    if hours < 24 {
        return match lang {
            Lang::En => format!("{hours} h ago"),
            Lang::Fr => format!("il y a {hours} h"),
        };
    }
    let days = hours / 24;
    match (lang, days) {
        (Lang::En, 1) => "yesterday".to_string(),
        (Lang::Fr, 1) => "hier".to_string(),
        (Lang::En, 2..=6) => format!("{days} d ago"),
        (Lang::Fr, 2..=6) => format!("il y a {days} j"),
        (Lang::En, 7..=27) => format!("{} wk ago", days / 7),
        (Lang::Fr, 7..=27) => format!("il y a {} sem.", days / 7),
        (Lang::En, 28..=59) => "1 mo ago".to_string(),
        (Lang::Fr, 28..=59) => "il y a 1 mois".to_string(),
        _ => full_date_in(time, offset_minutes, lang),
    }
}

pub fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

/// "Hugo Bernard" -> "HB".
pub fn initials(name: &str) -> String {
    let s: String = name
        .split_whitespace()
        .filter_map(|w| w.chars().find(|c| c.is_alphanumeric()))
        .take(2)
        .flat_map(char::to_uppercase)
        .collect();
    if s.is_empty() { "?".to_string() } else { s }
}

/// Case-insensitive substring search; returns the byte range in `haystack`.
pub fn find_ci(haystack: &str, needle: &str) -> Option<(usize, usize)> {
    if needle.is_empty() {
        return None;
    }
    let needle: Vec<char> = needle.chars().flat_map(char::to_lowercase).collect();
    let hay: Vec<(usize, char)> = haystack.char_indices().collect();
    'outer: for start in 0..hay.len() {
        let mut ni = 0;
        let mut hi = start;
        while ni < needle.len() {
            let Some(&(_, hc)) = hay.get(hi) else {
                continue 'outer;
            };
            for lc in hc.to_lowercase() {
                if needle.get(ni) != Some(&lc) {
                    continue 'outer;
                }
                ni += 1;
            }
            hi += 1;
        }
        let begin = hay[start].0;
        let end = hay.get(hi).map_or(haystack.len(), |&(i, _)| i);
        return Some((begin, end));
    }
    None
}

/// Commit body for display: drops the summary line and joins hard-wrapped
/// lines of a paragraph, keeping list items and indented lines as they are.
pub fn commit_body(message: &str) -> String {
    let mut out = String::new();
    let mut prev_joinable = false;
    for line in message.lines().skip(1) {
        let trimmed = line.trim_end();
        if trimmed.is_empty() {
            if !out.is_empty() && !out.ends_with("\n\n") {
                out.push_str("\n\n");
            }
            prev_joinable = false;
            continue;
        }
        let structural = line.starts_with([' ', '\t'])
            || trimmed.starts_with(['-', '*', '•', '>'])
            || trimmed
                .split_once(['.', ')'])
                .is_some_and(|(n, _)| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()));
        if prev_joinable && !structural {
            out.push(' ');
        } else if !out.is_empty() && !out.ends_with('\n') {
            out.push('\n');
        }
        out.push_str(trimmed);
        prev_joinable = true;
    }
    out.trim().to_string()
}

/// Cuts `s` to at most `max_chars` characters, ending with "…" when cut.
pub fn ellipsize(s: &str, max_chars: usize) -> std::borrow::Cow<'_, str> {
    if s.chars().count() <= max_chars {
        return std::borrow::Cow::Borrowed(s);
    }
    if max_chars == 0 {
        return std::borrow::Cow::Borrowed("");
    }
    let mut out: String = s.chars().take(max_chars - 1).collect();
    out.push('…');
    std::borrow::Cow::Owned(out)
}

/// Cuts `s` to at most `max_chars` characters from its start, beginning with
/// "…" when cut: the end of a path (file name) stays visible.
pub fn ellipsize_start(s: &str, max_chars: usize) -> std::borrow::Cow<'_, str> {
    let n = s.chars().count();
    if n <= max_chars {
        return std::borrow::Cow::Borrowed(s);
    }
    if max_chars == 0 {
        return std::borrow::Cow::Borrowed("");
    }
    let mut out = String::from("…");
    out.extend(s.chars().skip(n - (max_chars - 1)));
    std::borrow::Cow::Owned(out)
}

/// The path as the OS writes it, without a trailing separator: libgit2
/// gives `C:/dir/repo/` on Windows, shown as `C:\dir\repo`.
pub fn native_path(path: &std::path::Path) -> std::path::PathBuf {
    path.components().collect()
}

/// Same folder? Windows ignores case: `C:\X` is `c:\x`.
pub fn same_path(a: &std::path::Path, b: &std::path::Path) -> bool {
    a == b
        || (cfg!(windows)
            && a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase())
}

/// Parent folder of the repository for the top bar: the home folder becomes
/// "~" and a separator ends the string ("~/Projets/").
pub fn short_parent(parent: &str, home: Option<&str>) -> String {
    let sep = std::path::MAIN_SEPARATOR;
    let shortened = match home.map(|h| h.trim_end_matches(['/', '\\'])) {
        Some(h) if !h.is_empty() && parent == h => "~".to_string(),
        Some(h) if !h.is_empty() && parent.starts_with(h) => {
            let rest = &parent[h.len()..];
            if rest.starts_with(['/', '\\']) {
                format!("~{rest}")
            } else {
                parent.to_string()
            }
        }
        _ => parent.to_string(),
    };
    if shortened.is_empty() || shortened.ends_with(['/', '\\']) {
        shortened
    } else {
        format!("{shortened}{sep}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn badge_counts_stop_at_99() {
        assert_eq!(badge_count(1, false), "1");
        assert_eq!(badge_count(99, false), "99");
        assert_eq!(badge_count(100, false), "99+");
        assert_eq!(badge_count(12_345, false), "99+");
        assert_eq!(badge_count(3, true), "!3");
        assert_eq!(badge_count(128, true), "!99+");
    }

    #[test]
    fn native_paths() {
        use std::path::{Path, PathBuf};
        if cfg!(windows) {
            assert_eq!(
                native_path(Path::new("C:/Users/me/repo/")),
                PathBuf::from(r"C:\Users\me\repo")
            );
            assert_eq!(native_path(Path::new("C:/")), PathBuf::from(r"C:\"));
            assert!(same_path(
                Path::new(r"C:\Dev\Repo"),
                Path::new(r"c:\dev\repo")
            ));
        } else {
            assert_eq!(
                native_path(Path::new("/home/me/repo/")),
                PathBuf::from("/home/me/repo")
            );
            assert_eq!(native_path(Path::new("/")), PathBuf::from("/"));
            assert!(!same_path(Path::new("/dev/Repo"), Path::new("/dev/repo")));
        }
    }

    #[test]
    fn ellipsis() {
        assert_eq!(ellipsize("abc", 3), "abc");
        assert_eq!(ellipsize("abcdef", 4), "abc…");
        assert_eq!(ellipsize("éèàù", 2), "é…");
        assert_eq!(ellipsize("abc", 0), "");
        assert_eq!(ellipsize_start("src/a/b.rs", 7), "…a/b.rs");
        assert_eq!(ellipsize_start("b.rs", 7), "b.rs");
    }

    #[test]
    fn parent_folder() {
        let sep = std::path::MAIN_SEPARATOR;
        assert_eq!(
            short_parent("/home/ana/Projets", Some("/home/ana")),
            format!("~/Projets{sep}")
        );
        assert_eq!(
            short_parent("/home/ana", Some("/home/ana/")),
            format!("~{sep}")
        );
        assert_eq!(
            short_parent("/home/anabel/x", Some("/home/ana")),
            format!("/home/anabel/x{sep}")
        );
        assert_eq!(short_parent("/srv/git/", None), "/srv/git/");
        assert_eq!(short_parent("", None), "");
    }

    #[test]
    fn civil_dates() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(20_422), (2025, 11, 30));
        assert_eq!(civil_from_days(-1), (1969, 12, 31));
        assert_eq!(civil_from_days(11_016), (2000, 2, 29));
    }

    #[test]
    fn relative_dates() {
        let now = 1_800_000_000;
        assert_eq!(relative_date_in(now - 10, 0, now, Lang::En), "just now");
        assert_eq!(
            relative_date_in(now - 12 * 60, 0, now, Lang::En),
            "12 min ago"
        );
        assert_eq!(
            relative_date_in(now - 3 * 3600, 0, now, Lang::En),
            "3 h ago"
        );
        assert_eq!(
            relative_date_in(now - 30 * 3600, 0, now, Lang::En),
            "yesterday"
        );
        assert_eq!(
            relative_date_in(now - 3 * 86_400, 0, now, Lang::En),
            "3 d ago"
        );
        assert_eq!(
            relative_date_in(now - 15 * 86_400, 0, now, Lang::En),
            "2 wk ago"
        );
        assert_eq!(
            relative_date_in(now - 40 * 86_400, 0, now, Lang::En),
            "1 mo ago"
        );
        assert_eq!(relative_date_in(0, 0, now, Lang::En), "Jan 1, 1970");

        assert_eq!(relative_date_in(now - 10, 0, now, Lang::Fr), "à l'instant");
        assert_eq!(
            relative_date_in(now - 12 * 60, 0, now, Lang::Fr),
            "il y a 12 min"
        );
        assert_eq!(
            relative_date_in(now - 3 * 3600, 0, now, Lang::Fr),
            "il y a 3 h"
        );
        assert_eq!(relative_date_in(now - 30 * 3600, 0, now, Lang::Fr), "hier");
        assert_eq!(
            relative_date_in(now - 3 * 86_400, 0, now, Lang::Fr),
            "il y a 3 j"
        );
        assert_eq!(
            relative_date_in(now - 15 * 86_400, 0, now, Lang::Fr),
            "il y a 2 sem."
        );
        assert_eq!(
            relative_date_in(now - 40 * 86_400, 0, now, Lang::Fr),
            "il y a 1 mois"
        );
        assert_eq!(relative_date_in(0, 0, now, Lang::Fr), "1 janv. 1970");
    }

    #[test]
    fn datetime_uses_offset() {
        // 2026-11-30 14:02 UTC, +01:00.
        let t = 1_796_047_320;
        assert_eq!(full_datetime_in(t, 60, Lang::En), "Nov 30, 2026, 15:02");
        assert_eq!(full_datetime_in(t, 60, Lang::Fr), "30 nov. 2026, 15:02");
    }

    #[test]
    fn body_is_reflowed() {
        let msg = "title\n\nline one\nline two\n\n- item a\n- item b\n";
        assert_eq!(commit_body(msg), "line one line two\n\n- item a\n- item b");
        assert_eq!(commit_body("only title"), "");
    }

    #[test]
    fn initials_work() {
        assert_eq!(initials("Hugo Bernard"), "HB");
        assert_eq!(initials("léa"), "L");
        assert_eq!(initials(""), "?");
    }

    #[test]
    fn case_insensitive_find() {
        assert_eq!(find_ci("Graph: Route", "route"), Some((7, 12)));
        assert_eq!(find_ci("Éléphant", "élé"), Some((0, 5)));
        assert_eq!(find_ci("abc", "x"), None);
        assert_eq!(find_ci("abc", ""), None);
    }
}
