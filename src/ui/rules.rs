//! Screen "Commit rules" (T-017): the editor of `.oxtree/commit-rules`,
//! opened from the commit form's "Rules" link or from Settings › Project.
//!
//! Built like Settings (one 720 px card of sections). "On this computer"
//! applies at once; the rest is the team's file, written on "Save" only,
//! line by line (`rules_draft`): its comments stay.

use iced::widget::text::Wrapping;
use iced::widget::{Space, button, column, container, opaque, row, scrollable, text, text_input};
use iced::{Alignment, Border, Color, Element, Fill, Padding, Theme};

use crate::app::{App, Message, RulesEditor};
use crate::commit_rules::{self, Level, Loaded};
use crate::i18n;
use crate::rules_draft::{ADVANCED_KEYS, Draft, Field};
use crate::theme::{self, alpha};
use crate::ui::icons::{Icon, icon};
use crate::ui::settings::{CARD_MAX_W, CONTROL_W, ROW_PAD, control, section, segments, switch};
use crate::ui::{back_bar_to, back_button_hint, hline, primary_button, text_button, tip};

/// Left inset of the rows that depend on the row above (the types under
/// "Conventional Commits", the patterns under "Advanced").
const SUB_INSET: f32 = 24.0;
/// Width of a number field (a length).
const NUMBER_W: f32 = 64.0;

pub(crate) fn view(app: &App) -> Element<'_, Message> {
    let Some(ed) = app.rules_editor.as_ref() else {
        return Space::new().into();
    };
    let back = if ed.from_settings {
        back_button_hint(
            i18n::tr("Settings", "Réglages"),
            i18n::tr("Back to settings (Esc)", "Revenir aux réglages (Échap)"),
            Message::CloseRules,
        )
    } else {
        back_button_hint(
            i18n::tr("Changes", "Modifications"),
            i18n::tr("Back to changes (Esc)", "Revenir aux modifications (Échap)"),
            Message::CloseRules,
        )
    };
    let mut screen = column![
        back_bar_to(i18n::tr("Commit rules", "Règles de commit"), back),
        hline()
    ];
    let content: Element<'_, Message> = if !ed.loaded {
        container(
            text(i18n::tr("Reading the rules…", "Lecture des règles…"))
                .size(13)
                .color(theme::p().text_muted),
        )
        .center(Fill)
        .into()
    } else if let Some(d) = ed.draft.as_ref() {
        card(form(app, ed, d))
    } else if let Some(e) = &ed.error {
        card(
            column![
                banner(format!(
                    "{}{} {e}",
                    commit_rules::FILE,
                    i18n::tr(":", "\u{a0}:")
                )),
                open_file_button(),
            ]
            .spacing(16)
            .into(),
        )
    } else {
        empty_state()
    };
    screen = screen.push(content);
    if ed.draft.is_some() {
        screen = screen.push(hline()).push(footer(ed));
    }
    screen.into()
}

/// The card of Settings, scrolling under a fixed footer.
fn card(content: Element<'_, Message>) -> Element<'_, Message> {
    scrollable(
        container(
            container(content)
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
    .height(Fill)
    .into()
}

fn form<'a>(app: &'a App, ed: &'a RulesEditor, d: &'a Draft) -> Element<'a, Message> {
    let mut col = column![].spacing(24);
    // The file in the repository cannot be read: rules off meanwhile.
    if let Some(Loaded::Invalid(e)) = app.changes.as_ref().map(|c| &c.rules) {
        col = col.push(banner(format!(
            "{e}. {}",
            i18n::tr(
                "The rules are off meanwhile. The form shows the other values: fix the field in red, then save.",
                "Les règles sont désactivées en attendant. Le formulaire reprend les autres valeurs\u{a0}: corrigez le champ en rouge puis enregistrez.",
            )
        )));
    }
    let mut intro = row![
        text(i18n::tr(
            "The rules normalize the team's commit messages. They are saved in .oxtree/commit-rules, to be committed like any other file.",
            "Les règles normalisent les messages de commit de l'équipe. Elles sont enregistrées dans .oxtree/commit-rules, à committer comme un autre fichier.",
        ))
        .size(13)
        .color(theme::p().text_2)
        .width(Fill)
    ]
    .spacing(24)
    .align_y(Alignment::Center);
    if ed.original.is_some() {
        intro = intro.push(open_file_button());
    }
    col = col.push(container(intro).padding(Padding::from([0.0, ROW_PAD.left])));

    // This computer: applies at once, only for the file as saved.
    if let Some(team) = ed.saved.as_ref().map(|s| s.enforcement) {
        let local = app.local_enforcement().filter(|l| *l != team);
        let pick = |l: Level| Message::SetCommitEnforcement((l != team).then_some(l));
        col = col.push(section(
            "On this computer",
            "Sur cet ordinateur",
            vec![row_of(
                i18n::tr("How the rules apply", "Application des règles"),
                i18n::tr(
                    "Just for you. Applied at once, without saving.",
                    "Ne vaut que pour vous. Appliqué tout de suite, sans enregistrer.",
                )
                .to_string(),
                segments([
                    (
                        i18n::tr("Like the team", "Comme l'équipe"),
                        local.is_none(),
                        Message::SetCommitEnforcement(None),
                    ),
                    (
                        i18n::tr("Warn", "Avertir"),
                        local == Some(Level::Warning),
                        pick(Level::Warning),
                    ),
                    (
                        i18n::tr("Turn off", "Désactiver"),
                        local == Some(Level::Off),
                        pick(Level::Off),
                    ),
                ]),
                None,
                false,
            )],
        ));
    }

    let mut team_help = i18n::tr(
        "Block: the commit waits for a message that follows the rules. Warn: it goes through anyway.",
        "Bloquer\u{a0}: le commit attend un message conforme. Avertir\u{a0}: il passe quand même.",
    )
    .to_string();
    if d.enforcement == Level::Off {
        team_help.push(' ');
        team_help.push_str(i18n::tr(
            "The file turns them off (off).",
            "Le fichier les désactive (off).",
        ));
    }
    col = col.push(section(
        "For the whole team",
        "Pour toute l'équipe",
        vec![row_of(
            i18n::tr("Message not following the rules", "Message non conforme"),
            team_help,
            segments([
                (
                    i18n::tr("Block", "Bloquer"),
                    d.enforcement == Level::Error,
                    Message::RulesEdit(Field::Enforcement(Level::Error)),
                ),
                (
                    i18n::tr("Warn", "Avertir"),
                    d.enforcement == Level::Warning,
                    Message::RulesEdit(Field::Enforcement(Level::Warning)),
                ),
            ]),
            problem(ed, "enforcement"),
            false,
        )],
    ));

    let mut subject = vec![with_problem(
        ed,
        "conventional",
        switch(
            i18n::tr("Conventional Commits format", "Format Conventional Commits"),
            None,
            i18n::tr(
                "type(scope): description, e.g. feat(ui): add the badge",
                "type(portée): description, ex. feat(ui): add the badge",
            ),
            d.conventional,
            Message::RulesEdit(Field::Conventional(!d.conventional)),
        ),
    )];
    if d.conventional {
        subject.push(row_of(
            i18n::tr("Allowed types", "Types autorisés"),
            i18n::tr(
                "Separated by commas; Tab completes them in the subject. Empty: those of the specification.",
                "Séparés par des virgules\u{a0}; Tab les complète dans le sujet. Vide\u{a0}: ceux de la spécification.",
            )
            .to_string(),
            field(&d.types, "feat, fix, docs…", true, CONTROL_W, bad(ed, "types"), Field::Types),
            problem(ed, "types"),
            true,
        ));
        subject.push(row_of(
            i18n::tr("Allowed scopes", "Portées autorisées"),
            i18n::tr(
                "Separated by commas. Empty: any scope.",
                "Séparées par des virgules. Vide\u{a0}: portée libre.",
            )
            .to_string(),
            field(
                &d.scopes,
                i18n::tr("Any", "Toutes"),
                true,
                CONTROL_W,
                bad(ed, "scopes"),
                Field::Scopes,
            ),
            problem(ed, "scopes"),
            true,
        ));
        subject.push(inset(with_problem(
            ed,
            "scope_required",
            switch(
                i18n::tr("Scope required", "Portée obligatoire"),
                None,
                "",
                d.scope_required,
                Message::RulesEdit(Field::ScopeRequired(!d.scope_required)),
            ),
        )));
    }
    subject.push(row_of(
        i18n::tr("Maximum length", "Longueur maximale"),
        i18n::tr("Empty: no limit.", "Vide\u{a0}: pas de limite.").to_string(),
        length(&d.subject_max, bad(ed, "subject_max"), Field::SubjectMax),
        problem(ed, "subject_max"),
        false,
    ));
    subject.push(with_problem(
        ed,
        "subject_no_period",
        switch(
            i18n::tr("No final period", "Pas de point final"),
            None,
            "",
            d.subject_no_period,
            Message::RulesEdit(Field::NoPeriod(!d.subject_no_period)),
        ),
    ));
    col = col.push(section("Subject", "Sujet", subject));

    let in_advanced = ed
        .problem
        .as_ref()
        .is_some_and(|p| ADVANCED_KEYS.contains(&p.key.as_str()));
    let advanced = ed.advanced || in_advanced;
    let mut description = vec![
        row_of(
            i18n::tr("Maximum line length", "Longueur maximale des lignes"),
            i18n::tr("Empty: no limit.", "Vide\u{a0}: pas de limite.").to_string(),
            length(
                &d.body_line_max,
                bad(ed, "body_line_max"),
                Field::BodyLineMax,
            ),
            problem(ed, "body_line_max"),
            false,
        ),
        switch(
            i18n::tr("Require a ticket line", "Exiger une ligne de ticket"),
            None,
            i18n::tr(
                "E.g. Refs T-042, the ticket coming from the branch name (worktree-T-042), pre-filled.",
                "Ex. Refs T-042, le ticket venant du nom de la branche (worktree-T-042), pré-remplie.",
            ),
            d.ticket,
            Message::RulesEdit(Field::Ticket(!d.ticket)),
        ),
        container(advanced_toggle(
            button(
                row![
                    icon(
                        if advanced {
                            Icon::Chevron
                        } else {
                            Icon::ChevronRight
                        },
                        12.0
                    ),
                    text(i18n::tr(
                        "Advanced patterns (regular expressions)",
                        "Motifs avancés (expressions régulières)",
                    ))
                    .size(13),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            )
            .padding(Padding::from([4.0, 0.0]))
            .style(theme::button_link)
            .on_press_maybe((!in_advanced).then_some(Message::RulesToggleAdvanced)),
            in_advanced,
        ))
        .width(Fill)
        .padding(ROW_PAD)
        .into(),
    ];
    if advanced {
        let off = !d.ticket;
        description.push(row_of(
            i18n::tr("Ticket line pattern", "Motif de la ligne de ticket"),
            if off {
                i18n::tr(
                    "Used when a ticket line is required.",
                    "Sert quand une ligne de ticket est exigée.",
                )
            } else {
                i18n::tr(
                    "A line of the description must match it.",
                    "Une ligne de la description doit le suivre.",
                )
            }
            .to_string(),
            field(
                &d.trailer_pattern,
                r"^Refs [A-Z]+-\d+$",
                true,
                CONTROL_W,
                bad(ed, "trailer_pattern"),
                Field::TrailerPattern,
            ),
            problem(ed, "trailer_pattern"),
            true,
        ));
        description.push(row_of(
            i18n::tr("Ticket in the branch name", "Ticket pris dans la branche"),
            i18n::tr(
                "The group in brackets gives the ticket: worktree-T-042 → T-042.",
                "Le groupe entre parenthèses donne le ticket\u{a0}: worktree-T-042 → T-042.",
            )
            .to_string(),
            field(
                &d.ticket_from_branch,
                r"([A-Z]+-\d+)",
                true,
                CONTROL_W,
                bad(ed, "ticket_from_branch"),
                Field::TicketFromBranch,
            ),
            problem(ed, "ticket_from_branch"),
            true,
        ));
        description.push(row_of(
            i18n::tr(
                "Pre-filled description",
                "Pré-remplissage de la description",
            ),
            i18n::tr(
                "{ticket}: the branch's ticket; \\n: a line break.",
                "{ticket}\u{a0}: le ticket de la branche\u{a0}; \\n\u{a0}: un saut de ligne.",
            )
            .to_string(),
            field(
                &d.template,
                "Refs {ticket}",
                true,
                CONTROL_W,
                bad(ed, "template"),
                Field::Template,
            ),
            problem(ed, "template"),
            true,
        ));
    }
    col = col.push(section("Description", "Description", description));
    col.into()
}

/// "Advanced patterns": kept open while a value to fix is in it (said in
/// a tooltip, as the toggle then does nothing).
fn advanced_toggle<'a>(
    toggle: impl Into<Element<'a, Message>>,
    locked: bool,
) -> Element<'a, Message> {
    if locked {
        tip(
            toggle,
            i18n::tr(
                "A value to fix is in this part.",
                "Une valeur à corriger est dans cette partie.",
            ),
        )
    } else {
        toggle.into()
    }
}

/// The label of the field of `key`, for the footer's "fix the value in red".
fn field_label(key: &str) -> &'static str {
    match key {
        "enforcement" => i18n::tr("Message not following the rules", "Message non conforme"),
        "types" => i18n::tr("Allowed types", "Types autorisés"),
        "scopes" => i18n::tr("Allowed scopes", "Portées autorisées"),
        "subject_max" => i18n::tr("Maximum length", "Longueur maximale"),
        "body_line_max" => i18n::tr("Maximum line length", "Longueur maximale des lignes"),
        "trailer_pattern" => i18n::tr("Ticket line pattern", "Motif de la ligne de ticket"),
        "ticket_from_branch" => {
            i18n::tr("Ticket in the branch name", "Ticket pris dans la branche")
        }
        "template" => i18n::tr(
            "Pre-filled description",
            "Pré-remplissage de la description",
        ),
        _ => i18n::tr("a value", "une valeur"),
    }
}

/// A row of the form: label and help on the left, the control on the right,
/// and under it what is wrong with the value, if anything.
fn row_of<'a>(
    label: &'a str,
    help: String,
    ctl: impl Into<Element<'a, Message>>,
    problem: Option<String>,
    sub: bool,
) -> Element<'a, Message> {
    let mut right = column![ctl.into()].spacing(4).align_x(Alignment::End);
    if let Some(p) = problem {
        right = right.push(
            text(p)
                .size(12)
                .color(theme::p().error_text)
                .width(CONTROL_W)
                .align_x(iced::alignment::Horizontal::Right),
        );
    }
    let caption = column![
        text(label).size(13),
        text(help).size(12).color(theme::p().text_muted)
    ]
    .spacing(4)
    .width(Fill);
    let line = container(
        row![caption, control(right)]
            .spacing(24)
            .align_y(Alignment::Center),
    )
    .width(Fill)
    .padding(ROW_PAD);
    if sub { inset(line) } else { line.into() }
}

/// A switch whose value in the file cannot be read: the reason under it,
/// on the right like the other rows (using the switch fixes it).
fn with_problem<'a>(
    ed: &RulesEditor,
    key: &str,
    sw: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    match problem(ed, key) {
        None => sw.into(),
        Some(p) => column![
            sw.into(),
            container(text(p).size(12).color(theme::p().error_text))
                .width(Fill)
                .align_right(Fill)
                .padding(Padding {
                    top: 0.0,
                    ..ROW_PAD
                }),
        ]
        .into(),
    }
}

/// A row that depends on the one above it, set in.
fn inset<'a>(e: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    container(e)
        .padding(Padding {
            left: SUB_INSET,
            ..Padding::ZERO
        })
        .into()
}

/// The reason the value of `key` cannot be used, if it is the one.
fn problem(ed: &RulesEditor, key: &str) -> Option<String> {
    ed.problem
        .as_ref()
        .filter(|p| p.key == key)
        .map(commit_rules::RuleError::reason)
}

fn bad(ed: &RulesEditor, key: &str) -> bool {
    ed.problem.as_ref().is_some_and(|p| p.key == key)
}

/// A text field of the form (`mono`: lists and patterns, as in the file).
fn field<'a>(
    value: &'a str,
    placeholder: &'a str,
    mono: bool,
    width: f32,
    bad: bool,
    edit: fn(String) -> Field,
) -> Element<'a, Message> {
    let mut input = text_input(placeholder, value)
        .on_input(move |s| Message::RulesEdit(edit(s)))
        .size(if mono { 12 } else { 13 })
        .line_height(theme::lh(16.0))
        .padding(Padding::from([6.0, 8.0]))
        .width(width)
        .style(theme::input_invalid(bad));
    if mono {
        input = input.font(theme::MONO);
    }
    input.into()
}

/// A length: a short number field and its unit.
fn length<'a>(value: &'a str, bad: bool, edit: fn(String) -> Field) -> Element<'a, Message> {
    row![
        field(
            value,
            i18n::tr("None", "Aucune"),
            false,
            NUMBER_W,
            bad,
            edit
        ),
        text(i18n::tr("characters", "caractères"))
            .size(12)
            .color(theme::p().text_muted)
            .wrapping(Wrapping::None),
    ]
    .spacing(8)
    .align_y(Alignment::Center)
    .into()
}

/// An error across the card (the file cannot be read, the save failed).
fn banner<'a>(message: String) -> Element<'a, Message> {
    container(
        row![
            icon(
                Icon::Problem {
                    warning: false,
                    color: theme::p().error_text,
                },
                14.0
            ),
            text(message)
                .size(13)
                .color(theme::p().error_text)
                .width(Fill),
        ]
        .spacing(8)
        .align_y(Alignment::Start),
    )
    .width(Fill)
    .padding(12)
    .style(theme::filled(theme::p().del_gutter))
    .into()
}

fn open_file_button<'a>() -> Element<'a, Message> {
    button(
        row![
            icon(Icon::OpenFile, 13.0),
            text(i18n::tr("Open the file", "Ouvrir le fichier"))
                .size(12)
                .wrapping(Wrapping::None),
        ]
        .spacing(6)
        .align_y(Alignment::Center),
    )
    .padding(Padding::from([4.0, 0.0]))
    .style(theme::button_link)
    .on_press(Message::OpenChangedFile(commit_rules::FILE.to_string()))
    .into()
}

/// A project without rules: what they are, and "Add rules" (nothing is
/// written before "Save").
fn empty_state<'a>() -> Element<'a, Message> {
    let bullets = [
        i18n::tr(
            "Offered: Conventional Commits (feat, fix, refactor…)",
            "Proposées\u{a0}: Conventional Commits (feat, fix, refactor…)",
        ),
        i18n::tr(
            "Subject of 72 characters at most, no final period",
            "Sujet de 72 caractères au plus, sans point final",
        ),
        i18n::tr(
            "Nothing is written before \"Save\"",
            "Rien n'est écrit avant «\u{a0}Enregistrer\u{a0}»",
        ),
    ];
    let mut list = column![].spacing(4).align_x(Alignment::Center);
    for b in bullets {
        list = list.push(text(b).size(12).color(theme::p().text_muted));
    }
    let card = container(
        column![
            text(i18n::tr(
                "This project has no commit rules",
                "Ce projet n'a pas de règles de commit"
            ))
            .size(18)
            .font(theme::SANS_SEMIBOLD),
            text(i18n::tr(
                "They normalize the team's messages: the commit form says what is wrong, under the subject. They are saved in .oxtree/commit-rules, shared by the repository.",
                "Elles normalisent les messages de l'équipe\u{a0}: le formulaire de commit signale ce qui ne va pas, sous le sujet. Elles sont enregistrées dans .oxtree/commit-rules, partagé par le dépôt.",
            ))
            .size(13)
            .color(theme::p().text_2)
            .align_x(iced::alignment::Horizontal::Center),
            list,
            primary_button(
                i18n::tr("Add rules", "Ajouter des règles"),
                theme::CONTROL_L,
                Some(Message::RulesStartNew)
            ),
        ]
        .spacing(16)
        .align_x(Alignment::Center),
    )
    .max_width(CARD_MAX_W)
    .padding(24)
    .style(theme::panel);
    container(card)
        .center_x(Fill)
        .padding(Padding::from([24.0, theme::PAD_X]))
        .height(Fill)
        .into()
}

/// Fixed at the bottom: whether the form differs from the file, Cancel and
/// Save (also a failed save).
fn footer(ed: &RulesEditor) -> Element<'_, Message> {
    let dirty = ed.dirty();
    let (message, color) = if let Some(e) = &ed.error {
        (
            format!(
                "{}{} {e}",
                i18n::tr("Not saved", "Non enregistré"),
                i18n::tr(":", "\u{a0}:")
            ),
            theme::p().error_text,
        )
    } else if let Some(p) = ed.problem.as_ref().filter(|_| dirty) {
        (
            if i18n::is_fr() {
                format!(
                    "Corrigez la valeur en rouge pour enregistrer ({}).",
                    field_label(&p.key)
                )
            } else {
                format!("Fix the value in red to save ({}).", field_label(&p.key))
            },
            theme::p().error_text,
        )
    } else if dirty {
        (
            i18n::tr(
                "Unsaved changes. Only the changed lines of the file are rewritten; its comments stay.",
                "Modifications non enregistrées. Seules les lignes changées du fichier sont réécrites\u{a0}; ses commentaires restent.",
            )
            .to_string(),
            theme::p().text_2,
        )
    } else if ed.original.is_some() && ed.saved_once {
        (
            i18n::tr(
                "Saved in .oxtree/commit-rules: the file is to be committed.",
                "Enregistré dans .oxtree/commit-rules\u{a0}: le fichier est à committer.",
            )
            .to_string(),
            theme::p().text_2,
        )
    } else {
        (
            i18n::tr("No changes.", "Aucune modification.").to_string(),
            theme::p().text_muted,
        )
    };
    let mut line = row![text(message).size(12).color(color).width(Fill)]
        .spacing(8)
        .align_y(Alignment::Center);
    if dirty {
        line = line.push(text_button(
            i18n::tr("Cancel", "Annuler"),
            theme::CONTROL_L,
            (!ed.saving).then_some(Message::RulesRevert),
        ));
    }
    let can_save = dirty && ed.problem.is_none() && !ed.saving;
    line = line.push(primary_button(
        if ed.saving {
            i18n::tr("Saving…", "Enregistrement…")
        } else {
            i18n::tr("Save", "Enregistrer")
        },
        theme::CONTROL_L,
        can_save.then_some(Message::SaveRules),
    ));
    container(line)
        .width(Fill)
        .padding(Padding::from([12.0, theme::PAD_X]))
        .style(theme::panel)
        .into()
}

/// "Leave without saving?" over the whole window (Settings included, when
/// the editor waits behind it).
pub(crate) fn leave_overlay(app: &App) -> Option<Element<'_, Message>> {
    app.rules_editor.as_ref().filter(|ed| ed.confirm_leave)?;
    let card = column![
        text(i18n::tr("Leave without saving?", "Quitter sans enregistrer\u{a0}?"))
            .size(18)
            .font(theme::SANS_SEMIBOLD),
        text(i18n::tr(
            "The changes to the rules will be lost. The file .oxtree/commit-rules stays as it was.",
            "Les modifications des règles seront perdues. Le fichier .oxtree/commit-rules reste tel qu'il était.",
        ))
        .size(13)
        .color(theme::p().text_2),
        row![
            Space::new().width(Fill),
            text_button(
                i18n::tr("Keep editing", "Continuer à modifier"),
                theme::CONTROL_L,
                Some(Message::RulesLeave(false)),
            ),
            button(
                container(
                    text(i18n::tr("Leave without saving", "Quitter sans enregistrer"))
                        .size(13)
                        .wrapping(Wrapping::None)
                )
                .center_y(Fill)
            )
            .height(theme::CONTROL_L)
            .padding(Padding::from([0.0, 16.0]))
            .style(theme::button_danger)
            .on_press(Message::RulesLeave(true)),
        ]
        .spacing(8),
    ]
    .spacing(12);
    let card = container(card)
        .padding(24)
        .max_width(520)
        .style(|_: &Theme| container::Style {
            background: Some(theme::p().panel_bg.into()),
            border: Border {
                color: theme::p().control_border,
                width: 1.0,
                radius: theme::BLOCK_RADIUS.into(),
            },
            ..container::Style::default()
        });
    Some(opaque(
        container(card)
            .center(Fill)
            .style(theme::filled(alpha(Color::BLACK, 0.55))),
    ))
}
