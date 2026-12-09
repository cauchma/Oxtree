//! The worktrees section of the "Projets" screen: the list (open, delete
//! with its inline question) and the "New worktree" form. It shows a
//! `Worktrees` and speaks only its `Msg`; `App` maps it.

use iced::widget::text::Wrapping;
use iced::widget::{Space, button, column, container, row, text, text_input};
use iced::{Alignment, Element, Fill, Padding};

use super::projects::{ROW_H, section_title};
use crate::app::worktrees::{Msg, Worktrees};
use crate::format;
use crate::i18n;
use crate::theme;
use crate::ui::icons::{Icon, icon};
use crate::ui::{flat_icon_button, hline, primary_button, text_button, tip};
use crate::worktree::WorktreeInfo;

/// Worktrees of the open repository (issue #4): list, open, delete, create.
/// `busy`: a project is being picked or opened (rows cannot be opened).
/// Clicking a row asks `App` to open it (`Event::OpenProject`).
pub(super) fn view<'a>(
    wt: &'a Worktrees,
    home: Option<&str>,
    busy: bool,
    repo_name: &str,
    card_w: f32,
) -> Element<'a, Msg> {
    let mut col = column![].spacing(16);
    let count = match wt.list() {
        Some(Ok(w)) => w.len().to_string(),
        _ => String::new(),
    };
    col = col.push(
        row![
            section_title_owned(format!(
                "{} {}",
                i18n::tr("WORKTREES OF", "WORKTREES DE"),
                repo_name.to_uppercase()
            )),
            text(count)
                .size(11)
                .font(theme::SANS_SEMIBOLD)
                .color(theme::p().text_muted),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    );
    if let Some((ok, message)) = wt.notice() {
        col = col.push(text(message.to_string()).size(13).color(if ok {
            theme::p().add
        } else {
            theme::p().error_text
        }));
    }
    col = col.push(match wt.list() {
        None => container(
            text(i18n::tr("Loading worktrees…", "Lecture des worktrees…"))
                .size(13)
                .color(theme::p().text_muted),
        )
        .padding(16)
        .width(Fill)
        .style(theme::bordered_box),
        Some(Err(e)) => container(text(e.clone()).size(13).color(theme::p().error_text))
            .padding(16)
            .width(Fill)
            .style(theme::bordered_box),
        Some(Ok(list)) => {
            let mut rows = column![];
            for (i, w) in list.iter().enumerate() {
                if i > 0 {
                    rows = rows.push(hline());
                }
                rows = rows.push(worktree_row(wt, home, busy, w, card_w));
            }
            container(rows)
                .padding(1)
                .width(Fill)
                .style(theme::bordered_box)
        }
    });

    // Creation form.
    let label = |t: &'static str| {
        text(t)
            .size(12)
            .color(theme::p().text_2)
            .width(64)
            .wrapping(Wrapping::None)
    };
    let field = |placeholder: &'static str, value: &'a str, on_input: fn(String) -> Msg| {
        // 13 px text, 20 px line, 8 px padding: 36 px, like the buttons.
        text_input(placeholder, value)
            .on_input(on_input)
            .on_submit(Msg::Create)
            .font(theme::MONO)
            .size(13)
            .line_height(theme::lh(20.0))
            .padding(Padding::from([8.0, 12.0]))
            .style(theme::input(theme::p().link))
            .width(Fill)
    };
    let ready = wt.ready();
    col = col.push(
        column![
            section_title(i18n::tr("NEW WORKTREE", "NOUVEAU WORKTREE")),
            row![
                label(i18n::tr("Branch", "Branche")),
                field(
                    i18n::tr(
                        "existing, or new (created from HEAD)",
                        "existante, ou nouvelle (créée depuis HEAD)",
                    ),
                    wt.branch(),
                    Msg::BranchChanged
                ),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
            row![
                label(i18n::tr("Folder", "Dossier")),
                field(
                    i18n::tr(
                        "folder to create, next to the repository by default",
                        "dossier à créer, à côté du dépôt par défaut",
                    ),
                    wt.path(),
                    Msg::PathChanged
                ),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
            row![
                text(i18n::tr(
                    "A worktree is a second working folder for the same repository, on \
                     another branch: switch tasks without stashing.",
                    "Un worktree est un second dossier de travail du même dépôt, sur une \
                     autre branche : pas de stash pour passer d'une tâche à l'autre.",
                ))
                .size(12)
                .color(theme::p().text_muted)
                .width(Fill),
                primary_button(
                    if wt.is_busy() {
                        i18n::tr("Creating…", "En cours…")
                    } else {
                        i18n::tr("Create worktree", "Créer le worktree")
                    },
                    theme::CONTROL_L,
                    ready.then_some(Msg::Create),
                ),
            ]
            .spacing(12)
            .align_y(Alignment::Center),
        ]
        .spacing(8),
    );
    col.into()
}

fn section_title_owned<'a>(label: String) -> Element<'a, Msg> {
    text(label)
        .size(11)
        .font(theme::SANS_SEMIBOLD)
        .color(theme::p().text_muted)
        .wrapping(Wrapping::None)
        .into()
}

/// Folder over its parent, branch, badges; delete button (linked ones).
/// Click: open it. Deleting asks first, in the row itself.
fn worktree_row<'a>(
    wt: &'a Worktrees,
    home: Option<&str>,
    busy: bool,
    w: &'a WorktreeInfo,
    card_w: f32,
) -> Element<'a, Msg> {
    let path = w.path.display().to_string();
    if let (Some(name), Some(asked)) = (&w.name, wt.confirming())
        && name == asked
    {
        let detached_or_empty =
            w.head.starts_with("detached") || w.head.starts_with("détachée") || w.head.is_empty();
        let prompt = if i18n::is_fr() {
            if detached_or_empty {
                format!(
                    "Supprimer {path} ? Le dossier est effacé (fichiers ignorés compris) ; \
                     les branches restent."
                )
            } else {
                format!(
                    "Supprimer {path} ? Le dossier est effacé (fichiers ignorés compris) ; \
                     la branche {} reste.",
                    w.head
                )
            }
        } else if detached_or_empty {
            format!(
                "Delete {path}? The folder will be removed (including ignored files); \
                 branches are kept."
            )
        } else {
            format!(
                "Delete {path}? The folder will be removed (including ignored files); \
                 branch {} is kept.",
                w.head
            )
        };
        return container(
            row![
                text(prompt).size(13).color(theme::p().text).width(Fill),
                text_button(
                    i18n::tr("Cancel", "Annuler"),
                    theme::CONTROL_M,
                    Some(Msg::CancelRemove)
                ),
                text_button(
                    i18n::tr("Delete", "Supprimer"),
                    theme::CONTROL_M,
                    Some(Msg::Remove(name.clone()))
                )
                .style(theme::button_danger),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .padding(Padding::from([8.0, 12.0]))
        .width(Fill)
        .into();
    }

    let folder = w
        .path
        .file_name()
        .map_or_else(|| path.clone(), |n| n.to_string_lossy().into_owned());
    let parent = w
        .path
        .parent()
        .map(|p| format::short_parent(&p.to_string_lossy(), home))
        .unwrap_or_default();
    let mut badges: Vec<(&str, iced::Color, bool)> = Vec::new();
    if w.current {
        badges.push((i18n::tr("open", "ouvert"), theme::p().primary, true));
    }
    if w.name.is_none() {
        badges.push((i18n::tr("main", "principal"), theme::p().text_muted, false));
    }
    if w.locked {
        badges.push((i18n::tr("locked", "verrouillé"), theme::p().tag, false));
    }
    if w.missing {
        badges.push((i18n::tr("missing", "introuvable"), theme::p().del, false));
    }
    let badges_w: f32 = badges
        .iter()
        .map(|(l, _, _)| theme::mono_width(l.chars().count(), 11.0) + 12.0 + 8.0)
        .sum();
    let text_w = card_w - 2.0 - 2.0 * 12.0 - 4.0 - theme::CONTROL_M - 8.0 - badges_w;
    let fit = |size: f32| (text_w / theme::mono_width(1, size)).floor().max(4.0) as usize;
    let head = if w.missing {
        i18n::tr("folder deleted", "dossier supprimé").to_string()
    } else {
        w.head.clone()
    };
    let mut label = row![
        column![
            text(format::ellipsize(&folder, fit(14.0)).into_owned())
                .size(14)
                .font(theme::SANS_SEMIBOLD)
                .color(if w.missing {
                    theme::p().text_muted
                } else {
                    theme::p().text
                })
                .wrapping(Wrapping::None),
            row![
                icon(Icon::Branch, 12.0),
                text(format::ellipsize(&head, fit(12.0) / 2).into_owned())
                    .size(12)
                    .font(theme::MONO)
                    .color(theme::p().text_2)
                    .wrapping(Wrapping::None),
                text(format::ellipsize_start(&parent, fit(12.0) / 2).into_owned())
                    .size(12)
                    .font(theme::MONO)
                    .color(theme::p().text_muted)
                    .wrapping(Wrapping::None),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        ]
        .spacing(2)
        .width(Fill)
    ]
    .spacing(8)
    .height(Fill)
    .align_y(Alignment::Center);
    for (l, color, filled) in badges {
        label = label.push(
            container(
                text(l)
                    .size(11)
                    .font(if filled {
                        theme::MONO_BOLD
                    } else {
                        theme::MONO
                    })
                    .wrapping(Wrapping::None),
            )
            .padding(Padding::from([1.0, 6.0]))
            .style(theme::label(color, filled)),
        );
    }
    let busy = busy || wt.is_busy();
    let msg = if w.current {
        Some(Msg::BackToGraph)
    } else if w.missing || busy {
        None
    } else {
        Some(Msg::Open(w.path.clone()))
    };
    let open = button(label)
        .width(Fill)
        .height(ROW_H)
        .padding(Padding::from([0.0, 12.0]))
        .style(theme::button_item(false))
        .on_press_maybe(msg);
    let hint = if w.current {
        format!("{path} · {}", i18n::tr("open worktree", "worktree ouvert"))
    } else if w.missing {
        format!(
            "{path} · {}",
            i18n::tr("folder not found", "dossier introuvable")
        )
    } else {
        format!("{path} · {}", i18n::tr("Open", "Ouvrir"))
    };
    // The main working tree and the open one cannot be deleted from here.
    let remove: Element<'a, Msg> = match &w.name {
        Some(name) if !w.current && !w.locked => tip(
            flat_icon_button(
                "✕",
                theme::CONTROL_M,
                (!wt.is_busy()).then(|| {
                    if w.missing {
                        Msg::Remove(name.clone())
                    } else {
                        Msg::AskRemove(name.clone())
                    }
                }),
            ),
            if w.missing {
                i18n::tr(
                    "Forget this worktree (its folder no longer exists)",
                    "Oublier ce worktree (son dossier n'existe plus)",
                )
            } else {
                i18n::tr(
                    "Delete this worktree (asks for confirmation)",
                    "Supprimer ce worktree (demande confirmation)",
                )
            },
        ),
        _ => Space::new().width(theme::CONTROL_M).into(),
    };
    row![tip(open, hint), remove]
        .spacing(4)
        .padding(Padding {
            right: 8.0,
            ..Padding::ZERO
        })
        .align_y(Alignment::Center)
        .into()
}
