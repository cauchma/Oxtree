//! Detail panel of the "Uncommitted changes" row (T-015): a read-only
//! summary of the last status read, and the way to the Modifications screen
//! (the only place where files are staged and committed).

use iced::widget::text::{LineHeight, Wrapping};
use iced::widget::{Space, button, column, container, row, scrollable, text};
use iced::{Alignment, Element, Fill, Padding};

use crate::app::{App, Loaded, Message};
use crate::changes::Change;
use crate::format;
use crate::i18n;
use crate::repo::HeadState;
use crate::theme;
use crate::ui::changes::kind_color;
use crate::ui::{flat_icon_button, primary_button, tip};

use super::{MAX_FILES, meta_row};

/// What the summary explains, from the state of the working tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Situation {
    Normal,
    MergeConflicts,
    Merge,
    /// A rebase or cherry-pick (git busy, not a merge run by Oxtree).
    Busy,
}

fn situation(merge: bool, conflicts: bool, busy: bool) -> Situation {
    match (merge, conflicts, busy) {
        (true, true, _) => Situation::MergeConflicts,
        (true, false, _) => Situation::Merge,
        (false, _, true) => Situation::Busy,
        (false, _, false) => Situation::Normal,
    }
}

fn explanation(s: Situation) -> &'static str {
    match s {
        Situation::Normal => i18n::tr(
            "Not in the history yet: stage and commit them in the Changes screen.",
            "Pas encore dans l'historique\u{a0}: stagez-les puis commitez-les dans l'écran \
             Modifications.",
        ),
        Situation::MergeConflicts => i18n::tr(
            "Merge in progress: resolve the conflicts, then commit to finish the merge.",
            "Merge en cours\u{a0}: résolvez les conflits, puis commitez pour terminer le merge.",
        ),
        Situation::Merge => i18n::tr(
            "Merge in progress: commit to finish the merge.",
            "Merge en cours\u{a0}: commitez pour terminer le merge.",
        ),
        Situation::Busy => i18n::tr(
            "Rebase or cherry-pick in progress: finish it first, then commit.",
            "Rebase ou cherry-pick en cours\u{a0}: terminez-le d'abord, puis commitez.",
        ),
    }
}

fn parent_link<'a>(short: &'a str, commit: usize) -> Element<'a, Message> {
    tip(
        button(text(short).size(12).font(theme::MONO))
            .padding(0)
            .style(theme::button_link)
            .on_press(Message::SelectCommit(commit)),
        i18n::tr("Go to parent", "Aller au parent"),
    )
}

pub fn wip_panel<'a>(app: &'a App, loaded: &'a Loaded, width: f32) -> Element<'a, Message> {
    let pal = theme::p();
    let count = app.change_count.unwrap_or_default();
    let data = &loaded.data;

    let close = tip(
        flat_icon_button("✕", theme::CONTROL_M, Some(Message::CloseDetail)),
        i18n::tr("Close (Esc)", "Fermer (Échap)"),
    );
    let title = row![
        text(i18n::tr(
            "Uncommitted changes",
            "Modifications non commitées"
        ))
        .size(18)
        .font(theme::SANS_SEMIBOLD)
        .color(pal.text)
        .width(Fill),
        close,
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    let busy = app.changes.as_ref().is_some_and(|c| c.busy_state);
    let what = situation(app.merge.is_some(), count.conflicts > 0, busy);
    let mut head_block = column![
        title,
        text(explanation(what))
            .line_height(LineHeight::Relative(1.55))
            .color(pal.text_2),
    ]
    .spacing(8);
    if matches!(data.head, HeadState::Detached { .. }) {
        head_block = head_block.push(
            row![
                text("⚠").size(13).color(pal.tag),
                text(i18n::tr(
                    "Detached HEAD: a commit here will not be on any branch.",
                    "HEAD détachée\u{a0}: un commit ici ne sera sur aucune branche.",
                ))
                .size(12)
                .color(pal.text_2),
            ]
            .spacing(8)
            .align_y(Alignment::Start),
        );
    }

    let branch = match &data.head {
        HeadState::Branch { name, .. } => name.clone(),
        HeadState::Detached { .. } => i18n::tr("detached HEAD", "HEAD détachée").into(),
        HeadState::Unborn { name } => {
            format!(
                "{name} ({})",
                i18n::tr("no commit yet", "pas encore de commit")
            )
        }
    };
    // Parents of the next commit: HEAD, and MERGE_HEAD during a merge.
    let mut parents = row![].spacing(12).align_y(Alignment::Center);
    let mut n_parents = 0;
    if let Some(h) = data.head.target() {
        parents = parents.push(parent_link(&data.commits[h].short, h));
        n_parents += 1;
    }
    if let Some(m) = &app.merge {
        parents = parents.push(match app.merge_parent {
            Some(i) => parent_link(&data.commits[i].short, i),
            None => text(&m.theirs_short)
                .size(12)
                .font(theme::MONO)
                .color(pal.text_2)
                .into(),
        });
        n_parents += 1;
    }
    if n_parents == 0 {
        parents = parents.push(
            text(i18n::tr("none (initial commit)", "aucun (commit initial)"))
                .size(12)
                .color(pal.text_muted),
        );
    }
    let meta = column![
        meta_row(
            i18n::tr("Branch", "Branche"),
            text(branch)
                .size(12)
                .line_height(theme::lh(16.0))
                .font(theme::MONO)
                .color(pal.text)
                .into(),
            4.0
        ),
        meta_row(
            if n_parents > 1 { "Parents" } else { "Parent" },
            parents.into(),
            4.0
        ),
    ]
    .spacing(4);

    let action = row![
        tip(
            primary_button(
                i18n::tr("Open Changes", "Ouvrir Modifications"),
                theme::CONTROL_M,
                Some(Message::OpenChanges),
            ),
            i18n::tr(
                "Staging and commit (Enter, Ctrl+Shift+G)",
                "Staging et commit (Entrée, Ctrl+Maj+G)",
            ),
        ),
        text(i18n::tr("Enter", "Entrée"))
            .size(12)
            .color(pal.text_muted),
    ]
    .spacing(12)
    .align_y(Alignment::Center);

    let content = column![
        head_block,
        meta,
        action,
        files_box(app, count.files, width - 48.0)
    ]
    .spacing(16);
    container(
        scrollable(container(content).padding(Padding::from([20.0, 24.0])))
            .direction(theme::vertical_scrollbar())
            .style(theme::scroll_style)
            .height(Fill),
    )
    .width(width)
    .height(Fill)
    .style(theme::detail_panel)
    .into()
}

/// "N modified files", then the STAGED and UNSTAGED lists of the status
/// (empty ones left out); a click opens the Modifications screen on a file.
fn files_box<'a>(app: &'a App, files: usize, box_w: f32) -> Element<'a, Message> {
    let pal = theme::p();
    let title = if i18n::is_fr() {
        let plural = if files > 1 { "s" } else { "" };
        format!("{files} fichier{plural} modifié{plural}")
    } else {
        format!("{files} modified file{}", if files == 1 { "" } else { "s" })
    };
    let header = container(
        row![
            text(title)
                .size(12)
                .font(theme::SANS_SEMIBOLD)
                .color(pal.text_muted)
                .width(Fill)
                .wrapping(Wrapping::None),
            text(i18n::tr(
                "Click: open in Changes",
                "Clic\u{a0}: ouvrir dans Modifications"
            ))
            .size(12)
            .color(pal.text_muted)
            .wrapping(Wrapping::None),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    )
    .padding(Padding::from([0.0, 12.0]))
    .height(theme::ITEM_H + 4.0)
    .center_y(theme::ITEM_H + 4.0)
    .width(Fill)
    .style(theme::block_header);

    // Path width: box minus padding, status letter and gap.
    let path_w = box_w - 2.0 * 12.0 - 12.0 - 8.0 - 2.0;
    let path_chars = (path_w / theme::mono_width(1, 12.0)).floor().max(4.0) as usize;
    let mut list = column![header];
    let (staged, unstaged): (&[Change], &[Change]) = match &app.changes {
        Some(c) => (&c.staged, &c.unstaged),
        None => (&[], &[]),
    };
    let mut shown = 0;
    for (label, items, is_staged) in [("STAGED", staged, true), ("UNSTAGED", unstaged, false)] {
        if items.is_empty() || shown >= MAX_FILES {
            continue;
        }
        list = list.push(
            container(
                text(format!("{label} ({})", items.len()))
                    .size(11)
                    .font(theme::SANS_SEMIBOLD)
                    .color(pal.text_muted),
            )
            .padding(Padding {
                top: 10.0,
                right: 12.0,
                bottom: 4.0,
                left: 12.0,
            }),
        );
        for ch in items.iter().take(MAX_FILES - shown) {
            let item = row![
                text(ch.kind.letter())
                    .size(12)
                    .font(theme::MONO)
                    .color(kind_color(ch.kind))
                    .width(12),
                container(
                    text(format::ellipsize_start(&ch.path, path_chars).into_owned())
                        .size(12)
                        .font(theme::MONO)
                        .wrapping(Wrapping::None)
                )
                .width(Fill)
                .clip(true),
            ]
            .spacing(8)
            .height(Fill)
            .align_y(Alignment::Center);
            list = list.push(
                button(item)
                    .height(theme::ITEM_H)
                    .padding(Padding::from([0.0, 12.0]))
                    .width(Fill)
                    .style(theme::button_item(false))
                    .on_press(Message::OpenChangesAt(ch.path.clone(), is_staged)),
            );
            shown += 1;
        }
    }
    let total = staged.len() + unstaged.len();
    if total > shown {
        let more = total - shown;
        list = list.push(
            container(
                text(if i18n::is_fr() {
                    format!("… et {more} autres fichiers")
                } else {
                    format!("… and {more} more files")
                })
                .size(12)
                .color(pal.text_muted),
            )
            .padding(Padding::from([6.0, 12.0])),
        );
    } else {
        list = list.push(Space::new().height(4));
    }
    container(list)
        .width(Fill)
        .clip(true)
        .style(theme::bordered_box)
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explanation_follows_the_state() {
        assert_eq!(situation(false, false, false), Situation::Normal);
        assert_eq!(situation(true, true, true), Situation::MergeConflicts);
        assert_eq!(situation(true, false, true), Situation::Merge);
        assert_eq!(situation(false, false, true), Situation::Busy);
    }
}
