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
use crate::i18n;
use crate::theme;
use crate::ui::{back_bar, flat_icon_button, hline, lang_picker, primary_button, text_button, tip};

/// Width of the content (less in a narrower window).
const CARD_W: f32 = 640.0;
/// A project row: name over its folder.
pub(super) const ROW_H: f32 = 52.0;

pub(super) fn section_title<'a, M: 'a>(label: &'a str) -> Element<'a, M> {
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
            row![
                text(if app.implicit {
                    i18n::tr("Open a project", "Ouvrir un projet")
                } else {
                    i18n::tr("Could not open repository", "Impossible d'ouvrir le dépôt")
                })
                .size(18)
                .font(theme::SANS_SEMIBOLD),
                Space::new().width(Fill),
                lang_picker(app),
            ]
            .align_y(Alignment::Center),
        );
    }
    // Started from a shortcut: "« . » n'est pas un dépôt" would mean nothing.
    let welcome = app.implicit && app.path.as_os_str() == ".";
    // An offer to create the repository replaces the red error: the folder
    // is named once, and it reads as a question, not a failure.
    if let Some(dir) = app
        .init_offer
        .as_ref()
        .filter(|_| app.projects_error.is_some() || failure.is_some())
    {
        col = col.push(init_offer(app, dir));
    } else if let Some(e) = app
        .projects_error
        .as_deref()
        .or(failure.filter(|_| !welcome))
    {
        col = col.push(text(e).size(13).color(theme::p().error_text));
    }

    let add_label = if app.picking {
        i18n::tr("Choosing folder…", "Choix du dossier…")
    } else {
        i18n::tr("Add repository…", "Ajouter un dépôt…")
    };
    // One main action at a time: the offer to create comes first.
    let add: Element<'a, Message> = if app.init_offer.is_some() {
        text_button(
            add_label,
            theme::CONTROL_L,
            (!busy).then_some(Message::PickFolder),
        )
        .into()
    } else {
        primary_button(
            add_label,
            theme::CONTROL_L,
            (!busy).then_some(Message::PickFolder),
        )
        .into()
    };
    col = col.push(
        row![
            section_title(i18n::tr("PROJECTS", "PROJETS")),
            text(app.projects.len().to_string())
                .size(11)
                .font(theme::SANS_SEMIBOLD)
                .color(theme::p().text_muted),
            Space::new().width(Fill),
            tip(
                add,
                i18n::tr(
                    "Choose a Git repository folder: opens it and adds it to the list",
                    "Choisir le dossier d'un dépôt git : il est ouvert et ajouté à la liste",
                )
            ),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    );

    col = col.push(if app.projects.is_empty() {
        container(
            text(i18n::tr(
                "No projects yet. Every opened repository is added here: \
                 click \"Add repository…\", or paste a path below.",
                "Aucun projet pour l'instant. Chaque dépôt ouvert s'ajoute ici : \
                 « Ajouter un dépôt… », ou collez un chemin ci-dessous.",
            ))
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
            section_title(i18n::tr("OR A PATH", "OU UN CHEMIN")),
            row![
                // 13 px text, 20 px line, 8 px padding: 36 px, like the button.
                text_input(
                    i18n::tr(
                        "Repository folder or any subfolder",
                        "Dossier du dépôt ou un de ses sous-dossiers",
                    ),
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
                        i18n::tr("Opening…", "Ouverture…")
                    } else {
                        i18n::tr("Open", "Ouvrir")
                    },
                    theme::CONTROL_L,
                    (typed && !busy).then_some(Message::OpenRepo),
                ),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
            text(if cfg!(windows) {
                i18n::tr(
                    "In File Explorer, Ctrl+Shift+C copies a folder path. \
                     Ctrl+O opens this screen from the graph.",
                    "Dans l'Explorateur, Ctrl+Maj+C copie le chemin d'un dossier. \
                     Ctrl+O ouvre cet écran depuis le graphe.",
                )
            } else {
                i18n::tr(
                    "From a terminal: oxtree PATH. Ctrl+O opens this screen from the graph.",
                    "Dans un terminal : oxtree CHEMIN. Ctrl+O ouvre cet écran depuis le graphe.",
                )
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
        let busy = app.picking || app.opening;
        col = col.push(
            super::worktrees::view(
                &app.worktrees,
                app.home.as_deref(),
                busy,
                &l.repo_name,
                card_w,
            )
            .map(Message::Worktrees),
        );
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
        column![
            back_bar(i18n::tr("Projects", "Projets"), Message::CloseProjects),
            hline(),
            body
        ]
        .into()
    } else {
        body.into()
    }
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
        Some((i18n::tr("open", "ouvert"), theme::p().primary, true))
    } else if missing {
        Some((i18n::tr("missing", "introuvable"), theme::p().del, false))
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
        format!(
            "{} · {}",
            path.display(),
            i18n::tr("folder not found", "dossier introuvable")
        )
    } else if current {
        format!(
            "{} · {}",
            path.display(),
            i18n::tr("open project", "projet ouvert")
        )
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
            i18n::tr(
                "Remove from list (folder is untouched)",
                "Retirer de la liste (le dossier n'est pas touché)",
            ),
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

/// Under the "not a repository" error: create one in that folder (`git
/// init`: a `.git` folder, nothing else), or leave it.
fn init_offer<'a>(app: &'a App, dir: &'a std::path::Path) -> Element<'a, Message> {
    column![
        text(if i18n::is_fr() {
            format!(
                "« {} » n'est pas un dépôt git. Y en créer un ?",
                dir.display()
            )
        } else {
            format!(
                "\"{}\" is not a Git repository. Create one here?",
                dir.display()
            )
        })
        .size(13)
        .color(theme::p().text),
        text(i18n::tr(
            "Only a .git folder is added to it.",
            "Seul un dossier .git y est ajouté.",
        ))
        .size(12)
        .color(theme::p().text_muted),
        row![
            primary_button(
                if app.initing {
                    i18n::tr("Creating…", "Création…")
                } else {
                    i18n::tr("Create a repository here", "Créer un dépôt ici")
                },
                theme::CONTROL_L,
                (!app.initing).then(|| Message::InitRepo(dir.to_path_buf())),
            ),
            text_button(
                i18n::tr("Cancel", "Annuler"),
                theme::CONTROL_L,
                (!app.initing).then_some(Message::DismissInit),
            ),
        ]
        .spacing(8),
    ]
    .spacing(8)
    .into()
}
