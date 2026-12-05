//! The branch popup under the branch button of the top bar: its frame and
//! layer, and the creation form (T-020). T-021 adds the list.

use iced::widget::text::Wrapping;
use iced::widget::{
    Id, Space, button, checkbox, column, container, mouse_area, opaque, row, text, text_input,
};
use iced::{Alignment, Element, Fill, Padding};

use crate::app::{App, Base, MsgLevel, NameCheck, NewBranch, PopupMode, PopupMsg, check_message};
use crate::i18n;
use crate::repo::RefKind;
use crate::theme;
use crate::ui::icons::{Icon, icon};
use crate::ui::{flat_icon_button, primary_button, text_button, tip};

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
    let x = theme::PAD_X + theme::CONTROL_M + 12.0 + 18.0 + 12.0 + app.popup_anchor + 12.0;
    x.min(app.window.width - 20.0 - width).max(20.0)
}

/// The popup's layer over the window: a click outside closes it and reaches
/// nothing below.
pub(super) fn layer(app: &App) -> Option<Element<'_, Message>> {
    let width = crate::app::POPUP_W.min(app.window.width - 40.0).max(200.0);
    let content = match &app.branch_popup.as_ref()?.mode {
        PopupMode::Form(f) => form(app, f),
    };
    let frame = container(content)
        .width(width)
        .padding(12)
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
    let Some((level, message)) = said else {
        return Space::new().height(16).into();
    };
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

/// "From": the base, fixed by the entry used.
fn base_line<'a>(f: &'a NewBranch) -> Element<'a, Message> {
    let b = &f.label;
    let mono = |s: String, c: iced::Color| {
        text(s)
            .size(12)
            .font(theme::MONO)
            .color(c)
            .wrapping(Wrapping::None)
    };
    let mut line = row![].spacing(8).align_y(Alignment::Center);
    match f.base {
        Base::Head { .. } => {
            if let Some(branch) = &b.head_branch {
                line = line.push(chip(branch, theme::p().primary));
                line = line.push(mono(format!("HEAD · {}", b.short), theme::p().text_2));
            } else {
                line = line.push(mono(
                    format!(
                        "{} · {}",
                        i18n::tr("detached HEAD", "HEAD détachée"),
                        b.short
                    ),
                    theme::p().text_2,
                ));
            }
        }
        Base::Commit { .. } => {
            line = line.push(mono(b.short.clone(), theme::p().link));
            for r in &b.refs {
                line = line.push(chip(r, theme::p().tag));
            }
        }
    }
    line = line.push(
        text(b.summary.clone())
            .size(12)
            .color(theme::p().text)
            .wrapping(Wrapping::None),
    );
    container(line).width(Fill).clip(true).into()
}

/// Under "Switch to it": what happens to the changes, or where you stay.
fn after_line<'a>(app: &'a App, f: &'a NewBranch) -> Option<Element<'a, Message>> {
    let fr = i18n::is_fr();
    let x = f.name.as_str();
    let small = |s: String| {
        text(s)
            .size(11)
            .color(theme::p().text_muted)
            .wrapping(Wrapping::WordOrGlyph)
    };
    if !app.new_branch_switches() {
        let head = f
            .label
            .head_branch
            .clone()
            .or_else(|| app.loaded().and_then(head_name))
            .unwrap_or_default();
        return Some(
            small(if fr {
                format!("Vous restez sur {head}.")
            } else {
                format!("You stay on {head}.")
            })
            .into(),
        );
    }
    let mut col = column![].spacing(2);
    let lost = app.new_branch_loses();
    if lost > 0 {
        col = col.push(small(if fr {
            format!(
                "{lost} commit(s) de la HEAD détachée ne seront sur aucune branche\u{a0}: \
                 ils n'apparaîtront plus dans le graphe."
            )
        } else {
            format!(
                "{lost} commit(s) of the detached HEAD will be on no branch: they will no \
                 longer show in the graph."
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
    let title = row![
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
    .align_y(Alignment::Center);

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
        let mut lines = column![
            text(error.clone())
                .size(12)
                .color(theme::p().error_text)
                .wrapping(Wrapping::WordOrGlyph)
        ]
        .spacing(2)
        .width(Fill);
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
