//! Screen "Projets": the repositories opened before (saved in the
//! settings, most recent first), the folder dialog and a path field to open
//! another one. Also the screen shown when no repository could be opened
//! (no way back to a graph then).

use std::path::Path;

use iced::widget::text::Wrapping;
use iced::widget::{Space, button, column, container, row, scrollable, text, text_input};
use iced::{Alignment, Element, Fill, Padding};

use crate::app::{App, Message, OPEN_ID};
use crate::format;
use crate::theme;
use crate::ui::icons::{Icon, icon};
use crate::ui::{back_bar, flat_icon_button, hline, primary_button, text_button, tip};
use crate::worktree::WorktreeInfo;

/// Width of the content (less in a narrower window).
const CARD_W: f32 = 640.0;
/// A project row: name over its folder.
const ROW_H: f32 = 52.0;

fn section_title<'a>(label: &'a str) -> Element<'a, Message> {
    text(label)
        .size(11)
        .font(theme::SANS_SEMIBOLD)
        .color(theme::p().text_muted)
        .wrapping(Wrapping::None)
        .into()
}

/// `failure`: the repository could not be opened (this is the whole window).
pub fn view<'a>(app: &'a App, failure: Option<&'a str>) -> Element<'a, Message> {
    let card_w = CARD_W.min(app.window.width - 2.0 * theme::PAD_X);
    let busy = app.picking || app.opening;
    let mut col = column![].spacing(16);

    if failure.is_some() {
        col = col.push(
            text(if app.implicit {
                "Ouvrir un projet"
            } else {
                "Impossible d'ouvrir le dépôt"
            })
            .size(18)
            .font(theme::SANS_SEMIBOLD),
        );
    }
    // Started from a shortcut: "« . » n'est pas un dépôt" would mean nothing.
    let welcome = app.implicit && app.path.as_os_str() == ".";
    if let Some(e) = app
        .projects_error
        .as_deref()
        .or(failure.filter(|_| !welcome))
    {
        col = col.push(text(e).size(13).color(theme::p().error_text));
    }

    let add = primary_button(
        if app.picking {
            "Choix du dossier…"
        } else {
            "Ajouter un dépôt…"
        },
        theme::CONTROL_L,
        (!busy).then_some(Message::PickFolder),
    );
    col = col.push(
        row![
            section_title("PROJETS"),
            text(app.projects.len().to_string())
                .size(11)
                .font(theme::SANS_SEMIBOLD)
                .color(theme::p().text_muted),
            Space::new().width(Fill),
            tip(
                add,
                "Choisir le dossier d'un dépôt git : il est ouvert et ajouté à la liste"
            ),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    );

    col = col.push(if app.projects.is_empty() {
        container(
            text(
                "Aucun projet pour l'instant. Chaque dépôt ouvert s'ajoute ici : \
                 « Ajouter un dépôt… », ou collez un chemin ci-dessous.",
            )
            .size(13)
            .color(theme::p().text_2),
        )
        .padding(16)
        .width(Fill)
        .style(theme::bordered_box)
    } else {
        let current = app.loaded().map(|l| l.data.workdir.as_path());
        let mut list = column![];
        for (i, p) in app.projects.iter().enumerate() {
            if i > 0 {
                list = list.push(hline());
            }
            let is_current = current.is_some_and(|c| format::same_path(c, p));
            list = list.push(project_row(app, p, is_current, card_w));
        }
        container(list)
            .padding(1)
            .width(Fill)
            .style(theme::bordered_box)
    });

    let typed = !app.open_input.trim().is_empty();
    col = col.push(
        column![
            section_title("OU UN CHEMIN"),
            row![
                // 13 px text, 20 px line, 8 px padding: 36 px, like the button.
                text_input(
                    "Dossier du dépôt ou un de ses sous-dossiers",
                    &app.open_input
                )
                .id(OPEN_ID)
                .on_input(Message::OpenInputChanged)
                .on_submit(Message::OpenRepo)
                .font(theme::MONO)
                .size(13)
                .line_height(theme::lh(20.0))
                .padding(Padding::from([8.0, 12.0]))
                .style(theme::input(theme::p().link))
                .width(Fill),
                text_button(
                    if app.opening {
                        "Ouverture…"
                    } else {
                        "Ouvrir"
                    },
                    theme::CONTROL_L,
                    (typed && !busy).then_some(Message::OpenRepo),
                ),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
            text(if cfg!(windows) {
                "Dans l'Explorateur, Ctrl+Maj+C copie le chemin d'un dossier. \
                 Ctrl+O ouvre cet écran depuis le graphe."
            } else {
                "Dans un terminal : oxtree CHEMIN. Ctrl+O ouvre cet écran depuis le graphe."
            })
            .size(12)
            .color(theme::p().text_muted),
        ]
        .spacing(8),
    );

    if failure.is_none()
        && let Some(l) = app.loaded()
    {
        col = col.push(Space::new().height(8));
        col = col.push(worktrees_section(app, &l.repo_name, card_w));
    }

    let body = scrollable(
        container(container(col).width(card_w))
            .center_x(Fill)
            .padding(Padding::from([
                if failure.is_some() { 48.0 } else { 24.0 },
                theme::PAD_X,
            ])),
    )
    .direction(theme::vertical_scrollbar())
    .style(theme::scroll_style)
    .height(Fill);
    if failure.is_none() {
        column![back_bar("Projets", Message::CloseProjects), hline(), body].into()
    } else {
        body.into()
    }
}

/// Worktrees of the open repository (issue #4): list, open, delete, create.
fn worktrees_section<'a>(app: &'a App, repo_name: &str, card_w: f32) -> Element<'a, Message> {
    let mut col = column![].spacing(16);
    let count = match &app.worktrees {
        Some(Ok(w)) => w.len().to_string(),
        _ => String::new(),
    };
    col = col.push(
        row![
            section_title_owned(format!("WORKTREES DE {}", repo_name.to_uppercase())),
            text(count)
                .size(11)
                .font(theme::SANS_SEMIBOLD)
                .color(theme::p().text_muted),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    );
    if let Some((ok, message)) = &app.wt_notice {
        col = col.push(text(message.clone()).size(13).color(if *ok {
            theme::p().add
        } else {
            theme::p().error_text
        }));
    }
    col = col.push(match &app.worktrees {
        None => container(
            text("Lecture des worktrees…")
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
                rows = rows.push(worktree_row(app, w, card_w));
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
    let field = |placeholder: &'static str, value: &'a str, on_input: fn(String) -> Message| {
        // 13 px text, 20 px line, 8 px padding: 36 px, like the buttons.
        text_input(placeholder, value)
            .on_input(on_input)
            .on_submit(Message::CreateWorktree)
            .font(theme::MONO)
            .size(13)
            .line_height(theme::lh(20.0))
            .padding(Padding::from([8.0, 12.0]))
            .style(theme::input(theme::p().link))
            .width(Fill)
    };
    let ready = !app.wt_busy && !app.wt_branch.trim().is_empty() && !app.wt_path.trim().is_empty();
    col = col.push(
        column![
            section_title("NOUVEAU WORKTREE"),
            row![
                label("Branche"),
                field(
                    "existante, ou nouvelle (créée depuis HEAD)",
                    &app.wt_branch,
                    Message::WtBranchChanged
                ),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
            row![
                label("Dossier"),
                field(
                    "dossier à créer, à côté du dépôt par défaut",
                    &app.wt_path,
                    Message::WtPathChanged
                ),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
            row![
                text(
                    "Un worktree est un second dossier de travail du même dépôt, sur une \
                     autre branche : pas de stash pour passer d'une tâche à l'autre."
                )
                .size(12)
                .color(theme::p().text_muted)
                .width(Fill),
                primary_button(
                    if app.wt_busy {
                        "En cours…"
                    } else {
                        "Créer le worktree"
                    },
                    theme::CONTROL_L,
                    ready.then_some(Message::CreateWorktree),
                ),
            ]
            .spacing(12)
            .align_y(Alignment::Center),
        ]
        .spacing(8),
    );
    col.into()
}

fn section_title_owned<'a>(label: String) -> Element<'a, Message> {
    text(label)
        .size(11)
        .font(theme::SANS_SEMIBOLD)
        .color(theme::p().text_muted)
        .wrapping(Wrapping::None)
        .into()
}

/// Folder over its parent, branch, badges; delete button (linked ones).
/// Click: open it. Deleting asks first, in the row itself.
fn worktree_row<'a>(app: &'a App, w: &'a WorktreeInfo, card_w: f32) -> Element<'a, Message> {
    let path = w.path.display().to_string();
    if let (Some(name), Some(asked)) = (&w.name, &app.wt_confirm)
        && name == asked
    {
        return container(
            row![
                text(if w.head.starts_with("détachée") || w.head.is_empty() {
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
                })
                .size(13)
                .color(theme::p().text)
                .width(Fill),
                text_button(
                    "Annuler",
                    theme::CONTROL_M,
                    Some(Message::CancelRemoveWorktree)
                ),
                text_button(
                    "Supprimer",
                    theme::CONTROL_M,
                    Some(Message::RemoveWorktree(name.clone()))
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
        .map(|p| format::short_parent(&p.to_string_lossy(), app.home.as_deref()))
        .unwrap_or_default();
    let mut badges: Vec<(&str, iced::Color, bool)> = Vec::new();
    if w.current {
        badges.push(("ouvert", theme::p().primary, true));
    }
    if w.name.is_none() {
        badges.push(("principal", theme::p().text_muted, false));
    }
    if w.locked {
        badges.push(("verrouillé", theme::p().tag, false));
    }
    if w.missing {
        badges.push(("introuvable", theme::p().del, false));
    }
    let badges_w: f32 = badges
        .iter()
        .map(|(l, _, _)| theme::mono_width(l.chars().count(), 11.0) + 12.0 + 8.0)
        .sum();
    let text_w = card_w - 2.0 - 2.0 * 12.0 - 4.0 - theme::CONTROL_M - 8.0 - badges_w;
    let fit = |size: f32| (text_w / theme::mono_width(1, size)).floor().max(4.0) as usize;
    let head = if w.missing {
        "dossier supprimé".to_string()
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
    let busy = app.picking || app.opening || app.wt_busy;
    let msg = if w.current {
        Some(Message::CloseProjects)
    } else if w.missing || busy {
        None
    } else {
        Some(Message::OpenProject(w.path.clone()))
    };
    let open = button(label)
        .width(Fill)
        .height(ROW_H)
        .padding(Padding::from([0.0, 12.0]))
        .style(theme::button_item(false))
        .on_press_maybe(msg);
    let hint = if w.current {
        format!("{path} · worktree ouvert")
    } else if w.missing {
        format!("{path} · dossier introuvable")
    } else {
        format!("{path} · Ouvrir")
    };
    // The main working tree and the open one cannot be deleted from here.
    let remove: Element<'a, Message> = match &w.name {
        Some(name) if !w.current && !w.locked => tip(
            flat_icon_button(
                "✕",
                theme::CONTROL_M,
                (!app.wt_busy).then(|| {
                    if w.missing {
                        Message::RemoveWorktree(name.clone())
                    } else {
                        Message::AskRemoveWorktree(name.clone())
                    }
                }),
            ),
            if w.missing {
                "Oublier ce worktree (son dossier n'existe plus)"
            } else {
                "Supprimer ce worktree (demande confirmation)"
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

/// Name over the shortened folder; badge "ouvert" or "introuvable";
/// remove button. Click: open the project (the current one: back to it).
fn project_row<'a>(
    app: &'a App,
    path: &'a Path,
    current: bool,
    card_w: f32,
) -> Element<'a, Message> {
    let missing = app.projects_missing.contains(path);
    let busy = app.picking || app.opening;
    let name = path
        .file_name()
        .map_or_else(|| path.to_string_lossy(), |n| n.to_string_lossy())
        .into_owned();
    let parent = path
        .parent()
        .map(|p| format::short_parent(&p.to_string_lossy(), app.home.as_deref()))
        .unwrap_or_default();
    let badge = if current {
        Some(("ouvert", theme::p().primary, true))
    } else if missing {
        Some(("introuvable", theme::p().del, false))
    } else {
        None
    };
    // The card minus its border, the row paddings, the remove button and
    // the badge: room for the texts.
    let text_w = card_w
        - 2.0
        - 2.0 * 12.0
        - 4.0
        - theme::CONTROL_M
        - 8.0
        - badge.map_or(0.0, |(l, _, _)| {
            theme::mono_width(l.chars().count(), 11.0) + 12.0 + 8.0
        });
    let fit = |size: f32| (text_w / theme::mono_width(1, size)).floor().max(4.0) as usize;
    let mut label = row![
        column![
            text(format::ellipsize(&name, fit(14.0)).into_owned())
                .size(14)
                .font(theme::SANS_SEMIBOLD)
                .color(if missing {
                    theme::p().text_muted
                } else {
                    theme::p().text
                })
                .wrapping(Wrapping::None),
            text(format::ellipsize_start(&parent, fit(12.0)).into_owned())
                .size(12)
                .font(theme::MONO)
                .color(theme::p().text_muted)
                .wrapping(Wrapping::None),
        ]
        .spacing(2)
        .width(Fill)
    ]
    .spacing(8)
    .height(Fill)
    .align_y(Alignment::Center);
    if let Some((l, color, filled)) = badge {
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
    let msg = if current {
        Some(Message::CloseProjects)
    } else if missing || busy {
        None
    } else {
        Some(Message::OpenProject(path.to_path_buf()))
    };
    let open = button(label)
        .width(Fill)
        .height(ROW_H)
        .padding(Padding::from([0.0, 12.0]))
        .style(theme::button_item(false))
        .on_press_maybe(msg);
    let hint = if missing {
        format!("{} · dossier introuvable", path.display())
    } else if current {
        format!("{} · projet ouvert", path.display())
    } else {
        path.display().to_string()
    };
    row![
        tip(open, hint),
        tip(
            flat_icon_button(
                "✕",
                theme::CONTROL_M,
                Some(Message::RemoveProject(path.to_path_buf()))
            ),
            "Retirer de la liste (le dossier n'est pas touché)",
        ),
    ]
    .spacing(4)
    .padding(Padding {
        right: 8.0,
        ..Padding::ZERO
    })
    .align_y(Alignment::Center)
    .into()
}
