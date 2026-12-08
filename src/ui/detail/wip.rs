//! Detail panel of the "Uncommitted changes" row (T-015): a read-only
//! summary of the last status read, and the way to the Modifications screen
//! (the only place where files are staged and committed).

use iced::widget::text::{LineHeight, Wrapping};
use iced::widget::{Space, button, column, container, row, scrollable, text};
use iced::{Alignment, Element, Fill, Length, Padding};

use crate::app::{App, CHANGE_DIFF_ID, Loaded, Message};
use crate::changes::Change;
use crate::format;
use crate::i18n;
use crate::repo::HeadState;
use crate::sizes::Divider;
use crate::theme;
use crate::ui::changes::kind_color;
use crate::ui::{current_size, flat_icon_button, panel_divider, primary_button, text_button, tip};

use super::{MAX_FILES, diff_state, file_diff_body, meta_row};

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

    let title = || {
        row![
            text(i18n::tr(
                "Uncommitted changes",
                "Modifications non commitées"
            ))
            .size(18)
            .font(theme::SANS_SEMIBOLD)
            .color(pal.text)
            .width(Fill),
            tip(
                flat_icon_button("✕", theme::CONTROL_M, Some(Message::CloseDetail)),
                i18n::tr("Close (Esc)", "Fermer (Échap)"),
            ),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
    };
    let busy = app.changes.as_ref().is_some_and(|c| c.busy_state);
    let what = situation(app.merge.is_some(), count.conflicts > 0, busy);
    let mut head_block = column![
        title(),
        text(explanation(what))
            .line_height(LineHeight::Relative(1.55))
            .color(pal.text_2),
    ]
    .spacing(8);
    if matches!(data.head, HeadState::Detached { .. }) {
        head_block = head_block.push(
            row![
                text("⚠").size(12).color(pal.tag),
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

    let mono = |name: &'a str| {
        text(name)
            .size(12)
            .line_height(theme::lh(16.0))
            .font(theme::MONO)
            .color(pal.text)
    };
    let muted = |label: &'a str| text(label).size(12).color(pal.text_muted);
    let branch: Element<'a, Message> = match &data.head {
        HeadState::Branch { name, .. } => mono(name).into(),
        HeadState::Detached { .. } => muted(i18n::tr("detached HEAD", "HEAD détachée"))
            .font(theme::SANS)
            .into(),
        HeadState::Unborn { name } => row![
            mono(name),
            muted(i18n::tr("(no commit yet)", "(pas encore de commit)")),
        ]
        .spacing(8)
        .into(),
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
        meta_row(i18n::tr("Branch", "Branche"), branch, 4.0),
        meta_row(
            if n_parents > 1 { "Parents" } else { "Parent" },
            parents.into(),
            4.0
        ),
    ]
    .spacing(4);

    let stash_blocked = app.stash_blocked();
    let stash = text_button(
        "Stash…",
        theme::CONTROL_M,
        stash_blocked
            .is_none()
            .then_some(Message::Stash(crate::app::StashMsg::OpenForm)),
    )
    .style(theme::button_secondary);
    let action = row![
        tip(
            primary_button(
                i18n::tr("Open Changes", "Ouvrir Modifications"),
                theme::CONTROL_M,
                Some(Message::OpenChanges),
            ),
            i18n::tr(
                "Stage and commit (Enter, Ctrl+Shift+G)",
                "Staging et commit (Entrée, Ctrl+Maj+G)",
            ),
        ),
        text(i18n::tr("Enter", "Entrée"))
            .size(12)
            .color(pal.text_muted),
        tip(
            stash,
            stash_blocked.unwrap_or_else(|| {
                i18n::tr(
                    "Save these changes aside to switch tasks (Ctrl+Shift+S)",
                    "Stasher ces modifications pour changer de tâche (Ctrl+Maj+S)",
                )
                .to_string()
            }),
        ),
    ]
    .spacing(12)
    .align_y(Alignment::Center);

    // A file clicked in the panel: the list on top (with the title only, so
    // that the list is what the room goes to), its diff below, as for a
    // commit. Otherwise the summary.
    let selected = preview_file(app);
    let body: Element<'a, Message> = match selected {
        Some((path, staged)) => {
            let top =
                column![title(), files_box(app, count.files, width - 48.0)].spacing(WIP_TOP_GAP);
            let list = scrollable(container(top).padding(Padding::from([WIP_TOP_PAD, 24.0])))
                .id(iced::widget::Id::new(crate::app::WIP_LIST_ID))
                .on_scroll(|v| {
                    Message::ListScrolled(
                        crate::app::ScrollList::Wip,
                        v.absolute_offset().y,
                        v.bounds().height,
                    )
                })
                .direction(theme::vertical_scrollbar())
                .style(theme::scroll_style)
                .height(Length::Shrink);
            column![
                container(list).max_height(current_size(app, Divider::DetailSplit)),
                panel_divider(app, Divider::DetailSplit),
                preview(app, path, staged, width),
            ]
            .into()
        }
        None => {
            let content = column![
                head_block,
                meta,
                action,
                files_box(app, count.files, width - 48.0)
            ]
            .spacing(16);
            scrollable(container(content).padding(Padding::from([20.0, 24.0])))
                .direction(theme::vertical_scrollbar())
                .style(theme::scroll_style)
                .height(Fill)
                .into()
        }
    };
    container(body)
        .width(width)
        .height(Fill)
        .style(theme::detail_panel)
        .into()
}

/// Padding above the title and the gap under it when the list is on top (px).
const WIP_TOP_PAD: f32 = 16.0;
const WIP_TOP_GAP: f32 = 12.0;
/// Height of the title (18 px text) and of the box header above the rows.
const WIP_TITLE_H: f32 = 24.0;
/// A section label (10 px above, 4 below an 11 px text).
const WIP_LABEL_H: f32 = 28.0;

/// The file whose diff shows under the list: the one clicked in the panel
/// (the arrows then move in it); `None` until a click here, whatever the
/// Modifications screen has selected.
pub(crate) fn preview_file(app: &App) -> Option<(&str, bool)> {
    if app.list_focus != crate::app::ListFocus::WipFiles {
        return None;
    }
    let (path, staged) = app.change_sel.as_ref()?;
    wip_files(app)
        .iter()
        .any(|(p, s)| p == path && s == staged)
        .then_some((path.as_str(), *staged))
}

/// Top of the row of `(path, staged)` in the list shown with the preview
/// (the title, the box header, a label per non-empty section).
pub(crate) fn wip_row_y(app: &App, path: &str, staged: bool) -> Option<f32> {
    let c = app.changes.as_ref()?;
    let mut y = WIP_TOP_PAD + WIP_TITLE_H + WIP_TOP_GAP + theme::ITEM_H + 4.0;
    for (list, is_staged) in [(&c.staged, true), (&c.unstaged, false)] {
        if list.is_empty() {
            continue;
        }
        y += WIP_LABEL_H;
        if let Some(pos) = list.iter().position(|x| x.path == path)
            && is_staged == staged
        {
            return Some(y + pos as f32 * theme::ITEM_H);
        }
        y += list.len() as f32 * theme::ITEM_H;
    }
    None
}

/// Files of the panel's list, in its order (staged, then unstaged, the
/// first `MAX_FILES`): what ↑/↓ move through.
pub(crate) fn wip_files(app: &App) -> Vec<(String, bool)> {
    let Some(c) = app.changes.as_ref() else {
        return Vec::new();
    };
    c.staged
        .iter()
        .map(|x| (x.path.clone(), true))
        .chain(c.unstaged.iter().map(|x| (x.path.clone(), false)))
        .take(MAX_FILES)
        .collect()
}

/// Read-only diff of the selected file under the list: its path, where it
/// is (staged or not), a button to work on it in Modifications.
fn preview<'a>(app: &'a App, path: &'a str, staged: bool, width: f32) -> Element<'a, Message> {
    let pal = theme::p();
    // Room for the path: padding, the STAGED tag, the button, gaps.
    let chars = ((width - 2.0 * 16.0 - 72.0 - 190.0) / theme::mono_width(1, 12.0))
        .floor()
        .max(4.0) as usize;
    let shown = format::ellipsize_start(path, chars);
    let (dir, name) = match shown.rsplit_once('/') {
        Some((d, n)) => (format!("{d}/"), n.to_string()),
        None => (String::new(), shown.to_string()),
    };
    let header = container(
        row![
            container(tip(
                row![
                    text(dir)
                        .size(12)
                        .font(theme::MONO)
                        .color(pal.text_muted)
                        .wrapping(Wrapping::None),
                    text(name)
                        .size(12)
                        .font(theme::MONO)
                        .color(pal.text)
                        .wrapping(Wrapping::None),
                ],
                path,
            ))
            .width(Fill)
            .clip(true),
            text(if staged { "STAGED" } else { "UNSTAGED" })
                .size(11)
                .font(theme::SANS_SEMIBOLD)
                .color(pal.text_muted)
                .wrapping(Wrapping::None),
            tip(
                text_button(
                    i18n::tr("Open in Changes", "Ouvrir dans Modifications"),
                    theme::CONTROL_M,
                    Some(Message::OpenChangesAt(path.to_string(), staged)),
                ),
                i18n::tr(
                    "Stage, discard, commit (double-click, Enter)",
                    "Stager, annuler, commiter (double-clic, Entrée)",
                ),
            ),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    )
    .padding(Padding::from([0.0, 16.0]))
    .height(theme::BAR_H)
    .center_y(theme::BAR_H)
    .width(Fill);
    let body = match diff_state(app.change_diff.as_ref()) {
        Ok(fd) => file_diff_body(fd, false, None),
        Err(message) => message,
    };
    column![
        header,
        container(Space::new())
            .width(Fill)
            .height(1)
            .style(theme::divider),
        scrollable(body)
            .id(iced::widget::Id::new(CHANGE_DIFF_ID))
            .direction(theme::vertical_scrollbar())
            .style(theme::scroll_style)
            .width(Fill)
            .height(Fill),
    ]
    .width(Fill)
    .height(Fill)
    .into()
}

/// "N modified files", then the STAGED and UNSTAGED lists of the status
/// (empty ones left out); a click shows a file's diff under the list, a
/// double click opens the Modifications screen on it.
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
                "Double-click: open in Changes",
                "Double-clic\u{a0}: ouvrir dans Modifications"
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
            // Highlighted only once clicked here: that is when the arrows follow.
            let selected = preview_file(app).is_some_and(|(p, s)| p == ch.path && s == is_staged);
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
                    .style(theme::button_item(selected))
                    .on_press(Message::WipFileClicked(ch.path.clone(), is_staged)),
            );
            shown += 1;
        }
    }
    let total = staged.len() + unstaged.len();
    if total > shown {
        let more = total - shown;
        list = list.push(
            container(
                text(crate::ui::more_files(more))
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
