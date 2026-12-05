//! Merge conflict screen: stacked blocks (A) or three columns (B), with its
//! own top bar, a summary band and a bottom bar. Values from the design canvas
//! (Conflicts / ConflictsThreeWay boards).

use iced::mouse;
use iced::widget::canvas::{self, Frame, Geometry, LineDash, Path, Stroke};
use iced::widget::text::{Span, Wrapping};
use iced::widget::{
    Space, button, canvas as make_canvas, column, container, opaque, progress_bar, rich_text, row,
    scrollable, span, text,
};
use iced::{
    Alignment, Background, Border, Color, Element, Fill, Font, Length, Padding, Point, Rectangle,
    Renderer, Theme, border,
};

use crate::app::{App, CONFLICT_ID, Choice, Confirm, ConflictsView, EditorMsg, Loaded, Message};
use crate::format::{self, plural};
use crate::i18n;
use crate::merge::{Block, ConflictFile, MergeState, Segment, Side};
use crate::remote::RemoteOp;
use crate::theme::{self, alpha};

use super::icons::{Icon, icon};
use super::{CONFLICT_ROW_H, back_button, flat_icon_button, hline, repo_label, text_button, tip};

/// Colours of the merge screen, from the theme in use: the two sides take
/// the first two lane colours; tints are mixes with the background.
pub(super) mod colors {
    use iced::Color;

    use crate::theme::{mix, p};

    pub fn ours() -> Color {
        p().lanes[0]
    }
    pub fn theirs() -> Color {
        p().lanes[1]
    }
    pub fn yellow() -> Color {
        p().tag
    }
    pub fn green() -> Color {
        p().add
    }
    /// Text on the filled green, orange and blue buttons.
    pub fn green_text() -> Color {
        p().primary_text
    }
    pub fn ours_bg() -> Color {
        mix(p().app_bg, ours(), 0.13)
    }
    pub fn ours_used_bg() -> Color {
        mix(p().app_bg, ours(), 0.06)
    }
    pub fn ours_text() -> Color {
        mix(p().text, ours(), 0.35)
    }
    pub fn theirs_bg() -> Color {
        mix(p().app_bg, theirs(), 0.13)
    }
    pub fn theirs_used_bg() -> Color {
        mix(p().app_bg, theirs(), 0.06)
    }
    pub fn theirs_text() -> Color {
        mix(p().text, theirs(), 0.35)
    }
    pub fn result_bg() -> Color {
        p().add_gutter
    }
    /// Text on the filled "theirs" (blue) buttons and arrows.
    pub fn theirs_fg() -> Color {
        p().primary_text
    }
    pub fn result_text() -> Color {
        mix(p().text, green(), 0.3)
    }
    pub fn column_result_bg() -> Color {
        p().diff_blank_bg
    }
    pub fn pending_bg() -> Color {
        mix(p().app_bg, yellow(), 0.12)
    }
    pub fn pending_text() -> Color {
        mix(p().text, yellow(), 0.6)
    }
    pub fn pending_badge_bg() -> Color {
        mix(p().app_bg, yellow(), 0.18)
    }
    pub fn resolved_badge_text() -> Color {
        mix(p().text, green(), 0.55)
    }
    pub fn line_no() -> Color {
        p().dim_text
    }
}
/// Blocks view: colour marks only where lines come from (orange / blue code)
/// and the state (badge, green result); labels, buttons and frames stay grey.
/// Opacity of the side left out of a resolved block.
const DIMMED: f32 = 0.45;
/// Code lines of the stacked cards.
const CODE_LH: f32 = 20.0;

fn side_color(side: Side) -> Color {
    match side {
        Side::Ours => colors::ours(),
        Side::Theirs => colors::theirs(),
    }
}

fn bare(line: &str) -> &str {
    line.trim_end_matches(['\r', '\n'])
}

fn vline<'a>() -> Element<'a, Message> {
    container(Space::new())
        .width(1)
        .height(Fill)
        .style(theme::divider)
        .into()
}

/// "MERGE IN PROGRESS" / "MERGE EN COURS" label (top bar and main screen banner).
fn merge_badge<'a>() -> Element<'a, Message> {
    container(
        text(i18n::tr("MERGE IN PROGRESS", "MERGE EN COURS"))
            .size(11)
            .font(theme::MONO_BOLD)
            .color(colors::pending_text()),
    )
    .padding(Padding::from([1.0, 7.0]))
    .style(|_: &Theme| container::Style {
        background: Some(colors::pending_badge_bg().into()),
        border: Border::default().rounded(theme::LABEL_RADIUS),
        ..container::Style::default()
    })
    .into()
}

/// "theirs → ours", branch names in their lane colours.
fn branches_line<'a>(m: &'a MergeState, size: f32) -> Element<'a, Message> {
    let spans: [Span<'a, std::convert::Infallible, Font>; 3] = [
        span(m.theirs_name.as_str()).color(colors::theirs()),
        span(" → ").color(theme::p().text_muted),
        span(m.ours_name.as_str()).color(colors::ours()),
    ];
    rich_text(spans)
        .size(size)
        .font(theme::MONO)
        .wrapping(Wrapping::None)
        .on_link_click(iced::never)
        .into()
}

/// Filled action button (green: next step; red: destructive). Disabled: flat.
fn action_style(color: Color, fg: Color) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let (bg, text) = match status {
            button::Status::Disabled => (theme::p().button_bg, theme::p().text_muted),
            button::Status::Hovered | button::Status::Pressed => (alpha(color, 0.85), fg),
            button::Status::Active => (color, fg),
        };
        button::Style {
            background: Some(bg.into()),
            text_color: text,
            border: Border {
                color: bg,
                width: 1.0,
                radius: theme::RADIUS.into(),
            },
            ..button::Style::default()
        }
    }
}

fn action_button<'a>(
    label: &'a str,
    color: Color,
    fg: Color,
    msg: Option<Message>,
) -> Element<'a, Message> {
    button(container(text(label).size(13).font(theme::SANS_SEMIBOLD)).center_y(Fill))
        .height(theme::CONTROL_L)
        .padding(Padding::from([0.0, 16.0]))
        .style(action_style(color, fg))
        .on_press_maybe(msg)
        .into()
}

// ------------------------------------------------------------ main screen

/// Strip shown on the graph screen while a merge is in progress.
pub fn merge_banner(app: &App) -> Option<Element<'_, Message>> {
    let m = app.merge.as_ref()?;
    let bar = row![
        merge_badge(),
        branches_line(m, 12.0),
        text(format!(
            "· {} / {} {}",
            m.resolved_blocks(),
            plural(
                m.total_blocks(),
                "conflict",
                "conflicts",
                "conflit",
                "conflits"
            ),
            i18n::tr("resolved", "résolus"),
        ))
        .size(12)
        .color(theme::p().text_muted)
        .wrapping(Wrapping::None),
        Space::new().width(Fill),
        text_button(
            i18n::tr("Resolve conflicts", "Résoudre les conflits"),
            theme::CONTROL_S,
            Some(Message::OpenConflicts)
        ),
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    Some(
        column![
            container(bar)
                .padding(Padding::from([0.0, theme::PAD_X]))
                .height(theme::BAR_H)
                .center_y(theme::BAR_H)
                .width(Fill)
                .style(theme::panel),
            hline()
        ]
        .into(),
    )
}

// ---------------------------------------------------------------- top bar

/// Top bar of the conflict screen: back (to the graph, or to the
/// Modifications screen it was opened from), repository, merge, abort.
/// `blocked`: a commit or another write runs, aborting waits.
pub fn top_bar<'a>(loaded: &'a Loaded, from_changes: bool, blocked: bool) -> Element<'a, Message> {
    let back = if from_changes {
        i18n::tr("Changes", "Modifications")
    } else {
        i18n::tr("Graph", "Graphe")
    };
    let bar = row![
        back_button(back, Message::CloseConflicts),
        icon(Icon::Logo, 18.0),
        repo_label(loaded),
        merge_badge(),
        Space::new().width(Fill),
        tip(
            text_button(
                i18n::tr("Abort merge", "Annuler le merge"),
                theme::CONTROL_M,
                (!blocked).then_some(Message::AskAbort)
            ),
            if blocked {
                i18n::tr(
                    "An operation is already in progress…",
                    "Une opération est déjà en cours…",
                )
            } else {
                i18n::tr(
                    "Reset to HEAD (asks for confirmation)",
                    "Revenir à HEAD (demande confirmation)",
                )
            }
        ),
    ]
    .spacing(12)
    .align_y(Alignment::Center);
    container(bar)
        .padding(Padding::from([10.0, theme::PAD_X]))
        .width(Fill)
        .style(theme::panel)
        .into()
}

// ----------------------------------------------------------- summary band

/// Two lanes joining on the dashed merge node (as in the design).
struct Schema;

impl<M> canvas::Program<M> for Schema {
    type State = ();

    fn draw(
        &self,
        _: &(),
        renderer: &Renderer,
        _: &Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        let line = |color| Stroke::default().with_color(color).with_width(2.0);
        frame.stroke(
            &Path::line(Point::new(10.0, 34.0), Point::new(100.0, 34.0)),
            line(colors::ours()),
        );
        let theirs = Path::new(|b| {
            b.move_to(Point::new(10.0, 10.0));
            b.line_to(Point::new(60.0, 10.0));
            b.bezier_curve_to(
                Point::new(80.0, 10.0),
                Point::new(80.0, 34.0),
                Point::new(100.0, 34.0),
            );
        });
        frame.stroke(&theirs, line(colors::theirs()));
        for (center, color) in [
            (Point::new(30.0, 34.0), colors::ours()),
            (Point::new(40.0, 10.0), colors::theirs()),
        ] {
            let dot = Path::circle(center, 5.0);
            frame.fill(&dot, color);
            frame.stroke(&dot, line(theme::p().panel_bg));
        }
        // Not a commit yet: the dashed ring of the "Uncommitted changes" row.
        let node = Path::circle(Point::new(100.0, 34.0), theme::WIP_R);
        frame.fill(&node, theme::p().panel_bg);
        let dash = theme::wip_ring_dash(theme::WIP_R);
        frame.stroke(
            &node,
            Stroke {
                line_dash: LineDash {
                    segments: &dash,
                    offset: 0,
                },
                ..line(colors::yellow()).with_width(theme::WIP_STROKE)
            },
        );
        vec![frame.into_geometry()]
    }
}

fn summary<'a>(app: &'a App, m: &'a MergeState) -> Element<'a, Message> {
    let total = m.total_blocks();
    let done = m.resolved_blocks();
    let title: [Span<'a, std::convert::Infallible, Font>; 4] = [
        span(i18n::tr("Merging ", "Merge de ")),
        span(m.theirs_name.as_str())
            .font(theme::MONO)
            .color(colors::theirs()),
        span(i18n::tr(" into ", " dans ")),
        span(m.ours_name.as_str())
            .font(theme::MONO)
            .color(colors::ours()),
    ];
    let sub = if i18n::is_fr() {
        format!(
            "{} dans {} · {} automatiquement",
            plural(total, "conflict", "conflicts", "conflit", "conflits"),
            plural(m.files.len(), "file", "files", "fichier", "fichiers"),
            if m.auto_merged > 1 {
                format!("{} fichiers mergés", m.auto_merged)
            } else {
                format!("{} fichier mergé", m.auto_merged)
            }
        )
    } else {
        format!(
            "{} in {} · {} auto-merged",
            plural(total, "conflict", "conflicts", "conflit", "conflits"),
            plural(m.files.len(), "file", "files", "fichier", "fichiers"),
            plural(m.auto_merged, "file", "files", "fichier", "fichiers"),
        )
    };
    let progress = row![
        container(
            progress_bar(0.0..=total.max(1) as f32, done as f32)
                .girth(6)
                .style(|_: &Theme| progress_bar::Style {
                    background: Background::Color(theme::p().border),
                    bar: Background::Color(colors::green()),
                    border: Border::default().rounded(3),
                })
        )
        .width(120),
        text(format!(
            "{done} / {total} {}",
            i18n::tr("resolved", "résolus")
        ))
        .size(12)
        .font(theme::MONO)
        .color(theme::p().text_2)
        .wrapping(Wrapping::None),
    ]
    .spacing(10)
    .align_y(Alignment::Center);
    let segment = |label: &'static str, hint: &'static str, view: ConflictsView| {
        tip(
            button(container(text(label).size(12)).center_y(Fill))
                .height(theme::CONTROL_M)
                .padding(Padding::from([0.0, 10.0]))
                .style(theme::button_toggle(app.conflicts_view == view))
                .on_press(Message::SetConflictsView(view)),
            hint,
        )
    };
    let band = row![
        make_canvas(Schema).width(120).height(44),
        column![
            rich_text(title)
                .size(14)
                .font(theme::SANS_SEMIBOLD)
                .on_link_click(iced::never),
            text(sub).size(13).color(theme::p().text_2),
        ]
        .spacing(4)
        .width(Fill),
        progress,
        row![
            segment(
                i18n::tr("Blocks", "Blocs"),
                i18n::tr("One card per conflict", "Un bloc par conflit"),
                ConflictsView::Stacked
            ),
            segment(
                i18n::tr("Three columns", "Trois colonnes"),
                i18n::tr(
                    "Whole file: ours, result, theirs",
                    "Fichier entier : ma version, résultat, leur version",
                ),
                ConflictsView::Columns
            ),
        ]
        .spacing(4),
    ]
    .spacing(20)
    .align_y(Alignment::Center);
    container(band)
        .padding(Padding::from([12.0, theme::PAD_X]))
        .width(Fill)
        .style(theme::panel)
        .into()
}

// ----------------------------------------------------------------- screen

pub fn view(app: &App) -> Element<'_, Message> {
    let Some(m) = app.merge.as_ref() else {
        return Space::new().into();
    };
    let body: Element<'_, Message> = match app.conflicts_view {
        ConflictsView::Stacked => stacked(app, m),
        ConflictsView::Columns => columns(app, m),
    };
    let mut screen = column![summary(app, m), hline(), body];
    if let Some(f) = app
        .editor
        .conflict_changed
        .as_ref()
        .and_then(|p| m.files.iter().enumerate().find(|(_, f)| f.path == *p))
    {
        let (i, f) = f;
        let msg = crate::merge::MergeError::Changed(f.path.clone()).to_string();
        screen = screen.push(hline()).push(
            container(
                row![
                    text(msg)
                        .size(12)
                        .color(theme::p().error_text)
                        .width(Fill)
                        .wrapping(Wrapping::None),
                    text_button(
                        i18n::tr("Reload from disk", "Recharger depuis le disque"),
                        theme::CONTROL_S,
                        Some(Message::Editor(EditorMsg::Reload(i))),
                    ),
                    text_button(
                        i18n::tr("Overwrite with my choices", "Écraser avec mes choix"),
                        theme::CONTROL_S,
                        Some(Message::Editor(EditorMsg::Overwrite(i))),
                    ),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            )
            .padding(Padding::from([0.0, theme::PAD_X]))
            .height(theme::BAR_H)
            .center_y(theme::BAR_H)
            .width(Fill)
            .style(theme::filled(theme::p().del_gutter)),
        );
    }
    if let Some(err) = &app.merge_error {
        screen = screen.push(hline()).push(
            container(
                row![
                    text(err.clone())
                        .size(12)
                        .color(theme::p().error_text)
                        .width(Fill),
                    tip(
                        flat_icon_button("✕", theme::CONTROL_S, Some(Message::DismissError)),
                        i18n::tr("Close (Esc)", "Fermer (Échap)")
                    ),
                ]
                .align_y(Alignment::Center),
            )
            .padding(Padding::from([0.0, theme::PAD_X]))
            .height(theme::BAR_H)
            .center_y(theme::BAR_H)
            .width(Fill)
            .style(theme::filled(theme::p().del_gutter)),
        );
    }
    screen.push(hline()).push(bottom_bar(app, m)).into()
}

/// Confirmation (commit / abort the merge) over the whole window.
pub fn confirmation_overlay(app: &App) -> Option<Element<'_, Message>> {
    Some(confirmation(app.merge.as_ref()?, app.confirm?))
}

fn confirmation(m: &MergeState, confirm: Confirm) -> Element<'_, Message> {
    let (title, lines, yes, color) = match confirm {
        Confirm::Commit => (
            i18n::tr("Commit merge?", "Terminer le merge\u{a0}?"),
            if i18n::is_fr() {
                vec![
                    format!(
                        "Un commit de merge sera créé avec deux parents\u{a0}: {} ({}) et {} ({}).",
                        m.ours_name, m.ours_short, m.theirs_name, m.theirs_short
                    ),
                    format!(
                        "{} déjà écrits dans le working tree et l'index.",
                        if m.files.len() > 1 {
                            format!("{} fichiers résolus", m.files.len())
                        } else {
                            format!("{} fichier résolu", m.files.len())
                        }
                    ),
                    format!("Message : {}", m.message.lines().next().unwrap_or("")),
                ]
            } else {
                vec![
                    format!(
                        "A merge commit will be created with two parents: {} ({}) and {} ({}).",
                        m.ours_name, m.ours_short, m.theirs_name, m.theirs_short
                    ),
                    format!(
                        "{} already written to the working tree and index.",
                        plural(
                            m.files.len(),
                            "resolved file",
                            "resolved files",
                            "fichier résolu",
                            "fichiers résolus"
                        )
                    ),
                    format!("Message: {}", m.message.lines().next().unwrap_or("")),
                ]
            },
            i18n::tr("Commit merge", "Terminer le merge"),
            colors::green(),
        ),
        Confirm::Abort => (
            i18n::tr("Abort merge?", "Annuler le merge\u{a0}?"),
            vec![
                i18n::tr(
                    "Hard reset back to HEAD: working tree and index changes will be lost, including already resolved files.",
                    "Retour à HEAD par un reset --hard\u{a0}: les modifications du working tree et de l'index sont perdues, y compris les fichiers déjà résolus.",
                )
                .to_string(),
                i18n::tr(
                    "This action is irreversible.",
                    "Cette action est irréversible.",
                )
                .to_string(),
            ],
            i18n::tr("Abort merge", "Annuler le merge"),
            theme::p().del,
        ),
    };
    let mut card = column![text(title).size(18).font(theme::SANS_SEMIBOLD)].spacing(12);
    for l in lines {
        card = card.push(text(l).size(13).color(theme::p().text_2));
    }
    card = card.push(
        row![
            Space::new().width(Fill),
            text_button(
                i18n::tr("Back", "Retour"),
                theme::CONTROL_L,
                Some(Message::CancelConfirm)
            ),
            action_button(
                yes,
                color,
                theme::p().primary_text,
                Some(Message::ConfirmYes)
            ),
        ]
        .spacing(8),
    );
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
    opaque(
        container(card)
            .center(Fill)
            .style(theme::filled(alpha(Color::BLACK, 0.55))),
    )
}

fn bottom_bar<'a>(app: &'a App, m: &'a MergeState) -> Element<'a, Message> {
    let file = m.files.get(app.conflict_file);
    let can_mark = file.is_some_and(|f| f.is_resolved() && !f.written);
    let left: Element<'a, Message> = match app.conflicts_view {
        ConflictsView::Stacked => {
            let remaining = m.total_blocks() - m.resolved_blocks();
            let status = if remaining > 0 {
                if i18n::is_fr() {
                    format!(
                        "Encore {} à résoudre avant de terminer le merge.",
                        plural(remaining, "conflict", "conflicts", "conflit", "conflits")
                    )
                } else {
                    format!(
                        "{} left to resolve before committing the merge.",
                        plural(remaining, "conflict", "conflicts", "conflit", "conflits")
                    )
                }
            } else if m.ready() {
                i18n::tr(
                    "All conflicts resolved: ready to commit the merge.",
                    "Tous les conflits sont résolus\u{a0}: le merge peut être terminé.",
                )
                .to_string()
            } else {
                i18n::tr(
                    "All conflicts resolved: some files still need to be written.",
                    "Tous les conflits sont résolus : il reste des fichiers à écrire.",
                )
                .to_string()
            };
            text(status).size(13).color(theme::p().text_2).into()
        }
        ConflictsView::Columns => text(i18n::tr(
            "→ and ← send a side into the result · both: in click order",
            "→ et ← envoient un côté dans le résultat · les deux : dans l'ordre des clics",
        ))
        .size(12)
        .color(theme::p().text_muted)
        .into(),
    };
    let mut bar = row![container(left).width(Fill).clip(true)]
        .spacing(12)
        .align_y(Alignment::Center);
    // The file at the current conflict: the task finds its marker on disk
    // (`Block::line`, our version's line, if there is none).
    if let Some(f) = file.filter(|f| !f.binary) {
        let block = f.blocks().nth(app.conflict_cursor);
        let line = block.and_then(|b| u32::try_from(b.line).ok());
        let k = app.conflict_cursor + 1;
        let (msg, hint) = if block.is_some() {
            (
                EditorMsg::OpenConflict(f.path.clone(), app.conflict_cursor, line),
                if i18n::is_fr() {
                    format!("Ouvrir le fichier au conflit {k}")
                } else {
                    format!("Open the file at conflict {k}")
                },
            )
        } else {
            (
                EditorMsg::Open(f.path.clone(), None),
                i18n::tr("Open the file", "Ouvrir le fichier").to_string(),
            )
        };
        bar = bar.push(tip(
            text_button(
                i18n::tr("Open in editor", "Ouvrir dans l'éditeur"),
                theme::CONTROL_L,
                Some(Message::Editor(msg)),
            ),
            hint,
        ));
    }
    // Columns view: always shown. Stacked view: only when a resolved file is
    // not written yet (resolved in the other view, or a failed write).
    if app.conflicts_view == ConflictsView::Columns || can_mark {
        let label = if file.is_some_and(|f| f.written) {
            i18n::tr("File written ✓", "Fichier écrit ✓")
        } else {
            i18n::tr("Mark file as resolved", "Marquer le fichier comme résolu")
        };
        bar = bar.push(action_button(
            label,
            colors::green(),
            colors::green_text(),
            can_mark.then_some(Message::ConflictWrite(app.conflict_file)),
        ));
    }
    // `git commit` runs (hooks may take seconds): said on the button.
    let blocked = app.branch_busy || app.remote_busy == Some(RemoteOp::Pull);
    let go = action_button(
        if app.committing {
            i18n::tr("Committing…", "Commit en cours…")
        } else {
            i18n::tr("Commit merge", "Terminer le merge")
        },
        colors::green(),
        colors::green_text(),
        (m.ready() && !blocked).then_some(Message::AskCommit),
    );
    bar = bar.push(if blocked && !app.committing {
        tip(
            go,
            i18n::tr(
                "An operation is already in progress…",
                "Une opération est déjà en cours…",
            ),
        )
    } else {
        go
    });
    container(bar)
        .padding(Padding::from([12.0, theme::PAD_X]))
        .width(Fill)
        .style(theme::panel)
        .into()
}

// ------------------------------------------------------- variant A: blocks

fn dot<'a>(color: Color, size: f32, radius: f32) -> Element<'a, Message> {
    container(Space::new())
        .width(size)
        .height(size)
        .style(move |_: &Theme| container::Style {
            background: Some(color.into()),
            border: Border::default().rounded(radius),
            ..container::Style::default()
        })
        .into()
}

fn section_title<'a>(title: &'a str, right: String) -> Element<'a, Message> {
    container(row![
        text(title)
            .size(11)
            .font(theme::SANS_SEMIBOLD)
            .color(theme::p().text_muted)
            .width(Fill),
        text(right)
            .size(11)
            .font(theme::SANS_SEMIBOLD)
            .color(theme::p().text_muted),
    ])
    .padding(Padding {
        top: 0.0,
        right: 8.0,
        bottom: 4.0,
        left: 8.0,
    })
    .into()
}

fn file_sidebar<'a>(app: &'a App, m: &'a MergeState) -> Element<'a, Message> {
    let width = theme::sidebar_width(app.window.width);
    let done = m.files.iter().filter(|f| f.is_resolved()).count();
    // Path room: item padding, dot, counter (JetBrains Mono is fixed pitch).
    let path_chars = ((width - 24.0 - 16.0 - 16.0 - 56.0) / theme::mono_width(1, 12.0)).max(8.0);
    let mut list = column![section_title(
        i18n::tr("CONFLICTED FILES", "FICHIERS EN CONFLIT"),
        format!("{done} / {}", m.files.len())
    )]
    .spacing(2);
    for (i, f) in m.files.iter().enumerate() {
        let color = if f.is_resolved() {
            colors::green()
        } else {
            colors::yellow()
        };
        let item = row![
            dot(color, 8.0, 4.0),
            text(format::ellipsize_start(&f.path, path_chars as usize).into_owned())
                .size(12)
                .font(theme::MONO)
                .wrapping(Wrapping::None)
                .width(Fill),
            text(format!("{} / {}", f.resolved_count(), f.block_count()))
                .size(11)
                .font(theme::MONO)
                .color(theme::p().text_2),
        ]
        .spacing(8)
        .height(Fill)
        .align_y(Alignment::Center);
        list = list.push(tip(
            button(item)
                .width(Fill)
                .height(theme::ITEM_H)
                .padding(Padding::from([0.0, 8.0]))
                .style(theme::button_item(app.conflict_file == i))
                .on_press(Message::ConflictSelectFile(i)),
            f.path.as_str(),
        ));
    }
    let legend_item = |color, label: String| {
        row![
            dot(color, 10.0, 2.0),
            text(label).size(12).color(theme::p().text_2)
        ]
        .spacing(8)
        .align_y(Alignment::Center)
    };
    let legend = column![
        section_title(i18n::tr("LEGEND", "LÉGENDE"), String::new()),
        container(
            column![
                legend_item(
                    colors::ours(),
                    format!("{} ({})", i18n::tr("Ours", "Ma version"), m.ours_name)
                ),
                legend_item(
                    colors::theirs(),
                    format!("{} ({})", i18n::tr("Theirs", "Leur version"), m.theirs_name)
                ),
                legend_item(
                    colors::green(),
                    i18n::tr("Selected result", "Résultat retenu").to_string()
                ),
            ]
            .spacing(4)
        )
        .padding(Padding::from([0.0, 8.0])),
    ]
    .padding(Padding::from([12.0, 12.0]));
    container(column![
        scrollable(container(list).padding(Padding::from([16.0, 12.0])))
            .direction(theme::vertical_scrollbar())
            .style(theme::scroll_style)
            .height(Fill),
        hline(),
        legend
    ])
    .width(width)
    .height(Fill)
    .style(theme::panel)
    .into()
}

fn stacked<'a>(app: &'a App, m: &'a MergeState) -> Element<'a, Message> {
    let content: Element<'a, Message> = match m.files.get(app.conflict_file) {
        None => container(
            text(i18n::tr(
                "No conflicted files: ready to commit the merge.",
                "Aucun fichier en conflit\u{a0}: le merge peut être terminé.",
            ))
            .size(13)
            .color(theme::p().text_2),
        )
        .center(Fill)
        .into(),
        Some(file) => {
            // Global numbering: conflicts of the previous files come first.
            let before: usize = m.files[..app.conflict_file]
                .iter()
                .map(ConflictFile::block_count)
                .sum();
            let mut cards = column![].spacing(20).padding(20);
            if let Some(reason) = &file.unsupported {
                cards = cards.push(
                    text(format!("{} : {reason}", file.path))
                        .size(13)
                        .color(colors::pending_text()),
                );
            }
            for (n, block) in file.blocks().enumerate() {
                cards = cards.push(card(app, m, file, n, before + n + 1, block));
            }
            scrollable(cards)
                .id(CONFLICT_ID)
                .direction(theme::vertical_scrollbar())
                .style(theme::scroll_style)
                .width(Fill)
                .height(Fill)
                .into()
        }
    };
    row![file_sidebar(app, m), vline(), content].into()
}

/// One code line: 3 px edge, text clipped at the column edge.
fn code_line<'a>(content: &str, fg: Color, edge: Color) -> Element<'a, Message> {
    row![
        container(Space::new())
            .width(3)
            .height(CODE_LH)
            .style(theme::filled(edge)),
        container(
            text(content.to_string())
                .size(12)
                .font(theme::MONO)
                .line_height(theme::lh(CODE_LH))
                .color(fg)
                .wrapping(Wrapping::None),
        )
        .padding(Padding::from([0.0, 12.0]))
        .width(Fill)
        .clip(true),
    ]
    .width(Fill)
    .into()
}

fn code_block<'a>(
    lines: &'a [String],
    fg: Color,
    bg: Color,
    edge: Color,
    empty: &'static str,
) -> Element<'a, Message> {
    let mut col = column![];
    if lines.is_empty() {
        col = col.push(code_line(empty, alpha(fg, 0.6), edge));
    }
    for l in lines {
        col = col.push(code_line(bare(l), fg, edge));
    }
    container(col).width(Fill).style(theme::filled(bg)).into()
}

fn choice_button<'a>(
    label: &'a str,
    active: bool,
    color: Color,
    active_fg: Color,
    msg: Option<Message>,
) -> Element<'a, Message> {
    button(container(text(label).size(12)).center_y(Fill))
        .height(theme::CONTROL_M)
        .padding(Padding::from([0.0, 12.0]))
        .style(move |theme: &Theme, status| {
            if !active {
                return theme::button_secondary(theme, status);
            }
            let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
            let bg = if hovered { alpha(color, 0.85) } else { color };
            button::Style {
                background: Some(bg.into()),
                text_color: active_fg,
                border: Border {
                    color: bg,
                    width: 1.0,
                    radius: theme::RADIUS.into(),
                },
                ..button::Style::default()
            }
        })
        .on_press_maybe(msg)
        .into()
}

fn card<'a>(
    app: &'a App,
    m: &'a MergeState,
    file: &'a ConflictFile,
    n: usize,
    number: usize,
    block: &'a Block,
) -> Element<'a, Message> {
    let fi = app.conflict_file;
    let resolved = block.is_resolved();
    let (badge, badge_bg, badge_fg) = if resolved {
        (
            i18n::tr("Resolved", "Résolu"),
            colors::result_bg(),
            colors::resolved_badge_text(),
        )
    } else {
        (
            i18n::tr("Unresolved", "À résoudre"),
            colors::pending_badge_bg(),
            colors::pending_text(),
        )
    };
    let lines = match block.ours.len() {
        0 | 1 => block.line.to_string(),
        len => format!("{}–{}", block.line, block.line + len - 1),
    };
    let head = container(
        row![
            text(format!("{} {number}", i18n::tr("Conflict", "Conflit")))
                .size(12)
                .font(theme::MONO_BOLD)
                .wrapping(Wrapping::None),
            container(
                text(format!(
                    "{} · {} {lines}",
                    file.path,
                    i18n::tr("lines", "lignes")
                ))
                .size(12)
                .font(theme::MONO)
                .color(theme::p().text_2)
                .wrapping(Wrapping::None),
            )
            .width(Fill)
            .clip(true),
            container(
                text(badge)
                    .size(11)
                    .font(theme::SANS_SEMIBOLD)
                    .color(badge_fg)
            )
            .padding(Padding::from([1.0, 8.0]))
            .style(move |_: &Theme| container::Style {
                background: Some(badge_bg.into()),
                border: Border::default().rounded(theme::LABEL_RADIUS),
                ..container::Style::default()
            }),
        ]
        .spacing(12)
        .align_y(Alignment::Center),
    )
    .padding(Padding::from([0.0, 12.0]))
    .height(theme::BAR_H)
    .center_y(theme::BAR_H)
    .width(Fill)
    .style(|_: &Theme| container::Style {
        background: Some(theme::p().block_header_bg.into()),
        border: Border {
            radius: border::top(theme::BLOCK_RADIUS - 1.0),
            ..Border::default()
        },
        ..container::Style::default()
    });

    // The side left out of a resolved block fades (labels, lines, background).
    let op = |side: Side| {
        if resolved && !block.choice.contains(&side) {
            DIMMED
        } else {
            1.0
        }
    };
    let side = |side: Side| {
        let (label, name, short, color, fg, bg, lines) = match side {
            Side::Ours => (
                i18n::tr("OURS", "MA VERSION"),
                &m.ours_name,
                &m.ours_short,
                colors::ours(),
                colors::ours_text(),
                colors::ours_bg(),
                &block.ours,
            ),
            Side::Theirs => (
                i18n::tr("THEIRS", "LEUR VERSION"),
                &m.theirs_name,
                &m.theirs_short,
                colors::theirs(),
                colors::theirs_text(),
                colors::theirs_bg(),
                &block.theirs,
            ),
        };
        let o = op(side);
        column![
            container(
                row![
                    container(
                        text(format!("{label} · {name}"))
                            .size(11)
                            .font(theme::SANS_SEMIBOLD)
                            .color(alpha(theme::p().text_muted, o))
                            .wrapping(Wrapping::None),
                    )
                    .width(Fill)
                    .clip(true),
                    text(short.as_str())
                        .size(11)
                        .font(theme::MONO)
                        .color(alpha(theme::p().text_muted, o)),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            )
            .padding(Padding::from([0.0, 12.0]))
            .height(theme::CONTROL_M)
            .center_y(theme::CONTROL_M),
            code_block(
                lines,
                alpha(fg, o),
                alpha(bg, o),
                alpha(color, o),
                i18n::tr("(no lines)", "(aucune ligne)")
            ),
        ]
        .width(Fill)
    };
    let sides = row![side(Side::Ours), vline(), side(Side::Theirs)];

    let c = &block.choice;
    let buttons = row![
        choice_button(
            i18n::tr("Keep ours", "Garder ma version"),
            c == &[Side::Ours],
            colors::ours(),
            theme::p().primary_text,
            Some(Message::ConflictChoose(fi, n, Choice::Ours))
        ),
        choice_button(
            i18n::tr("Keep theirs", "Garder leur version"),
            c == &[Side::Theirs],
            colors::theirs(),
            colors::theirs_fg(),
            Some(Message::ConflictChoose(fi, n, Choice::Theirs))
        ),
        choice_button(
            i18n::tr(
                "Keep both (ours then theirs)",
                "Les deux (ma version puis la leur)",
            ),
            c == &[Side::Ours, Side::Theirs],
            theme::p().text_muted,
            theme::p().app_bg,
            Some(Message::ConflictChoose(fi, n, Choice::Both))
        ),
        Space::new().width(Fill),
        choice_button(
            i18n::tr("Reset", "Réinitialiser"),
            false,
            theme::p().text_2,
            theme::p().app_bg,
            resolved.then_some(Message::ConflictChoose(fi, n, Choice::Reset))
        ),
    ]
    .spacing(8)
    .padding(12);

    let result: Element<'a, Message> = if resolved {
        let mut col = column![];
        let kept = block.result();
        if kept.is_empty() {
            col = col.push(code_line(
                i18n::tr(
                    "(no lines: block removed)",
                    "(aucune ligne : le bloc est supprimé)",
                ),
                alpha(colors::result_text(), 0.6),
                colors::result_bg(),
            ));
        }
        for (s, l) in kept {
            col = col.push(code_line(bare(l), colors::result_text(), side_color(s)));
        }
        container(col)
            .width(Fill)
            .style(theme::filled(colors::result_bg()))
            .into()
    } else {
        container(
            text(i18n::tr(
                "Choose a version: the result will appear here before being written.",
                "Choisis une version : le résultat s'affichera ici avant d'être écrit.",
            ))
            .size(12)
            .color(theme::p().text_muted),
        )
        .padding(Padding::from([8.0, 12.0]))
        .width(Fill)
        .style(|_: &Theme| container::Style {
            border: Border {
                color: theme::p().control_border,
                width: 1.0,
                radius: theme::RADIUS.into(),
            },
            ..container::Style::default()
        })
        .into()
    };
    let result = column![
        container(
            text(i18n::tr("RESULT IN FILE", "RÉSULTAT DANS LE FICHIER"))
                .size(11)
                .font(theme::SANS_SEMIBOLD)
                .color(theme::p().text_muted),
        )
        .padding(Padding::from([0.0, 12.0]))
        .height(theme::CONTROL_M)
        .center_y(theme::CONTROL_M),
        container(result).padding(Padding {
            top: 0.0,
            right: if resolved { 0.0 } else { 12.0 },
            bottom: 12.0,
            left: if resolved { 0.0 } else { 12.0 },
        }),
    ];

    container(column![
        head,
        hline(),
        sides,
        hline(),
        buttons,
        hline(),
        result
    ])
    .width(Fill)
    .style(|_: &Theme| container::Style {
        background: Some(theme::p().panel_bg.into()),
        border: Border {
            color: theme::p().border,
            width: 1.0,
            radius: theme::BLOCK_RADIUS.into(),
        },
        ..container::Style::default()
    })
    .into()
}

// ------------------------------------------------------ variant B: columns

/// Cell of the three-column view (22 px): edge, line number, text, buttons.
struct Cell<'a> {
    num: Option<usize>,
    content: &'a str,
    fg: Color,
    bg: Option<Color>,
    /// 3 px edge (result column only; transparent keeps the text aligned).
    edge: Option<Color>,
    leading: Option<Element<'a, Message>>,
    trailing: Option<Element<'a, Message>>,
}

impl<'a> Cell<'a> {
    fn plain(num: Option<usize>, content: &'a str, fg: Color) -> Self {
        Cell {
            num,
            content,
            fg,
            bg: None,
            edge: None,
            leading: None,
            trailing: None,
        }
    }

    fn view(self) -> Element<'a, Message> {
        let mut r = row![].align_y(Alignment::Center);
        if let Some(edge) = self.edge {
            r = r.push(
                container(Space::new())
                    .width(3)
                    .height(CONFLICT_ROW_H)
                    .style(theme::filled(edge)),
            );
        }
        if let Some(l) = self.leading {
            r = r.push(container(l).padding(Padding::from([0.0, 4.0])));
        }
        r = r.push(
            container(
                text(self.num.map_or(String::new(), |n| n.to_string()))
                    .size(12)
                    .font(theme::MONO)
                    .color(colors::line_no()),
            )
            .width(40)
            .padding(Padding {
                right: 10.0,
                ..Padding::ZERO
            })
            .align_right(40),
        );
        r = r.push(
            container(
                text(self.content.to_string())
                    .size(12)
                    .font(theme::MONO)
                    .color(self.fg)
                    .wrapping(Wrapping::None),
            )
            .width(Fill)
            .clip(true),
        );
        if let Some(t) = self.trailing {
            r = r.push(container(t).padding(Padding::from([0.0, 4.0])));
        }
        let bg = self.bg;
        container(r)
            .height(CONFLICT_ROW_H)
            .center_y(CONFLICT_ROW_H)
            .width(Fill)
            .style(move |_: &Theme| container::Style {
                background: bg.map(Background::Color),
                ..container::Style::default()
            })
            .into()
    }
}

fn arrow<'a>(label: &'static str, color: Color, fg: Color, msg: Message) -> Element<'a, Message> {
    button(container(text(label).size(13).font(theme::MONO_BOLD).color(fg)).center(Fill))
        .width(28)
        .height(18)
        .padding(0)
        .style(move |_: &Theme, status| button::Style {
            background: Some(
                if matches!(status, button::Status::Hovered | button::Status::Pressed) {
                    alpha(color, 0.85)
                } else {
                    color
                }
                .into(),
            ),
            border: Border::default().rounded(theme::RADIUS),
            ..button::Style::default()
        })
        .on_press(msg)
        .into()
}

/// Column with a 1 px border on its right (the cells keep their own backgrounds).
fn with_right_border<'a>(col: Element<'a, Message>, bg: Color) -> Element<'a, Message> {
    container(container(col).width(Fill).style(theme::filled(bg)))
        .padding(Padding {
            right: 1.0,
            ..Padding::ZERO
        })
        .width(Length::FillPortion(1))
        .style(theme::divider)
        .into()
}

fn columns_toolbar<'a>(app: &'a App, m: &'a MergeState) -> Element<'a, Message> {
    let fi = app.conflict_file;
    let mut chips = row![].spacing(8);
    for (i, f) in m.files.iter().enumerate() {
        chips = chips.push(
            button(
                row![
                    text(f.path.as_str()).size(12).font(theme::MONO),
                    text(format!("{}/{}", f.resolved_count(), f.block_count()))
                        .size(12)
                        .font(theme::MONO)
                        .color(theme::p().text_2),
                ]
                .spacing(8)
                .height(Fill)
                .align_y(Alignment::Center),
            )
            .height(theme::CONTROL_M)
            .padding(Padding::from([0.0, 10.0]))
            .style(theme::button_chip(i == fi))
            .on_press(Message::ConflictSelectFile(i)),
        );
    }
    let count = m.files.get(fi).map_or(0, ConflictFile::block_count);
    let nav = row![
        text(i18n::tr(
            "Previous / next conflict",
            "Conflit précédent / suivant",
        ))
        .size(12)
        .color(theme::p().text_muted)
        .wrapping(Wrapping::None),
        tip(
            flat_icon_button(
                "↑",
                theme::CONTROL_M,
                (app.conflict_cursor > 0).then_some(Message::ConflictNav(-1))
            ),
            i18n::tr("Previous conflict", "Conflit précédent")
        ),
        tip(
            flat_icon_button(
                "↓",
                theme::CONTROL_M,
                (app.conflict_cursor + 1 < count).then_some(Message::ConflictNav(1))
            ),
            i18n::tr("Next conflict", "Conflit suivant")
        ),
    ]
    .spacing(4)
    .align_y(Alignment::Center);
    container(
        row![container(chips.wrap().vertical_spacing(8)).width(Fill), nav]
            .spacing(16)
            .align_y(Alignment::Center),
    )
    .padding(Padding::from([8.0, theme::PAD_X]))
    .width(Fill)
    .into()
}

fn columns<'a>(app: &'a App, m: &'a MergeState) -> Element<'a, Message> {
    let fi = app.conflict_file;
    let toolbar = columns_toolbar(app, m);
    let Some(file) = m.files.get(fi) else {
        return column![
            toolbar,
            hline(),
            container(
                text(i18n::tr(
                    "No conflicted files.",
                    "Aucun fichier en conflit."
                ))
                .size(13)
                .color(theme::p().text_2)
            )
            .center(Fill)
        ]
        .into();
    };
    if let Some(reason) = &file.unsupported {
        return column![
            toolbar,
            hline(),
            container(
                text(format!("{} : {reason}", file.path))
                    .size(13)
                    .color(colors::pending_text())
            )
            .center(Fill)
        ]
        .into();
    }

    let mut left = column![];
    let mut mid = column![];
    let mut right = column![];
    let (mut ln, mut rn, mut mn) = (1usize, 1usize, 1usize);
    let mut block_no = 0usize;
    for seg in &file.segments {
        match seg {
            Segment::Common(lines) => {
                for l in lines {
                    let t = bare(l);
                    left = left.push(Cell::plain(Some(ln), t, theme::p().text_2).view());
                    mid = mid.push(
                        Cell {
                            edge: Some(Color::TRANSPARENT),
                            ..Cell::plain(Some(mn), t, theme::p().text_2)
                        }
                        .view(),
                    );
                    right = right.push(Cell::plain(Some(rn), t, theme::p().text_2).view());
                    ln += 1;
                    mn += 1;
                    rn += 1;
                }
            }
            Segment::Conflict(b) => {
                let result = b.result();
                let h = b.height().max(result.len()).max(1);
                let used_o = b.choice.contains(&Side::Ours);
                let used_t = b.choice.contains(&Side::Theirs);
                for i in 0..h {
                    let first = i == 0;
                    // Mine.
                    let (t, num, bg) = match b.ours.get(i) {
                        Some(l) => (
                            bare(l),
                            Some(ln + i),
                            if used_o {
                                colors::ours_used_bg()
                            } else {
                                colors::ours_bg()
                            },
                        ),
                        None => ("", None, theme::p().diff_blank_bg),
                    };
                    left = left.push(
                        Cell {
                            bg: Some(bg),
                            trailing: (first && !used_o).then(|| {
                                tip(
                                    arrow(
                                        "→",
                                        colors::ours(),
                                        theme::p().primary_text,
                                        Message::ConflictSend(fi, block_no, Side::Ours),
                                    ),
                                    i18n::tr(
                                        "Send ours to result",
                                        "Envoyer ma version dans le résultat",
                                    ),
                                )
                            }),
                            ..Cell::plain(
                                num,
                                t,
                                if used_o {
                                    theme::p().text_muted
                                } else {
                                    colors::ours_text()
                                },
                            )
                        }
                        .view(),
                    );
                    // Theirs.
                    let (t, num, bg) = match b.theirs.get(i) {
                        Some(l) => (
                            bare(l),
                            Some(rn + i),
                            if used_t {
                                colors::theirs_used_bg()
                            } else {
                                colors::theirs_bg()
                            },
                        ),
                        None => ("", None, theme::p().diff_blank_bg),
                    };
                    right = right.push(
                        Cell {
                            bg: Some(bg),
                            leading: (first && !used_t).then(|| {
                                tip(
                                    arrow(
                                        "←",
                                        colors::theirs(),
                                        colors::theirs_fg(),
                                        Message::ConflictSend(fi, block_no, Side::Theirs),
                                    ),
                                    i18n::tr(
                                        "Send theirs to result",
                                        "Envoyer leur version dans le résultat",
                                    ),
                                )
                            }),
                            ..Cell::plain(
                                num,
                                t,
                                if used_t {
                                    theme::p().text_muted
                                } else {
                                    colors::theirs_text()
                                },
                            )
                        }
                        .view(),
                    );
                    // Result.
                    let cell = if b.is_resolved() {
                        let reset = first.then(|| {
                            tip(
                                button(
                                    container(text(i18n::tr("Reset", "Réinitialiser")).size(11))
                                        .center_y(Fill),
                                )
                                .height(18)
                                .padding(Padding::from([0.0, 8.0]))
                                .style(theme::button_secondary)
                                .on_press(Message::ConflictChoose(fi, block_no, Choice::Reset)),
                                i18n::tr(
                                    "Clear result for this block",
                                    "Vider le résultat de ce bloc",
                                ),
                            )
                        });
                        match result.get(i) {
                            Some((s, l)) => Cell {
                                bg: Some(colors::result_bg()),
                                edge: Some(side_color(*s)),
                                trailing: reset,
                                ..Cell::plain(Some(mn + i), bare(l), colors::result_text())
                            },
                            None => Cell {
                                edge: Some(Color::TRANSPARENT),
                                trailing: reset,
                                ..Cell::plain(
                                    None,
                                    if result.is_empty() && first {
                                        i18n::tr("(no lines)", "(aucune ligne)")
                                    } else {
                                        ""
                                    },
                                    theme::p().text_muted,
                                )
                            },
                        }
                    } else {
                        Cell {
                            bg: Some(colors::pending_bg()),
                            edge: Some(colors::yellow()),
                            ..Cell::plain(
                                None,
                                if first {
                                    i18n::tr(
                                        "⟨ unresolved: choose → or ← ⟩",
                                        "⟨ à résoudre : choisis → ou ← ⟩",
                                    )
                                } else {
                                    ""
                                },
                                colors::pending_text(),
                            )
                        }
                    };
                    mid = mid.push(cell.view());
                }
                ln += b.ours.len();
                rn += b.theirs.len();
                mn += result.len();
                block_no += 1;
            }
        }
    }

    let head =
        |label: String, color: Color, extra: String, extra_font: Font| -> Element<'a, Message> {
            container(
                row![
                    container(
                        text(label)
                            .size(11)
                            .font(theme::SANS_SEMIBOLD)
                            .color(color)
                            .wrapping(Wrapping::None),
                    )
                    .width(Fill)
                    .clip(true),
                    text(extra)
                        .size(11)
                        .font(extra_font)
                        .color(theme::p().text_muted)
                        .wrapping(Wrapping::None),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            )
            .padding(Padding::from([0.0, 12.0]))
            .height(theme::COLUMN_HEADER_H)
            .center_y(theme::COLUMN_HEADER_H)
            .width(Fill)
            .style(theme::block_header)
            .into()
        };
    let heads = row![
        with_right_border(
            head(
                format!("{} · {}", i18n::tr("OURS", "MA VERSION"), m.ours_name),
                colors::ours(),
                m.ours_short.clone(),
                theme::MONO
            ),
            theme::p().block_header_bg
        ),
        with_right_border(
            head(
                i18n::tr(
                    "RESULT · WHAT WILL BE WRITTEN",
                    "RÉSULTAT · CE QUI SERA ÉCRIT",
                )
                .to_string(),
                colors::green(),
                format!(
                    "{} / {} {}",
                    file.resolved_count(),
                    file.block_count(),
                    i18n::tr("resolved", "résolus")
                ),
                theme::SANS
            ),
            theme::p().block_header_bg
        ),
        container(head(
            format!("{} · {}", i18n::tr("THEIRS", "LEUR VERSION"), m.theirs_name),
            colors::theirs(),
            m.theirs_short.clone(),
            theme::MONO
        ))
        .width(Length::FillPortion(1)),
    ];
    let body = scrollable(row![
        with_right_border(left.into(), theme::p().app_bg),
        with_right_border(mid.into(), colors::column_result_bg()),
        container(right).width(Length::FillPortion(1)),
    ])
    .id(CONFLICT_ID)
    .direction(theme::vertical_scrollbar())
    .style(theme::scroll_style)
    .width(Fill)
    .height(Fill);
    column![toolbar, hline(), heads, hline(), body].into()
}
