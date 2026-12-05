//! The branch popup under the branch button of the top bar: its frame and
//! layer, the selector (T-021) and the creation form (T-020).

use iced::widget::text::Wrapping;
use iced::widget::{
    Id, Space, button, checkbox, column, container, mouse_area, opaque, row, scrollable, text,
    text_input,
};
use iced::{Alignment, Element, Fill, Padding};

use crate::app::{
    Active, App, Base, BranchList, EnterAction, FooterLevel, HEADER_H, Loaded, MsgLevel, NameCheck,
    NewBranch, PopupMode, PopupMsg, ROW_H, Section, check_message, footer_text,
};
use crate::format::{self, plural};
use crate::i18n;
use crate::repo::{HeadState, RefKind};
use crate::theme;
use crate::ui::icons::{Icon, icon};
use crate::ui::{flat_icon_button, label_w, primary_button, text_button, tip};

use super::Message;

/// Width of the labels column ("Name", "From").
const LABEL_W: f32 = 56.0;

fn msg(m: PopupMsg) -> Message {
    Message::BranchPopup(m)
}

/// Left edge of the popup: under the branch button, whose left edge
/// follows the project button (its width read from the layout, see
/// `top_bar`), brought back into the window.
fn left(app: &App, width: f32) -> f32 {
    // Bar padding, sidebar button, gap, logo, gap, project button, gap.
    let x = super::IDENTITY_X + app.popup_anchor + 12.0;
    x.min(app.window.width - 20.0 - width).max(20.0)
}

/// The popup's layer over the window: a click outside closes it and reaches
/// nothing below.
pub(super) fn layer(app: &App) -> Option<Element<'_, Message>> {
    let width = crate::app::POPUP_W.min(app.window.width - 40.0).max(200.0);
    let (content, pad) = match &app.branch_popup.as_ref()?.mode {
        PopupMode::List(l) => (list(app, l, width), 8),
        PopupMode::Form(f) => (form(app, f), 12),
    };
    let frame = container(content)
        .width(width)
        .padding(pad)
        .style(theme::menu_box);
    Some(opaque(
        mouse_area(
            container(opaque(frame))
                .width(Fill)
                .height(Fill)
                .padding(Padding {
                    top: crate::app::POPUP_TOP,
                    left: left(app, width),
                    ..Padding::ZERO
                }),
        )
        .on_press(msg(PopupMsg::Close)),
    ))
}

fn label<'a>(s: &'a str) -> Element<'a, Message> {
    container(text(s).size(12).color(theme::p().text_muted))
        .width(LABEL_W)
        .height(28)
        .center_y(28)
        .into()
}

/// A link with 4 px above and below: a 24 px target.
fn link<'a>(s: String, m: Message) -> Element<'a, Message> {
    button(text(s).size(12).wrapping(Wrapping::None))
        .padding(Padding::from([4.0, 0.0]))
        .style(theme::button_link)
        .on_press(m)
        .into()
}

fn chip<'a>(name: &str, color: iced::Color) -> Element<'a, Message> {
    container(
        text(name.to_string())
            .size(11)
            .font(theme::MONO)
            .wrapping(Wrapping::None),
    )
    .padding(Padding::from([1.0, 6.0]))
    .style(theme::label(color, false))
    .into()
}

/// The line under the name: what the check says (with its link), else an
/// information about the base, else nothing (16 px kept).
fn name_message<'a>(app: &'a App, f: &'a NewBranch) -> Element<'a, Message> {
    let Some(loaded) = app.loaded() else {
        return Space::new().height(16).into();
    };
    let refs = &loaded.data.refs;
    let check = app.new_branch_check().unwrap_or(NameCheck::Empty);
    let fr = i18n::is_fr();
    let said = check_message(&check, &f.name, refs, f.submitted).or_else(|| {
        if check.blocks() {
            None
        } else if let Some(up) = &f.label.remote_tip {
            Some((
                MsgLevel::Muted,
                if fr {
                    format!("Ne suivra pas {up}\u{a0}: Publish au premier push.")
                } else {
                    format!("Will not track {up}: Publish on first push.")
                },
            ))
        } else if f.label.keeps > 0 && matches!(f.base, Base::Head { .. }) {
            let n = f.label.keeps;
            Some((
                MsgLevel::Good,
                if fr {
                    format!("Garde les {n} commits qui ne sont sur aucune branche.")
                } else {
                    format!("Keeps the {n} commits that are on no branch.")
                },
            ))
        } else {
            None
        }
    });
    let Some((level, mut message)) = said else {
        return Space::new().height(16).into();
    };
    if matches!(check, NameCheck::Exists { current: true, .. }) {
        message.push_str(i18n::tr(" (you are on it)", " (vous êtes dessus)"));
    }
    let (mark, color) = match level {
        MsgLevel::Muted => (None, theme::p().text_muted),
        MsgLevel::Error => (
            Some(icon(
                Icon::Problem {
                    warning: false,
                    color: theme::p().del,
                },
                12.0,
            )),
            theme::p().text_2,
        ),
        MsgLevel::Warning => (
            Some(icon(
                Icon::Problem {
                    warning: true,
                    color: theme::p().tag,
                },
                12.0,
            )),
            theme::p().text_2,
        ),
        MsgLevel::Good => (Some(icon(Icon::Check, 12.0)), theme::p().text_2),
    };
    let action = match &check {
        NameCheck::Exists {
            index,
            current: false,
        } if !f.running => Some(link(
            i18n::tr("Switch to it", "Switcher dessus").to_string(),
            msg(PopupMsg::SwitchTo(*index)),
        )),
        NameCheck::Valid {
            remote: Some(i), ..
        } if !f.running => {
            let up = refs.get(*i).map_or("", |r| r.name.as_str());
            Some(link(
                if fr {
                    format!("Switcher dessus à la place (upstream {up})")
                } else {
                    format!("Switch to it instead (tracking {up})")
                },
                msg(PopupMsg::SwitchTo(*i)),
            ))
        }
        _ => None,
    };
    let mut lines = column![
        text(message)
            .size(12)
            .color(color)
            .wrapping(Wrapping::WordOrGlyph)
    ];
    if let Some(a) = action {
        lines = lines.push(a);
    }
    let mut line = row![].spacing(6).align_y(Alignment::Start);
    if let Some(m) = mark {
        line = line.push(container(m).padding(Padding {
            top: 2.0,
            ..Padding::ZERO
        }));
    }
    line.push(lines.width(Fill)).into()
}

/// Room for "From"'s value: the popup minus its paddings, the labels
/// column and its gap.
const BASE_ROOM: f32 = crate::app::POPUP_W - 2.0 * 12.0 - LABEL_W - 8.0;

/// "From": the base, fixed by the entry used: hash first, the refs, then
/// the subject cut to the room left; all of it on hover.
fn base_line<'a>(f: &'a NewBranch) -> Element<'a, Message> {
    let b = &f.label;
    let mono = |s: String, c: iced::Color| {
        text(s)
            .size(12)
            .font(theme::MONO)
            .color(c)
            .wrapping(Wrapping::None)
    };
    let mut used = label_w(&b.short, 12.0) + 8.0;
    let mut line = row![mono(b.short.clone(), theme::p().link)]
        .spacing(8)
        .align_y(Alignment::Center);
    let mut pill = |line: iced::widget::Row<'a, Message>, name: &str, color| {
        let shown = format::ellipsize(name, 16).into_owned();
        used += label_w(&shown, 11.0) + 12.0 + 8.0;
        line.push(chip(&shown, color))
    };
    let mut all = vec![b.short.clone()];
    match f.base {
        Base::Head { .. } => {
            if let Some(branch) = &b.head_branch {
                line = pill(line, branch, theme::p().primary);
                all.push(branch.clone());
                line = line.push(mono("HEAD".to_string(), theme::p().text_2));
                used += label_w("HEAD", 12.0) + 8.0;
            } else {
                let d = i18n::tr("detached HEAD", "HEAD détachée");
                line = line.push(mono(d.to_string(), theme::p().text_2));
                used += label_w(d, 12.0) + 8.0;
                all.push(d.to_string());
            }
        }
        Base::Commit { .. } => {
            for r in &b.refs {
                line = pill(line, r, theme::p().tag);
                all.push(r.clone());
            }
        }
    }
    all.push(b.summary.clone());
    let chars = ((BASE_ROOM - used) / theme::mono_width(1, 12.0))
        .floor()
        .max(0.0) as usize;
    if chars >= 4 {
        line = line.push(
            text(format::ellipsize(&b.summary, chars).into_owned())
                .size(12)
                .color(theme::p().text)
                .wrapping(Wrapping::None),
        );
    }
    tip(container(line).width(Fill).clip(true), all.join(" "))
}

/// Under "Switch to it": what happens to the changes, or where you stay.
fn after_line<'a>(app: &'a App, f: &'a NewBranch) -> Option<Element<'a, Message>> {
    let fr = i18n::is_fr();
    let nb = '\u{a0}';
    let new_branch = i18n::tr("the new branch", "la nouvelle branche");
    let x = if f.name.is_empty() {
        new_branch
    } else {
        f.name.as_str()
    };
    let small = |s: String| {
        text(s)
            .size(11)
            .color(theme::p().text_muted)
            .wrapping(Wrapping::WordOrGlyph)
    };
    if !app.new_branch_switches() {
        let stay = match (&f.label.head_branch, f.label.detached, fr) {
            (_, true, true) => format!("Vous restez sur la HEAD détachée ({}).", f.label.short),
            (_, true, false) => format!("You stay on the detached HEAD ({}).", f.label.short),
            (head, false, _) => {
                let head = head
                    .clone()
                    .or_else(|| app.loaded().and_then(head_name))
                    .unwrap_or_default();
                if fr {
                    format!("Vous restez sur {head}.")
                } else {
                    format!("You stay on {head}.")
                }
            }
        };
        return Some(small(stay).into());
    }
    let mut col = column![].spacing(2);
    let lost = app.new_branch_loses();
    if lost > 0 {
        let n = plural(lost, "commit", "commits", "commit", "commits");
        let tick = if fr {
            format!("«{nb}Switcher dessus{nb}»")
        } else {
            "\u{201c}Switch to it\u{201d}".to_string()
        };
        col = col.push(small(if fr {
            let (sont, ils) = if lost > 1 {
                ("ne sont", "ils n'apparaîtront")
            } else {
                ("n'est", "il n'apparaîtra")
            };
            format!(
                "{n} de la HEAD détachée {sont} sur aucune branche{nb}: {ils} plus dans le \
                 graphe. Décochez {tick} pour les garder."
            )
        } else {
            let (are, they) = if lost == 1 {
                ("is", "it")
            } else {
                ("are", "they")
            };
            format!(
                "{n} of the detached HEAD {are} on no branch: {they} will no longer show in \
                 the graph. Untick {tick} to keep them."
            )
        }));
    }
    let n = app.change_count.map_or(0, |c| c.files);
    if n > 0 {
        let files = crate::app::modified_files(n);
        let head_base = matches!(f.base, Base::Head { .. });
        let text = match (fr, head_base) {
            (true, true) => {
                let suit = if n > 1 { "vous suivent" } else { "vous suit" };
                format!("{files} {suit} sur {x} (rien n'est perdu).")
            }
            (true, false) => {
                let suit = if n > 1 { "vous suivent" } else { "vous suit" };
                format!(
                    "{files} {suit} sur {x} (rien n'est perdu). Pour les laisser ici, \
                     commitez-les d'abord."
                )
            }
            (false, true) => {
                let come = if n == 1 { "comes" } else { "come" };
                format!("{files} {come} with you to {x} (nothing is lost).")
            }
            (false, false) => {
                let come = if n == 1 { "comes" } else { "come" };
                format!(
                    "{files} {come} with you to {x} (nothing is lost). To leave them here, \
                     commit them first."
                )
            }
        };
        col = col.push(small(text));
        if !head_base {
            col = col.push(link(
                i18n::tr("View changes", "Voir les modifications").to_string(),
                msg(PopupMsg::ViewChanges),
            ));
        }
    }
    (lost > 0 || n > 0).then(|| col.into())
}

fn head_name(l: &crate::app::Loaded) -> Option<String> {
    l.data
        .refs
        .iter()
        .find(|r| r.kind == RefKind::Local && r.is_head)
        .map(|r| r.name.clone())
}

fn form<'a>(app: &'a App, f: &'a NewBranch) -> Element<'a, Message> {
    let mut title = row![].spacing(4).align_y(Alignment::Center);
    if f.from_list.is_some() {
        title = title.push(tip(
            flat_icon_button(
                "‹",
                theme::CONTROL_S,
                (!f.running).then_some(msg(PopupMsg::Back)),
            ),
            i18n::tr("Back to the list (Esc)", "Retour à la liste (Échap)"),
        ));
    }
    let title = title.push(
        row![
            text(i18n::tr("New branch", "Nouvelle branche"))
                .size(13)
                .font(theme::SANS_SEMIBOLD)
                .color(theme::p().text)
                .width(Fill),
            tip(
                flat_icon_button("✕", theme::CONTROL_S, Some(msg(PopupMsg::Close))),
                i18n::tr("Close (Esc)", "Fermer (Échap)"),
            ),
        ]
        .align_y(Alignment::Center),
    );

    let mut field = text_input(i18n::tr("branch-name", "nom-de-la-branche"), &f.name)
        .id(Id::new(crate::app::NAME_ID))
        .font(theme::MONO)
        .size(12)
        .line_height(theme::lh(16.0))
        .padding(Padding::from([6.0, 8.0]))
        .style(theme::input(theme::p().link));
    if !f.running {
        field = field
            .on_input(|s| msg(PopupMsg::Name(s)))
            .on_submit(msg(PopupMsg::Submit));
    }
    let name = row![
        label(i18n::tr("Name", "Nom")),
        column![field, name_message(app, f)].spacing(4).width(Fill),
    ]
    .spacing(8)
    .align_y(Alignment::Start);

    let from = row![
        label(i18n::tr("From", "Depuis")),
        container(base_line(f)).height(28).center_y(28).width(Fill),
    ]
    .spacing(8);

    // "Switch to it": not during a merge (creation only).
    let merge_reason = app
        .merge
        .is_some()
        .then(|| crate::app::busy_reason("merge"));
    let mut tick = checkbox(app.new_branch_switches())
        .label(i18n::tr("Switch to it", "Switcher dessus"))
        .size(14)
        .spacing(8)
        .text_size(12)
        .style(theme::checkbox_style);
    if merge_reason.is_none() && !f.running {
        tick = tick.on_toggle(|on| msg(PopupMsg::Switch(on)));
    }
    let tick: Element<'a, Message> = match merge_reason {
        Some(reason) => tip(tick, reason),
        None => tick.into(),
    };
    let mut checks = column![container(tick).height(28).center_y(28)].spacing(2);
    if let Some(after) = after_line(app, f) {
        checks = checks.push(after);
    }
    let checks = row![Space::new().width(LABEL_W), checks.width(Fill)].spacing(8);

    let lost = app.new_branch_loses() > 0;
    let switches = app.new_branch_switches();
    let action = if f.running {
        i18n::tr("Creating…", "Création…")
    } else if lost {
        i18n::tr("Create and switch anyway", "Créer et switcher quand même")
    } else if switches {
        i18n::tr("Create and switch", "Créer et switcher")
    } else {
        i18n::tr("Create branch", "Créer la branche")
    };
    let blocked = app.new_branch_blocked();
    let press = (blocked.is_none() && !f.running).then(|| msg(PopupMsg::Confirm));
    let mut main = primary_button(action, theme::CONTROL_S, press);
    if lost {
        main = main.style(theme::button_danger);
    }
    let main: Element<'a, Message> = match blocked.filter(|_| !f.running) {
        Some(reason) => tip(main, reason),
        None if lost => tip(
            main,
            i18n::tr(
                "Enter disabled: commits would be lost, confirm with the mouse",
                "Entrée inactive\u{a0}: des commits seraient perdus, confirmez à la souris",
            ),
        ),
        None => main.into(),
    };
    let buttons = row![
        Space::new().width(Fill),
        text_button(
            i18n::tr("Cancel", "Annuler"),
            theme::CONTROL_S,
            (!f.running).then(|| msg(PopupMsg::Close)),
        ),
        main,
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let mut col = column![title, name, from, checks, buttons].spacing(8);
    if let Some((error, changes)) = &f.error {
        // With files in the way, the second line lists them (in mono).
        let mut lines = column![].spacing(2).width(Fill);
        for (i, l) in error.lines().enumerate() {
            let files = *changes && i == 1;
            lines = lines.push(
                text(l.to_string())
                    .size(if files { 11 } else { 12 })
                    .font(if files { theme::MONO } else { theme::SANS })
                    .color(theme::p().error_text)
                    .wrapping(Wrapping::WordOrGlyph),
            );
        }
        if *changes {
            lines = lines.push(
                button(
                    text(i18n::tr("View changes", "Voir les modifications"))
                        .size(12)
                        .color(theme::p().error_text),
                )
                .padding(Padding::from([4.0, 0.0]))
                .style(theme::button_link)
                .on_press(msg(PopupMsg::ViewChanges)),
            );
        }
        col = col.push(
            container(
                row![
                    icon(
                        Icon::Problem {
                            warning: false,
                            color: theme::p().error_text,
                        },
                        14.0
                    ),
                    lines,
                ]
                .spacing(8)
                .align_y(Alignment::Start),
            )
            .width(Fill)
            .padding(8)
            .style(theme::filled(theme::p().del_gutter)),
        );
    }
    col.into()
}

/// HEAD as the create row says it: its branch, or the detached commit.
fn head_label(l: &Loaded) -> String {
    match &l.data.head {
        HeadState::Branch { name, .. } | HeadState::Unborn { name } => name.clone(),
        HeadState::Detached { target } => {
            let short = l.data.commits.get(*target).map_or("", |c| c.short.as_str());
            if i18n::is_fr() {
                format!("HEAD détachée ({short})")
            } else {
                format!("detached HEAD ({short})")
            }
        }
    }
}

fn rule<'a>() -> Element<'a, Message> {
    container(Space::new())
        .width(Fill)
        .height(1)
        .style(theme::divider)
        .into()
}

/// The selector: the field, the pinned create row, the sections, the
/// footer.
fn list<'a>(app: &'a App, l: &'a BranchList, width: f32) -> Element<'a, Message> {
    let Some(loaded) = app.loaded() else {
        return Space::new().into();
    };
    // Inside the popup's 8 px paddings.
    let room = width - 2.0 * 8.0;
    let field = text_input(
        i18n::tr(
            "Filter, or type a new branch name…",
            "Filtrer, ou taper le nom d'une nouvelle branche…",
        ),
        &l.filter,
    )
    .id(Id::new(crate::app::NAME_ID))
    .font(theme::MONO)
    .size(12)
    .line_height(theme::lh(16.0))
    .padding(Padding::from([6.0, 8.0]))
    .style(theme::input(theme::p().link))
    .on_input(|s| msg(PopupMsg::Name(s)))
    .on_submit(msg(PopupMsg::Submit));

    let mut col = column![field, create_line(app, loaded, l, room)].spacing(4);
    if l.rows.is_empty() {
        if !l.filter.is_empty() {
            let none = if i18n::is_fr() {
                format!("Aucune branche ne contient «\u{a0}{}\u{a0}».", l.filter)
            } else {
                format!("No branch contains \u{201c}{}\u{201d}.", l.filter)
            };
            col = col.push(rule()).push(
                container(
                    text(none)
                        .size(12)
                        .color(theme::p().text_muted)
                        .wrapping(Wrapping::WordOrGlyph),
                )
                .padding(Padding::from([6.0, 8.0])),
            );
        }
    } else {
        // The list shrinks with a low window (3 rows at least); the field
        // and the footer stay.
        let max_h = crate::app::list_max_h(app.window.height);
        col = col.push(rule()).push(
            container(
                scrollable(sections(app, loaded, l, room))
                    .direction(theme::vertical_scrollbar())
                    .style(theme::scroll_style)
                    .id(Id::new(crate::app::BRANCH_LIST_ID))
                    .on_scroll(|v| {
                        msg(PopupMsg::Scrolled(v.absolute_offset().y, v.bounds().height))
                    }),
            )
            .max_height(max_h),
        );
    }
    col.push(rule()).push(footer(app, room)).into()
}

/// The pinned create row (always from HEAD) and its "Options…".
fn create_line<'a>(
    app: &'a App,
    loaded: &'a Loaded,
    l: &'a BranchList,
    room: f32,
) -> Element<'a, Message> {
    let Some(c) = app.list_create() else {
        return Space::new().into();
    };
    let fr = i18n::is_fr();
    let color = if c.enabled {
        theme::p().text
    } else {
        theme::p().text_muted
    };
    let label = if c.new {
        i18n::tr("New branch…", "Nouvelle branche…").to_string()
    } else if fr {
        format!("Créer la branche «\u{a0}{}\u{a0}»", l.filter)
    } else {
        format!("Create branch \u{201c}{}\u{201d}", l.filter)
    };
    let from = if fr {
        format!("depuis {}", head_label(loaded))
    } else {
        format!("from {}", head_label(loaded))
    };
    let options = c.options && !c.new;
    let options_label = i18n::tr("Options…", "Options…");
    // What the label and "from …" have once the +, the paddings and the
    // right side are placed.
    let mut right_w = if options {
        label_w(options_label, 12.0) + 24.0 + 8.0
    } else {
        0.0
    };
    if let Some(note) = &c.note {
        right_w += label_w(note, 12.0) + 8.0 + if c.mark { 18.0 } else { 0.0 };
    }
    let label_room = room - 2.0 * 8.0 - 12.0 - 8.0 - right_w;
    let label_chars = (label_room / label_w("x", 13.0)).floor().max(8.0) as usize;
    let shown_label = format::ellipsize(&label, label_chars).into_owned();
    let from_room = label_room - label_w(&shown_label, 13.0) - 8.0;
    let from_chars = (from_room / label_w("x", 12.0)).floor().max(0.0) as usize;
    let mut line = row![
        text("+").size(14).color(theme::p().text_muted),
        text(shown_label)
            .size(13)
            .color(color)
            .wrapping(Wrapping::None),
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    if from_chars >= 8 {
        line = line.push(
            text(format::ellipsize(&from, from_chars).into_owned())
                .size(12)
                .color(theme::p().text_muted)
                .wrapping(Wrapping::None),
        );
    }
    line = line.push(Space::new().width(Fill));
    if let Some(note) = &c.note {
        if c.mark {
            line = line.push(icon(
                Icon::Problem {
                    warning: false,
                    color: theme::p().del,
                },
                12.0,
            ));
        }
        line = line.push(
            text(note.clone())
                .size(12)
                .color(theme::p().text_muted)
                .wrapping(Wrapping::None),
        );
    }
    let asking = app.branch_confirm.as_ref().is_some_and(|c| c.popup);
    let active = l.active == Active::Create && !asking;
    let main = button(line.height(Fill))
        .width(Fill)
        .height(ROW_H)
        .padding(Padding::from([0.0, 8.0]))
        .style(theme::button_item(active && c.enabled))
        .on_press_maybe(c.enabled.then(|| msg(PopupMsg::PickCreate)));
    let main: Element<'a, Message> = match c.reason.clone().filter(|_| !c.enabled) {
        Some(reason) => tip(main, reason),
        None => main.into(),
    };
    if !options {
        return main;
    }
    row![
        main,
        tip(
            text_button(
                options_label,
                theme::CONTROL_S,
                Some(msg(PopupMsg::Options))
            ),
            i18n::tr(
                "Create without switching, or check the base (Shift+Enter)",
                "Créer sans switcher, ou vérifier la base (Maj+Entrée)",
            ),
        ),
    ]
    .spacing(8)
    .align_y(Alignment::Center)
    .into()
}

fn section_title(loaded: &Loaded, section: Section) -> String {
    match section {
        Section::Recent => i18n::tr("RECENT", "RÉCENTES").to_string(),
        Section::Local => "LOCAL".to_string(),
        Section::Remote => format!(
            "{} · {}",
            super::sidebar::remote_title(loaded),
            i18n::tr("not local yet", "pas encore en local")
        ),
    }
}

/// The rows under their section headers, the question under its row, and
/// "… and n more".
fn sections<'a>(
    app: &'a App,
    loaded: &'a Loaded,
    l: &'a BranchList,
    room: f32,
) -> Element<'a, Message> {
    let mut col = column![].width(Fill);
    let mut last = None;
    for (i, r) in l.rows.iter().enumerate() {
        if last != Some(r.section) {
            last = Some(r.section);
            let count = l.rows.iter().filter(|x| x.section == r.section).count();
            col = col.push(
                row![
                    text(section_title(loaded, r.section))
                        .size(11)
                        .font(theme::SANS_SEMIBOLD)
                        .color(theme::p().text_muted)
                        .width(Fill)
                        .wrapping(Wrapping::None),
                    text(count.to_string())
                        .size(11)
                        .font(theme::SANS_SEMIBOLD)
                        .color(theme::p().text_muted),
                ]
                .height(HEADER_H)
                .padding(Padding::from([0.0, 8.0]))
                .align_y(Alignment::Center),
            );
        }
        col = col.push(branch_row(app, loaded, l, i, room));
        if let Some(c) = app
            .branch_confirm
            .as_ref()
            .filter(|c| c.popup && c.ref_index == r.ref_index && l.active == Active::Row(i))
        {
            // The sidebar's question, given the room it has in a sidebar
            // that wide (its paddings and scrollbar added back).
            col = col.push(super::sidebar::confirm_banner(
                app,
                c,
                room + 2.0 * 12.0 + 8.0,
            ));
        }
    }
    if l.more > 0 {
        let n = l.more;
        let more = if i18n::is_fr() {
            format!("… et {n} autres\u{a0}: précisez le filtre")
        } else {
            format!("… and {n} more: refine the filter")
        };
        col = col.push(
            container(text(more).size(12).color(theme::p().text_muted))
                .height(ROW_H)
                .center_y(ROW_H)
                .padding(Padding::from([0.0, 8.0])),
        );
    }
    col.into()
}

/// The name with the part matching the filter highlighted.
fn highlighted<'a>(name: &str, filter: &str, color: iced::Color) -> Element<'a, Message> {
    let mono = |s: &str, c: iced::Color| {
        text(s.to_string())
            .size(13)
            .font(theme::MONO)
            .color(c)
            .wrapping(Wrapping::None)
    };
    match format::find_ci(name, filter) {
        Some((a, b)) => row![
            mono(&name[..a], color),
            container(mono(&name[a..b], theme::p().match_text))
                .style(theme::filled(theme::p().match_bg)),
            mono(&name[b..], color),
        ]
        .into(),
        None => mono(name, color).into(),
    }
}

/// A branch row: mark, name, badges, date (hidden first when the name is
/// long, then the name is cut, complete on hover).
fn branch_row<'a>(
    app: &'a App,
    loaded: &'a Loaded,
    l: &'a BranchList,
    i: usize,
    room: f32,
) -> Element<'a, Message> {
    let Some(r) = l
        .rows
        .get(i)
        .and_then(|row| loaded.data.refs.get(row.ref_index))
    else {
        return Space::new().into();
    };
    let local = r.kind == RefKind::Local;
    let lane = theme::lane_color(app.color_of(loaded, r.target));
    let mark = container(icon(
        Icon::Dot {
            color: lane,
            filled: local,
        },
        10.0,
    ))
    .width(16)
    .center_x(16);
    // A badge: its text, its paddings (pills only) and the gap.
    let badge_w = |label: &str, pill: bool| {
        theme::mono_width(label.chars().count(), 11.0) + if pill { 12.0 } else { 0.0 } + 8.0
    };
    let mut badges = row![].spacing(8).align_y(Alignment::Center);
    let mut badges_w = 0.0;
    if r.is_head {
        badges_w += badge_w("HEAD", true);
        badges = badges.push(
            container(
                text("HEAD")
                    .size(11)
                    .font(theme::MONO_BOLD)
                    .color(theme::p().primary_text),
            )
            .padding(Padding::from([1.0, 6.0]))
            .style(theme::label(theme::p().primary, true)),
        );
    }
    if let Some((ahead, behind)) = r.ahead_behind.filter(|_| local) {
        for (n, glyph, color) in [(ahead, "↑", theme::p().add), (behind, "↓", theme::p().del)] {
            if n > 0 {
                let label = format!("{glyph}{n}");
                badges_w += badge_w(&label, false);
                badges = badges.push(
                    text(label)
                        .size(11)
                        .font(theme::MONO)
                        .color(color)
                        .wrapping(Wrapping::None),
                );
            }
        }
    }
    if let Some(path) = local.then(|| app.worktree_of(&r.name)).flatten() {
        badges_w += badge_w("worktree", true);
        badges = badges.push(tip(
            container(
                text("worktree")
                    .size(11)
                    .font(theme::MONO)
                    .color(theme::p().text_2),
            )
            .padding(Padding::from([1.0, 6.0]))
            .style(theme::label(theme::p().text_muted, false)),
            path.display().to_string(),
        ));
    }
    let date = l.dates.get(i).cloned().unwrap_or_default();
    let date_w = label_w(&date, 12.0) + 8.0;
    // Inside the row: its paddings, the mark and its gap, the badges.
    let name_room = room - 2.0 * 8.0 - 16.0 - 8.0 - badges_w;
    let show_date = theme::mono_width(r.name.chars().count(), 13.0) + date_w <= name_room;
    let chars = (name_room / theme::mono_width(1, 13.0)).floor().max(4.0) as usize;
    let shown = format::ellipsize(&r.name, chars);
    let cut = matches!(shown, std::borrow::Cow::Owned(_));
    let color = if local {
        theme::p().text
    } else {
        theme::p().text_2
    };
    let mut line = row![mark, highlighted(&shown, &l.filter, color), badges]
        .spacing(8)
        .align_y(Alignment::Center)
        .push(Space::new().width(Fill));
    if show_date {
        line = line.push(
            text(date)
                .size(12)
                .color(theme::p().text_muted)
                .wrapping(Wrapping::None),
        );
    }
    let b = button(line.height(Fill))
        .width(Fill)
        .height(ROW_H)
        .padding(Padding::from([0.0, 8.0]))
        .style(theme::button_item(l.active == Active::Row(i)))
        .on_press(msg(PopupMsg::Pick(i)));
    if cut {
        tip(b, r.name.clone())
    } else {
        b.into()
    }
}

/// What Enter does (or why nothing, with ⚠), and the keys on the right
/// only when it fits; cut last ("…"), a path by its start.
fn footer<'a>(app: &'a App, room: f32) -> Element<'a, Message> {
    let Some(enter) = app.list_enter() else {
        return Space::new().height(ROW_H).into();
    };
    let question = matches!(enter, EnterAction::Question { .. });
    let (full, level) = footer_text(&enter);
    let warn = matches!(level, Some(FooterLevel::Warning | FooterLevel::Error));
    let hint = if question {
        i18n::tr("Esc cancel", "Échap annuler")
    } else {
        i18n::tr("↑↓ select · Esc close", "↑↓ choisir · Échap fermer")
    };
    let inner = room - 2.0 * 8.0 - if warn { 18.0 } else { 0.0 };
    let full_w = label_w(&full, 12.0);
    let show_hint = full_w + 16.0 + theme::mono_width(hint.chars().count(), 11.0) <= inner;
    let shown = if full_w <= inner {
        full.clone()
    } else {
        let chars = (inner / label_w("x", 12.0)).floor().max(8.0) as usize;
        match &enter {
            EnterAction::Worktree(path) => {
                let head = footer_text(&EnterAction::Worktree(String::new())).0;
                let keep = chars.saturating_sub(head.chars().count()).max(8);
                footer_text(&EnterAction::Worktree(
                    format::ellipsize_start(path, keep).into_owned(),
                ))
                .0
            }
            _ => format::ellipsize(&full, chars).into_owned(),
        }
    };
    let cut = shown != full;
    let mut line = row![].spacing(6).align_y(Alignment::Center);
    if warn {
        let error = level == Some(FooterLevel::Error);
        line = line.push(icon(
            Icon::Problem {
                warning: !error,
                color: if error {
                    theme::p().del
                } else {
                    theme::p().tag
                },
            },
            12.0,
        ));
    }
    line = line
        .push(
            text(shown)
                .size(12)
                .color(theme::p().text_2)
                .wrapping(Wrapping::None),
        )
        .push(Space::new().width(Fill));
    if show_hint {
        line = line.push(
            text(hint)
                .size(11)
                .font(theme::MONO)
                .color(theme::p().text_muted)
                .wrapping(Wrapping::None),
        );
    }
    let bar = container(line)
        .width(Fill)
        .height(ROW_H)
        .center_y(ROW_H)
        .padding(Padding::from([0.0, 8.0]))
        .clip(true);
    if cut { tip(bar, full) } else { bar.into() }
}
