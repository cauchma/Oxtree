//! Screen "Pull request": title, description and base branch, created with
//! the GitHub CLI for the current branch (which must already be pushed).

use iced::widget::pick_list::Handle;
use iced::widget::text::Wrapping;
use iced::widget::{
    Space, column, container, pick_list, row, scrollable, text, text_editor, text_input,
};
use iced::{Alignment, Element, Fill, Padding};

use crate::app::{App, Message, PR_TITLE_ID};
use crate::format;
use crate::i18n;
use crate::remote::RemoteOp;
use crate::repo::{HeadState, RefKind};
use crate::theme;
use crate::ui::{back_bar, hline, primary_button, text_button};

pub fn view(app: &App) -> Element<'_, Message> {
    let branch = app
        .loaded()
        .map(|l| match &l.data.head {
            HeadState::Branch { name, .. } | HeadState::Unborn { name } => name.clone(),
            HeadState::Detached { .. } => String::new(),
        })
        .unwrap_or_default();
    // (has an upstream, commits not pushed yet) for the current branch.
    let sync = app.loaded().and_then(|l| {
        l.data
            .refs
            .iter()
            .find(|r| r.is_head && r.kind == RefKind::Local)
            .map(|r| (r.upstream.is_some(), r.ahead_behind.map_or(0, |(a, _)| a)))
    });
    let running = app.remote_busy == Some(RemoteOp::PullRequest);
    let base = app.pr_base.trim();

    // Why the button is disabled, if it is.
    let blocked: Option<&str> = if branch.is_empty() {
        Some(i18n::tr(
            "HEAD is detached: switch to a branch first.",
            "HEAD est détachée : placez-vous sur une branche.",
        ))
    } else if app.pr_title.trim().is_empty() {
        Some(i18n::tr("Enter a title.", "Saisissez un titre."))
    } else if base.is_empty() {
        Some(i18n::tr(
            "Select a base branch.",
            "Indiquez la branche de base.",
        ))
    } else if base == branch {
        Some(i18n::tr(
            "The base branch must be different from the current branch.",
            "La branche de base doit être différente de la branche courante.",
        ))
    } else {
        None
    };
    let ready = blocked.is_none() && !running;

    let label = |t: &'static str| text(t).size(12).color(theme::p().text_muted);
    let plain = |placeholder: &'static str, value: &str, on_input: fn(String) -> Message| {
        text_input(placeholder, value)
            .on_input(on_input)
            .size(13)
            .line_height(theme::lh(16.0))
            .padding(Padding::from([6.0, 8.0]))
            .style(theme::input(theme::p().link))
    };
    let mut title = plain(
        i18n::tr("Title", "Titre"),
        &app.pr_title,
        Message::PrTitleChanged,
    )
    .id(PR_TITLE_ID);
    if ready {
        title = title.on_submit(Message::RemoteRun(RemoteOp::PullRequest));
    }

    let mut card = column![
        text(i18n::tr("New pull request", "Nouvelle pull request"))
            .size(18)
            .font(theme::SANS_SEMIBOLD),
        text(if branch.is_empty() {
            "—".to_string()
        } else {
            format!(
                "{} → {}",
                format::ellipsize(&branch, 28),
                format::ellipsize(base, 28)
            )
        })
        .size(13)
        .font(theme::MONO)
        .color(theme::p().text_2)
        .wrapping(Wrapping::None),
    ]
    .spacing(8);
    // Warn before gh fails: the branch must be on the remote.
    match sync {
        Some((false, _)) => {
            card = card.push(
                text(i18n::tr(
                    "This branch is not on the remote yet: click \"Publish\" first.",
                    "Cette branche n'est pas encore sur le remote\u{a0}: cliquez d'abord sur «\u{a0}Publish\u{a0}».",
                ))
                .size(12)
                .color(theme::p().tag),
            );
        }
        Some((true, ahead)) if ahead > 0 => {
            card = card.push(
                text(if i18n::is_fr() {
                    format!(
                        "{ahead} commit(s) ne sont pas encore sur le remote\u{a0}: cliquez d'abord sur «\u{a0}Push\u{a0}»."
                    )
                } else {
                    format!(
                        "{ahead} commit{} not pushed yet: click \"Push\" first.",
                        if ahead == 1 { " is" } else { "s are" }
                    )
                })
                .size(12)
                .color(theme::p().tag),
            );
        }
        _ => {}
    }
    card = card
        .push(label(i18n::tr("Title", "Titre")))
        .push(title)
        .push(label(i18n::tr(
            "Description (optional)",
            "Description (optionnelle)",
        )))
        .push(
            text_editor(&app.pr_body)
                .placeholder("Description")
                .on_action(Message::PrBodyAction)
                .size(13)
                .line_height(theme::lh(18.0))
                .height(3.0 * 18.0 + 12.0)
                .padding(Padding::from([6.0, 8.0]))
                .style(theme::editor_style),
        )
        .push(label(i18n::tr("Base branch", "Branche de base")))
        .push(base_field(app, &branch))
        .push(
            text(i18n::tr(
                "Uses the GitHub CLI: install it and run `gh auth login` (once).",
                "Utilise le CLI GitHub : installez-le puis `gh auth login` (une seule fois).",
            ))
            .size(12)
            .color(theme::p().text_muted),
        );

    let create = primary_button(
        if running {
            i18n::tr("Creating…", "Création…")
        } else {
            i18n::tr("Create pull request", "Créer la pull request")
        },
        theme::CONTROL_L,
        ready.then_some(Message::RemoteRun(RemoteOp::PullRequest)),
    );
    let cancel = text_button(
        i18n::tr("Cancel", "Annuler"),
        theme::CONTROL_L,
        (!running).then_some(Message::ClosePr),
    );
    let reason: Element<'_, Message> = match blocked {
        Some(r) => text(r)
            .size(12)
            .color(theme::p().text_muted)
            .width(Fill)
            .into(),
        None => Space::new().width(Fill).into(),
    };
    card = card.push(Space::new().height(4)).push(
        row![reason, cancel, create]
            .spacing(8)
            .align_y(Alignment::Center),
    );

    column![
        back_bar("Pull request", Message::ClosePr),
        hline(),
        // Scrolls when the window is too short; centred horizontally only.
        scrollable(
            container(container(card).width(520).padding(24).style(theme::panel))
                .center_x(Fill)
                .padding(Padding::from([24.0, theme::PAD_X])),
        )
        .direction(theme::vertical_scrollbar())
        .style(theme::scroll_style)
        .height(Fill),
    ]
    .into()
}

/// Base branch: a list of the branches known on the remote (main / master
/// first), or a plain field when there is none.
fn base_field<'a>(app: &'a App, branch: &str) -> Element<'a, Message> {
    let mut options: Vec<String> = app
        .loaded()
        .map(|l| {
            l.data
                .refs
                .iter()
                .filter(|r| r.kind == RefKind::Remote)
                .filter_map(|r| r.name.split_once('/').map(|(_, n)| n.to_string()))
                .filter(|n| n != "HEAD" && n != branch)
                .collect()
        })
        .unwrap_or_default();
    options.sort();
    options.dedup();
    options.sort_by_key(|n| !matches!(n.as_str(), "main" | "master"));
    if options.is_empty() {
        return text_input("main", &app.pr_base)
            .on_input(Message::PrBaseChanged)
            .size(13)
            .line_height(theme::lh(16.0))
            .padding(Padding::from([6.0, 8.0]))
            .style(theme::input(theme::p().link))
            .into();
    }
    let selected = options.iter().find(|n| **n == app.pr_base.trim()).cloned();
    pick_list(options, selected, Message::PrBaseChanged)
        .placeholder(i18n::tr("Choose a branch", "Choisir une branche"))
        .text_size(13)
        .text_line_height(theme::lh(16.0))
        .padding(Padding::from([6.0, 8.0]))
        .handle(Handle::Arrow {
            size: Some(10.into()),
        })
        .style(theme::pick_list_style)
        .width(Fill)
        .into()
}
