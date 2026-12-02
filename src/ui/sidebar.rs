//! Screen "Branches & tags": left sidebar with filter and ref sections.

use iced::widget::text::Wrapping;
use iced::widget::{Space, button, checkbox, column, container, row, scrollable, text, text_input};
use iced::{Alignment, Element, Fill, Padding};

use crate::app::{App, Loaded, Message};
use crate::format;
use crate::i18n;
use crate::repo::{RefInfo, RefKind};
use crate::theme;
use crate::ui::icons::{Icon, icon};
use crate::ui::tip;

/// Marker column (dot, tag, stash): names start on one vertical line.
fn marker_box<'a>(marker: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    container(marker)
        .width(16)
        .align_x(iced::alignment::Horizontal::Left)
        .into()
}

fn section_header<'a>(title: String, count: usize) -> Element<'a, Message> {
    container(row![
        text(title)
            .size(11)
            .font(theme::SANS_SEMIBOLD)
            .color(theme::p().text_muted)
            .width(Fill),
        text(count.to_string())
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

fn ref_item<'a>(
    app: &'a App,
    loaded: &'a Loaded,
    index: usize,
    r: &'a RefInfo,
    width: f32,
) -> Element<'a, Message> {
    let lane = theme::lane_color(app.color_of(loaded, r.target));
    let marker: Element<'a, Message> = match r.kind {
        RefKind::Local => icon(
            Icon::Dot {
                color: lane,
                filled: true,
            },
            10.0,
        )
        .into(),
        RefKind::Remote => icon(
            Icon::Dot {
                color: lane,
                filled: false,
            },
            10.0,
        )
        .into(),
        RefKind::Tag => icon(Icon::Tag, 12.0).into(),
    };
    let name_color = match r.kind {
        RefKind::Local => theme::p().text,
        RefKind::Remote => theme::p().text_2,
        RefKind::Tag => theme::p().tag,
    };
    // Badges after the name (HEAD, ↑n ↓n or "fusionnée"), 11 px Mono.
    let badge_w = |label: &str| theme::mono_width(label.chars().count(), 11.0) + 8.0;
    let mut badges: Vec<Element<'a, Message>> = Vec::new();
    let mut badges_w = 0.0;
    if r.is_head {
        badges_w += badge_w("HEAD") + 12.0;
        badges.push(
            container(
                text("HEAD")
                    .size(11)
                    .font(theme::MONO_BOLD)
                    .color(theme::p().primary_text),
            )
            .padding(Padding::from([1.0, 6.0]))
            .style(theme::label(theme::p().primary, true))
            .into(),
        );
    }
    if r.kind == RefKind::Local {
        match r.ahead_behind {
            Some((ahead, behind)) if ahead > 0 || behind > 0 => {
                for (n, glyph, color) in
                    [(ahead, "↑", theme::p().add), (behind, "↓", theme::p().del)]
                {
                    if n > 0 {
                        let label = format!("{glyph}{n}");
                        badges_w += badge_w(&label);
                        badges.push(
                            text(label)
                                .size(11)
                                .font(theme::MONO)
                                .color(color)
                                .wrapping(Wrapping::None)
                                .into(),
                        );
                    }
                }
            }
            _ if !r.is_head && loaded.head_ancestors.contains(&r.target) => {
                let merged = i18n::tr("merged", "fusionnée");
                badges_w += badge_w(merged);
                badges.push(
                    text(merged)
                        .size(11)
                        .font(theme::MONO)
                        .color(theme::p().text_muted)
                        .wrapping(Wrapping::None)
                        .into(),
                );
            }
            _ => {}
        }
    }
    // Name: the panel minus its paddings and scrollbar, the item padding, the
    // marker and the badges; cut with "…" (full name on hover).
    let name_w = width - 2.0 * 12.0 - 8.0 - 2.0 * 8.0 - 16.0 - 8.0 - badges_w;
    let chars = (name_w / theme::mono_width(1, 13.0)).floor().max(4.0) as usize;
    let shown = format::ellipsize(&r.name, chars);
    let cut = matches!(shown, std::borrow::Cow::Owned(_));
    let name: Element<'a, Message> = text(shown.into_owned())
        .size(13)
        .font(theme::MONO)
        .color(name_color)
        .wrapping(Wrapping::None)
        .into();
    let name = if cut {
        tip(name, r.name.as_str())
    } else {
        name
    };
    let mut item = row![marker_box(marker), container(name).width(Fill).clip(true)]
        .spacing(8)
        .height(Fill)
        .align_y(Alignment::Center);
    for b in badges {
        item = item.push(b);
    }
    let selected = app.highlight.as_ref().is_some_and(|h| h.ref_index == index);
    button(item)
        .height(theme::ITEM_H)
        .width(Fill)
        .padding(Padding::from([0.0, 8.0]))
        .style(theme::button_item(selected))
        .on_press(Message::RefClicked(index))
        .into()
}

pub fn panel<'a>(app: &'a App, loaded: &'a Loaded, width: f32) -> Element<'a, Message> {
    let filter = app.ref_filter.trim().to_lowercase();
    let keep = |name: &str| filter.is_empty() || name.to_lowercase().contains(&filter);
    let data = &loaded.data;

    let mut sections = column![].spacing(16);
    // 12 px text, 16 px line, 6 px padding: a 28 px field.
    sections = sections.push(
        text_input(
            i18n::tr("Filter branches…", "Filtrer les branches…"),
            &app.ref_filter,
        )
        .on_input(Message::RefFilterChanged)
        .font(theme::MONO)
        .size(12)
        .line_height(theme::lh(16.0))
        .padding(Padding::from([6.0, 8.0]))
        .style(theme::input(theme::p().link)),
    );

    sections = sections.push(tip(
        container(
            checkbox(app.only_origin)
                .label(i18n::tr("On origin only", "Sur origin seulement"))
                .on_toggle(|_| Message::ToggleOnlyOrigin)
                .size(14)
                .spacing(8)
                .text_size(12)
                .text_wrapping(Wrapping::None)
                .style(theme::checkbox_style),
        )
        .height(theme::ITEM_H)
        .center_y(theme::ITEM_H)
        .padding(Padding::from([0.0, 8.0])),
        i18n::tr(
            "Hide local branches not on remote (updated after Fetch)",
            "Masquer les branches locales absentes du remote (à jour après un Fetch)",
        ),
    ));

    let groups = [
        ("LOCAL".to_string(), RefKind::Local),
        (remote_title(loaded), RefKind::Remote),
        ("TAGS".to_string(), RefKind::Tag),
    ];
    for (title, kind) in groups {
        let items: Vec<(usize, &RefInfo)> = data
            .refs
            .iter()
            .enumerate()
            .filter(|(_, r)| r.kind == kind && keep(&r.name))
            .filter(|(_, r)| !(app.only_origin && kind == RefKind::Local) || on_remote(data, r))
            .collect();
        let mut col = column![section_header(title, items.len())];
        for (i, r) in items {
            col = col.push(ref_item(app, loaded, i, r, width));
        }
        sections = sections.push(col);
    }

    let stashes: Vec<_> = data.stashes.iter().filter(|s| keep(&s.message)).collect();
    let mut col = column![section_header("STASHES".to_string(), stashes.len())];
    for s in stashes {
        let label = format!("stash@{{{}}} {}", s.index, s.message);
        let chars = ((width - 72.0) / theme::mono_width(1, 13.0))
            .floor()
            .max(4.0) as usize;
        let shown = format::ellipsize(&label, chars).into_owned();
        // Stash commits are not in the graph: listed, not clickable.
        col = col.push(tip(
            container(
                row![
                    marker_box(icon(Icon::Stash, 12.0)),
                    container(
                        text(shown)
                            .size(13)
                            .font(theme::MONO)
                            .color(theme::p().text_2)
                            .wrapping(Wrapping::None)
                    )
                    .width(Fill)
                    .clip(true),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            )
            .height(theme::ITEM_H)
            .align_y(Alignment::Center)
            .padding(Padding::from([0.0, 8.0])),
            format!(
                "{label}\n{}",
                i18n::tr(
                    "Preview unavailable (stash outside graph)",
                    "Aperçu non disponible (stash hors du graphe)",
                )
            ),
        ));
    }
    sections = sections.push(col).push(Space::new().height(8));

    container(
        scrollable(container(sections).padding(Padding::from([16.0, 12.0])))
            .direction(theme::vertical_scrollbar())
            .style(theme::scroll_style)
            .height(Fill),
    )
    .width(width)
    .height(Fill)
    .style(theme::panel)
    .into()
}

/// "ORIGIN" when every remote branch comes from origin, else "DISTANTES".
fn remote_title(loaded: &Loaded) -> String {
    let mut remotes = loaded
        .data
        .refs
        .iter()
        .filter(|r| r.kind == RefKind::Remote)
        .filter_map(|r| r.name.split('/').next());
    match remotes.next() {
        Some(first) if remotes.all(|r| r == first) => first.to_uppercase(),
        _ => i18n::tr("REMOTES", "DISTANTES").to_string(),
    }
}

/// A local branch that also exists on a remote (upstream, or `<remote>/<name>`).
fn on_remote(data: &crate::repo::RepoData, r: &RefInfo) -> bool {
    data.refs.iter().any(|o| {
        o.kind == RefKind::Remote
            && (r.upstream.as_deref() == Some(o.name.as_str())
                || o.name.split_once('/').is_some_and(|(_, n)| n == r.name))
    })
}
