//! Screen "Settings": every preference in one place, applied and saved at
//! once (no "Save" button). Each control sends the message of its in-context
//! twin (status bar, sidebar, diff and conflict screens): one value, one
//! logic.

use iced::widget::text::Wrapping;
use iced::widget::{Space, button, checkbox, column, container, row, scrollable, text};
use iced::{Alignment, Element, Fill, Padding};

use crate::app::{App, ConflictsView, DiffLayout, Message};
use crate::i18n::{self, Lang};
use crate::settings;
use crate::theme;
use crate::ui::{back_bar, hline, text_button, theme_item};

/// Widest the card gets (px); narrower windows get the window.
const CARD_MAX_W: f32 = 640.0;

pub(crate) fn view(app: &App) -> Element<'_, Message> {
    let mut card = column![appearance(app), display(app)].spacing(24);
    // EDITOR / ÉDITEUR (T-012): its section goes here, between DISPLAY and
    // ABOUT, built like the others (`section` + `setting`).
    card = card.push(about());
    if let Some(e) = &app.settings_error {
        card = card.push(
            text(if i18n::is_fr() {
                format!("Réglages non enregistrés\u{a0}: {e} (appliqués pour cette session)")
            } else {
                format!("Settings could not be saved: {e} (applied for this session)")
            })
            .size(12)
            .color(theme::p().del),
        );
    }

    column![
        back_bar(i18n::tr("Settings", "Réglages"), Message::CloseSettings),
        hline(),
        scrollable(
            container(
                container(card)
                    .max_width(CARD_MAX_W)
                    .width(Fill)
                    .padding(24)
                    .style(theme::panel),
            )
            .center_x(Fill)
            .padding(Padding::from([24.0, theme::PAD_X])),
        )
        .direction(theme::vertical_scrollbar())
        .style(theme::scroll_style)
        .height(Fill),
    ]
    .into()
}

/// A titled group of settings: the title as in the sidebar (11 px capitals,
/// semibold, muted), then the rows 12 px apart.
fn section<'a>(
    en: &'static str,
    fr: &'static str,
    rows: Vec<Element<'a, Message>>,
) -> Element<'a, Message> {
    let title = text(i18n::tr(en, fr).to_uppercase())
        .size(11)
        .font(theme::SANS_SEMIBOLD)
        .color(theme::p().text_muted)
        .wrapping(Wrapping::None);
    column![title, column(rows).spacing(12)].spacing(12).into()
}

/// One setting: its label (13 px) and a one-line help (12 px, muted) on the
/// left, its control on the right.
fn setting<'a>(
    label: &'a str,
    help: &'a str,
    control: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    row![
        column![
            text(label).size(13),
            text(help).size(12).color(theme::p().text_muted),
        ]
        .spacing(4)
        .width(Fill),
        control.into(),
    ]
    .spacing(16)
    .align_y(Alignment::Center)
    .into()
}

/// An on / off setting: a checkbox sending `msg`, as its in-context twin.
fn switch<'a>(
    label: &'a str,
    help: &'a str,
    on: bool,
    msg: impl Fn(bool) -> Message + 'a,
) -> Element<'a, Message> {
    setting(
        label,
        help,
        checkbox(on)
            .on_toggle(msg)
            .size(14)
            .style(theme::checkbox_style),
    )
}

/// One button of a segmented control (as "Blocks | Three columns" of the
/// conflict screen).
fn segment<'a>(label: &'a str, active: bool, msg: Message) -> Element<'a, Message> {
    button(container(text(label).size(12)).center_y(Fill))
        .height(theme::CONTROL_M)
        .padding(Padding::from([0.0, 10.0]))
        .style(theme::button_toggle(active))
        .on_press(msg)
        .into()
}

fn appearance(app: &App) -> Element<'_, Message> {
    let lang = row![
        segment("English", app.lang == Lang::En, Message::SetLang(Lang::En)),
        segment("Français", app.lang == Lang::Fr, Message::SetLang(Lang::Fr)),
    ]
    .spacing(4);
    let theme_row = column![
        setting(
            i18n::tr("Theme", "Thème"),
            i18n::tr(
                "Colours of the whole interface, graph included.",
                "Couleurs de toute l'interface, graphe compris.",
            ),
            Space::new(),
        ),
        theme_grid(app),
    ]
    .spacing(8);
    section(
        "Appearance",
        "Apparence",
        vec![
            theme_row.into(),
            setting(
                i18n::tr("Language", "Langue"),
                i18n::tr("Language of the interface.", "Langue de l'interface."),
                lang,
            ),
        ],
    )
}

/// The four theme families in a 2 × 2 grid, each a title and its themes
/// (the items of the status bar menu).
fn theme_grid(app: &App) -> Element<'_, Message> {
    let family = |(en, fr, themes): &(&'static str, &'static str, &'static [theme::ThemeName])| {
        let mut list = column![
            container(
                text(i18n::tr(en, fr))
                    .size(12)
                    .color(theme::p().text_muted)
                    .wrapping(Wrapping::None),
            )
            .padding(Padding::from([4.0, 8.0]))
        ]
        .width(Fill);
        for &t in *themes {
            list = list.push(theme_item(t, t == app.theme_name));
        }
        Element::from(list)
    };
    let mut grid = column![].spacing(12);
    for pair in theme::ThemeName::GROUPS.chunks(2) {
        let mut line = row![].spacing(12);
        for group in pair {
            line = line.push(family(group));
        }
        grid = grid.push(line);
    }
    grid.into()
}

fn display(app: &App) -> Element<'_, Message> {
    let split = app.diff_layout == DiffLayout::Split;
    let columns = app.conflicts_view == ConflictsView::Columns;
    let changes_tree = app.changes_tree;
    section(
        "Display",
        "Affichage",
        vec![
            switch(
                i18n::tr(
                    "Current branch only (Ctrl+H)",
                    "Branche courante seule (Ctrl+H)",
                ),
                i18n::tr(
                    "Graph: hide the branches that don't affect the current one.",
                    "Graphe\u{a0}: masquer les branches qui n'impactent pas la courante.",
                ),
                app.only_current,
                |_| Message::ToggleOnlyCurrent,
            ),
            switch(
                i18n::tr("Branches pane (Ctrl+B)", "Volet des branches (Ctrl+B)"),
                i18n::tr(
                    "Branches, tags and stashes on the left of the graph.",
                    "Branches, tags et stashes à gauche du graphe.",
                ),
                app.sidebar_open,
                |_| Message::ToggleSidebar,
            ),
            switch(
                i18n::tr("On origin only", "Sur origin seulement"),
                i18n::tr(
                    "Branches pane: only the local branches also on the remote.",
                    "Volet des branches\u{a0}: seulement les branches locales aussi sur le remote.",
                ),
                app.only_origin,
                |_| Message::ToggleOnlyOrigin,
            ),
            switch(
                i18n::tr("Files as a tree", "Fichiers en arbre"),
                i18n::tr(
                    "Changes: modified files by folder rather than as a list.",
                    "Modifications\u{a0}: fichiers modifiés par dossier plutôt qu'en liste.",
                ),
                changes_tree,
                Message::SetChangesTree,
            ),
            switch(
                i18n::tr("Side-by-side diff", "Diff côte à côte"),
                i18n::tr(
                    "Full-window diff: old and new versions in two columns.",
                    "Diff plein écran\u{a0}: ancienne et nouvelle version en deux colonnes.",
                ),
                split,
                |on| {
                    Message::SetDiffLayout(if on {
                        DiffLayout::Split
                    } else {
                        DiffLayout::Unified
                    })
                },
            ),
            switch(
                i18n::tr("Conflicts in three columns", "Conflits en trois colonnes"),
                i18n::tr(
                    "Merge conflicts: whole file (ours, result, theirs) rather than one card per conflict.",
                    "Conflits de fusion\u{a0}: fichier entier (ma version, résultat, leur version) plutôt qu'un bloc par conflit.",
                ),
                columns,
                |on| {
                    Message::SetConflictsView(if on {
                        ConflictsView::Columns
                    } else {
                        ConflictsView::Stacked
                    })
                },
            ),
            setting(
                i18n::tr("Panel and column sizes", "Taille des volets et colonnes"),
                i18n::tr(
                    "Set by dragging their dividers (double-click resets one).",
                    "Réglées en glissant leurs séparateurs (double-clic\u{a0}: une seule).",
                ),
                text_button(
                    i18n::tr(
                        "Reset panel and column sizes",
                        "Réinitialiser la taille des volets et colonnes",
                    ),
                    theme::CONTROL_M,
                    Some(Message::ResetSizes),
                ),
            ),
        ],
    )
}

fn about<'a>() -> Element<'a, Message> {
    let file = settings::path();
    let path_text = file.as_ref().map_or_else(
        || {
            i18n::tr(
                "unknown (no configuration folder)",
                "inconnu (pas de dossier de configuration)",
            )
            .to_string()
        },
        |p| p.display().to_string(),
    );
    let path = column![
        text(i18n::tr("Settings file", "Fichier des réglages")).size(13),
        text(path_text)
            .size(12)
            .font(theme::MONO)
            .color(theme::p().text_muted),
    ]
    .spacing(4)
    .width(Fill);
    section(
        "About",
        "À propos",
        vec![
            setting(
                "Version",
                i18n::tr("Version of Oxtree running.", "Version d'Oxtree en cours."),
                text(env!("CARGO_PKG_VERSION"))
                    .size(13)
                    .font(theme::MONO)
                    .wrapping(Wrapping::None),
            ),
            row![
                path,
                text_button(
                    i18n::tr("Open folder", "Ouvrir le dossier"),
                    theme::CONTROL_M,
                    file.is_some().then_some(Message::OpenSettingsFolder),
                ),
            ]
            .spacing(16)
            .align_y(Alignment::Center)
            .into(),
        ],
    )
}
