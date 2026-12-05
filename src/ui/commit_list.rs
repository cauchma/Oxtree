//! Screen "Graphe des commits": column headers and the virtualised commit list.

use std::borrow::Cow;

use iced::widget::text::{Span, Wrapping};
use iced::widget::{
    Space, button, canvas, column, container, rich_text, row, scrollable, span, stack, text,
};
use iced::{Alignment, Color, Element, Fill, Length, Padding};

use crate::app::{App, LIST_ID, ListRow, Loaded, Message};
use crate::format;
use crate::i18n;
use crate::repo::{HeadState, RefKind};
use crate::sizes::Divider;
use crate::theme::{self, alpha};
use crate::ui::graph_canvas::{Emphasis, GraphLayer, LayerRow, WipNode};
use crate::ui::icons::{Icon, icon};
use crate::ui::{column_handle, current_size};

mod wip;

/// Rows built above and below the visible area.
const MARGIN_ROWS: usize = 12;
/// Space between labels, and between the labels and the message.
const LABEL_GAP: f32 = 8.0;
/// Label text size and padding (brief: 11 px, padding 1 × 7 px).
const LABEL_SIZE: f32 = 11.0;
const LABEL_PAD_X: f32 = 7.0;
/// Width of the selection bar on the left of the selected row.
const SELECTION_BAR: f32 = 2.0;

/// Column layout of the list for the width it gets.
pub struct Columns {
    pub graph: f32,
    /// Width of each optional column, `None` when hidden.
    pub author: Option<f32>,
    pub hash: Option<f32>,
    pub date: Option<f32>,
    /// Width of the description cell (labels and message).
    pub desc: f32,
}

impl Columns {
    /// From the graph column to the right padding: the text of the
    /// "Uncommitted changes" row covers the author, commit and date cells.
    fn text_span(&self) -> f32 {
        self.desc
            + [self.author, self.hash, self.date]
                .into_iter()
                .flatten()
                .map(|w| w + theme::COL_GAP)
                .sum::<f32>()
    }
}

/// Rows built for the current scroll position: visible ones plus a margin.
fn built_range(app: &App) -> (usize, usize) {
    let count = app.row_count();
    let first = ((app.scroll_y / theme::ROW_H).floor() as usize)
        .saturating_sub(MARGIN_ROWS)
        .min(count);
    let visible = (app.viewport_h / theme::ROW_H).ceil() as usize + 2 * MARGIN_ROWS + 1;
    (first, (first + visible).min(count))
}

/// Width of the graph column: just what the built rows need (80 px at least),
/// so that a wide part of the history does not leave a gap everywhere else.
pub(crate) fn auto_graph_width(app: &App, loaded: &Loaded) -> f32 {
    let lanes_width = |max_lane: usize| {
        (theme::LANE_X0 * 2.0 + max_lane as f32 * theme::LANE_W)
            .clamp(theme::COL_GRAPH, theme::COL_GRAPH_MAX)
    };
    // Narrow history: the whole graph fits in the minimum width.
    let graph = app.graph(loaded);
    let whole = lanes_width(graph.width.saturating_sub(1));
    if whole <= theme::COL_GRAPH {
        return whole;
    }
    // Visible rows only: the margin rows are off screen, a wider part of the
    // history there must not widen the column yet.
    let count = app.row_count();
    let first = ((app.scroll_y / theme::ROW_H).floor() as usize).min(count);
    let last = (first + (app.viewport_h / theme::ROW_H).ceil() as usize + 1).min(count);
    let node_only = app.nodes_only();
    let mut max_lane = 0;
    for pos in first..last {
        let Some(row) = app.commit_at(pos).and_then(|c| graph.rows.get(c)) else {
            continue;
        };
        max_lane = max_lane.max(row.lane);
        if !node_only {
            let segs = row
                .passing
                .iter()
                .chain(&row.converging)
                .chain(&row.outgoing);
            max_lane = segs.map(|s| s.lane).fold(max_lane, usize::max);
        }
    }
    lanes_width(max_lane)
}

/// Columns shown for a list of `list_w` px: the date, then the author, then the
/// hash are dropped when the description would get narrower than `DESC_MIN`.
pub fn columns(app: &App, list_w: f32) -> Columns {
    // Bounded by `size_bounds`: the description keeps at least 160 px.
    let graph = current_size(app, Divider::Graph);
    let inner = list_w - 2.0 * theme::PAD_X - graph - theme::COL_GAP;
    let widths = [
        current_size(app, Divider::Author),
        current_size(app, Divider::Commit),
        current_size(app, Divider::Date),
    ];
    fit_columns(
        graph,
        inner,
        app.detail_open && (app.selected.is_some() || app.wip_selected),
        widths,
    )
}

/// Pure part of `columns`: `inner` px after the graph column, `widths` of the
/// author, commit and date columns.
fn fit_columns(graph: f32, inner: f32, detail: bool, widths: [f32; 3]) -> Columns {
    let [author_w, hash_w, date_w] = widths;
    // Detail open: author and date hidden, as in the "Détail du commit" mockup.
    let mut cols = Columns {
        graph,
        author: (!detail).then_some(author_w),
        hash: Some(hash_w),
        date: (!detail).then_some(date_w),
        desc: 0.0,
    };
    let used = |c: &Columns| {
        [c.author, c.hash, c.date]
            .into_iter()
            .flatten()
            .map(|w| w + theme::COL_GAP)
            .sum::<f32>()
    };
    if inner - used(&cols) < theme::DESC_MIN {
        cols.date = None;
    }
    if inner - used(&cols) < theme::DESC_MIN {
        cols.author = None;
    }
    if inner - used(&cols) < theme::DESC_MIN {
        cols.hash = None;
    }
    cols.desc = (inner - used(&cols)).max(0.0);
    cols
}

fn header_cell<'a>(label: &'a str, width: Length) -> Element<'a, Message> {
    text(label)
        .size(11)
        .font(theme::SANS_SEMIBOLD)
        .color(theme::p().text_muted)
        .width(width)
        .into()
}

/// Column headers. The handles sit in the gaps: on the right of the graph
/// column (anchored left), on the left of the other fixed columns (anchored
/// right), so that each handle follows the cursor.
pub fn header(app: &App, cols: &Columns) -> Element<'static, Message> {
    let mut r = row![
        header_cell(i18n::tr("GRAPH", "GRAPHE"), Length::Fixed(cols.graph)),
        column_handle(app, Divider::Graph),
        header_cell("DESCRIPTION", Fill),
    ]
    .height(Fill)
    .align_y(Alignment::Center);
    for (width, label, divider) in [
        (cols.author, i18n::tr("AUTHOR", "AUTEUR"), Divider::Author),
        (cols.hash, "COMMIT", Divider::Commit),
        (cols.date, "DATE", Divider::Date),
    ] {
        if let Some(w) = width {
            r = r
                .push(column_handle(app, divider))
                .push(header_cell(label, Length::Fixed(w)));
        }
    }
    container(r)
        .padding(Padding::from([0.0, theme::PAD_X]))
        .height(theme::COLUMN_HEADER_H)
        .align_y(Alignment::Center)
        .width(Fill)
        .into()
}

/// A label in front of the message, before layout.
struct Pill {
    text: String,
    color: Color,
    filled: bool,
    bold: bool,
    tag: bool,
    /// "point de départ": muted, no border.
    plain: bool,
}

impl Pill {
    fn width_for(&self, chars: usize) -> f32 {
        let icon = if self.tag { 10.0 + 4.0 } else { 0.0 };
        theme::mono_width(chars, LABEL_SIZE) + 2.0 * LABEL_PAD_X + 2.0 + icon
    }

    fn width(&self) -> f32 {
        self.width_for(self.text.chars().count())
    }

    /// Characters that fit in `w` px.
    fn chars_for(&self, w: f32) -> usize {
        let fixed = self.width_for(0);
        ((w - fixed) / (LABEL_SIZE * theme::MONO_ADVANCE))
            .floor()
            .max(0.0) as usize
    }

    fn view<'a>(self, opacity: f32) -> Element<'a, Message> {
        let label = text(self.text)
            .size(LABEL_SIZE)
            .font(if self.bold {
                theme::MONO_BOLD
            } else {
                theme::MONO
            })
            .wrapping(Wrapping::None);
        let padding = Padding::from([1.0, LABEL_PAD_X]);
        if self.plain {
            return container(label)
                .padding(padding)
                .style(|_| container::Style {
                    background: Some(theme::p().button_bg.into()),
                    text_color: Some(theme::p().text_muted),
                    border: iced::Border {
                        radius: theme::LABEL_RADIUS.into(),
                        ..iced::Border::default()
                    },
                    ..container::Style::default()
                })
                .into();
        }
        let color = alpha(self.color, opacity);
        let content: Element<'a, Message> = if self.tag {
            row![icon(Icon::Tag, 10.0), label]
                .spacing(4)
                .align_y(Alignment::Center)
                .into()
        } else {
            label.into()
        };
        container(content)
            .padding(padding)
            .style(theme::label(color, self.filled))
            .into()
    }
}

/// Labels of a commit: HEAD, branches, tags and the fork point marker.
fn pills(app: &App, loaded: &Loaded, commit: usize, lane_color: Color) -> Vec<Pill> {
    let data = &loaded.data;
    let mut out = Vec::new();
    let pill = |text: String, color: Color| Pill {
        text,
        color,
        filled: false,
        bold: false,
        tag: false,
        plain: false,
    };
    let mut head_branch: Option<&str> = None;
    match &data.head {
        HeadState::Branch { name, target } if *target == commit => {
            out.push(Pill {
                filled: true,
                bold: true,
                ..pill(format!("HEAD → {name}"), theme::p().primary)
            });
            head_branch = Some(name.as_str());
        }
        HeadState::Detached { target } if *target == commit => {
            out.push(Pill {
                filled: true,
                bold: true,
                ..pill("HEAD".to_string(), theme::p().primary)
            });
        }
        _ => {}
    }
    for &ri in data.refs_by_commit.get(&commit).into_iter().flatten() {
        let r = &data.refs[ri];
        match r.kind {
            RefKind::Local if Some(r.name.as_str()) == head_branch && r.is_head => {}
            RefKind::Local | RefKind::Remote => out.push(pill(r.name.clone(), lane_color)),
            RefKind::Tag => out.push(Pill {
                tag: true,
                ..pill(r.name.clone(), theme::p().tag)
            }),
        }
    }
    if app
        .highlight
        .as_ref()
        .is_some_and(|h| h.fork == Some(commit))
    {
        out.push(Pill {
            plain: true,
            ..pill(
                i18n::tr("fork point", "point de départ").to_string(),
                theme::p().text_muted,
            )
        });
    }
    out
}

/// How the labels of a row fit: how many are shown, the length the first one
/// is cut to, how many are left as "+n", and the width taken.
#[derive(Debug, PartialEq)]
struct PillFit {
    shown: usize,
    first_chars: Option<usize>,
    more: usize,
    width: f32,
}

/// Fits the labels in at most half of the description: the first ones that
/// fit, then "+n"; the first label alone is cut with "…" if needed.
fn plan_pills(pills: &[Pill], desc_w: f32) -> PillFit {
    let budget = desc_w * 0.5;
    let total = pills.len();
    let more_w = |n: usize| LABEL_GAP + theme::mono_width(format!("+{n}").len(), LABEL_SIZE);
    let mut fit = PillFit {
        shown: 0,
        first_chars: None,
        more: 0,
        width: 0.0,
    };
    for (i, p) in pills.iter().enumerate() {
        let after = total - i - 1;
        let reserve = if after > 0 { more_w(after) } else { 0.0 };
        let gap = if fit.shown == 0 { 0.0 } else { LABEL_GAP };
        let w = p.width();
        if fit.shown == 0 && w + reserve > budget {
            let chars = p.chars_for(budget - reserve).max(4);
            fit.first_chars = Some(chars);
            fit.width = p.width_for(chars.min(p.text.chars().count()));
            fit.shown = 1;
        } else if fit.width + gap + w + reserve <= budget {
            fit.width += gap + w;
            fit.shown += 1;
        } else {
            fit.more = total - i;
            fit.width += more_w(fit.more);
            break;
        }
    }
    fit
}

/// The labels laid out by `plan_pills`, and the width they take.
fn fit_pills<'a>(pills: Vec<Pill>, desc_w: f32, opacity: f32) -> (Vec<Element<'a, Message>>, f32) {
    let plan = plan_pills(&pills, desc_w);
    let mut out: Vec<Element<'a, Message>> = Vec::with_capacity(plan.shown + 1);
    for (i, mut p) in pills.into_iter().take(plan.shown).enumerate() {
        if let (0, Some(chars)) = (i, plan.first_chars) {
            p.text = format::ellipsize(&p.text, chars).into_owned();
        }
        out.push(p.view(opacity));
    }
    if plan.more > 0 {
        out.push(
            text(format!("+{}", plan.more))
                .size(LABEL_SIZE)
                .font(theme::MONO)
                .color(alpha(theme::p().text_muted, opacity))
                .into(),
        );
    }
    (out, plan.width)
}

/// Message with the search match highlighted.
fn message_text<'a>(
    summary: Cow<'a, str>,
    query: &str,
    color: Color,
    highlight: bool,
) -> Element<'a, Message> {
    if highlight && let Some((a, b)) = format::find_ci(&summary, query) {
        let spans: Vec<Span<'a, (), iced::Font>> = vec![
            span(summary[..a].to_string()).color(color),
            span(summary[a..b].to_string())
                .color(theme::p().match_text)
                .background(theme::p().match_bg)
                .border(iced::Border {
                    radius: 2.0.into(),
                    ..iced::Border::default()
                }),
            span(summary[b..].to_string()).color(color),
        ];
        return rich_text(spans)
            .size(13)
            .font(theme::MONO)
            .wrapping(Wrapping::None)
            .into();
    }
    text(summary)
        .size(13)
        .font(theme::MONO)
        .color(color)
        .wrapping(Wrapping::None)
        .into()
}

/// Whether the commit is shown at full strength (not dimmed by a search or a
/// highlighted branch).
fn row_opacity(app: &App, commit: usize) -> f32 {
    let search_active = app.search.is_active() && app.search.results.is_some();
    let matches = !search_active
        || app
            .search
            .results
            .as_ref()
            .is_some_and(|r| r.binary_search(&commit).is_ok());
    let in_branch = app
        .highlight
        .as_ref()
        .is_none_or(|h| h.chain.contains(&commit) || h.fork == Some(commit))
        || app.merge_target_tip() == Some(commit);
    if matches && in_branch {
        1.0
    } else {
        theme::DIM
    }
}

/// Opacity of the "Uncommitted changes" row: dimmed during a search (never
/// a result), otherwise exactly as HEAD's row (highlighted branch).
fn wip_opacity(app: &App, head: Option<usize>) -> f32 {
    if app.search.is_active() && app.search.results.is_some() {
        theme::DIM
    } else {
        head.map_or(1.0, |h| row_opacity(app, h))
    }
}

fn commit_row<'a>(
    app: &'a App,
    loaded: &'a Loaded,
    commit: usize,
    cols: &Columns,
) -> Element<'a, Message> {
    let info = &loaded.data.commits[commit];
    let graph_row = &app.graph(loaded).rows[commit];
    let selected = app.selected == Some(commit);
    let opacity = row_opacity(app, commit);
    let dimmed = opacity < 1.0;
    let search_active = app.search.is_active() && app.search.results.is_some();
    let lane_color = theme::lane_color(graph_row.color);

    // Labels, then the message cut to the remaining width.
    let (labels, labels_w) = fit_pills(pills(app, loaded, commit, lane_color), cols.desc, opacity);
    let mut desc = row![].spacing(LABEL_GAP).align_y(Alignment::Center);
    let has_labels = !labels.is_empty();
    for l in labels {
        desc = desc.push(l);
    }
    let rest = cols.desc - labels_w - if has_labels { LABEL_GAP } else { 0.0 } - 4.0;
    let max_chars = (rest / theme::mono_width(1, 13.0)).floor().max(0.0) as usize;
    let msg_color = match (dimmed, info.is_merge()) {
        (true, _) => theme::p().dim_text,
        (false, true) => theme::p().text_muted,
        (false, false) => theme::p().text,
    };
    desc = desc.push(message_text(
        format::ellipsize(&info.summary, max_chars),
        app.search.query.trim(),
        msg_color,
        search_active && !dimmed,
    ));

    // The graph itself is drawn by the layer over the rows (see `list`).
    let mut r = row![
        Space::new().width(cols.graph),
        container(desc).width(Fill).clip(true)
    ]
    .spacing(theme::COL_GAP)
    .align_y(Alignment::Center);
    let secondary = match (dimmed, selected) {
        (true, _) => theme::p().dim_text,
        (false, true) => theme::p().text_2,
        (false, false) => theme::p().text_muted,
    };
    if let Some(w) = cols.author {
        r = r.push(
            container(
                text(&info.author)
                    .color(if dimmed {
                        theme::p().dim_text
                    } else {
                        theme::p().text_2
                    })
                    .wrapping(Wrapping::None),
            )
            .width(w)
            .clip(true),
        );
    }
    if let Some(w) = cols.hash {
        r = r.push(
            text(&info.short)
                .font(theme::MONO)
                .color(secondary)
                .width(w),
        );
    }
    if let Some(w) = cols.date {
        r = r.push(
            container(
                text(format::relative_date(
                    info.time,
                    info.offset_minutes,
                    app.now,
                ))
                .color(secondary)
                .wrapping(Wrapping::None),
            )
            .width(w)
            .clip(true),
        );
    }

    let bar: Element<'a, Message> = if selected {
        container(Space::new())
            .width(SELECTION_BAR)
            .height(Fill)
            .style(theme::filled(lane_color))
            .into()
    } else {
        Space::new().width(SELECTION_BAR).into()
    };
    let cell = row![
        bar,
        container(r)
            .padding(Padding {
                top: 0.0,
                right: theme::PAD_X,
                bottom: 0.0,
                left: theme::PAD_X - SELECTION_BAR,
            })
            .height(Fill)
            .width(Fill)
            .align_y(Alignment::Center)
    ]
    .height(theme::ROW_H);
    button(cell)
        .on_press(Message::SelectRow(commit))
        .padding(0)
        .width(Fill)
        .style(theme::button_row(selected))
        .into()
}

/// Virtualised list: only rows around the viewport are built. The graph of
/// those rows is one canvas laid over them.
pub fn list<'a>(app: &'a App, loaded: &'a Loaded, cols: &Columns) -> Element<'a, Message> {
    let count = app.row_count();
    if count == 0 {
        let empty: Element<'a, Message> = if loaded.data.commits.is_empty() {
            text(i18n::tr(
                "Empty repository: no commits yet.",
                "Dépôt vide : aucun commit pour l'instant.",
            ))
            .color(theme::p().text_muted)
            .into()
        } else {
            column![
                text(i18n::tr(
                    "No commits match your search.",
                    "Aucun commit ne correspond à la recherche.",
                ))
                .color(theme::p().text_muted),
                button(text(i18n::tr("Clear search", "Effacer la recherche")))
                    .padding(Padding::from([6.0, 12.0]))
                    .style(theme::button_secondary)
                    .on_press(Message::CloseSearch),
            ]
            .spacing(12)
            .into()
        };
        return container(empty)
            .padding(theme::PAD_X)
            .width(Fill)
            .height(Fill)
            .into();
    }
    let (first, last) = built_range(app);

    let head = loaded.data.head.target();
    let wip = app.wip_shown().then(|| {
        let lane = head.map_or(0, |h| app.color_of(loaded, h));
        (lane, wip_opacity(app, head))
    });
    let mut rows = column![].width(Fill);
    let mut layer_rows = Vec::with_capacity(last - first);
    let mut built_rows = 0;
    let mut first_slot = 0;
    for pos in first..last {
        match app.row_at(pos) {
            Some(ListRow::Wip) => {
                let (lane, opacity) = wip.unwrap_or((0, 1.0));
                rows = rows.push(wip::wip_row(
                    app,
                    cols.graph,
                    cols.text_span(),
                    opacity,
                    lane,
                ));
                first_slot = 1;
            }
            Some(ListRow::Commit(commit)) => {
                rows = rows.push(commit_row(app, loaded, commit, cols));
                layer_rows.push(LayerRow {
                    index: commit,
                    row: &app.graph(loaded).rows[commit],
                    selected: app.selected == Some(commit),
                    opacity: row_opacity(app, commit),
                });
            }
            None => continue,
        }
        built_rows += 1;
    }
    // Rows above the built ones are a whole number of rows: the
    // "Uncommitted changes" row (position 0) is at `-first` rows.
    let rel = |pos: usize| (pos as f32 - first as f32) * theme::ROW_H;
    let wip_node = wip.map(|(color, opacity)| WipNode {
        top: rel(0),
        head_y: head
            .and_then(|h| app.position_of(h))
            .map(|p| rel(p) + theme::ROW_H / 2.0),
        color,
        selected: app.wip_selected,
        opacity,
        built: first == 0,
    });
    let built = built_rows as f32 * theme::ROW_H;
    let graph = canvas(GraphLayer {
        rows: layer_rows,
        first_slot,
        wip: wip_node,
        head,
        x0: theme::PAD_X,
        width: cols.graph,
        node_only: app.nodes_only(),
        emphasis: app.highlight.as_ref().map(|h| Emphasis {
            chain: &h.chain,
            fork: h.fork,
            also: app.merge_target_tip(),
        }),
    })
    .width(Fill)
    .height(built);

    let below = count.saturating_sub(first + built_rows);
    let mut col = column![
        Space::new().height(first as f32 * theme::ROW_H),
        stack![rows, graph],
        Space::new().height(below as f32 * theme::ROW_H),
    ]
    .width(Fill);
    // Empty repository with files: the row alone, then the usual message.
    if loaded.data.commits.is_empty() {
        col = col.push(
            container(
                text(i18n::tr(
                    "Empty repository: no commits yet.",
                    "Dépôt vide\u{a0}: aucun commit pour l'instant.",
                ))
                .color(theme::p().text_muted),
            )
            .padding(theme::PAD_X),
        );
    }

    scrollable(col)
        .id(LIST_ID)
        .on_scroll(Message::Scrolled)
        .direction(theme::vertical_scrollbar())
        .style(theme::scroll_style)
        .width(Fill)
        .height(Fill)
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn label(text: &str) -> Pill {
        Pill {
            text: text.to_string(),
            color: theme::p().link,
            filled: false,
            bold: false,
            tag: false,
            plain: false,
        }
    }

    #[test]
    fn columns_dropped_by_width() {
        let widths = [150.0, 90.0, 110.0];
        let all = fit_columns(80.0, 1000.0, false, widths);
        assert_eq!(
            (all.author, all.hash, all.date),
            (Some(150.0), Some(90.0), Some(110.0))
        );
        assert_eq!(all.desc, 1000.0 - (166.0 + 106.0 + 126.0));
        // Narrow: the date goes first, then the author; the hash stays.
        let narrow = fit_columns(80.0, 500.0, false, widths);
        assert_eq!(
            (narrow.author, narrow.hash, narrow.date),
            (None, Some(90.0), None)
        );
        assert_eq!(narrow.desc, 500.0 - 106.0);
        // Detail open: no author / date; too narrow for the hash as well.
        let detail = fit_columns(80.0, 350.0, true, widths);
        assert_eq!(
            (detail.author, detail.hash, detail.date),
            (None, None, None)
        );
        assert_eq!(detail.desc, 350.0);
        // Widened by the user: a wider author column leaves less description.
        let wide = fit_columns(80.0, 1000.0, false, [300.0, 90.0, 110.0]);
        assert_eq!(wide.desc, 1000.0 - (316.0 + 106.0 + 126.0));
    }

    #[test]
    fn labels_fit_in_half_the_description() {
        // One short label: shown whole.
        let one = plan_pills(&[label("main")], 400.0);
        assert_eq!((one.shown, one.first_chars, one.more), (1, None, 0));
        assert!(one.width <= 200.0);
        // Several: as many as fit in 200 px, then "+n".
        let many: Vec<Pill> = (0..5).map(|_| label("origin/feature-x")).collect();
        let fit = plan_pills(&many, 400.0);
        assert!(fit.shown >= 1 && fit.shown < 5);
        assert_eq!(fit.shown + fit.more, 5);
        assert!(fit.width <= 200.0);
        // One label longer than the budget: cut, at least 4 characters.
        let long = plan_pills(&[label(&"x".repeat(80))], 200.0);
        assert_eq!(long.shown, 1);
        assert!(long.first_chars.is_some_and(|c| (4..80).contains(&c)));
        assert!(long.width <= 100.0);
        // No labels.
        assert_eq!(plan_pills(&[], 400.0).shown, 0);
    }
}
