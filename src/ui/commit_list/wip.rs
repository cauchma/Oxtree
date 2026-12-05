//! The "Uncommitted changes" row at the top of the commit list (T-015):
//! what the last status read found, without any git read here.

use std::time::Duration;

use iced::widget::text::{Span, Wrapping};
use iced::widget::{Space, button, container, rich_text, row, span, text, tooltip};
use iced::{Alignment, Element, Fill, Padding};

use crate::app::{App, Message};
use crate::changes::ChangeCount;
use crate::format;
use crate::i18n;
use crate::theme::{self, alpha};
use crate::ui::icons::{Icon, icon};

use super::SELECTION_BAR;

/// Inter's average advance, in em: a little over its lowercase letters
/// (digits and capitals are wider, spaces and dots narrower).
const INTER_EM: f32 = 0.52;
/// Icon, gap after it, gap between the title and the counters.
const ICON: f32 = 14.0;
const ICON_GAP: f32 = 8.0;
const TITLE_GAP: f32 = 12.0;
const TITLE_SIZE: f32 = 13.0;
const COUNT_SIZE: f32 = 12.0;

/// How much of the counters fits, widest first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tier {
    /// "2 en conflit · 3 staged · 4 unstaged · 2 untracked"
    Full,
    /// "9 fichiers, dont 2 en conflit"
    Short,
    /// "2 en conflit" (no conflict: "9 fichiers")
    Minimal,
    /// The minimal text cut to that many characters.
    Cut(usize),
}

fn files(n: usize, fr: bool) -> String {
    match (fr, n) {
        (true, 1) => "1 fichier".into(),
        (true, n) => format!("{n} fichiers"),
        (false, 1) => "1 file".into(),
        (false, n) => format!("{n} files"),
    }
}

fn conflicts(n: usize, fr: bool) -> String {
    match (fr, n) {
        (true, n) => format!("{n} en conflit"),
        (false, 1) => "1 conflict".into(),
        (false, n) => format!("{n} conflicts"),
    }
}

/// Counters at `tier`: pieces of text, `true` for the conflicts (in red).
/// Zero counts are left out.
pub(crate) fn counter_parts(c: &ChangeCount, tier: Tier, fr: bool) -> Vec<(String, bool)> {
    match tier {
        Tier::Full => {
            let mut out: Vec<(String, bool)> = Vec::new();
            let mut push = |s: String, conflict: bool| {
                if !out.is_empty() {
                    out.push((" · ".into(), false));
                }
                out.push((s, conflict));
            };
            if c.conflicts > 0 {
                push(conflicts(c.conflicts, fr), true);
            }
            for (n, word) in [
                (c.staged, "staged"),
                (c.unstaged, "unstaged"),
                (c.untracked, "untracked"),
            ] {
                if n > 0 {
                    push(format!("{n} {word}"), false);
                }
            }
            out
        }
        Tier::Short if c.conflicts > 0 => {
            let sep = if fr { ", dont " } else { ", " };
            vec![
                (format!("{}{sep}", files(c.files, fr)), false),
                (conflicts(c.conflicts, fr), true),
            ]
        }
        Tier::Short => vec![(files(c.files, fr), false)],
        Tier::Minimal if c.conflicts > 0 => vec![(conflicts(c.conflicts, fr), true)],
        Tier::Minimal => vec![(files(c.files, fr), false)],
        Tier::Cut(max) => counter_parts(c, Tier::Minimal, fr)
            .into_iter()
            .map(|(s, k)| (format::ellipsize(&s, max).into_owned(), k))
            .collect(),
    }
}

fn sans_w(chars: usize, size: f32) -> f32 {
    chars as f32 * INTER_EM * size
}

fn parts_chars(parts: &[(String, bool)]) -> usize {
    parts.iter().map(|(s, _)| s.chars().count()).sum()
}

/// Widest tier whose text fits in `avail` px (from the graph column to the
/// right padding) after the icon and the whole title.
pub(crate) fn pick_tier(avail: f32, c: &ChangeCount, title: &str, fr: bool) -> Tier {
    let room = avail - ICON - ICON_GAP - sans_w(title.chars().count(), TITLE_SIZE) - TITLE_GAP;
    for tier in [Tier::Full, Tier::Short, Tier::Minimal] {
        if sans_w(parts_chars(&counter_parts(c, tier, fr)), COUNT_SIZE) <= room {
            return tier;
        }
    }
    Tier::Cut((room.max(0.0) / sans_w(1, COUNT_SIZE)).floor() as usize)
}

fn title() -> &'static str {
    i18n::tr("Uncommitted changes", "Modifications non commitées")
}

/// The row: `avail` px of text after the graph column, `opacity` of HEAD's
/// row (or `DIM` during a search: never a result), `lane` colour of HEAD.
pub(super) fn wip_row<'a>(
    app: &'a App,
    graph_w: f32,
    avail: f32,
    opacity: f32,
    lane: usize,
) -> Element<'a, Message> {
    let pal = theme::p();
    let c = app.change_count.unwrap_or_default();
    let selected = app.wip_selected;
    let dimmed = opacity < 1.0;
    let fr = i18n::is_fr();
    let tier = pick_tier(avail, &c, title(), fr);
    let conflict = theme::wip_conflict_color(pal);
    let spans: Vec<Span<'a, (), iced::Font>> = counter_parts(&c, tier, fr)
        .into_iter()
        .map(|(s, k)| {
            span(s).color(match (dimmed, k) {
                (true, _) => pal.dim_text,
                (false, true) => conflict,
                (false, false) => pal.text_muted,
            })
        })
        .collect();
    let icon_color = if dimmed {
        alpha(pal.text_2, theme::DIM)
    } else {
        pal.text_2
    };
    let content = row![
        row![
            icon(Icon::Changes(icon_color), ICON),
            text(title())
                .size(TITLE_SIZE)
                .font(theme::SANS)
                .color(if dimmed { pal.dim_text } else { pal.text })
                .wrapping(Wrapping::None),
        ]
        .spacing(ICON_GAP)
        .align_y(Alignment::Center),
        rich_text(spans)
            .size(COUNT_SIZE)
            .font(theme::SANS)
            .wrapping(Wrapping::None),
    ]
    .spacing(TITLE_GAP)
    .align_y(Alignment::Center);
    // On the right: below, it hid the HEAD label of the next row.
    let tip = tooltip(
        content,
        container(text(tip_text(&c, fr)).size(12))
            .padding(Padding::from([4.0, 8.0]))
            .style(theme::tooltip_box),
        tooltip::Position::Right,
    )
    .gap(8.0)
    .delay(Duration::from_millis(700));

    let r = row![
        Space::new().width(graph_w),
        container(tip).width(Fill).clip(true)
    ]
    .spacing(theme::COL_GAP)
    .align_y(Alignment::Center);
    let bar: Element<'a, Message> = if selected {
        container(Space::new())
            .width(SELECTION_BAR)
            .height(Fill)
            .style(theme::filled(theme::lane_color(lane)))
            .into()
    } else {
        Space::new().width(SELECTION_BAR).into()
    };
    let cell = row![
        bar,
        container(r)
            .padding(Padding {
                top: 0.0,
                right: theme::PAD_X,
                bottom: 0.0,
                left: theme::PAD_X - SELECTION_BAR,
            })
            .height(Fill)
            .width(Fill)
            .align_y(Alignment::Center)
    ]
    .height(theme::ROW_H);
    button(cell)
        .on_press(Message::SelectWip)
        .padding(0)
        .width(Fill)
        .style(theme::button_row(selected))
        .into()
}

/// Tooltip: every counter and the total, then what a click does.
fn tip_text(c: &ChangeCount, fr: bool) -> String {
    let all: String = counter_parts(c, Tier::Full, fr)
        .into_iter()
        .map(|(s, _)| s)
        .collect();
    let how = i18n::tr(
        "Click: summary · double-click or Enter: open Changes (Ctrl+Shift+G)",
        "Clic\u{a0}: résumé · double-clic ou Entrée\u{a0}: ouvrir Modifications (Ctrl+Maj+G)",
    );
    format!("{all} ({})\n{how}", files(c.files, fr))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn counts(conflicts: usize, staged: usize, unstaged: usize, untracked: usize) -> ChangeCount {
        ChangeCount {
            files: conflicts + staged + unstaged + untracked,
            tracked: conflicts + staged + unstaged,
            conflicts,
            staged,
            unstaged,
            untracked,
        }
    }

    fn joined(c: &ChangeCount, tier: Tier, fr: bool) -> String {
        counter_parts(c, tier, fr)
            .into_iter()
            .map(|(s, _)| s)
            .collect()
    }

    #[test]
    fn counters_in_screen_order_without_zeros() {
        let c = counts(2, 3, 4, 2);
        assert_eq!(
            joined(&c, Tier::Full, true),
            "2 en conflit · 3 staged · 4 unstaged · 2 untracked"
        );
        assert_eq!(
            joined(&c, Tier::Full, false),
            "2 conflicts · 3 staged · 4 unstaged · 2 untracked"
        );
        assert_eq!(
            joined(&counts(0, 3, 0, 2), Tier::Full, true),
            "3 staged · 2 untracked"
        );
        // Only the conflicts are red.
        let red: Vec<String> = counter_parts(&c, Tier::Short, true)
            .into_iter()
            .filter(|(_, k)| *k)
            .map(|(s, _)| s)
            .collect();
        assert_eq!(red, ["2 en conflit"]);
        assert_eq!(
            joined(&c, Tier::Short, true),
            "11 fichiers, dont 2 en conflit"
        );
        assert_eq!(joined(&c, Tier::Short, false), "11 files, 2 conflicts");
        assert_eq!(joined(&counts(0, 1, 0, 0), Tier::Short, true), "1 fichier");
        assert_eq!(joined(&c, Tier::Minimal, true), "2 en conflit");
        assert_eq!(
            joined(&counts(0, 5, 4, 0), Tier::Minimal, true),
            "9 fichiers"
        );
    }

    #[test]
    fn tiers_follow_the_width() {
        let title = "Modifications non commitées";
        let c = counts(2, 3, 4, 2);
        // Smallest window (1060 px, sidebar and detail open).
        assert_eq!(pick_tier(292.0, &c, title, true), Tier::Minimal);
        // A 600 px list: 600 − 2 × PAD_X − 80 (graph) − COL_GAP.
        let list = |w: f32| w - 2.0 * theme::PAD_X - theme::COL_GRAPH - theme::COL_GAP;
        assert_eq!(pick_tier(list(600.0), &c, title, true), Tier::Short);
        assert_eq!(pick_tier(list(1000.0), &c, title, true), Tier::Full);
        // Too narrow even for the conflicts: cut, the title kept whole.
        let Tier::Cut(n) = pick_tier(250.0, &c, title, true) else {
            panic!("expected a cut");
        };
        assert!(n < "2 en conflit".len());
        let cut = joined(&c, Tier::Cut(n), true);
        assert!(cut.ends_with('…') || cut.is_empty());
    }

    #[test]
    fn tip_lists_every_counter_and_the_total() {
        let t = tip_text(&counts(0, 3, 4, 2), true);
        assert!(t.starts_with("3 staged · 4 unstaged · 2 untracked (9 fichiers)\n"));
    }
}
