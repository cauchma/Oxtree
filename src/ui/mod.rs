//! Views. One file per screen or panel; `view` assembles them.

mod branch_popup;
pub(crate) mod changes;
mod commit_list;
mod conflicts;
pub(crate) mod console;
pub(crate) mod detail;
pub(crate) use detail::wip_files;
mod graph_canvas;
mod icons;
mod merge_bar;
mod minimap;
mod pr;
mod projects;
mod rules;
mod search;
mod settings;
pub(crate) mod sidebar;
mod spinner;
mod stash;
mod worktrees;

use iced::widget::text::Wrapping;
use iced::widget::{
    Space, button, checkbox, column, container, mouse_area, opaque, row, sensor, stack, text,
    tooltip,
};
use iced::{Alignment, Element, Fill, Length, Padding, mouse};

use crate::app::{App, LoadState, Loaded, Message, NoticeAction, PopupMsg, RunMsg, StashMsg};
use crate::branch::SwitchTarget;
use crate::cancel::Running;
use crate::format;
use crate::i18n;
use crate::remote::RemoteOp;
use crate::repo::{HeadState, RefInfo, RefKind};
use crate::sizes::{self, Divider};
use crate::theme;
use icons::{Icon, icon};

/// Height of the panels between the bars (detail panel, list, diff).
pub fn panel_height(app: &App) -> f32 {
    let search = if app.search.open {
        theme::SEARCH_BAR_H + 1.0
    } else {
        0.0
    };
    // Merge in progress: banner above the main screen.
    let banner = if app.merge.is_some() {
        theme::BAR_H + 1.0
    } else {
        0.0
    };
    let notice = match notice_height(app) {
        0.0 => 0.0,
        h => h + 1.0,
    };
    app.window.height
        - (theme::TOP_BAR_H + 1.0)
        - notice
        - banner
        - search
        - (theme::STATUS_H + 1.0)
        - console::docked_height(app)
}

/// Height of the result notice under the top bar (0 when there is none): one
/// bar, or two when git's output is shown under the headline.
pub fn notice_height(app: &App) -> f32 {
    if let Some((_, run)) = app.running_shown() {
        // The room of the notice it replaces, if any: nothing moves.
        let tall = run.stuck()
            || app
                .remote_notice
                .as_ref()
                .is_some_and(|(_, msg)| !notice_parts(msg).1.is_empty());
        return if tall { NOTICE_TALL_H } else { theme::BAR_H };
    }
    match &app.remote_notice {
        None => 0.0,
        Some((_, msg)) if notice_parts(msg).1.is_empty() => theme::BAR_H,
        Some(_) => NOTICE_TALL_H,
    }
}

/// Notice with git's output: headline (18 px line) and two 15 px lines.
const NOTICE_TALL_H: f32 = 64.0;

/// Most lines of a notice shown on hover when it is cut (the last ones).
const NOTICE_TIP_LINES: usize = 24;

/// A held notice (`App::hold_notice`): what runs, neutral (no ✓ nor ⚠), in
/// the room of the notice it replaces so that nothing moves.
fn notice_waiting<'a>(app: &App, label: &'a str) -> Element<'a, Message> {
    let bar = row![
        text(label)
            .size(13)
            .line_height(theme::lh(18.0))
            .color(theme::p().text_muted)
            .wrapping(Wrapping::None)
            .width(Fill),
        tip(
            flat_icon_button("✕", theme::CONTROL_S, Some(Message::DismissRemote)),
            i18n::tr("Close (Esc)", "Fermer (Échap)"),
        ),
    ]
    .spacing(8)
    .height(Fill)
    .align_y(Alignment::Center);
    container(bar)
        .padding(Padding::from([0.0, theme::PAD_X]))
        .height(notice_height(app))
        .width(Fill)
        .clip(true)
        .style(theme::filled(theme::p().panel_bg))
        .into()
}

/// "Cancel" for what runs: greyed out while git stops, back if it does not.
pub(crate) fn cancel_button<'a>(run: &Running, msg: RunMsg) -> Element<'a, Message> {
    let ready = !run.stopping() || run.stuck();
    labelled_button(
        if run.stuck() {
            i18n::tr("Try again", "Réessayer")
        } else {
            i18n::tr("Cancel", "Annuler")
        },
        theme::CONTROL_S,
        ready.then_some(Message::Run(msg)),
        theme::SANS_SEMIBOLD,
    )
    .style(theme::button_cancel)
    .into()
}

/// A remote operation that lasts: what runs, for how long, and "Cancel".
fn running_notice<'a>(app: &'a App, op: RemoteOp, run: &'a Running) -> Element<'a, Message> {
    let line = |label: String, color| {
        text(label)
            .size(13)
            .line_height(theme::lh(18.0))
            .color(color)
            .wrapping(Wrapping::None)
    };
    let mut lines = column![];
    if run.stuck() {
        lines = lines
            .push(line(
                i18n::tr("⚠ Could not stop git", "⚠ Impossible d'arrêter git").to_string(),
                theme::p().error_text,
            ))
            .push(
                text(i18n::tr(
                    "The operation is still running. You can try again.",
                    "L'opération continue. Vous pouvez réessayer.",
                ))
                .size(11)
                .line_height(theme::lh(15.0))
                .font(theme::MONO)
                .color(theme::p().text_muted)
                .wrapping(Wrapping::None),
            );
    } else {
        let label = if run.stopping() {
            match op {
                RemoteOp::Fetch => i18n::tr("Cancelling fetch…", "Annulation du fetch…"),
                RemoteOp::Pull => i18n::tr("Cancelling pull…", "Annulation du pull…"),
                RemoteOp::Push | RemoteOp::PushNew => {
                    i18n::tr("Cancelling push…", "Annulation du push…")
                }
                RemoteOp::PullRequest => i18n::tr(
                    "Cancelling the pull request…",
                    "Annulation de la pull request…",
                ),
                RemoteOp::DeleteBranch => {
                    i18n::tr("Cancelling the deletion…", "Annulation de la suppression…")
                }
            }
            .to_string()
        } else {
            run.label.clone()
        };
        lines = lines.push(line(label, theme::p().text_2));
    }
    let bar = row![
        container(lines).width(Fill).clip(true),
        text(run.clock())
            .size(12)
            .font(theme::MONO)
            .color(theme::p().text_muted)
            .wrapping(Wrapping::None),
        cancel_button(run, RunMsg::CancelRemote),
    ]
    .spacing(8)
    .height(Fill)
    .align_y(Alignment::Center);
    container(bar)
        .padding(Padding::from([0.0, theme::PAD_X]))
        .height(notice_height(app))
        .width(Fill)
        .style(theme::filled(if run.stuck() {
            theme::p().del_gutter
        } else {
            theme::p().panel_bg
        }))
        .into()
}

/// Headline and the last two lines of detail of a notice message.
fn notice_parts(msg: &str) -> (&str, Vec<&str>) {
    let mut lines = msg.lines().filter(|l| !l.trim().is_empty());
    let headline = lines.next().unwrap_or_default();
    let rest: Vec<&str> = lines.collect();
    let detail = rest[rest.len().saturating_sub(2)..].to_vec();
    (headline, detail)
}

/// Allowed range of the size behind `divider` for the current window.
pub fn size_bounds(app: &App, divider: Divider) -> (f32, f32) {
    // Only the detail split depends on the panel height (which depends on
    // the console height: asking it for the console would loop).
    let panel_h = if divider == Divider::DetailSplit {
        panel_height(app)
    } else {
        0.0
    };
    let (min, max) = sizes::bounds(divider, app.window, panel_h);
    if matches!(divider, Divider::Graph) {
        // The graph never takes the description's last 160 px; bounding the
        // size itself (not only the drawing) keeps dragging responsive.
        let cap = list_width(app) - 2.0 * theme::PAD_X - theme::COL_GAP - 160.0;
        return (min, max.min(cap).max(min));
    }
    (min, max)
}

/// Width of the commit list: the window minus the open side panels.
pub fn list_width(app: &App) -> f32 {
    let full = app.diff_full && app.selected.is_some();
    let side = if app.sidebar_open && !full {
        current_size(app, Divider::Sidebar) + theme::DIVIDER_HIT
    } else {
        0.0
    };
    let detail = if app.detail_open && (app.selected.is_some() || app.wip_selected) && !full {
        current_size(app, Divider::Detail) + theme::DIVIDER_HIT
    } else {
        0.0
    };
    app.window.width - side - detail
}

/// Size in use behind `divider`: the dragged one, else the default, kept in
/// bounds when the window changes.
pub fn current_size(app: &App, divider: Divider) -> f32 {
    let w = app.window.width;
    let s = &app.sizes;
    let value = match divider {
        Divider::Sidebar => s.sidebar.unwrap_or_else(|| theme::sidebar_width(w)),
        Divider::Detail => s.detail.unwrap_or_else(|| theme::detail_width(w)),
        Divider::DetailSplit => s.detail_top.unwrap_or_else(|| panel_height(app) * 0.55),
        Divider::DiffFiles => s.diff_files,
        Divider::Graph => s.graph.unwrap_or_else(|| {
            app.loaded()
                .map_or(theme::COL_GRAPH, |l| commit_list::auto_graph_width(app, l))
        }),
        Divider::Author => s.author,
        Divider::Commit => s.commit,
        Divider::Date => s.date,
        Divider::Console => s.console,
    };
    let (min, max) = size_bounds(app, divider);
    value.clamp(min, max)
}

/// The divider is hovered or dragged: its line is highlighted.
fn divider_active(app: &App, divider: Divider) -> bool {
    app.hovered_divider == Some(divider) || app.drag.is_some_and(|d| d.divider == divider)
}

/// Makes `content` a drag handle for `divider`: resize cursor, drag on press,
/// default size on double-click, highlight on hover.
fn resize_area<'a>(
    content: impl Into<Element<'a, Message>>,
    divider: Divider,
) -> Element<'a, Message> {
    mouse_area(content)
        .interaction(if divider.vertical() {
            mouse::Interaction::ResizingVertically
        } else {
            mouse::Interaction::ResizingHorizontally
        })
        .on_press(Message::DragStart(divider))
        .on_double_click(Message::ResetSize(divider))
        .on_enter(Message::DividerHover(Some(divider)))
        .on_exit(Message::DividerHover(None))
        .into()
}

/// Divider between two panels: a 1 px line (2 px, blue, when hovered or
/// dragged) in a `DIVIDER_HIT` px wide area.
pub(crate) fn panel_divider<'a>(app: &App, divider: Divider) -> Element<'a, Message> {
    let active = divider_active(app, divider);
    let color = if active {
        theme::p().link
    } else {
        theme::p().border
    };
    let thickness = if active { 2.0 } else { 1.0 };
    let hit = if divider.vertical() {
        container(
            container(Space::new())
                .width(Fill)
                .height(thickness)
                .style(theme::filled(color)),
        )
        .width(Fill)
        .height(theme::DIVIDER_HIT)
        .center_y(theme::DIVIDER_HIT)
    } else {
        container(
            container(Space::new())
                .width(thickness)
                .height(Fill)
                .style(theme::filled(color)),
        )
        .width(theme::DIVIDER_HIT)
        .height(Fill)
        .center_x(theme::DIVIDER_HIT)
    };
    resize_area(hit, divider)
}

/// Handle between two column headers: a short line in the column gap.
pub(crate) fn column_handle<'a>(app: &App, divider: Divider) -> Element<'a, Message> {
    let active = divider_active(app, divider);
    let line = container(Space::new())
        .width(if active { 2.0 } else { 1.0 })
        .height(14)
        .style(theme::filled(if active {
            theme::p().link
        } else {
            theme::p().control_border
        }));
    resize_area(
        container(line)
            .width(theme::COL_GAP)
            .height(Fill)
            .center_x(theme::COL_GAP)
            .center_y(Fill),
        divider,
    )
}

pub fn view(app: &App) -> Element<'_, Message> {
    let body: Element<'_, Message> = match &app.state {
        // Over any screen with the top bar, the welcome screen included.
        _ if app.rules_shown() => rules::view(app),
        _ if app.settings_open => settings::view(app),
        LoadState::Loading => centered(
            column![
                text(i18n::tr("Loading history…", "Chargement de l'historique…"))
                    .color(theme::p().text_2),
                text(app.path.to_string_lossy())
                    .size(12)
                    .font(theme::MONO)
                    .color(theme::p().text_muted),
            ]
            .spacing(8)
            .align_x(Alignment::Center)
            .into(),
        ),
        LoadState::Failed(err) => projects::view(app, Some(err)),
        LoadState::Ready(_) if app.projects_open => projects::view(app, None),
        LoadState::Ready(_) if app.pr_open => pr::view(app),
        LoadState::Ready(_) if app.changes_open => changes::view(app),
        LoadState::Ready(loaded) if app.conflicts_open && app.merge.is_some() => {
            // An editor that did not start, as on the other screens.
            let screen = column![
                conflicts::top_bar(
                    loaded,
                    app.conflicts_from_changes,
                    app.branch_busy || app.remote_busy == Some(RemoteOp::Pull),
                ),
                hline(),
                notice_slot(app),
                conflicts::view(app),
            ];
            // The confirmation veil covers the whole window, top bar included.
            let screen: Element<'_, Message> = match conflicts::confirmation_overlay(app) {
                Some(overlay) => stack![screen, overlay].into(),
                None => screen.into(),
            };
            // Same root as the other screens (a stack): going in and out of
            // this screen keeps the state of the graph (its scrolling).
            let screen = container(screen)
                .width(Fill)
                .height(Fill)
                .style(theme::app_bg);
            return stack![screen, Space::new()].into();
        }
        // The banner keeps its slot (empty without a merge): the graph below
        // keeps its state (scrolling) when it comes and goes.
        LoadState::Ready(loaded) => column![
            conflicts::merge_banner(app).unwrap_or_else(|| Space::new().into()),
            main_screen(app, loaded),
        ]
        .into(),
    };
    let screen = container(column![top_bar(app), hline(), notice_slot(app), body])
        .width(Fill)
        .height(Fill)
        .style(theme::app_bg);
    // The theme menu floats over the window, above the status bar. Its layer
    // is always there (empty when closed): the screen below keeps its state.
    // Screens with the status bar: the graph and Modifications.
    let with_status = matches!(app.state, LoadState::Ready(_))
        && !app.projects_open
        && !app.pr_open
        && !app.settings_open
        && !app.rules_shown();
    let menu: Element<'_, Message> = if app.theme_menu && with_status {
        theme_menu(app)
    } else if with_status {
        // The branch popup: the same layer (one menu at a time).
        branch_popup::layer(app).unwrap_or_else(|| Space::new().into())
    } else {
        Space::new().into()
    };
    // "Leave without saving?" of the rules editor covers the whole window.
    let veil: Element<'_, Message> =
        rules::leave_overlay(app).unwrap_or_else(|| Space::new().into());
    stack![screen, menu, veil].into()
}

fn centered(content: Element<'_, Message>) -> Element<'_, Message> {
    container(content).center(Fill).into()
}

pub(super) fn hline<'a, M: 'a>() -> Element<'a, M> {
    container(Space::new())
        .width(Fill)
        .height(1)
        .style(theme::divider)
        .into()
}

/// One choice of `segmented`.
pub(crate) struct Segment<'a> {
    pub icon: Option<fn(iced::Color) -> Icon>,
    pub label: &'a str,
    pub tip: Option<&'a str>,
    pub active: bool,
    pub on_press: Message,
}

/// Exclusive choices drawn as one control: a single light background (no
/// border), the chosen cell filled and outlined, a line between two cells
/// not chosen. Separate buttons read as separate actions (T-017). Its width
/// never changes with the choice (no bold word, the line's place always
/// kept), and its cells take the full height.
pub(crate) fn segmented(choices: Vec<Segment<'_>>, height: f32) -> Element<'_, Message> {
    let mut line = row![].height(Fill);
    let mut previous_active = true;
    for (i, c) in choices.into_iter().enumerate() {
        if i > 0 {
            let shown = !previous_active && !c.active;
            line = line.push(
                container(
                    container(Space::new())
                        .width(1)
                        .height(Fill)
                        .style(theme::filled(if shown {
                            theme::p().control_border
                        } else {
                            iced::Color::TRANSPARENT
                        })),
                )
                .height(Fill)
                .padding(Padding::from([5.0, 0.0])),
            );
        }
        previous_active = c.active;
        let color = if c.active {
            theme::p().text
        } else {
            theme::p().text_2
        };
        let mut content = row![].spacing(4).align_y(Alignment::Center);
        if let Some(make) = c.icon {
            content = content.push(icon(make(color), 14.0));
        }
        content = content.push(text(c.label).size(12).wrapping(Wrapping::None));
        let cell = button(container(content).center_y(Fill))
            .height(Fill)
            .padding(Padding::from([0.0, 8.0]))
            .style(theme::button_segment(c.active))
            .on_press(c.on_press);
        line = line.push(match c.tip {
            Some(t) => tip(cell, t),
            None => cell.into(),
        });
    }
    container(line)
        .height(height)
        .style(theme::segmented_frame)
        .into()
}

/// Tooltip with the app's style, below the element.
pub(crate) fn tip<'a, M: 'a>(
    content: impl Into<Element<'a, M>>,
    label: impl text::IntoFragment<'a>,
) -> Element<'a, M> {
    tip_at(content, label, tooltip::Position::Bottom, 0.0)
}

/// `tip` shown only after a pause on the element: a hint on a row hovered
/// in passing (the sidebar's branches) must not flash at every move.
pub(crate) fn tip_slow<'a, M: 'a>(
    content: impl Into<Element<'a, M>>,
    label: impl text::IntoFragment<'a>,
) -> Element<'a, M> {
    tip_slow_at(content, label, tooltip::Position::Bottom, 0.0)
}

/// `tip_slow` on that side of the element, `gap` px away from it.
pub(crate) fn tip_slow_at<'a, M: 'a>(
    content: impl Into<Element<'a, M>>,
    label: impl text::IntoFragment<'a>,
    position: tooltip::Position,
    gap: f32,
) -> Element<'a, M> {
    tooltip(
        content,
        container(text(label).size(12))
            .padding(Padding::from([4.0, 8.0]))
            .style(theme::tooltip_box),
        position,
    )
    .gap(gap)
    .delay(std::time::Duration::from_millis(700))
    .into()
}

/// "… and N more files" under a list cut at its first files.
pub(crate) fn more_files(more: usize) -> String {
    match (i18n::is_fr(), more) {
        (true, 1) => "… et 1 autre fichier".into(),
        (true, n) => format!("… et {n} autres fichiers"),
        (false, 1) => "… and 1 more file".into(),
        (false, n) => format!("… and {n} more files"),
    }
}

/// `tip` above the element, for the status bar: below it there is no room,
/// and iced pushes the tooltip back up over the element (issue #1).
pub(crate) fn tip_above<'a, M: 'a>(
    content: impl Into<Element<'a, M>>,
    label: impl text::IntoFragment<'a>,
) -> Element<'a, M> {
    tip_at(content, label, tooltip::Position::Top, 6.0)
}

fn tip_at<'a, M: 'a>(
    content: impl Into<Element<'a, M>>,
    label: impl text::IntoFragment<'a>,
    position: tooltip::Position,
    gap: f32,
) -> Element<'a, M> {
    tooltip(
        content,
        container(text(label).size(12))
            .padding(Padding::from([4.0, 8.0]))
            .style(theme::tooltip_box),
        position,
    )
    .gap(gap)
    .into()
}

/// Secondary button with a text label: `height` px high (`CONTROL_L` / `_M` /
/// `_S`), label centred vertically and never wrapped. Restyle it with `.style`.
pub(crate) fn text_button<'a, M: Clone + 'a>(
    label: impl text::IntoFragment<'a>,
    height: f32,
    msg: Option<M>,
) -> button::Button<'a, M> {
    labelled_button(label, height, msg, theme::SANS).style(theme::button_secondary)
}

/// Primary (orange) button: `text_button` in semibold.
pub(crate) fn primary_button<'a, M: Clone + 'a>(
    label: impl text::IntoFragment<'a>,
    height: f32,
    msg: Option<M>,
) -> button::Button<'a, M> {
    labelled_button(label, height, msg, theme::SANS_SEMIBOLD).style(theme::button_primary)
}

fn labelled_button<'a, M: Clone + 'a>(
    label: impl text::IntoFragment<'a>,
    height: f32,
    msg: Option<M>,
    font: iced::Font,
) -> button::Button<'a, M> {
    let (size, pad) = if height >= theme::CONTROL_L {
        (13, 14.0)
    } else if height >= theme::CONTROL_M {
        (13, 12.0)
    } else {
        (12, 10.0)
    };
    button(
        container(text(label).size(size).font(font).wrapping(Wrapping::None))
            .height(Fill)
            .center_y(Fill),
    )
    .height(height)
    .padding(Padding::from([0.0, pad]))
    .on_press_maybe(msg)
}

/// Side padding of Fetch, Pull and Push: more than the other buttons, for the
/// arc shown while they run.
const SYNC_PAD: f32 = 16.0;

/// `text_button` (or `primary_button`) of the operation that runs: disabled,
/// with a turning arc before its label (greyed out only, it looked frozen).
/// As wide as at rest (`SYNC_PAD`), so that nothing moves.
fn running_button<'a>(label: String, primary: bool) -> button::Button<'a, Message> {
    const ARC: f32 = 10.0;
    const GAP: f32 = 4.0;
    let font = if primary {
        theme::SANS_SEMIBOLD
    } else {
        theme::SANS
    };
    let content = row![
        // One pixel up: in the middle of the letters, not of their line.
        container(spinner::spinner(ARC, theme::p().primary)).padding(Padding::ZERO.bottom(2.0)),
        text(label).size(13).font(font).wrapping(Wrapping::None),
    ]
    .spacing(GAP)
    .align_y(Alignment::Center);
    button(container(content).height(Fill).center_y(Fill))
        .height(theme::CONTROL_M)
        .padding(Padding::from([0.0, SYNC_PAD - (ARC + GAP) / 2.0]))
        .style(if primary {
            theme::button_primary
        } else {
            theme::button_secondary
        })
}

/// Way back to the graph: flat, an arrow and a label, like the project and
/// branch buttons of the top bar (issue #8: no more bordered "← …" button).
pub(crate) fn back_button<'a, M: Clone + 'static>(label: &'a str, msg: M) -> Element<'a, M> {
    back_button_hint(
        label,
        i18n::tr("Back to graph (Esc)", "Revenir au graphe (Échap)"),
        msg,
    )
}

/// `back_button` with its own tooltip (another destination than the graph).
pub(crate) fn back_button_hint<'a, M: Clone + 'static>(
    label: &'a str,
    hint: &'a str,
    msg: M,
) -> Element<'a, M> {
    tip(
        button(
            row![
                icon(Icon::Back, 14.0),
                text(label)
                    .size(13)
                    .color(theme::p().text_2)
                    .wrapping(Wrapping::None),
            ]
            .spacing(6)
            .height(Fill)
            .align_y(Alignment::Center),
        )
        .height(theme::CONTROL_M)
        .padding(Padding {
            top: 0.0,
            right: 10.0,
            bottom: 0.0,
            left: 6.0,
        })
        .style(theme::button_item(false))
        .on_press(msg),
        hint,
    )
}

/// Square flat icon button (✕, previous / next…), `size` px wide and high.
pub(crate) fn flat_icon_button<'a, M: Clone + 'a>(
    label: &'a str,
    size: f32,
    msg: Option<M>,
) -> button::Button<'a, M> {
    // Disabled: a muted glyph, so that it does not look clickable.
    let color = if msg.is_some() {
        theme::p().text_2
    } else {
        theme::p().text_muted
    };
    button(container(text(label).size(12).font(theme::MONO).color(color)).center(Fill))
        .width(size)
        .height(size)
        .padding(0)
        .style(theme::button_item(false))
        .on_press_maybe(msg)
}

/// Repository: folder name in front, its parent muted, full path on hover.
pub(super) fn repo_label(l: &Loaded) -> Element<'_, Message> {
    tip(
        repo_label_fit(l, 320.0, usize::MAX),
        l.data.display_path.as_str(),
    )
}

/// `repo_label` in `parent_w` px for the parent folder (hidden under 8
/// characters) and at most `name_chars` characters for the name.
fn repo_label_fit(l: &Loaded, parent_w: f32, name_chars: usize) -> Element<'_, Message> {
    let parent_chars = (parent_w.min(320.0) / theme::mono_width(1, 12.0)).floor() as usize;
    let mut repo = row![].align_y(Alignment::Center);
    if parent_chars >= 8 {
        let mut parent = format::ellipsize_start(&l.repo_parent, parent_chars).into_owned();
        // Cut on a folder boundary: "…\Projects\", not "…p\Projects\".
        if let Some(rest) = parent.strip_prefix('…')
            && let Some(i) = rest.find(['/', '\\'])
            && i > 0
        {
            parent = format!("…{}", &rest[i..]);
        }
        repo = repo.push(
            text(parent)
                .size(12)
                .font(theme::MONO)
                .color(theme::p().text_muted)
                .wrapping(Wrapping::None),
        );
    }
    repo = repo.push(
        text(format::ellipsize(&l.repo_name, name_chars).into_owned())
            .size(14)
            .font(theme::SANS_SEMIBOLD)
            .color(theme::p().text)
            .wrapping(Wrapping::None),
    );
    repo.into()
}

/// What the top bar shows, by window width (see docs/DECISIONS.md).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Tier {
    /// Under 1180 px: short labels, parent folder only if there is room.
    S,
    /// 1180 to 1359 px.
    M,
    /// 1360 px and more: everything, shortcuts included.
    L,
}

impl Tier {
    fn of(width: f32) -> Tier {
        if width >= 1360.0 {
            Tier::L
        } else if width >= 1180.0 {
            Tier::M
        } else {
            Tier::S
        }
    }

    /// Characters kept for the branch and the repository names.
    fn caps(self) -> (usize, usize) {
        match self {
            Tier::L => (28, 24),
            Tier::M => (20, 20),
            Tier::S => (14, 18),
        }
    }
}

/// Estimated width of a label of `size` px: 0.6 em per character (exact for
/// JetBrains Mono; over Inter's width for a whole label, if not for every
/// capital).
pub(crate) fn label_w(label: &str, size: f32) -> f32 {
    theme::mono_width(label.chars().count(), size)
}

/// Vertical line between groups of the top bar: 1 px and 4 px on each side.
fn bar_separator<'a>() -> Element<'a, Message> {
    container(
        container(Space::new())
            .width(1)
            .height(24)
            .style(theme::divider),
    )
    .padding(Padding::from([0.0, 4.0]))
    .into()
}

/// Width of `bar_separator`.
const BAR_SEPARATOR_W: f32 = 9.0;

/// Right part of the top bar and its width (upper bound): it is laid out
/// first and keeps its width, whatever the window.
fn top_actions(app: &App, tier: Tier) -> (Element<'_, Message>, f32) {
    let loaded = app.loaded();
    let other_screen = app.changes_open || app.pr_open || app.projects_open || app.settings_open;
    // Every control of the bar is 28 px high, like the project and branch
    // buttons (issue #5); 13 px labels, 12 px paddings.
    let button_w = |label: &str| label_w(label, 13.0) + 24.0;
    let mut actions = row![].spacing(8).align_y(Alignment::Center);
    let mut width = 0.0;
    let mut count = 0;

    if loaded.is_some() {
        // Under Settings, the screen below is not the one shown.
        let changes_open = app.changes_open && !app.settings_open;
        let changes_word = i18n::tr("Changes", "Modifications");
        // Counted when the status is read (`App::change_count`): none before
        // the first read, after a failed one (bare repository…) or at 0.
        let counted = app.change_count.filter(|c| c.files > 0);
        let mut content = row![
            icon(Icon::Changes(theme::p().text_2), 14.0),
            text(changes_word)
                .size(13)
                .font(theme::SANS)
                .wrapping(Wrapping::None)
        ]
        .spacing(8)
        .height(Fill)
        .align_y(Alignment::Center);
        if let Some(c) = counted {
            content = content.push(
                container(
                    text(format::badge_count(c.files, c.conflicts > 0))
                        .size(theme::BADGE_TEXT)
                        .font(theme::MONO_BOLD)
                        .wrapping(Wrapping::None),
                )
                .height(theme::BADGE_H)
                .padding(Padding::from([0.0, 5.0]))
                .center_y(theme::BADGE_H)
                .style(theme::count_badge(c.conflicts > 0)),
            );
        }
        // Icon, label and the widest badge ("!99+"), always: the buttons
        // on the right do not move when the count appears or grows.
        let badge_w = label_w("!99+", theme::BADGE_TEXT) + 10.0;
        width += 14.0 + 8.0 + button_w(changes_word) + 8.0 + badge_w;
        count += 1;
        let hint = if changes_open {
            i18n::tr("Back to graph (Esc)", "Revenir au graphe (Échap)")
        } else {
            i18n::tr(
                "Modified files, staging and commit (Ctrl+Shift+G)",
                "Fichiers modifiés, staging et commit (Ctrl+Maj+G)",
            )
        };
        // Conflicts first; the exact count when the badge says "99+".
        let mut parts = Vec::new();
        if let Some(c) = counted.filter(|c| c.conflicts > 0) {
            parts.push(format::plural(
                c.conflicts,
                "conflicted file",
                "conflicted files",
                "fichier en conflit",
                "fichiers en conflit",
            ));
        }
        parts.push(hint.to_string());
        if let Some(c) = counted.filter(|c| c.files > 99) {
            parts.push(format::plural(
                c.files,
                "modified file",
                "modified files",
                "fichier modifié",
                "fichiers modifiés",
            ));
        }
        let hint = parts.join(" · ");
        actions = actions.push(tip(
            button(content)
                .height(theme::CONTROL_M)
                .padding(Padding::from([0.0, 12.0]))
                .style(theme::button_toggle(changes_open))
                .on_press(if changes_open {
                    Message::CloseChanges
                } else {
                    Message::OpenChanges
                }),
            hint,
        ));

        // Merge bar (T-014): a toggle, pressed while the bar is open.
        let merge_open = app.merge_bar.is_some() && !other_screen;
        let merge_word = i18n::tr("Merge…", "Merge…");
        let blocked = app.merge_bar_blocked();
        let merge_hint = blocked.clone().unwrap_or_else(|| {
            if merge_open {
                i18n::tr(
                    "Close the merge bar (Esc)",
                    "Fermer la barre de merge (Échap)",
                )
                .to_string()
            } else {
                // What the click opens with.
                let fr = i18n::is_fr();
                match app.merge_opening() {
                    (source, _) if !source.is_empty() => {
                        let s = crate::app::short_ref(&source);
                        if fr {
                            format!("Merger {s} dans une autre branche (Ctrl+Maj+M)")
                        } else {
                            format!("Merge {s} into another branch (Ctrl+Shift+M)")
                        }
                    }
                    (_, Some(t)) if fr => format!("Merger une branche dans {t} (Ctrl+Maj+M)"),
                    (_, Some(t)) => format!("Merge a branch into {t} (Ctrl+Shift+M)"),
                    (_, None) => i18n::tr(
                        "Merge a branch into another (Ctrl+Shift+M)",
                        "Merger une branche dans une autre (Ctrl+Maj+M)",
                    )
                    .to_string(),
                }
            }
        });
        let merge_icon = if blocked.is_some() {
            theme::p().text_muted
        } else {
            theme::p().text_2
        };
        let merge_msg = blocked.is_none().then_some(Message::ToggleMergeBar);
        width += 14.0 + 8.0 + button_w(merge_word);
        let merge_button = button(
            row![
                icon(Icon::Merge(merge_icon), 14.0),
                text(merge_word).size(13).wrapping(Wrapping::None)
            ]
            .spacing(8)
            .height(Fill)
            .align_y(Alignment::Center),
        )
        .height(theme::CONTROL_M)
        .padding(Padding::from([0.0, 12.0]));
        count += 1;
        actions = actions.push(tip(
            merge_button
                .style(theme::button_toggle(merge_open))
                .on_press_maybe(merge_msg),
            merge_hint,
        ));

        // A toggle: shown pressed while the search bar is open; label only
        // in tier L, icon only below (like the gear), so that « Merge… »
        // keeps its label and the identity its minimum at 1180 px.
        let open = app.search.open && !other_screen;
        let search_word = i18n::tr("Search", "Rechercher");
        let search_button = if tier == Tier::L {
            width += 14.0 + 8.0 + button_w(search_word) + 8.0 + label_w("Ctrl+F", 11.0);
            button(
                row![
                    icon(Icon::Search(theme::p().text_2), 14.0),
                    text(search_word).wrapping(Wrapping::None),
                    text("Ctrl+F")
                        .size(11)
                        .font(theme::MONO)
                        .color(theme::p().text_muted)
                        .wrapping(Wrapping::None)
                ]
                .spacing(8)
                .height(Fill)
                .align_y(Alignment::Center),
            )
            .height(theme::CONTROL_M)
            .padding(Padding::from([0.0, 12.0]))
        } else {
            width += theme::CONTROL_M;
            button(container(icon(Icon::Search(theme::p().text_2), 16.0)).center(Fill))
                .width(theme::CONTROL_M)
                .height(theme::CONTROL_M)
                .padding(0)
        };
        count += 1;
        actions = actions.push(tip(
            search_button
                .style(theme::button_toggle(open))
                .on_press(Message::ToggleSearch),
            if open {
                i18n::tr("Close search (Esc)", "Fermer la recherche (Échap)")
            } else {
                i18n::tr("Search (Ctrl+F)", "Rechercher (Ctrl+F)")
            },
        ));

        // Sync group, after a separator.
        actions = actions.push(bar_separator());
        width += BAR_SEPARATOR_W;
        count += 1;
    }

    let head_ref = loaded.and_then(|l| {
        l.data
            .refs
            .iter()
            .find(|r| r.is_head && r.kind == RefKind::Local)
    });
    let ahead = head_ref.and_then(|r| r.ahead_behind).map_or(0, |(a, _)| a);
    // A branch that is not on the remote yet: Push publishes it.
    let needs_publish = head_ref.is_some_and(|r| r.upstream.is_none());
    let push_label = if needs_publish {
        i18n::tr("Publish", "Publish").to_string()
    } else if ahead > 0 {
        format!("Push ↑{ahead}")
    } else {
        "Push".to_string()
    };
    let busy = app.remote_busy;
    // Not during a branch switch either: a Pull would move the wrong branch.
    let enabled = loaded.is_some() && busy.is_none() && !app.branch_busy;
    // Only one action is highlighted: Push, when there is something to push.
    let sync_button = |op: RemoteOp, label: String, primary: bool, hint: &'static str| {
        let running = busy.is_some_and(|b| b.label() == op.label());
        let msg = enabled.then_some(Message::RemoteRun(op));
        tip(
            if running {
                running_button(label, primary)
            } else if primary {
                primary_button(label, theme::CONTROL_M, msg).padding(Padding::from([0.0, SYNC_PAD]))
            } else {
                text_button(label, theme::CONTROL_M, msg).padding(Padding::from([0.0, SYNC_PAD]))
            },
            if (busy.is_some() || app.branch_busy) && !running {
                i18n::tr(
                    "An operation is already in progress…",
                    "Une opération est déjà en cours…",
                )
            } else {
                hint
            },
        )
    };
    width += button_w("Fetch") + button_w("Pull") + button_w(&push_label) + 1.0;
    width += 3.0 * 2.0 * (SYNC_PAD - 12.0);
    count += 3;
    actions = actions
        .push(sync_button(
            RemoteOp::Fetch,
            "Fetch".into(),
            false,
            i18n::tr(
                "Fetch changes from remote (prunes deleted branches)",
                "Fetch depuis le remote (retire les branches supprimées)",
            ),
        ))
        .push(sync_button(
            RemoteOp::Pull,
            "Pull".into(),
            false,
            i18n::tr(
                "Fetch and fast-forward current branch (no merge)",
                "Pull de la branche courante, en fast-forward seulement (sans merge)",
            ),
        ))
        .push(sync_button(
            RemoteOp::Push,
            push_label,
            ahead > 0 || needs_publish,
            if needs_publish {
                i18n::tr(
                    "Publish current branch to remote",
                    "Premier push de la branche courante, qui définit son upstream (git push -u)",
                )
            } else {
                i18n::tr(
                    "Push commits of current branch",
                    "Push des commits de la branche courante",
                )
            },
        ));
    let pr_label = if tier == Tier::S {
        "PR"
    } else {
        "Pull request"
    };
    width += button_w(pr_label);
    count += 1;
    actions = actions.push(tip(
        text_button(
            pr_label,
            theme::CONTROL_M,
            enabled.then_some(Message::OpenPr),
        ),
        i18n::tr(
            "Create a GitHub pull request for the current branch",
            "Créer une pull request GitHub pour la branche courante",
        ),
    ));
    // Settings, last and never hidden (any tier, with or without a
    // repository): a square bordered button like its neighbours, 8 px after
    // Pull request (a flat icon behind a separator looked detached). Room
    // for T-012's editor choice is on that screen, not here.
    actions = actions.push(tip(
        button(container(icon(Icon::Gear, 16.0)).center(Fill))
            .width(theme::CONTROL_M)
            .height(theme::CONTROL_M)
            .padding(0)
            .style(theme::button_toggle(app.settings_open))
            .on_press(Message::ToggleSettings),
        if app.settings_open {
            i18n::tr("Close settings (Esc)", "Fermer les réglages (Échap)")
        } else {
            i18n::tr("Settings (Ctrl+,)", "Réglages (Ctrl+,)")
        },
    ));
    width += theme::CONTROL_M;
    count += 1;
    width += 8.0 * (count - 1) as f32;
    (actions.into(), width)
}

/// Left edge of the identity (project button) in the top bar: padding,
/// sidebar button, gap, logo, gap.
pub(crate) const IDENTITY_X: f32 = theme::PAD_X + theme::CONTROL_M + 12.0 + 18.0 + 12.0;

/// Top bar identity without its two names: gap, branch icon, gap and
/// paddings, gap and chevron of the branch button, project switcher
/// paddings, gap and chevron.
const IDENTITY_FIXED_W: f32 = 12.0 + 14.0 + 8.0 + 20.0 + 8.0 + 12.0 + 20.0 + 8.0 + 12.0;

/// Characters kept for the branch and the repository names: the tier's caps
/// (`caps`), cut further, the longer first and down to 8 each, so that both
/// buttons fit in `room` (the actions keep their width: in French, at the
/// narrowest window, long names would be clipped otherwise).
fn identity_caps(
    (branch_cap, name_cap): (usize, usize),
    (branch_len, name_len): (usize, usize),
    room: f32,
) -> (usize, usize) {
    const MIN: usize = 8;
    let mut branch = branch_len.min(branch_cap);
    let mut name = name_len.min(name_cap);
    let fits = |b: usize, n: usize| {
        theme::mono_width(b, 13.0) + theme::mono_width(n, 14.0) + IDENTITY_FIXED_W <= room
    };
    while !fits(branch, name) && (branch > MIN || name > MIN) {
        if branch >= name && branch > MIN || name <= MIN {
            branch -= 1;
        } else {
            name -= 1;
        }
    }
    (branch, name)
}

fn top_bar(app: &App) -> Element<'_, Message> {
    let tier = Tier::of(app.window.width);
    let toggle = tip(
        button(container(icon(Icon::Sidebar, 16.0)).center(Fill))
            .width(theme::CONTROL_M)
            .height(theme::CONTROL_M)
            .padding(0)
            .style(theme::button_item(app.sidebar_open))
            .on_press(Message::ToggleSidebar),
        if app.sidebar_open {
            i18n::tr("Hide branches (Ctrl+B)", "Masquer les branches (Ctrl+B)")
        } else {
            i18n::tr("Show branches (Ctrl+B)", "Afficher les branches (Ctrl+B)")
        },
    );
    let (actions, actions_w) = top_actions(app, tier);
    // Room left for the repository and the branch: the window minus the
    // paddings, the sidebar button, the logo, three gaps and the actions.
    let room =
        app.window.width - 2.0 * theme::PAD_X - theme::CONTROL_M - 18.0 - 3.0 * 12.0 - actions_w;

    let mut identity = row![].spacing(12).align_y(Alignment::Center);
    if let Some(l) = app.loaded() {
        let full = match &l.data.head {
            HeadState::Branch { name, .. } | HeadState::Unborn { name } => name.clone(),
            HeadState::Detached { target } => format!(
                "{} {}",
                i18n::tr("detached", "détachée"),
                l.data.commits[*target].short
            ),
        };
        let (branch_chars, name_chars) = identity_caps(
            tier.caps(),
            (full.chars().count(), l.repo_name.chars().count()),
            room,
        );
        let shown = format::ellipsize(&full, branch_chars).into_owned();
        let name = format::ellipsize(&l.repo_name, name_chars);
        // Branch button: icon, gap, label, 10 px paddings. Project button:
        // 10 px paddings, gap and chevron.
        let head_w = 14.0 + 8.0 + label_w(&shown, 13.0) + 8.0 + 12.0 + 20.0;
        let switcher_w = 20.0 + 8.0 + 12.0;
        let parent_w = room - label_w(&name, 14.0) - 12.0 - head_w - switcher_w;
        let switcher = button(
            row![
                repo_label_fit(l, parent_w, name_chars),
                icon(Icon::Chevron, 12.0)
            ]
            .spacing(8)
            .height(Fill)
            .align_y(Alignment::Center),
        )
        .height(theme::CONTROL_M)
        .padding(Padding::from([0.0, 10.0]))
        .style(theme::button_item(app.projects_open && !app.settings_open))
        .on_press(if app.projects_open && !app.settings_open {
            Message::CloseProjects
        } else {
            Message::OpenProjects
        });
        // Its width, read from the layout, places the branch popup under
        // the branch button that follows (no text width estimate).
        identity = identity.push(
            sensor(tip(
                switcher,
                format!(
                    "{} · {}",
                    l.data.display_path,
                    i18n::tr("Switch project (Ctrl+O)", "Changer de projet (Ctrl+O)")
                ),
            ))
            .on_resize(|s| Message::BranchPopup(PopupMsg::Anchor(s.width))),
        );
        // Current branch: opens the branch selector (pressed while open).
        let open = app.branch_popup.is_some();
        let head = button(
            row![
                icon(Icon::Branch, 14.0),
                text(shown)
                    .font(theme::MONO)
                    .color(theme::p().text)
                    .wrapping(Wrapping::None),
                icon(Icon::Chevron, 12.0),
            ]
            .spacing(8)
            .height(Fill)
            .align_y(Alignment::Center),
        )
        .height(theme::CONTROL_M)
        .padding(Padding::from([0.0, 10.0]))
        .style(theme::button_item(open))
        .on_press(Message::BranchPopup(PopupMsg::Toggle));
        identity = identity.push(tip(
            head,
            format!(
                "{full} · {}",
                i18n::tr(
                    "Switch branch or create one (Ctrl+Shift+B)",
                    "Switcher de branche ou en créer une (Ctrl+Maj+B)"
                )
            ),
        ));
    }

    // The identity takes what the actions leave, and is cut if needed: the
    // actions are never pushed out of the window.
    let bar = row![
        toggle,
        icon(Icon::Logo, 18.0),
        container(identity).width(Fill).clip(true),
        actions,
    ]
    .spacing(12)
    .align_y(Alignment::Center);
    container(bar)
        .padding(Padding::from([10.0, theme::PAD_X]))
        .width(Fill)
        .style(theme::panel)
        .into()
}

/// Actions on the highlighted branch, after the text of its bar: "Switch"
/// (hidden for the current branch and tags; disabled, with the reason on
/// hover, when it cannot start now; a question is brought into sight by
/// `ask_switch`). Room for more to its right.
/// Longest branch name shown whole in the highlight bar.
const BANNER_NAME_CHARS: usize = 40;

fn branch_actions<'a>(
    app: &App,
    bar: iced::widget::Row<'a, Message>,
    index: usize,
) -> iced::widget::Row<'a, Message> {
    let Some(plan) = app.switch_plan(index).filter(|p| !p.current) else {
        return bar;
    };
    // As the double-click: an open question is replaced, not a refusal.
    let blocked = app.switch_refused(&plan.target);
    let label = if app.switch_name.as_deref() == Some(plan.target.local()) {
        i18n::tr("Switching…", "Switch…")
    } else {
        i18n::tr("Switch", "Switch")
    };
    let msg = blocked.is_none().then_some(Message::SwitchBranch(index));
    let hint = blocked.unwrap_or_else(|| match (&plan.target, i18n::is_fr()) {
        (SwitchTarget::Track { local, remote_ref }, fr) => {
            let up = remote_ref
                .strip_prefix("refs/remotes/")
                .unwrap_or(remote_ref);
            if fr {
                format!("Créer {local} (upstream {up}) et switcher dessus")
            } else {
                format!("Create {local} (tracking {up}) and switch to it")
            }
        }
        // From a remote branch: the local branch it lands on.
        (SwitchTarget::Local { name } | SwitchTarget::New { local: name, .. }, true) => {
            format!("Switch vers «\u{a0}{name}\u{a0}» (double-clic sur la branche)")
        }
        (SwitchTarget::Local { name } | SwitchTarget::New { local: name, .. }, false) => {
            format!("Switch to \u{201c}{name}\u{201d} (double-click the branch)")
        }
    });
    bar.push(tip(text_button(label, theme::CONTROL_S, msg), hint))
}

fn branch_banner<'a>(app: &'a App, loaded: &'a Loaded) -> Option<Element<'a, Message>> {
    let h = app.highlight.as_ref()?;
    let r = loaded.data.refs.get(h.ref_index)?;
    let color = theme::lane_color(app.color_of(loaded, r.target));
    // An action bar: the actions follow the sentence, ✕ alone on the right.
    // Short of room, "other rows dimmed" goes first; the actions stay whole.
    let lead = i18n::tr("Highlighted branch:", "Branche mise en avant :");
    let dimmed = i18n::tr("other rows dimmed", "autres lignes estompées");
    let shown = crate::format::ellipsize(&r.name, BANNER_NAME_CHARS).into_owned();
    let small_button = |l: &str| label_w(l, 12.0) + 20.0;
    let switch_w = app
        .switch_plan(h.ref_index)
        .filter(|p| !p.current)
        .map_or(0.0, |_| small_button(i18n::tr("Switch", "Switch")) + 8.0);
    let needed = 2.0 * theme::PAD_X
        + label_w(lead, 12.0)
        + 8.0
        + theme::mono_width(shown.chars().count(), 11.0)
        + 14.0
        + 8.0
        + label_w(dimmed, 12.0)
        + 8.0
        + switch_w
        + small_button(i18n::tr("Merge…", "Merge…"))
        + 8.0
        + theme::CONTROL_S;
    let mut banner = row![
        text(lead)
            .size(12)
            .color(theme::p().text_2)
            .wrapping(Wrapping::None),
        // Cut (full name on hover).
        tip(
            container(
                text(shown)
                    .size(11)
                    .font(theme::MONO)
                    .wrapping(Wrapping::None)
            )
            .padding(Padding::from([1.0, 7.0]))
            .style(theme::label(color, false)),
            r.name.as_str(),
        ),
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    if needed <= list_width(app) {
        banner = banner.push(
            text(dimmed)
                .size(12)
                .color(theme::p().text_muted)
                .wrapping(Wrapping::None),
        );
    }
    // Same rule as the top bar's "Merge…".
    let merge_reason = app.merge_bar_blocked();
    let merge_msg =
        merge_reason
            .is_none()
            .then_some(Message::MergeBar(crate::app::MergeBarMsg::Open(
                h.ref_index,
            )));
    let merge_hint = merge_reason.unwrap_or_else(|| {
        if i18n::is_fr() {
            format!(
                "Merger {} dans une autre branche\u{a0}: choix de la cible et aperçu \
                 ensuite, rien n'est écrit avant le clic final",
                r.name
            )
        } else {
            format!(
                "Merge {} into another branch: pick the target and see a preview first, \
                 nothing is written before the final click",
                r.name
            )
        }
    });
    let banner = branch_actions(app, banner, h.ref_index)
        .push(tip(
            text_button(i18n::tr("Merge…", "Merge…"), theme::CONTROL_S, merge_msg),
            merge_hint,
        ))
        .push(Space::new().width(Fill))
        .push(tip(
            flat_icon_button(
                "✕",
                theme::CONTROL_S,
                (!app.switching).then_some(Message::ClearHighlight),
            ),
            i18n::tr("Clear highlight (Esc)", "Retirer la mise en avant (Échap)"),
        ));
    Some(
        container(banner)
            .padding(Padding::from([0.0, theme::PAD_X]))
            .height(theme::BAR_H)
            .center_y(theme::BAR_H)
            .width(Fill)
            .into(),
    )
}

fn main_screen<'a>(app: &'a App, loaded: &'a Loaded) -> Element<'a, Message> {
    // Every optional panel keeps its slot (an empty `Space` when hidden) so the
    // commit list stays at the same place in the widget tree and keeps its
    // scroll position when panels open or close.
    let empty = || -> Element<'a, Message> { Space::new().into() };

    // Panel widths: dragged by the user, else a share of the window; the list
    // gets the rest.
    let full = app.diff_full && app.selected.is_some();
    let show_side = app.sidebar_open && !full;
    let show_detail = app.detail_open
        && (app.selected.is_some()
            || app.wip_selected
            || app.stash_selected.is_some()
            || app.stash_form.as_ref().is_some_and(|f| !f.in_changes))
        && !full;
    let side_w = current_size(app, Divider::Sidebar);
    let detail_w = current_size(app, Divider::Detail);
    let cols = commit_list::columns(app, list_width(app));

    let banner = match &app.merge_bar {
        Some(b) => Some(merge_bar::bar(app, b, list_width(app))),
        None => branch_banner(app, loaded),
    };
    let (banner, banner_line) = match banner {
        Some(b) => (b, hline()),
        None => (empty(), empty()),
    };
    let list_col = column![
        banner,
        banner_line,
        commit_list::header(app, &cols),
        hline(),
        commit_list::list(app, loaded, &cols),
    ];

    let (side, side_line) = if show_side {
        (
            sidebar::panel(app, loaded, side_w),
            panel_divider(app, Divider::Sidebar),
        )
    } else {
        (empty(), empty())
    };
    let (detail, detail_line) = if show_detail {
        (
            if let Some(form) = app.stash_form.as_ref().filter(|f| !f.in_changes) {
                stash::form_panel(app, form, detail_w)
            } else if app.stash_selected.is_some() {
                stash::panel(app, loaded, detail_w)
            } else if app.wip_selected {
                detail::wip_panel(app, loaded, detail_w)
            } else {
                detail::panel(app, loaded, detail_w)
            },
            panel_divider(app, Divider::Detail),
        )
    } else {
        (empty(), empty())
    };
    // Full-window diff: the list stays in the tree (zero width) so it keeps
    // its scroll position.
    let list_width = if full { Length::Fixed(0.0) } else { Fill };
    let diff_view: Element<'a, Message> = if full {
        let files_w = current_size(app, Divider::DiffFiles);
        row![
            detail::diff_sidebar(app, loaded, files_w),
            panel_divider(app, Divider::DiffFiles),
            detail::diff_pane(
                app,
                detail::DiffIn::Full,
                app.window.width - files_w - theme::DIVIDER_HIT
            )
        ]
        .into()
    } else {
        empty()
    };
    let middle = row![
        side,
        side_line,
        container(list_col)
            .width(list_width)
            .height(Fill)
            .clip(true),
        detail_line,
        detail,
        diff_view,
    ];

    let (search_bar, search_line) = if app.search.open && !app.console.full {
        (search::bar(app), hline())
    } else {
        (empty(), empty())
    };
    let console_panel = if app.console.open {
        console::panel(app, loaded)
    } else {
        empty()
    };
    column![
        search_bar,
        search_line,
        container(middle)
            .height(console::screen_height(app))
            .clip(true),
        console_panel,
        hline(),
        status_bar(app, loaded),
    ]
    .into()
}

/// Bottom bar of the graph screen, also under the Modifications screen
/// (issue #11): sync state, counts, "branche courante seule", theme.
pub(super) fn status_bar<'a>(app: &'a App, loaded: &'a Loaded) -> Element<'a, Message> {
    let data = &loaded.data;
    let small = |s: String| {
        text(s)
            .size(12)
            .font(theme::MONO)
            .color(theme::p().text_muted)
            .wrapping(Wrapping::None)
    };
    let mut bar = row![console::status_toggle(app)]
        .spacing(16)
        .align_y(Alignment::Center);

    if app.diff_full && app.selected.is_some() {
        bar = bar.push(small(
            i18n::tr(
                "↑↓: file · PgUp/PgDn: scroll · Home/End · Esc: back to graph",
                "↑↓ : fichier · Pg↑/Pg↓ : défiler · Début/Fin · Échap : retour au graphe",
            )
            .into(),
        ));
    } else if app.search.open && app.search.is_active() {
        let n = app.search.results.as_ref().map_or(0, |r| r.len());
        let matches = if i18n::is_fr() {
            format!("{n} correspondance{}", if n > 1 { "s" } else { "" })
        } else {
            format!("{n} match{}", if n == 1 { "" } else { "es" })
        };
        bar = bar.push(small(matches)).push(small(
            i18n::tr(
                "Enter: next · Shift+Enter: previous · Esc: clear",
                "Entrée : suivant · Maj+Entrée : précédent · Échap : effacer",
            )
            .into(),
        ));
    } else if let Some(h) = &app.highlight {
        let name = data.refs.get(h.ref_index).map_or("", |r| r.name.as_str());
        let head = match &data.head {
            HeadState::Branch { name, .. } => name.clone(),
            _ => "HEAD".to_string(),
        };
        let n = h.own_commits;
        let s = if n > 1 { "s" } else { "" };
        let text = if i18n::is_fr() {
            match (n, h.merged) {
                (0, _) => format!("{name} · branche de HEAD"),
                (_, true) => format!("{name} · {n} commit{s} propre{s} · mergée dans {head}"),
                (_, false) => format!("{name} · {n} commit{s} devant {head}"),
            }
        } else {
            let cs = if n == 1 { "" } else { "s" };
            match (n, h.merged) {
                (0, _) => format!("{name} · HEAD branch"),
                (_, true) => format!("{name} · {n} own commit{cs} · merged into {head}"),
                (_, false) => format!("{name} · {n} commit{cs} ahead of {head}"),
            }
        };
        bar = bar.push(small(text));
    } else {
        let head_ref = data
            .refs
            .iter()
            .find(|r| r.is_head && r.kind == RefKind::Local);
        let (dot, sync) = match head_ref {
            Some(RefInfo {
                upstream: Some(up),
                ahead_behind: Some((0, 0)),
                ..
            }) => {
                let remote = up.split('/').next().unwrap_or(up);
                (
                    theme::p().add,
                    if i18n::is_fr() {
                        format!("à jour avec {remote}")
                    } else {
                        format!("up to date with {remote}")
                    },
                )
            }
            Some(RefInfo {
                upstream: Some(up),
                ahead_behind: Some((a, b)),
                ..
            }) => (
                theme::p().tag,
                if i18n::is_fr() {
                    format!("↑{a} ↓{b} par rapport à {up}")
                } else {
                    format!("↑{a} ↓{b} vs {up}")
                },
            ),
            _ if matches!(data.head, HeadState::Detached { .. }) => (
                theme::p().tag,
                i18n::tr("detached HEAD", "HEAD détachée").to_string(),
            ),
            _ => (
                theme::p().text_muted,
                i18n::tr("no upstream", "pas d'upstream").to_string(),
            ),
        };
        bar = bar.push(
            row![
                icon(
                    Icon::Dot {
                        color: dot,
                        filled: true
                    },
                    8.0
                ),
                small(sync)
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        );
        let count = |k: RefKind| data.refs.iter().filter(|r| r.kind == k).count();
        let plural = |n: usize, en_s: &str, en_p: &str, fr_s: &str, fr_p: &str| {
            if i18n::is_fr() {
                format!("{n} {}", if n > 1 { fr_p } else { fr_s })
            } else {
                format!("{n} {}", if n == 1 { en_s } else { en_p })
            }
        };
        let commits_total = plural(data.commits.len(), "commit", "commits", "commit", "commits");
        let commits = if app.only_current {
            format!("{} / {commits_total}", loaded.focus.rows.len())
        } else {
            commits_total
        };
        bar = bar
            .push(small(commits))
            .push(small(plural(
                count(RefKind::Local),
                "branch",
                "branches",
                "branche",
                "branches",
            )))
            .push(small(plural(
                count(RefKind::Tag),
                "tag",
                "tags",
                "tag",
                "tags",
            )));
    }
    let branch = match &data.head {
        HeadState::Branch { name, .. } | HeadState::Unborn { name } => name.as_str(),
        HeadState::Detached { .. } => "HEAD",
    };
    let toggle = tip_above(
        checkbox(app.only_current)
            .label(i18n::tr("Current branch only", "Branche courante seule"))
            .on_toggle(|_| Message::ToggleOnlyCurrent)
            .size(14)
            .spacing(8)
            .text_size(12)
            .text_wrapping(Wrapping::None)
            .style(theme::checkbox_style),
        if i18n::is_fr() {
            format!(
                "Masquer les branches qui n'impactent pas {branch}\u{a0}: ni mergées dedans, \
                 ni son upstream (Ctrl+H)"
            )
        } else {
            format!(
                "Hide branches that don't affect {branch}: neither merged into it \
                 nor its upstream (Ctrl+H)"
            )
        },
    );
    let right = match (app.detail_open, app.selected, &data.head) {
        (true, Some(s), _) => format!(
            "{} {}",
            i18n::tr("selected", "sélection"),
            data.commits[s].short
        ),
        (_, _, HeadState::Unborn { name }) => {
            format!("HEAD {name} ({})", i18n::tr("no commits", "aucun commit"))
        }
        (_, _, head) => head
            .target()
            .map(|t| format!("HEAD {}", data.commits[t].short))
            .unwrap_or_default(),
    };
    // The left part takes what is left and is cut if needed: the toggle and
    // the selection are never pushed out of the window.
    let bar = row![
        container(bar).width(Fill).clip(true),
        toggle,
        small(right),
        theme_picker(app),
    ]
    .spacing(16)
    .align_y(Alignment::Center);
    container(bar)
        .padding(Padding::from([0.0, theme::PAD_X]))
        .height(theme::STATUS_H)
        .center_y(theme::STATUS_H)
        .width(Fill)
        .style(theme::panel)
        .into()
}

/// Compact language toggle (`EN` / `FR`) of the welcome screen (the
/// "Settings" screen has the full choice).
pub(crate) fn lang_picker(app: &App) -> Element<'_, Message> {
    let next = app.lang.toggle();
    let hint = match next {
        i18n::Lang::Fr => "Switch to Français",
        i18n::Lang::En => "Passer en English",
    };
    tip_above(
        button(
            row![
                text(app.lang.code())
                    .size(12)
                    .font(theme::SANS_SEMIBOLD)
                    .wrapping(Wrapping::None),
            ]
            .height(Fill)
            .align_y(Alignment::Center),
        )
        .height(22)
        .padding(Padding::from([0.0, 8.0]))
        .style(theme::dropdown(false))
        .on_press(Message::SetLang(next)),
        hint,
    )
}

/// Theme button, at the right of the status bar (issue #3): opens the menu
/// of the themes by group. No tooltip: the menu opens upwards, and a tooltip
/// would cover it.
fn theme_picker(app: &App) -> Element<'_, Message> {
    button(
        row![
            text(i18n::tr("Theme", "Thème"))
                .size(12)
                .color(theme::p().text_muted)
                .wrapping(Wrapping::None),
            text(app.theme_name.to_string())
                .size(12)
                .wrapping(Wrapping::None),
            icon(Icon::ChevronUp, 10.0),
        ]
        .spacing(6)
        .height(Fill)
        .align_y(Alignment::Center),
    )
    .height(22)
    .padding(Padding::from([0.0, 8.0]))
    .style(theme::dropdown(app.theme_menu))
    .on_press(Message::ToggleThemeMenu)
    .into()
}

/// Width of the theme menu (px).
const THEME_MENU_W: f32 = 196.0;
/// Height of a theme of the menu (px).
pub(crate) const THEME_MENU_ROW_H: f32 = 24.0;
/// Height of the line between two families of the menu (px): 4 + 1 + 4,
/// as `BAR_SEPARATOR_W`.
const THEME_MENU_SEP_H: f32 = 9.0;
/// Padding inside the menu box (px).
const THEME_MENU_PAD: f32 = 4.0;

/// Top of theme `t` in the menu's scrolled content (↑/↓ keep it in sight).
pub(crate) fn theme_menu_y(t: theme::ThemeName) -> f32 {
    let mut y = 0.0;
    for (i, (_, _, themes)) in theme::ThemeName::GROUPS.iter().enumerate() {
        if i > 0 {
            y += THEME_MENU_SEP_H;
        }
        if let Some(pos) = themes.iter().position(|x| *x == t) {
            return y + pos as f32 * THEME_MENU_ROW_H;
        }
        y += themes.len() as f32 * THEME_MENU_ROW_H;
    }
    0.0
}

/// Height of the help line under the menu: two lines of 11 px text at
/// most (it wraps in French), 4 px padding.
const THEME_MENU_HINT_H: f32 = 2.0 * 15.0 + 8.0;

/// Height of the menu's list in a window `window_h` high: all its themes,
/// or what is left above the status bar under the top bar (then it
/// scrolls), the help line and its rule kept.
pub(crate) fn theme_menu_list_h(window_h: f32) -> f32 {
    let groups = &theme::ThemeName::GROUPS;
    let content_h = groups
        .iter()
        .map(|(_, _, t)| t.len() as f32 * THEME_MENU_ROW_H)
        .sum::<f32>()
        + groups.len().saturating_sub(1) as f32 * THEME_MENU_SEP_H;
    let room = window_h
        - theme::STATUS_H
        - 4.0
        - theme::TOP_BAR_H
        - 8.0
        - 2.0 * THEME_MENU_PAD
        - 1.0
        - THEME_MENU_HINT_H;
    content_h.min(room.max(4.0 * THEME_MENU_ROW_H))
}

/// The themes in one narrow column, just above the theme button: a thin
/// line between families, no titles. ↑/↓ show each theme at once, Enter
/// keeps it, Escape goes back. It scrolls when the window is low. It covers
/// the window: a click outside closes it (theme as before) and reaches
/// nothing below.
fn theme_menu(app: &App) -> Element<'_, Message> {
    let mut list = column![].width(THEME_MENU_W);
    for (i, (_, _, themes)) in theme::ThemeName::GROUPS.iter().enumerate() {
        if i > 0 {
            list = list.push(
                container(hline())
                    .height(THEME_MENU_SEP_H)
                    .center_y(THEME_MENU_SEP_H)
                    .padding(Padding::from([0.0, 8.0])),
            );
        }
        for &t in *themes {
            list = list.push(theme_menu_item(t, t == app.theme_name));
        }
    }
    let hint = container(
        text(i18n::tr(
            "↑↓ try · Enter keep · Esc cancel",
            "↑↓ essayer · Entrée garder · Échap annuler",
        ))
        .size(11)
        .color(theme::p().text_muted)
        .wrapping(Wrapping::Word),
    )
    .padding(Padding::from([4.0, 8.0]));
    // Room above the status bar, minus a margin under the top bar.
    let list_h = theme_menu_list_h(app.window.height);
    let menu = container(
        column![
            iced::widget::scrollable(list)
                .id(iced::widget::Id::new(crate::app::THEME_MENU_ID))
                .direction(theme::vertical_scrollbar())
                .style(theme::scroll_style)
                .on_scroll(|v| {
                    Message::ListScrolled(
                        crate::app::ScrollList::ThemeMenu,
                        v.absolute_offset().y,
                        v.bounds().height,
                    )
                })
                .height(list_h),
            hline(),
            hint,
        ]
        .width(THEME_MENU_W),
    )
    .padding(THEME_MENU_PAD)
    .style(theme::menu_box);
    opaque(
        mouse_area(
            container(opaque(menu))
                .align_right(Fill)
                .align_bottom(Fill)
                .padding(Padding {
                    bottom: theme::STATUS_H + 4.0,
                    right: theme::PAD_X,
                    ..Padding::ZERO
                }),
        )
        .on_press(Message::CloseThemeMenu),
    )
}

/// A theme of the status bar menu: a small swatch (its background and two
/// branch colours), its name, a tick on the one shown.
fn theme_menu_item<'a>(t: theme::ThemeName, current: bool) -> Element<'a, Message> {
    let colors = t.palette();
    let dot = |c: iced::Color| {
        container(Space::new())
            .width(6)
            .height(6)
            .style(move |_: &iced::Theme| container::Style {
                background: Some(c.into()),
                border: iced::Border {
                    radius: 3.0.into(),
                    ..iced::Border::default()
                },
                ..container::Style::default()
            })
    };
    let swatch = container(row![dot(colors.lanes[0]), dot(colors.lanes[1])].spacing(2))
        .padding(Padding::from([3.0, 4.0]))
        .style(move |_: &iced::Theme| container::Style {
            background: Some(colors.app_bg.into()),
            border: iced::Border {
                color: theme::p().control_border,
                width: 1.0,
                radius: 3.0.into(),
            },
            ..container::Style::default()
        });
    let tick: Element<'a, Message> = if current {
        icon(Icon::Check, 11.0).into()
    } else {
        Space::new().width(11).into()
    };
    button(
        row![
            swatch,
            text(t.to_string())
                .size(12)
                .width(Fill)
                .wrapping(Wrapping::None),
            tick,
        ]
        .spacing(8)
        .height(Fill)
        .align_y(Alignment::Center),
    )
    .width(Fill)
    .height(THEME_MENU_ROW_H)
    .padding(Padding::from([0.0, 8.0]))
    .style(theme::button_item(current))
    .on_press(Message::SetTheme(t))
    .into()
}

/// One theme of the menu: a preview (its background and three branch
/// colours), its name, a tick on the current one.
pub(crate) fn theme_item<'a>(t: theme::ThemeName, current: bool) -> Element<'a, Message> {
    let colors = t.palette();
    let dot = |c: iced::Color| {
        container(Space::new())
            .width(8)
            .height(8)
            .style(move |_: &iced::Theme| container::Style {
                background: Some(c.into()),
                border: iced::Border {
                    radius: 4.0.into(),
                    ..iced::Border::default()
                },
                ..container::Style::default()
            })
    };
    let preview = container(
        row![
            dot(colors.lanes[0]),
            dot(colors.lanes[1]),
            dot(colors.lanes[2])
        ]
        .spacing(3),
    )
    .padding(Padding::from([4.0, 6.0]))
    .style(move |_: &iced::Theme| container::Style {
        background: Some(colors.app_bg.into()),
        border: iced::Border {
            color: theme::p().control_border,
            width: 1.0,
            radius: 4.0.into(),
        },
        ..container::Style::default()
    });
    let tick: Element<'a, Message> = if current {
        icon(Icon::Check, 12.0).into()
    } else {
        Space::new().width(12).into()
    };
    button(
        row![
            preview,
            text(t.to_string())
                .size(13)
                .width(Fill)
                .wrapping(Wrapping::None),
            tick,
        ]
        .spacing(10)
        .height(Fill)
        .align_y(Alignment::Center),
    )
    .width(Fill)
    .height(28)
    .padding(Padding::from([0.0, 8.0]))
    .style(theme::button_item(current))
    .on_press(Message::SetTheme(t))
    .into()
}

/// Height of a line of the three-column conflict view (px).
pub const CONFLICT_ROW_H: f32 = 22.0;

/// Vertical offset of the `n`-th conflict block in the three-column view.
pub fn conflict_offset(file: &crate::merge::ConflictFile, n: usize) -> f32 {
    let mut rows = 0usize;
    let mut seen = 0usize;
    for seg in &file.segments {
        match seg {
            crate::merge::Segment::Common(l) => rows += l.len(),
            crate::merge::Segment::Conflict(b) => {
                if seen == n {
                    break;
                }
                seen += 1;
                rows += b.height().max(b.result().len()).max(1);
            }
        }
    }
    rows as f32 * CONFLICT_ROW_H
}

/// The notice and its line, or nothing: always one child of the screen's
/// column, so that the screen below keeps its index there and its state
/// (iced matches children by position; an inserted notice reset the graph's
/// scrolling each time it came and went).
fn notice_slot(app: &App) -> Element<'_, Message> {
    match remote_notice(app) {
        Some(n) => column![n, hline()].into(),
        None => Space::new().into(),
    }
}

/// Result of the last remote operation or commit: a headline, the end of
/// git's output in small print, and the next useful action. Fixed height
/// (`notice_height`): long lines are cut, never wrapped.
fn remote_notice(app: &App) -> Option<Element<'_, Message>> {
    if let Some((op, run)) = app.running_shown() {
        return Some(running_notice(app, op, run));
    }
    let (ok, msg) = app.remote_notice.as_ref()?;
    if let Some(label) = app.notice_waiting() {
        return Some(notice_waiting(app, label));
    }
    let (headline, detail) = notice_parts(msg);
    let cut = msg.lines().filter(|l| !l.trim().is_empty()).count() > 1 + detail.len();
    // Colour and a symbol: the state does not rely on colour alone.
    let (mark, color, bg) = match &app.notice_action {
        // Asked for by the user: neither a success nor an error.
        Some(NoticeAction::Cancelled(RemoteOp::Fetch | RemoteOp::Pull, _)) => {
            ("", theme::p().text_2, theme::p().panel_bg)
        }
        Some(NoticeAction::Cancelled(..)) => ("", theme::p().tag, theme::p().panel_bg),
        _ if *ok => ("✓ ", theme::p().add, theme::p().panel_bg),
        _ => ("⚠ ", theme::p().error_text, theme::p().del_gutter),
    };
    let mut lines = column![
        text(format!("{mark}{headline}"))
            .size(13)
            .line_height(theme::lh(18.0))
            .color(color)
            .wrapping(Wrapping::None)
    ];
    for l in detail {
        lines = lines.push(
            text(l.to_string())
                .size(11)
                .line_height(theme::lh(15.0))
                .font(theme::MONO)
                .color(theme::p().text_muted)
                .wrapping(Wrapping::None),
        );
    }
    let action =
        |label: &'static str, msg: Message| text_button(label, theme::CONTROL_S, Some(msg));
    // Lines left out (git's longer output): all of them on hover.
    let lines: Element<'_, Message> = if cut {
        let all: Vec<&str> = msg.lines().filter(|l| !l.trim().is_empty()).collect();
        let shown = all[all.len().saturating_sub(NOTICE_TIP_LINES)..].join("\n");
        tip(container(lines).width(Fill), shown)
    } else {
        lines.into()
    };
    let mut bar = row![container(lines).width(Fill).clip(true)]
        .spacing(8)
        .height(Fill)
        .align_y(Alignment::Center);
    match &app.notice_action {
        Some(NoticeAction::Cancelled(op @ (RemoteOp::Fetch | RemoteOp::Pull), _)) => {
            bar = bar.push(action(
                i18n::tr("Run again", "Relancer"),
                Message::RemoteRun(*op),
            ));
        }
        Some(NoticeAction::Cancelled(RemoteOp::PullRequest, Some(url))) => {
            bar = bar.push(action(
                i18n::tr("Open GitHub", "Ouvrir GitHub"),
                Message::OpenUrl(url.clone()),
            ));
        }
        Some(NoticeAction::Cancelled(RemoteOp::PullRequest, None)) => {}
        Some(NoticeAction::Cancelled(..)) => {
            bar = bar.push(action("Fetch", Message::RemoteRun(RemoteOp::Fetch)));
        }
        Some(NoticeAction::Url(url)) => {
            bar = bar
                .push(action(
                    i18n::tr("Open in browser", "Ouvrir dans le navigateur"),
                    Message::OpenUrl(url.clone()),
                ))
                .push(action(
                    i18n::tr("Copy link", "Copier le lien"),
                    Message::CopyText(url.clone()),
                ));
        }
        Some(NoticeAction::Restore { upstream, .. }) => {
            bar = bar.push(tip(
                text_button(
                    i18n::tr("Restore", "Restaurer"),
                    theme::CONTROL_S,
                    (!app.branch_busy).then_some(Message::RestoreBranch),
                ),
                if upstream.is_some() {
                    i18n::tr(
                        "Recreate the branch at the same commit, with its upstream",
                        "Recréer la branche sur le même commit, avec son upstream",
                    )
                } else {
                    i18n::tr(
                        "Recreate the branch at the same commit",
                        "Recréer la branche sur le même commit",
                    )
                },
            ));
        }
        Some(NoticeAction::EditorSettings) => {
            bar = bar.push(action(
                i18n::tr("Open Settings", "Ouvrir les réglages"),
                Message::Editor(crate::app::EditorMsg::OpenSettings),
            ));
        }
        Some(
            NoticeAction::SwitchBack(prev)
            | NoticeAction::SwitchTo(prev)
            | NoticeAction::SwitchToThen(prev),
        ) => {
            let fr = i18n::is_fr();
            let label = match (&app.notice_action, fr) {
                (Some(NoticeAction::SwitchTo(_)), _) => {
                    i18n::tr("Switch to it", "Switcher dessus").to_string()
                }
                (Some(NoticeAction::SwitchToThen(_)), true) => format!("Switcher vers {prev}"),
                (Some(NoticeAction::SwitchToThen(_)), false) => format!("Switch to {prev}"),
                (_, true) => format!("Revenir sur {prev}"),
                (_, false) => format!("Back to {prev}"),
            };
            // A branch just created: not before the reload shows it.
            let loaded = app.loaded().is_some_and(|l| {
                l.data
                    .refs
                    .iter()
                    .any(|r| r.kind == RefKind::Local && r.name == *prev)
            });
            let blocked = app.branch_busy || app.remote_busy.is_some() || !loaded;
            let button = text_button(
                label,
                theme::CONTROL_S,
                (!blocked).then(|| Message::SwitchBack(prev.clone())),
            );
            bar = bar.push(if blocked {
                tip(
                    button,
                    i18n::tr(
                        "An operation is already in progress…",
                        "Une opération est déjà en cours…",
                    ),
                )
            } else {
                button.into()
            });
        }
        Some(NoticeAction::CopyHash(hash)) => {
            bar = bar.push(action(
                i18n::tr("Copy hash", "Copier le hash"),
                Message::CopyText(hash.clone()),
            ));
        }
        Some(NoticeAction::CopyOutput(out)) => {
            bar = bar.push(action(
                i18n::tr("Copy output", "Copier la sortie"),
                Message::CopyText(out.clone()),
            ));
        }
        Some(NoticeAction::CopyMessage) => {
            bar = bar.push(action(
                i18n::tr("Copy message", "Copier le message"),
                Message::CopyText(msg.clone()),
            ));
        }
        Some(NoticeAction::OpenChanges) => {
            bar = bar.push(action(
                i18n::tr("View changes", "Voir les modifications"),
                Message::OpenChanges,
            ));
        }
        Some(NoticeAction::OpenWorktree(path)) => {
            bar = bar.push(action(
                i18n::tr("Open this worktree", "Ouvrir ce worktree"),
                Message::OpenProject(path.clone()),
            ));
        }
        Some(NoticeAction::RestoreStash(oid, message)) => {
            bar = bar.push(tip(
                text_button(
                    i18n::tr("Restore", "Restaurer"),
                    theme::CONTROL_S,
                    (!app.branch_busy)
                        .then(|| Message::Stash(StashMsg::Undo(*oid, message.clone()))),
                ),
                i18n::tr(
                    "Put the stash back (on top of the list)",
                    "Remettre le stash (en haut de la liste)",
                ),
            ));
        }
        Some(NoticeAction::PopStash(oid, label)) => {
            let blocked = app.stash_blocked();
            let button = text_button(
                format!("Pop {label}"),
                theme::CONTROL_S,
                blocked
                    .is_none()
                    .then(|| Message::Stash(StashMsg::Pop(*oid))),
            );
            bar = bar.push(match blocked {
                Some(reason) => tip(button, reason),
                None => tip(
                    button,
                    i18n::tr(
                        "Bring those changes back and drop the stash",
                        "Remettre ces modifications et supprimer le stash",
                    ),
                ),
            });
        }
        Some(NoticeAction::CreatePr) => {
            bar = bar.push(action(
                i18n::tr("Create pull request", "Créer une pull request"),
                Message::OpenPr,
            ));
        }
        None if !*ok => {
            bar = bar.push(action(
                i18n::tr("Copy message", "Copier le message"),
                Message::CopyText(msg.clone()),
            ));
        }
        None => {}
    }
    bar = bar.push(tip(
        flat_icon_button("✕", theme::CONTROL_S, Some(Message::DismissRemote)),
        i18n::tr("Close (Esc)", "Fermer (Échap)"),
    ));
    Some(
        container(bar)
            .padding(Padding::from([0.0, theme::PAD_X]))
            .height(notice_height(app))
            .width(Fill)
            .style(theme::filled(bg))
            .into(),
    )
}

/// Title bar of a full-window screen (`BAR_H` high): way back to the graph.
pub(crate) fn back_bar(title: &str, back: Message) -> Element<'_, Message> {
    back_bar_to(title, back_button(i18n::tr("Graph", "Graphe"), back))
}

/// `back_bar` with its own way back (`back_button_hint`).
pub(crate) fn back_bar_to<'a>(title: &'a str, back: Element<'a, Message>) -> Element<'a, Message> {
    container(
        row![
            back,
            text(title)
                .size(14)
                .font(theme::SANS_SEMIBOLD)
                .wrapping(Wrapping::None),
            Space::new().width(Fill),
            text(i18n::tr("Esc to go back", "Échap pour revenir"))
                .size(11)
                .color(theme::p().text_muted)
                .wrapping(Wrapping::None),
        ]
        .spacing(12)
        .align_y(Alignment::Center),
    )
    .padding(Padding::from([0.0, theme::PAD_X]))
    .height(theme::BAR_H)
    .center_y(theme::BAR_H)
    .width(Fill)
    .style(theme::panel)
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theme_menu_y_counts_rows_and_family_lines() {
        let groups = &theme::ThemeName::GROUPS;
        assert_eq!(theme_menu_y(groups[0].2[0]), 0.0);
        assert_eq!(theme_menu_y(groups[0].2[1]), THEME_MENU_ROW_H);
        let second = groups[0].2.len() as f32 * THEME_MENU_ROW_H + THEME_MENU_SEP_H;
        assert_eq!(theme_menu_y(groups[1].2[0]), second);
    }

    /// Room left for the identity at `window` px (French, repository open,
    /// Push reading « Publish », widest badge), as `top_actions` counts the
    /// actions (9 items, gear included, 8 gaps).
    fn room_at(window: f32) -> f32 {
        let tier = Tier::of(window);
        let button_w = |l: &str| label_w(l, 13.0) + 24.0;
        let search = if tier == Tier::L {
            14.0 + 8.0 + button_w("Rechercher") + 8.0 + label_w("Ctrl+F", 11.0)
        } else {
            theme::CONTROL_M
        };
        let pr = if tier == Tier::S {
            "PR"
        } else {
            "Pull request"
        };
        let actions = 14.0
            + 8.0
            + button_w("Modifications")
            + 8.0
            + label_w("!99+", theme::BADGE_TEXT)
            + 10.0
            + 14.0
            + 8.0
            + button_w("Merge…")
            + search
            + BAR_SEPARATOR_W
            + button_w("Fetch")
            + button_w("Pull")
            + button_w("Publish")
            + 3.0 * 2.0 * (SYNC_PAD - 12.0)
            + 1.0
            + button_w(pr)
            + theme::CONTROL_M
            + 8.0 * 8.0;
        window - 2.0 * theme::PAD_X - theme::CONTROL_M - 18.0 - 3.0 * 12.0 - actions
    }

    /// Long names keep at least 8 characters each at `window` px.
    fn assert_identity_fits(window: f32) {
        let room = room_at(window);
        let (b, n) = identity_caps(Tier::of(window).caps(), (40, 40), room);
        assert!(b >= 8 && n >= 8, "{window} px: {b}/{n} chars");
        let used = theme::mono_width(b, 13.0) + theme::mono_width(n, 14.0) + IDENTITY_FIXED_W;
        assert!(used <= room, "{window} px: {used} > {room}");
    }

    #[test]
    fn identity_fits_at_narrowest_window() {
        assert_identity_fits(1060.0);
    }

    #[test]
    fn identity_fits_at_tier_m() {
        assert_identity_fits(1180.0);
    }

    #[test]
    fn identity_fits_at_tier_l() {
        assert_identity_fits(1360.0);
    }

    #[test]
    fn identity_keeps_short_names_and_caps() {
        assert_eq!(identity_caps((14, 18), (5, 6), 300.0), (5, 6));
        assert_eq!(identity_caps((28, 24), (40, 40), 2000.0), (28, 24));
        // No room at all: never under 8 characters.
        assert_eq!(identity_caps((14, 18), (40, 40), 0.0), (8, 8));
    }
}
