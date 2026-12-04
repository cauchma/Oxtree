//! Merge bar (T-014): three fixed lines (36 + 36 + 28 px) in place of the
//! highlight bar, above the commit list. Everything shown comes from
//! `App::merge_bar_view` (no I/O here).

use iced::widget::pick_list::{self as pl, Handle};
use iced::widget::text::Wrapping;
use iced::widget::{Space, button, checkbox, column, container, pick_list, row, text};
use iced::{Alignment, Border, Element, Fill, Padding, Theme};

use super::conflicts::colors;
use super::icons::{Icon, icon};
use super::{flat_icon_button, primary_button, tip};
use crate::app::{App, Badge, MergeBar, MergeBarMsg, Message, RefChoice};
use crate::i18n;
use crate::theme;

/// Inner width under which "Switch and merge" reads "Merge…".
const NARROW_W: f32 = 560.0;
/// Characters of a pill's name under `NARROW_W`.
const NARROW_CHARS: usize = 14;

fn bar_msg(m: MergeBarMsg) -> Message {
    Message::MergeBar(m)
}

/// Pill of a branch: `theirs` colours for the source, `ours` for the target.
/// `empty`: no branch chosen: same outline, muted placeholder.
fn pill_style(source: bool, empty: bool) -> impl Fn(&Theme, pl::Status) -> pl::Style {
    move |_, status| {
        let (edge, fg, bg) = if source {
            (colors::theirs(), colors::theirs_text(), colors::theirs_bg())
        } else {
            (colors::ours(), colors::ours_text(), colors::ours_bg())
        };
        let edge = match status {
            pl::Status::Active => edge,
            _ => theme::mix(edge, theme::p().text, 0.25),
        };
        let fg = if empty { theme::p().text_muted } else { fg };
        pl::Style {
            text_color: fg,
            placeholder_color: theme::p().text_muted,
            handle_color: fg,
            background: bg.into(),
            border: Border {
                color: edge,
                width: 1.0,
                radius: theme::RADIUS.into(),
            },
        }
    }
}

/// A branch menu, or a still pill while the merge runs.
fn pill<'a>(
    options: Vec<RefChoice>,
    selected: Option<RefChoice>,
    source: bool,
    enabled: bool,
    narrow: bool,
    on: fn(RefChoice) -> MergeBarMsg,
) -> Element<'a, Message> {
    let placeholder = if source {
        i18n::tr("Choose a branch…", "Choisir une branche…")
    } else {
        i18n::tr("Choose…", "Choisir…")
    };
    let full = selected.as_ref().map(|c| c.name.clone());
    let empty = selected.is_none();
    // Narrow: a shorter name, no "— checked out" in the pill (the menu keeps it).
    let selected = selected.map(|c| {
        if narrow {
            RefChoice {
                chars: NARROW_CHARS,
                note: None,
                ..c
            }
        } else {
            RefChoice { note: None, ..c }
        }
    });
    let frozen_w = pill_width(&options, placeholder);
    let menu: Element<'a, Message> = if enabled {
        pick_list(options, selected, move |c| bar_msg(on(c)))
            .placeholder(placeholder)
            .font(theme::MONO)
            .text_size(11)
            .text_line_height(theme::lh(14.0))
            .padding(Padding::from([5.0, 8.0]))
            .handle(Handle::Arrow {
                size: Some(10.into()),
            })
            .style(pill_style(source, empty))
            .into()
    } else {
        let label = selected.map_or_else(|| placeholder.to_string(), |c| c.to_string());
        let style = pill_style(source, empty);
        // The menu's width, ▾ on its right edge: nothing moves on the click.
        container(
            row![
                text(label)
                    .font(theme::MONO)
                    .size(11)
                    .wrapping(Wrapping::None),
                Space::new().width(Fill),
                text("▾").size(10).wrapping(Wrapping::None),
            ]
            .align_y(Alignment::Center),
        )
        .width(frozen_w)
        .clip(true)
        .height(theme::CONTROL_S)
        .center_y(theme::CONTROL_S)
        .padding(Padding::from([0.0, 8.0]))
        .style(move |t: &Theme| {
            let s = style(t, pl::Status::Active);
            container::Style {
                text_color: Some(theme::alpha(s.text_color, 0.6)),
                background: Some(s.background),
                border: s.border,
                ..container::Style::default()
            }
        })
        .into()
    };
    match (full, enabled) {
        (_, false) => tip(menu, wait_hint()),
        (Some(f), true) => tip(menu, f),
        (None, true) => menu,
    }
}

/// Width of a branch menu as iced sizes a pick list: the longest label
/// (options or placeholder, monospace 11 px), the handle and the paddings.
fn pill_width(choices: &[RefChoice], placeholder: &str) -> f32 {
    let chars = choices
        .iter()
        .map(|c| c.to_string().chars().count())
        .chain([placeholder.chars().count()])
        .max()
        .unwrap_or(0);
    theme::mono_width(chars, 11.0) + 35.0
}

/// Tooltip of the controls frozen while the merge runs.
fn wait_hint() -> &'static str {
    i18n::tr("Wait for the merge to finish", "Attendez la fin du merge")
}

fn badge<'a>(kind: Badge, label: String) -> Element<'a, Message> {
    let pal = theme::p();
    let (fg, bg) = match kind {
        Badge::Green => (
            theme::mix(pal.text, pal.add, 0.6),
            theme::mix(pal.app_bg, pal.add, 0.18),
        ),
        Badge::Yellow => (colors::pending_text(), colors::pending_badge_bg()),
        Badge::Red => (pal.error_text, pal.del_gutter),
        Badge::Neutral => (pal.text_muted, pal.button_bg),
    };
    container(
        text(label)
            .size(11)
            .font(theme::MONO_BOLD)
            .color(fg)
            .wrapping(Wrapping::None),
    )
    .padding(Padding::from([1.0, 7.0]))
    .style(move |_: &Theme| container::Style {
        background: Some(bg.into()),
        border: Border::default().rounded(theme::LABEL_RADIUS),
        ..container::Style::default()
    })
    .into()
}

fn line<'a>(content: impl Into<Element<'a, Message>>, height: f32) -> Element<'a, Message> {
    container(content)
        .padding(Padding::from([0.0, theme::PAD_X]))
        .height(height)
        .center_y(height)
        .width(Fill)
        .into()
}

/// The bar, `width` px wide (the list column).
pub(super) fn bar<'a>(app: &'a App, bar: &'a MergeBar, width: f32) -> Element<'a, Message> {
    let Some(v) = app.merge_bar_view() else {
        return Space::new().into();
    };
    let idle = bar.running.is_none();
    let muted = theme::p().text_2;
    let word = |s: &'static str| text(s).size(12).color(muted).wrapping(Wrapping::None);

    // Line 1: Merge [source ▾] ⇄ into [target ▾] [main button] … ✕
    let sources = app.merge_source_choices();
    let targets = app.merge_target_choices();
    let selected_source = sources.iter().find(|c| c.full == bar.source).cloned();
    let selected_target = bar
        .target
        .as_ref()
        .and_then(|t| targets.iter().find(|c| c.name == *t).cloned());
    let source_name = crate::app::short_ref(&bar.source).to_string();
    let swap_hint = match (
        &bar.target,
        bar.source.starts_with("refs/heads/"),
        i18n::is_fr(),
    ) {
        (_, false, true) => format!(
            "{} ne peut pas recevoir de merge\u{a0}: ce n'est pas une branche locale",
            source_name
        ),
        (_, false, false) => format!("{source_name} cannot receive a merge: not a local branch"),
        (Some(t), true, true) => format!("Inverser\u{a0}: merger {t} dans {source_name}"),
        (Some(t), true, false) => format!("Swap: merge {t} into {source_name}"),
        (None, true, _) => i18n::tr("Choose a target first", "Choisissez d'abord une cible").into(),
    };
    let swap_hint = if bar.source.is_empty() {
        crate::app::no_source().to_string()
    } else {
        swap_hint
    };
    let swap_hint = if idle {
        swap_hint
    } else {
        wait_hint().to_string()
    };
    let narrow = width - 2.0 * theme::PAD_X < NARROW_W;
    // Drawn arrows, centred; filled when swapping is the thing to do.
    // A canvas icon keeps its colour: muted by hand when disabled.
    let swap_color = if v.swap_primary {
        theme::p().primary_text
    } else if bar.can_swap() && idle {
        theme::p().text_2
    } else {
        theme::p().text_muted
    };
    let swap = tip(
        button(container(icon(Icon::Swap(swap_color), 14.0)).center(Fill))
            .width(theme::CONTROL_S)
            .height(theme::CONTROL_S)
            .padding(0)
            .style(if v.swap_primary {
                theme::button_primary
            } else {
                theme::button_secondary
            })
            .on_press_maybe(bar.can_swap().then(|| bar_msg(MergeBarMsg::Swap))),
        swap_hint,
    );
    let close = tip(
        flat_icon_button(
            "✕",
            theme::CONTROL_S,
            idle.then(|| bar_msg(MergeBarMsg::Close)),
        ),
        if idle {
            i18n::tr("Close (Esc)", "Fermer (Échap)")
        } else {
            wait_hint()
        },
    );
    let inner = width - 2.0 * theme::PAD_X;
    let names = row![
        word(i18n::tr("Merge", "Merge")),
        pill(
            sources,
            selected_source,
            true,
            idle,
            narrow,
            MergeBarMsg::SetSource
        ),
        swap,
        word(i18n::tr("into", "dans")),
        pill(
            targets,
            selected_target,
            false,
            idle,
            narrow,
            MergeBarMsg::SetTarget
        ),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    // The one main button, right after the target: "Merge [x] into [y]
    // [Merge]", the sentence and its action; ✕ alone on the right.
    let switch_label = i18n::tr("Switch and merge", "Switch et merge");
    let (label, hint) = if narrow && v.button == switch_label {
        let full = v.hint.clone().unwrap_or_default();
        (
            i18n::tr("Merge…", "Merge…").to_string(),
            Some(format!("{switch_label} · {full}")),
        )
    } else if narrow && v.button == i18n::tr("Merging…", "Merge en cours…") {
        // The running label, short like the narrow "Merge…".
        (i18n::tr("Merging…", "Merge…").to_string(), v.hint.clone())
    } else {
        (v.button.clone(), v.hint.clone())
    };
    let button_w = super::label_w(&label, 12.0) + 24.0;
    let go = v.go.map(|_| bar_msg(MergeBarMsg::Run));
    let main: Element<'a, Message> = primary_button(label, theme::CONTROL_S, go).into();
    let main = match hint {
        Some(h) => tip(main, h),
        None => main,
    };
    // The names keep their width while they fit, else are cut to what
    // is left (button width estimated at the monospace advance, never
    // under the real one): the button always follows the target and ✕
    // stays alone on the right.
    let names_max = (inner - button_w - theme::CONTROL_S - 12.0 - 2.0 * 8.0).max(0.0);
    let l1 = row![
        container(names).max_width(names_max).clip(true),
        // 8 + 4 px: the action set apart from its sentence.
        container(main).padding(Padding {
            left: 4.0,
            ..Padding::ZERO
        }),
        Space::new().width(Fill),
        close
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    // Line 2: label · sentence, cut with "…" where it would be clipped
    // (estimated at 7 px a character) and given whole on hover.
    let badge_w = v.badge.as_ref().map_or(0.0, |(_, b)| {
        theme::mono_width(b.chars().count(), 11.0) + 22.0
    });
    let free = (inner - badge_w - 8.0).max(0.0);
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // A small positive width.
    let chars = ((free / 7.0).floor() as usize).max(8);
    let phrase = crate::format::ellipsize(&v.phrase, chars).into_owned();
    let mut l2 = row![].spacing(8).align_y(Alignment::Center);
    if let Some((kind, label)) = v.badge.clone() {
        l2 = l2.push(badge(kind, label));
    }
    // Whole on hover, only when cut.
    let cut = phrase != v.phrase;
    let sentence = container(text(phrase).size(13).wrapping(Wrapping::None))
        .width(Fill)
        .clip(true);
    l2 = l2.push(if cut {
        tip(sentence, v.phrase.clone())
    } else {
        sentence.into()
    });

    // Line 3: details, then the checkbox or the link right after them.
    let mut details = row![].align_y(Alignment::Center);
    let mut details_w = 0.0;
    for (t, mono) in &v.details {
        let size = if *mono { 11.0 } else { 12.0 };
        details_w += super::label_w(t, size);
        let t = text(t.clone())
            .wrapping(Wrapping::None)
            .color(theme::p().text_muted);
        details = details.push(if *mono {
            t.font(theme::MONO).size(11)
        } else {
            t.size(12)
        });
    }
    let mut extras: Vec<Element<'a, Message>> = Vec::new();
    let mut extras_w = 0.0;
    if let Some(on) = v.no_ff {
        let full = i18n::tr(
            "Create a merge commit anyway (--no-ff)",
            "Créer quand même un commit de merge (--no-ff)",
        );
        let short = i18n::tr("Merge commit (--no-ff)", "Commit de merge (--no-ff)");
        let shown = if narrow { short } else { full };
        extras_w += 12.0 + 6.0 + super::label_w(shown, 12.0) + 16.0;
        let b = checkbox(on)
            .label(shown)
            .on_toggle_maybe(idle.then_some(|b| bar_msg(MergeBarMsg::ToggleNoFf(b))))
            .size(12)
            .spacing(6)
            .text_size(12)
            .text_wrapping(Wrapping::None)
            .style(theme::checkbox_style);
        extras.push(if narrow { tip(b, full) } else { b.into() });
    }
    if let Some((label, msg)) = v.link.clone() {
        extras_w += super::label_w(&label, 12.0) + 16.0;
        extras.push(
            button(text(label).size(12).wrapping(Wrapping::None))
                .padding(Padding::from([4.0, 0.0]))
                .style(theme::button_link)
                .on_press_maybe(idle.then_some(msg))
                .into(),
        );
    }
    // Same rule as line 1: the details are cut to what is left, the
    // checkbox or link right after them; whole on hover when cut.
    let cut = details_w + extras_w > inner;
    let details: Element<'a, Message> = container(details)
        .max_width((inner - extras_w).max(0.0))
        .clip(true)
        .into();
    let whole = v
        .details
        .iter()
        .map(|(t, _)| t.as_str())
        .collect::<String>();
    let details = match (v.details_tip.clone(), cut) {
        (Some(t), _) => tip(details, t),
        (None, true) => tip(details, whole),
        (None, false) => details,
    };
    let l3 = row![details]
        .extend(extras)
        .spacing(16)
        .align_y(Alignment::Center);
    container(column![
        line(l1, theme::BAR_H),
        line(l2, theme::BAR_H),
        line(l3, theme::ITEM_H)
    ])
    .width(Fill)
    .style(theme::panel)
    .into()
}
