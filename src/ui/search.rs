//! Screen "Recherche & filtres": search bar with filters.
//!
//! Two rows on one left edge: the search field (36 px controls), then the
//! filters (28 px controls) with the "hide" toggle right after them.

use iced::widget::pick_list::Handle;
use iced::widget::text::Wrapping;
use iced::widget::{button, checkbox, column, container, pick_list, row, text, text_input};
use iced::{Alignment, Element, Fill, Padding};

use crate::app::{App, Message, Period, SEARCH_ID};
use crate::format;
use crate::i18n;
use crate::theme;
use crate::ui::{flat_icon_button, tip};

/// Text input of the filter row: 12 px text, 16 px line, 6 px padding = 28 px.
fn filter_input<'a>(
    placeholder: &'a str,
    value: &'a str,
    on_input: fn(String) -> Message,
) -> text_input::TextInput<'a, Message> {
    text_input(placeholder, value)
        .on_input(on_input)
        .font(theme::MONO)
        .size(12)
        .line_height(theme::lh(16.0))
        .padding(Padding::from([6.0, 10.0]))
        .style(theme::input(theme::p().selected_border))
}

pub fn bar(app: &App) -> Element<'_, Message> {
    let s = &app.search;
    let counter = match (&s.results, s.busy) {
        (_, true) => "…".to_string(),
        (Some(r), _) => format!("{} / {}", s.current.map_or(0, |c| c + 1), r.len()),
        (None, _) => "0 / 0".to_string(),
    };
    let no_result = s.results.as_ref().is_some_and(|r| r.is_empty()) && !s.busy;

    // 14 px text, 20 px line, 8 px padding = 36 px, like the buttons.
    let query = text_input(
        i18n::tr("Message, hash or author…", "Message, hash ou auteur…"),
        &s.query,
    )
    .id(SEARCH_ID)
    .on_input(Message::QueryChanged)
    .on_submit(Message::SearchSubmit)
    .font(theme::MONO)
    .size(14)
    .line_height(theme::lh(20.0))
    .padding(Padding::from([8.0, 12.0]))
    .style(theme::input(if no_result {
        theme::p().del
    } else {
        theme::p().link
    }))
    .width(Fill);
    let nav = |label: &'static str, msg: Message, hint: &'static str| {
        tip(
            button(container(text(label).size(14).font(theme::MONO)).center(Fill))
                .width(theme::CONTROL_L)
                .height(theme::CONTROL_L)
                .padding(0)
                .style(theme::button_secondary)
                .on_press(msg),
            hint,
        )
    };
    let first = row![
        query,
        text(counter)
            .font(theme::MONO)
            .color(if no_result {
                theme::p().del
            } else {
                theme::p().text_2
            })
            .width(64)
            .align_x(Alignment::End),
        row![
            nav(
                "↑",
                Message::PrevResult,
                i18n::tr(
                    "Previous match (Shift+Enter)",
                    "Résultat précédent (Maj+Entrée)"
                )
            ),
            nav(
                "↓",
                Message::NextResult,
                i18n::tr("Next match (Enter)", "Résultat suivant (Entrée)")
            ),
        ]
        .spacing(4),
        // Kept apart from the arrows: closing is not a navigation step.
        container(tip(
            flat_icon_button("✕", theme::CONTROL_L, Some(Message::CloseSearch)),
            i18n::tr("Close search (Esc)", "Fermer la recherche (Échap)"),
        ))
        .padding(Padding {
            left: 8.0,
            ..Padding::ZERO
        }),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    // Narrower filter fields in a narrow window: the row stays on one line.
    let narrow = app.window.width < 1200.0;
    let mut filters = row![
        filter_input(
            i18n::tr("Author", "Auteur"),
            &s.author,
            Message::AuthorChanged
        )
        .width(if narrow { 160 } else { 200 }),
        filter_input(
            i18n::tr("Path (Enter)", "Chemin (Entrée)"),
            &s.path_input,
            Message::PathInputChanged
        )
        .on_submit(Message::ApplyPath)
        .width(if narrow { 180 } else { 220 }),
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    if let Some((p, set)) = &s.path_filter {
        let shown = format::ellipsize_start(p, 20);
        let prefix = i18n::tr("path:", "chemin :");
        let label = match set {
            Some(_) => format!("{prefix} {shown}  ✕"),
            None => format!("{prefix} {shown}  ({})", i18n::tr("computing…", "calcul…")),
        };
        filters = filters.push(tip(
            button(
                text(label)
                    .size(12)
                    .line_height(theme::lh(16.0))
                    .font(theme::MONO)
                    .wrapping(Wrapping::None),
            )
            .height(theme::CONTROL_M)
            .padding(Padding::from([6.0, 10.0]))
            .style(theme::button_chip(true))
            .on_press(Message::ClearPath),
            format!(
                "{} ({p})",
                i18n::tr("Remove path filter", "Retirer le filtre de chemin")
            ),
        ));
    }
    filters = filters
        .push(
            pick_list(
                &Period::ALL[..],
                s.period.or(Some(Period::All)),
                Message::PeriodChanged,
            )
            .text_size(12)
            .text_line_height(theme::lh(16.0))
            .padding(Padding::from([6.0, 10.0]))
            .handle(Handle::Arrow {
                size: Some(10.into()),
            })
            .style(theme::pick_list_style),
        )
        .push(
            container(
                checkbox(s.hide)
                    .label(i18n::tr(
                        "Hide non-matching",
                        "Masquer les non-correspondants",
                    ))
                    .on_toggle(Message::HideToggled)
                    .size(14)
                    .spacing(8)
                    .text_size(12)
                    .text_wrapping(Wrapping::None)
                    .style(theme::checkbox_style),
            )
            .padding(Padding {
                left: 8.0,
                ..Padding::ZERO
            }),
        );

    container(column![first, filters].spacing(8))
        .padding(Padding::from([12.0, theme::PAD_X]))
        .width(Fill)
        .style(theme::panel)
        .into()
}
