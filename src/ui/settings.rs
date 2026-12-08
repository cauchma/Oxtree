//! Screen "Settings": every preference in one place, applied and saved at
//! once (no "Save" button). Each control sends the message of its in-context
//! twin (status bar, sidebar, diff and conflict screens): one value, one
//! logic. It opens over the current screen and goes back to it.

use iced::alignment::Horizontal;
use iced::widget::pick_list::Handle;
use iced::widget::text::Wrapping;
use iced::widget::{
    button, checkbox, column, container, pick_list, row, scrollable, text, text_input,
};
use iced::{Alignment, Element, Fill, Padding};

use crate::app::{App, ConflictsView, DiffLayout, EditorMsg, LoadState, Message};
use crate::commit_rules::{Level, Loaded};
use crate::editor::{Choice, Known};
use crate::i18n::{self, Lang};
use crate::settings;
use crate::sizes::Sizes;
use crate::theme;
use crate::ui::icons::{Icon, icon};
use crate::ui::{
    Segment, back_bar_to, back_button_hint, hline, segmented, text_button, theme_item, tip,
};

/// Widest the card gets (px); narrower windows get the window.
pub(super) const CARD_MAX_W: f32 = 720.0;
/// Inset of every row and section title: the clickable rows (buttons whose
/// hover fills it) and the plain rows share the same edges.
pub(super) const ROW_PAD: Padding = Padding {
    top: 12.0,
    right: 8.0,
    bottom: 12.0,
    left: 8.0,
};
/// Control column, right-aligned: every control ends on the same edge and
/// every caption wraps at the same width.
pub(super) const CONTROL_W: f32 = 260.0;

pub(crate) fn view(app: &App) -> Element<'_, Message> {
    let mut card = column![appearance(app), display(app)].spacing(32);
    if let Some(p) = project(app) {
        card = card.push(p);
    }
    card = card.push(editor(app));
    card = card.push(about());

    let mut screen = column![
        back_bar_to(i18n::tr("Settings", "Réglages"), back(app)),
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
    ];
    // Fixed at the bottom, out of the scrolling: always in sight.
    if let Some(e) = &app.settings_error {
        screen = screen.push(hline()).push(save_error(e));
    }
    screen.into()
}

/// Way back, named after the screen Settings was opened from.
fn back(app: &App) -> Element<'_, Message> {
    let (label, hint) = if !matches!(app.state, LoadState::Ready(_)) {
        (
            i18n::tr("Back", "Retour"),
            i18n::tr("Close settings (Esc)", "Fermer les réglages (Échap)"),
        )
    } else if app.conflicts_open && app.merge.is_some() {
        (
            i18n::tr("Conflicts", "Conflits"),
            i18n::tr("Back to conflicts (Esc)", "Revenir aux conflits (Échap)"),
        )
    } else if app.projects_open {
        (
            i18n::tr("Projects", "Projets"),
            i18n::tr("Back to projects (Esc)", "Revenir aux projets (Échap)"),
        )
    } else if app.pr_open {
        (
            "Pull request",
            i18n::tr(
                "Back to pull request (Esc)",
                "Revenir à la pull request (Échap)",
            ),
        )
    } else if app.changes_open {
        (
            i18n::tr("Changes", "Modifications"),
            i18n::tr("Back to changes (Esc)", "Revenir aux modifications (Échap)"),
        )
    } else {
        (
            i18n::tr("Graph", "Graphe"),
            i18n::tr("Back to graph (Esc)", "Revenir au graphe (Échap)"),
        )
    };
    back_button_hint(label, hint, Message::CloseSettings)
}

/// The last save failed: what was set stays for this session.
fn save_error(e: &str) -> Element<'_, Message> {
    let msg = if i18n::is_fr() {
        format!("⚠ Réglages non enregistrés\u{a0}: {e} (appliqués pour cette session)")
    } else {
        format!("⚠ Settings could not be saved: {e} (applied for this session)")
    };
    container(text(msg).size(13).color(theme::p().error_text))
        .padding(Padding::from([8.0, theme::PAD_X]))
        .width(Fill)
        .style(|_: &iced::Theme| container::Style {
            background: Some(theme::p().del_gutter.into()),
            ..container::Style::default()
        })
        .into()
}

/// A titled group of settings: the title as in the sidebar (11 px capitals,
/// semibold, muted) on the rows' left edge, then the rows, a hairline
/// between two.
pub(super) fn section<'a>(
    en: &'static str,
    fr: &'static str,
    rows: Vec<Element<'a, Message>>,
) -> Element<'a, Message> {
    titled_section(i18n::tr(en, fr).to_string(), rows)
}

/// `section` with a title built at run time (the project's name).
pub(super) fn titled_section<'a>(
    title: String,
    rows: Vec<Element<'a, Message>>,
) -> Element<'a, Message> {
    let title = container(
        text(title.to_uppercase())
            .size(11)
            .font(theme::SANS_SEMIBOLD)
            .color(theme::p().text_muted)
            .wrapping(Wrapping::None),
    )
    .padding(Padding::from([0.0, ROW_PAD.left]));
    let mut list = column![];
    for (i, r) in rows.into_iter().enumerate() {
        if i > 0 {
            list = list.push(hline());
        }
        list = list.push(r);
    }
    column![title, list].spacing(8).into()
}

/// The control of a row, in the right-aligned control column.
pub(super) fn control<'a>(c: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    container(c)
        .width(CONTROL_W)
        .align_x(Horizontal::Right)
        .into()
}

/// Label (13 px), an optional shortcut after it (mono 11 px, muted) and a
/// one-line help (12 px, muted) under it, when there is one.
fn caption<'a>(label: &'a str, shortcut: Option<&'a str>, help: &'a str) -> Element<'a, Message> {
    let mut title = row![text(label).size(13)]
        .spacing(8)
        .align_y(Alignment::Center);
    if let Some(keys) = shortcut {
        title = title.push(
            text(keys)
                .size(11)
                .font(theme::MONO)
                .color(theme::p().text_muted)
                .wrapping(Wrapping::None),
        );
    }
    let mut col = column![title].spacing(4).width(Fill);
    if !help.is_empty() {
        col = col.push(text(help).size(12).color(theme::p().text_muted));
    }
    col.into()
}

/// One setting: its caption on the left, its control on the right.
fn setting<'a>(
    label: &'a str,
    help: &'a str,
    control: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    container(
        row![caption(label, None, help), self::control(control)]
            .spacing(24)
            .align_y(Alignment::Center),
    )
    .width(Fill)
    .padding(ROW_PAD)
    .into()
}

/// An on / off setting: the whole row is clickable, the box on the right;
/// both send `msg`, as its in-context twin.
pub(super) fn switch<'a>(
    label: &'a str,
    shortcut: Option<&'a str>,
    help: &'a str,
    on: bool,
    msg: Message,
) -> Element<'a, Message> {
    let toggled = msg.clone();
    button(
        row![
            caption(label, shortcut, help),
            control(
                checkbox(on)
                    .on_toggle(move |_| toggled.clone())
                    .size(14)
                    .style(theme::checkbox_style),
            ),
        ]
        .spacing(24)
        .align_y(Alignment::Center),
    )
    .width(Fill)
    .padding(ROW_PAD)
    .style(theme::button_item(false))
    .on_press(msg)
    .into()
}

/// A setting of the row above (same group): its caption indented by 24,
/// close under it; the hover fill keeps the rows' full width.
fn child_switch<'a>(label: &'a str, help: &'a str, on: bool, msg: Message) -> Element<'a, Message> {
    let toggled = msg.clone();
    button(
        row![
            container(caption(label, None, help)).padding(Padding {
                left: 24.0,
                ..Padding::ZERO
            }),
            control(
                checkbox(on)
                    .on_toggle(move |_| toggled.clone())
                    .size(14)
                    .style(theme::checkbox_style),
            ),
        ]
        .spacing(24)
        .align_y(Alignment::Center),
    )
    .width(Fill)
    .padding(Padding {
        top: 4.0,
        ..ROW_PAD
    })
    .style(theme::button_item(false))
    .on_press(msg)
    .into()
}

/// One button of a segmented control (as "Blocks | Three columns" of the
/// conflict screen).
/// Control of a few exclusive choices: `(label, active, message)` for
/// each, as one segmented control.
pub(super) fn segments<'a>(
    choices: impl IntoIterator<Item = (&'a str, bool, Message)>,
) -> Element<'a, Message> {
    let choices = choices
        .into_iter()
        .map(|(label, active, on_press)| Segment {
            icon: None,
            label,
            tip: None,
            active,
            on_press,
        })
        .collect();
    segmented(choices, theme::CONTROL_M)
}

fn appearance(app: &App) -> Element<'_, Message> {
    let theme_row = container(
        column![
            caption(
                i18n::tr("Theme", "Thème"),
                Some("↑ ↓"),
                i18n::tr(
                    "Colours of the whole interface, graph included.",
                    "Couleurs de toute l'interface, graphe compris.",
                ),
            ),
            theme_grid(app),
        ]
        .spacing(12),
    )
    .width(Fill)
    .padding(ROW_PAD);
    section(
        "Appearance",
        "Apparence",
        vec![
            theme_row.into(),
            setting(
                i18n::tr("Language", "Langue"),
                i18n::tr("Language of the interface.", "Langue de l'interface."),
                segments([
                    ("English", app.lang == Lang::En, Message::SetLang(Lang::En)),
                    ("Français", app.lang == Lang::Fr, Message::SetLang(Lang::Fr)),
                ]),
            ),
        ],
    )
}

/// The themes family by family, in two balanced columns read down the
/// first then down the second (the order of ↑/↓, `ThemeName::menu_order`,
/// as the status bar menu). A family cut between the columns shows its
/// title again at the top of the second.
fn theme_grid(app: &App) -> Element<'_, Message> {
    let order = theme::ThemeName::menu_order();
    let (first, second) = order.split_at(order.len().div_ceil(2));
    row![theme_column(app, first), theme_column(app, second)]
        .spacing(16)
        .into()
}

/// A column of the theme grid: each family title above the themes it starts.
fn theme_column<'a>(app: &App, themes: &[theme::ThemeName]) -> Element<'a, Message> {
    let mut list = column![].width(Fill);
    let mut last = None;
    for &t in themes {
        let family = theme::ThemeName::GROUPS
            .iter()
            .position(|(_, _, g)| g.contains(&t));
        if family != last
            && let Some((en, fr, _)) = family.and_then(|f| theme::ThemeName::GROUPS.get(f))
        {
            list = list.push(
                container(
                    text(i18n::tr(en, fr))
                        .size(12)
                        .color(theme::p().text_2)
                        .wrapping(Wrapping::None),
                )
                .padding(Padding::from([4.0, 8.0])),
            );
        }
        list = list.push(theme_item(t, t == app.theme_name));
        last = family;
    }
    list.into()
}

fn display(app: &App) -> Element<'_, Message> {
    let split = app.diff_layout == DiffLayout::Split;
    let columns = app.conflicts_view == ConflictsView::Columns;
    let tree = app.changes_tree;
    let default_sizes = app.sizes == Sizes::default();
    let reset = text_button(
        i18n::tr("Reset", "Réinitialiser"),
        theme::CONTROL_M,
        (!default_sizes).then_some(Message::ResetSizes),
    );
    let reset: Element<'_, Message> = if default_sizes {
        tip(reset, i18n::tr("Default sizes", "Tailles par défaut"))
    } else {
        reset.into()
    };
    section(
        "Display",
        "Affichage",
        vec![
            switch(
                i18n::tr("Current branch only", "Branche courante seule"),
                Some("Ctrl+H"),
                i18n::tr(
                    "Graph: hide the branches that don't affect the current one.",
                    "Graphe\u{a0}: masquer les branches qui n'impactent pas la courante.",
                ),
                app.only_current,
                Message::ToggleOnlyCurrent,
            ),
            switch(
                i18n::tr("Branches pane", "Volet des branches"),
                Some("Ctrl+B"),
                i18n::tr(
                    "Branches, tags and stashes on the left of the graph.",
                    "Branches, tags et stashes à gauche du graphe.",
                ),
                app.sidebar_open,
                Message::ToggleSidebar,
            ),
            // The console and its own setting: one group (no hairline
            // between), the child indented right under it.
            column![
                switch(
                    i18n::tr(
                        "Git console open at launch",
                        "Console Git ouverte au lancement"
                    ),
                    Some(i18n::tr("Ctrl+`", "Ctrl+²")),
                    i18n::tr(
                        "Otherwise closed: Ctrl+` or the git button of the status bar opens it.",
                        "Sinon fermée\u{a0}: Ctrl+² ou le bouton git de la barre d'état l'ouvre.",
                    ),
                    app.console.at_launch,
                    Message::ToggleConsoleAtLaunch,
                ),
                child_switch(
                    i18n::tr("Suggestions while typing", "Suggestions pendant la frappe"),
                    i18n::tr(
                        "The list follows what you type. Off: only with Tab.",
                        "La liste suit la frappe. Désactivées\u{a0}: seulement avec Tab.",
                    ),
                    !app.console.quiet,
                    Message::ToggleConsoleSuggest,
                ),
            ]
            .into(),
            switch(
                i18n::tr("On origin only", "Sur origin seulement"),
                None,
                i18n::tr(
                    "Branches pane: only the local branches also on the remote.",
                    "Volet des branches\u{a0}: seulement les branches locales aussi sur le remote.",
                ),
                app.only_origin,
                Message::ToggleOnlyOrigin,
            ),
            setting(
                i18n::tr("Changed files", "Fichiers modifiés"),
                i18n::tr(
                    "Changes: full paths, or files grouped by folder.",
                    "Modifications\u{a0}: chemins complets, ou fichiers rangés par dossier.",
                ),
                segments([
                    (
                        i18n::tr("List", "Liste"),
                        !tree,
                        Message::SetChangesTree(false),
                    ),
                    (
                        i18n::tr("Tree", "Arbre"),
                        tree,
                        Message::SetChangesTree(true),
                    ),
                ]),
            ),
            setting(
                "Diff",
                i18n::tr(
                    "Full-window diff: lines stacked, or old and new side by side.",
                    "Diff plein écran\u{a0}: lignes l'une sous l'autre, ou ancien et nouveau côte à côte.",
                ),
                segments([
                    (
                        i18n::tr("Unified", "Unifié"),
                        !split,
                        Message::SetDiffLayout(DiffLayout::Unified),
                    ),
                    (
                        i18n::tr("Side by side", "Côte à côte"),
                        split,
                        Message::SetDiffLayout(DiffLayout::Split),
                    ),
                ]),
            ),
            setting(
                i18n::tr("Merge conflicts", "Conflits de merge"),
                i18n::tr(
                    "One card per conflict, or the whole file (ours, result, theirs).",
                    "Un bloc par conflit, ou le fichier entier (ma version, résultat, leur version).",
                ),
                segments([
                    (
                        i18n::tr("Blocks", "Blocs"),
                        !columns,
                        Message::SetConflictsView(ConflictsView::Stacked),
                    ),
                    (
                        i18n::tr("Three columns", "Trois colonnes"),
                        columns,
                        Message::SetConflictsView(ConflictsView::Columns),
                    ),
                ]),
            ),
            setting(
                i18n::tr("Panel and column sizes", "Taille des volets et colonnes"),
                i18n::tr(
                    "Double-click a divider to reset just that one.",
                    "Double-cliquer sur un séparateur rétablit sa taille par défaut.",
                ),
                reset,
            ),
        ],
    )
}

/// PROJECT / PROJET: the commit message rules of the open project (T-017):
/// what applies, and the way to the rules editor (also for a project
/// without rules, to add some).
fn project(app: &App) -> Option<Element<'_, Message>> {
    if !matches!(app.state, LoadState::Ready(_)) {
        return None;
    }
    // The labels of the editor's choices.
    let level_name = |l: Level| match l {
        Level::Error => i18n::tr("Block", "Bloquer"),
        Level::Warning => i18n::tr("Warn", "Avertir"),
        Level::Off => i18n::tr("Turn off", "Désactiver"),
    };
    let (help, help_color, action) = match &app.changes.as_ref()?.rules {
        Loaded::Absent => (
            i18n::tr("No rules for this project.", "Aucune règle pour ce projet.").to_string(),
            theme::p().text_muted,
            i18n::tr("Add", "Ajouter"),
        ),
        Loaded::Rules(r) => {
            let mut help = if i18n::is_fr() {
                format!("Équipe\u{a0}: {}", level_name(r.enforcement))
            } else {
                format!("Team: {}", level_name(r.enforcement))
            };
            if let Some(l) = app.local_enforcement().filter(|l| *l != r.enforcement) {
                help = if i18n::is_fr() {
                    format!("{help} · Cet ordinateur\u{a0}: {}", level_name(l))
                } else {
                    format!("{help} · This computer: {}", level_name(l))
                };
            }
            (help, theme::p().text_muted, i18n::tr("Edit", "Modifier"))
        }
        Loaded::Invalid(e) => (
            format!(
                "{e}. {}",
                i18n::tr(
                    "Rules are off until it is fixed.",
                    "Règles désactivées en attendant."
                )
            ),
            theme::p().error_text,
            i18n::tr("Fix", "Corriger"),
        ),
    };
    let name = app
        .path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let title = format!("{} · {name}", i18n::tr("Project", "Projet"));
    let row = container(
        row![
            column![
                text(i18n::tr(
                    "Commit message rules",
                    "Règles des messages de commit"
                ))
                .size(13),
                text(help).size(12).color(help_color),
            ]
            .spacing(4)
            .width(Fill),
            control(text_button(
                action,
                theme::CONTROL_M,
                Some(Message::OpenRules(true)),
            )),
        ]
        .spacing(24)
        .align_y(Alignment::Center),
    )
    .width(Fill)
    .padding(ROW_PAD);
    Some(titled_section(title, vec![row.into()]))
}

/// An entry of the "Open files with" menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Pick(Choice);

impl std::fmt::Display for Pick {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self.0 {
            Choice::Auto => i18n::tr("Automatic", "Automatique"),
            Choice::System => i18n::tr("System default app", "Application par défaut"),
            Choice::Custom => i18n::tr("Custom command…", "Commande personnalisée…"),
            Choice::Editor(k) => k.name(),
        })
    }
}

/// Section "Editor": the editor files open with, what it resolves to on
/// this computer (detected in the background when Settings opened), and
/// the custom command.
fn editor(app: &App) -> Element<'_, Message> {
    let ed = &app.editor;
    let detected = ed.detected.as_deref();
    // Automatic, the editors found (and the chosen one, even if not found),
    // the system's application, the custom command.
    let mut editors: Vec<Known> = detected
        .unwrap_or_default()
        .iter()
        .map(|d| d.editor)
        .collect();
    if let Choice::Editor(k) = ed.choice
        && !editors.contains(&k)
    {
        editors.push(k);
    }
    let mut options = vec![Pick(Choice::Auto)];
    options.extend(editors.into_iter().map(|k| Pick(Choice::Editor(k))));
    options.extend([Pick(Choice::System), Pick(Choice::Custom)]);

    let muted = theme::p().text_muted;
    let error = theme::p().error_text;
    // The path of a found editor in mono, as the settings file's.
    let mut mono = false;
    let (status, color) = match ed.choice {
        Choice::Custom if ed.command.trim().is_empty() => (
            format!(
                "⚠ {}",
                i18n::tr(
                    "No command: files won't open",
                    "Aucune commande\u{a0}: les fichiers ne s'ouvriront pas",
                )
            ),
            error,
        ),
        Choice::Auto | Choice::Editor(_) if detected.is_none() => ("…".to_string(), muted),
        Choice::Auto => (
            match ed.auto.as_deref() {
                Some(p) if i18n::is_fr() => format!("→ {p} (éditeur de Git)"),
                Some(p) => format!("→ {p} (Git editor)"),
                None => format!(
                    "→ {}",
                    i18n::tr(
                        "system default application",
                        "application par défaut du système",
                    )
                ),
            },
            muted,
        ),
        Choice::System => (
            i18n::tr(
                "Each file opens with the application the system gives its type.",
                "Chaque fichier s'ouvre avec l'application que le système associe à son type.",
            )
            .to_string(),
            muted,
        ),
        Choice::Custom => (
            i18n::tr(
                "{file} and {line} are replaced; without {file}, the file is added at the end. Started without a shell.",
                "{file} et {line} sont remplacés\u{a0}; sans {file}, le fichier est ajouté à la fin. Lancée sans shell.",
            )
            .to_string(),
            muted,
        ),
        Choice::Editor(k) => match detected
            .unwrap_or_default()
            .iter()
            .find(|d| d.editor == k)
        {
            Some(d) => {
                mono = true;
                (format!("✓ {}", d.path.display()), muted)
            }
            None => (
                format!(
                    "⚠ {}",
                    i18n::tr(
                        "not found: install it or pick another",
                        "introuvable\u{a0}: installez-le ou choisissez-en un autre",
                    )
                ),
                error,
            ),
        },
    };
    let menu = pick_list(options, Some(Pick(ed.choice)), |p: Pick| {
        Message::Editor(EditorMsg::Choose(p.0))
    })
    .text_size(13)
    .text_line_height(theme::lh(16.0))
    .padding(Padding::from([6.0, 10.0]))
    .handle(Handle::Arrow {
        size: Some(10.into()),
    })
    .style(theme::pick_list_style)
    .width(Fill);
    let mut status = text(status)
        .size(12)
        .color(color)
        .wrapping(Wrapping::WordOrGlyph);
    if mono {
        status = status.font(theme::MONO);
    }
    let mut body = column![
        row![
            column![
                text(i18n::tr("Open files with", "Ouvrir les fichiers avec")).size(13),
                status,
            ]
            .spacing(4)
            .width(Fill),
            control(menu),
        ]
        .spacing(24)
        .align_y(Alignment::Center),
    ]
    .spacing(12);
    if ed.choice == Choice::Custom {
        body = body.push(
            text_input("code -g {file}:{line}", &ed.command)
                .on_input(|c| Message::Editor(EditorMsg::CommandChanged(c)))
                .font(theme::MONO)
                .size(13)
                .line_height(theme::lh(16.0))
                .padding(Padding::from([6.0, 8.0]))
                .style(theme::input(theme::p().link)),
        );
    }
    section(
        "Editor",
        "Éditeur",
        vec![container(body).width(Fill).padding(ROW_PAD).into()],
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
        text(path_text.clone())
            .size(12)
            .font(theme::MONO)
            .color(theme::p().text_muted)
            .wrapping(Wrapping::WordOrGlyph),
    ]
    .spacing(4)
    .width(Fill);
    let copy = tip(
        button(container(icon(Icon::Copy, 14.0)).center(Fill))
            .width(theme::CONTROL_M)
            .height(theme::CONTROL_M)
            .padding(0)
            .style(theme::button_secondary)
            .on_press_maybe(file.is_some().then_some(Message::CopyText(path_text))),
        i18n::tr("Copy path", "Copier le chemin"),
    );
    section(
        "About",
        "À propos",
        vec![
            setting(
                "Version",
                "",
                text(env!("CARGO_PKG_VERSION"))
                    .size(13)
                    .font(theme::MONO)
                    .wrapping(Wrapping::None),
            ),
            container(
                row![
                    path,
                    control(
                        row![
                            copy,
                            text_button(
                                i18n::tr("Open folder", "Ouvrir le dossier"),
                                theme::CONTROL_M,
                                file.is_some().then_some(Message::OpenSettingsFolder),
                            ),
                        ]
                        .spacing(8)
                        .align_y(Alignment::Center),
                    ),
                ]
                .spacing(24)
                .align_y(Alignment::Center),
            )
            .width(Fill)
            .padding(ROW_PAD)
            .into(),
        ],
    )
}
