//! Screen "Branches & tags": left sidebar with filter and ref sections.

use iced::widget::text::Wrapping;
use iced::widget::{
    Space, button, checkbox, column, container, mouse_area, row, scrollable, text, text_input,
};
use iced::{Alignment, Element, Fill, Padding};

use crate::app::{
    App, BranchConfirm, BranchTarget, Loaded, Message, NewFrom, PopupMsg, StashAsk, StashMsg,
    SwitchAsk,
};
use crate::branch::SwitchTarget;
use crate::format;
use crate::format::plural;
use crate::i18n;
use crate::repo::{RefInfo, RefKind};
use crate::theme;
use crate::ui::icons::{Icon, icon};
use crate::ui::{flat_icon_button, label_w, text_button, tip, tip_slow};

/// Marker column (dot, tag, stash): names start on one vertical line.
fn marker_box<'a>(marker: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    container(marker)
        .width(16)
        .align_x(iced::alignment::Horizontal::Left)
        .into()
}

/// Height of a section header (its "+" is a 24 px target).
pub(crate) const HEADER_H: f32 = 24.0;

/// Title, count, and an action at the right end ("+" of LOCAL).
fn section_header<'a>(
    title: String,
    count: usize,
    action: Option<Element<'a, Message>>,
) -> Element<'a, Message> {
    let mut line = row![
        text(title)
            .size(11)
            .font(theme::SANS_SEMIBOLD)
            .color(theme::p().text_muted)
            .width(Fill),
        text(count.to_string())
            .size(11)
            .font(theme::SANS_SEMIBOLD)
            .color(theme::p().text_muted),
    ]
    .spacing(6)
    .align_y(Alignment::Center);
    let right = if action.is_some() { 0.0 } else { 8.0 };
    if let Some(a) = action {
        line = line.push(a);
    }
    container(line)
        .height(HEADER_H)
        .center_y(HEADER_H)
        .padding(Padding {
            right,
            left: 8.0,
            ..Padding::ZERO
        })
        .into()
}

/// "+" of LOCAL: a new branch from HEAD (greyed in a repository with no
/// commit yet).
fn new_branch_button<'a>(loaded: &Loaded) -> Element<'a, Message> {
    let data = &loaded.data;
    let head = data.head.target().and_then(|t| data.commits.get(t));
    let (glyph, hint, press) = match head {
        Some(c) => {
            let what = match &data.head {
                crate::repo::HeadState::Branch { name, .. } => name.clone(),
                _ => format!("{} {}", i18n::tr("detached", "détachée"), c.short),
            };
            (
                Icon::Plus,
                if i18n::is_fr() {
                    format!("Nouvelle branche depuis HEAD ({what})…")
                } else {
                    format!("New branch from HEAD ({what})…")
                },
                Some(Message::BranchPopup(PopupMsg::OpenNew(NewFrom::Head))),
            )
        }
        None => (
            Icon::PlusOff,
            i18n::tr(
                "No commit yet: make a first commit",
                "Pas encore de commit\u{a0}: faites d'abord un premier commit",
            )
            .to_string(),
            None,
        ),
    };
    tip(
        button(container(icon(glyph, 12.0)).center(Fill))
            .width(HEADER_H)
            .height(HEADER_H)
            .padding(0)
            .style(theme::button_item(false))
            .on_press_maybe(press),
        hint,
    )
}

/// "Clear" and "+" of STASHES: drop them all (asked first), stash the
/// local changes (the form, in the detail panel).
fn stash_header_actions<'a>(app: &App, any: bool) -> Element<'a, Message> {
    let has_changes = app.change_count.is_some_and(|c| c.files > 0);
    let blocked = app.stash_blocked();
    let plus_hint = match (&blocked, has_changes) {
        (Some(r), _) => r.clone(),
        (None, false) => {
            i18n::tr("No local change to stash", "Aucune modification à stasher").to_string()
        }
        (None, true) => i18n::tr(
            "Stash local changes… (Ctrl+Shift+S)",
            "Stasher les modifications… (Ctrl+Maj+S)",
        )
        .to_string(),
    };
    let plus = tip(
        button(container(icon(Icon::Plus, 12.0)).center(Fill))
            .width(HEADER_H)
            .height(HEADER_H)
            .padding(0)
            .style(theme::button_item(false))
            .on_press_maybe(
                (blocked.is_none() && has_changes).then_some(Message::Stash(StashMsg::OpenForm)),
            ),
        plus_hint,
    );
    let mut r = row![].spacing(2).align_y(Alignment::Center);
    if any {
        r = r.push(tip(
            button(text("Clear").size(11).color(theme::p().text_muted))
                .padding(Padding::from([2.0, 4.0]))
                .style(theme::button_item(false))
                .on_press_maybe(
                    blocked
                        .is_none()
                        .then_some(Message::Stash(StashMsg::AskClear)),
                ),
            i18n::tr(
                "Drop every stash… (git stash clear)",
                "Supprimer tous les stashes… (git stash clear)",
            ),
        ));
    }
    r.push(plus).into()
}

/// "Stash and switch" link of the switch question.
fn stash_switch_link<'a>() -> Element<'a, Message> {
    tip(
        button(
            text(i18n::tr("Stash changes and switch", "Stasher et switcher"))
                .size(11)
                .wrapping(Wrapping::WordOrGlyph),
        )
        .padding(Padding::from([4.0, 0.0]))
        .style(theme::button_link)
        .on_press(Message::Stash(StashMsg::AndSwitch)),
        i18n::tr(
            "Your changes wait in a stash; coming back here offers to pop them",
            "Vos modifications attendent dans un stash\u{a0}; en revenant ici, Oxtree propose de les remettre",
        ),
    )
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
    // Badges after the name (HEAD, ↑n ↓n or "mergée"), 11 px Mono.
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
                let merged = i18n::tr("merged", "mergée");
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
    let selected = app.highlight.as_ref().is_some_and(|h| h.ref_index == index);
    // ✕ (delete) on hover or on the highlighted row; never on tags.
    let asked = app
        .branch_confirm
        .as_ref()
        .is_some_and(|c| c.ref_index == index && !c.popup);
    let show_delete =
        r.kind != RefKind::Tag && (app.ref_row_hover == Some(index) || selected || asked);
    // Its room: the icon and the row gap, minus the 4 px of right padding
    // it gives back.
    let delete_w = if show_delete {
        theme::CONTROL_S + 4.0
    } else {
        0.0
    };
    // Name: the panel minus its paddings and scrollbar, the item padding, the
    // marker, the badges and the ✕; cut with "…" (full name on hover).
    let name_w = width - 2.0 * 12.0 - 8.0 - 2.0 * 8.0 - 16.0 - 8.0 - badges_w - delete_w;
    let chars = (name_w / theme::mono_width(1, 13.0)).floor().max(4.0) as usize;
    let shown = format::ellipsize(&r.name, chars);
    let cut = matches!(shown, std::borrow::Cow::Owned(_));
    let name: Element<'a, Message> = text(shown.into_owned())
        .size(13)
        .font(theme::MONO)
        .color(name_color)
        .wrapping(Wrapping::None)
        .into();
    // How to switch, on a pause over the name (with the full name when it
    // is cut): the double-click is otherwise invisible.
    // Only where the double-click does something (not the current branch,
    // nor a remote branch of no known remote or whose branch is current).
    let hint = match r.kind {
        RefKind::Local if !r.is_head => Some(
            i18n::tr(
                "Click: highlight (Switch, Merge…) · double-click: switch",
                "Clic\u{a0}: mettre en avant (Switch, Merge…) · double-clic\u{a0}: switcher vers cette branche",
            )
            .to_string(),
        ),
        RefKind::Remote => {
            app.switch_plan(index)
                .filter(|p| !p.current)
                .map(|p| match (p.target, i18n::is_fr()) {
                    (SwitchTarget::Track { local, .. } | SwitchTarget::New { local, .. }, true) => {
                        format!(
                            "Clic\u{a0}: mettre en avant (Switch, Merge…) · \
                             double-clic\u{a0}: créer {local} et switcher dessus"
                        )
                    }
                    (SwitchTarget::Track { local, .. } | SwitchTarget::New { local, .. }, false) => {
                        format!(
                            "Click: highlight (Switch, Merge…) · \
                             double-click: create {local} and switch to it"
                        )
                    }
                    (SwitchTarget::Local { name }, true) => {
                        format!(
                            "Clic\u{a0}: mettre en avant (Switch, Merge…) · \
                             double-clic\u{a0}: switcher vers {name}"
                        )
                    }
                    (SwitchTarget::Local { name }, false) => {
                        format!(
                            "Click: highlight (Switch, Merge…) · double-click: switch to {name}"
                        )
                    }
                })
        }
        RefKind::Local | RefKind::Tag => None,
    };
    let name = match (cut, hint) {
        (true, Some(h)) => tip_slow(name, format!("{}\n{h}", r.name)),
        (true, None) => tip(name, r.name.as_str()),
        (false, Some(h)) => tip_slow(name, h),
        (false, None) => name,
    };
    let mut item = row![marker_box(marker), container(name).width(Fill).clip(true)]
        .spacing(8)
        .height(Fill)
        .align_y(Alignment::Center);
    for b in badges {
        item = item.push(b);
    }
    if show_delete {
        item = item.push(delete_button(app, index, r));
    }
    let row = button(item)
        .height(theme::ITEM_H)
        .width(Fill)
        .padding(Padding {
            top: 0.0,
            right: if show_delete { 4.0 } else { 8.0 },
            bottom: 0.0,
            left: 8.0,
        })
        .style(theme::button_item(selected))
        .on_press(Message::RefClicked(index));
    mouse_area(row)
        .on_enter(Message::RefRowHover(index, true))
        .on_exit(Message::RefRowHover(index, false))
        .into()
}

/// ✕ at the end of a branch row: asks to confirm the deletion. Disabled
/// (muted, with the reason on hover) on the checked-out branch, a remote
/// branch of no known remote, while a question is open or a deletion runs.
fn delete_button<'a>(app: &App, index: usize, r: &RefInfo) -> Element<'a, Message> {
    let blocked = app.delete_blocked(index);
    let label = match (blocked, &r.remote) {
        (Some(reason), _) => reason.to_string(),
        (None, Some(remote)) if r.kind == RefKind::Remote => {
            if i18n::is_fr() {
                format!("Supprimer sur {remote}… (Suppr)")
            } else {
                format!("Delete on {remote}… (Del)")
            }
        }
        (None, _) => i18n::tr("Delete branch… (Del)", "Supprimer la branche… (Suppr)").to_string(),
    };
    tip(
        flat_icon_button(
            "✕",
            theme::CONTROL_S,
            blocked.is_none().then_some(Message::AskDeleteBranch(index)),
        )
        .style(theme::button_row_action),
        label,
    )
}

/// "1 commit exists only <where>…" / "3 commits exist only <where>…" (and
/// the French agreement).
fn lost_line(n: usize, en_where: &str, fr_where: &str) -> String {
    let count = plural(n, "commit", "commits", "commit", "commits");
    if i18n::is_fr() {
        let (exists, vanish) = if n > 1 {
            ("n'existent", "disparaîtront")
        } else {
            ("n'existe", "disparaîtra")
        };
        format!("{count} {exists} que {fr_where} et {vanish} du graphe")
    } else {
        let exists = if n == 1 { "exists" } else { "exist" };
        format!("{count} {exists} only {en_where} and will disappear from the graph")
    }
}

/// Width of a `CONTROL_S` text button (12 px label, 10 px paddings).
fn small_button_w(label: &str) -> f32 {
    label_w(label, 12.0) + 20.0
}

/// A button of the question: the usual one, or, when its label cannot fit
/// on one line in `room`, a full-width one whose label wraps (never cut).
fn banner_button<'a>(
    label: String,
    msg: Option<Message>,
    style: fn(&iced::Theme, button::Status) -> button::Style,
    room: f32,
) -> Element<'a, Message> {
    if small_button_w(&label) <= room {
        return text_button(label, theme::CONTROL_S, msg)
            .style(style)
            .into();
    }
    button(text(label).size(12).wrapping(Wrapping::WordOrGlyph))
        .width(Fill)
        .padding(Padding::from([4.0, 10.0]))
        .style(style)
        .on_press_maybe(msg)
        .into()
}

/// Question shown under the row of a branch about to be deleted: what goes,
/// what stays, then Cancel and the (danger) action on a line of their own
/// (stacked when the sidebar is too narrow for both). `width`: the sidebar's.
pub(crate) fn confirm_banner<'a>(app: &App, c: &BranchConfirm, width: f32) -> Element<'a, Message> {
    let fr = i18n::is_fr();
    let nb = '\u{a0}';
    let (title, details, action) = match &c.target {
        BranchTarget::Switch(ask) => return switch_banner(app, c, ask, width),
        BranchTarget::Local { upstream } => {
            let title = if fr {
                format!("Supprimer la branche locale «{nb}{}{nb}»{nb}?", c.name)
            } else {
                format!("Delete local branch \u{201c}{}\u{201d}?", c.name)
            };
            let lost = if c.lost == 0 {
                if fr {
                    format!(
                        "Aucun commit perdu{nb}: tous sont sur d'autres branches (pointe {}).",
                        c.hash
                    )
                } else {
                    format!(
                        "No commit lost: all are on other branches (tip {}).",
                        c.hash
                    )
                }
            } else if fr {
                format!(
                    "{} (pointe {}).",
                    lost_line(c.lost, "", "sur cette branche"),
                    c.hash
                )
            } else {
                format!(
                    "{} (tip {}).",
                    lost_line(c.lost, "on this branch", ""),
                    c.hash
                )
            };
            let mut details = vec![lost];
            if let Some(up) = upstream {
                details.push(if fr {
                    format!("{up} reste sur le remote.")
                } else {
                    format!("{up} is kept on the remote.")
                });
            }
            let action = if c.lost == 0 {
                i18n::tr("Delete", "Supprimer").to_string()
            } else {
                i18n::tr("Delete anyway", "Supprimer quand même").to_string()
            };
            (title, details, action)
        }
        BranchTarget::Remote {
            remote,
            branch,
            local,
        } => {
            let title = if fr {
                format!("Supprimer «{nb}{branch}{nb}» sur {remote}{nb}?")
            } else {
                format!("Delete \u{201c}{branch}\u{201d} on {remote}?")
            };
            let mut details = Vec::new();
            // What is lost first.
            if c.lost > 0 {
                let full = &c.name;
                details.push(format!(
                    "{}.",
                    lost_line(c.lost, &format!("on {full}"), &format!("sur {full}"))
                ));
            }
            details.push(if fr {
                format!("Retirée du serveur pour tout le monde (git push {remote} --delete).")
            } else {
                format!("Removed from the server for everyone (git push {remote} --delete).")
            });
            if let Some(local) = local {
                details.push(if fr {
                    format!("La branche locale {local} reste.")
                } else {
                    format!("Local branch {local} is kept.")
                });
            }
            details.push(
                i18n::tr(
                    "Irreversible: cannot be restored from Oxtree.",
                    "Irréversible\u{a0}: pas de restauration depuis Oxtree.",
                )
                .to_string(),
            );
            let action = match (c.lost > 0, fr) {
                (true, true) => format!("Supprimer quand même sur {remote}"),
                (true, false) => format!("Delete anyway on {remote}"),
                (false, true) => format!("Supprimer sur {remote}"),
                (false, false) => format!("Delete on {remote}"),
            };
            (title, details, action)
        }
    };
    // Another operation of the same kind runs: wait for it.
    let busy = match c.target {
        BranchTarget::Local { .. } | BranchTarget::Switch(_) => app.branch_busy,
        BranchTarget::Remote { .. } => app.remote_busy.is_some(),
    };
    let action = if c.running {
        i18n::tr("Deleting…", "Suppression…").to_string()
    } else {
        action
    };
    question_banner(
        Question {
            title,
            details,
            link: None,
            action,
            confirm: (!c.running && !busy).then_some(Message::ConfirmDeleteBranch),
            running: c.running,
            danger: true,
        },
        width,
    )
}

/// Question shown under the row of a branch about to be switched to: what
/// comes along, then Cancel and Switch (same layout as a deletion).
fn switch_banner<'a>(
    app: &App,
    c: &BranchConfirm,
    ask: &SwitchAsk,
    width: f32,
) -> Element<'a, Message> {
    let fr = i18n::is_fr();
    let nb = '\u{a0}';
    let x = c.name.as_str();
    let mut details = Vec::new();
    let title = if let Some(up) = &ask.homonym {
        match (up, fr) {
            (Some(up), true) => {
                format!("Une branche locale «{nb}{x}{nb}» existe déjà (upstream {up}).")
            }
            (None, true) => {
                format!("Une branche locale «{nb}{x}{nb}» existe déjà (sans upstream).")
            }
            (Some(up), false) => {
                format!("A local branch \u{201c}{x}\u{201d} already exists (tracks {up}).")
            }
            (None, false) => {
                format!("A local branch \u{201c}{x}\u{201d} already exists (no upstream).")
            }
        }
    } else if c.lost > 0 {
        i18n::tr("Leave detached HEAD?", "Quitter la HEAD détachée\u{a0}?").to_string()
    } else if fr {
        format!("Switch vers «{nb}{x}{nb}»{nb}?")
    } else {
        format!("Switch to \u{201c}{x}\u{201d}?")
    };
    if ask.homonym.is_some() {
        // The remote branch the question was asked from.
        let remote = app
            .loaded()
            .and_then(|l| l.data.refs.get(c.ref_index))
            .map_or("", |r| r.name.as_str());
        details.push(if fr {
            format!(
                "Oxtree passera sur la branche locale telle quelle{nb}; \
                 {remote} n'y est pas appliquée."
            )
        } else {
            format!("Oxtree switches to the local branch as it is; {remote} is not applied to it.")
        });
    }
    if c.lost > 0 {
        let n = plural(c.lost, "commit", "commits", "commit", "commits");
        let h = &c.hash;
        details.push(if fr {
            let (sont, apparaitront) = if c.lost > 1 {
                ("ne sont", "ils n'apparaîtront")
            } else {
                ("n'est", "il n'apparaîtra")
            };
            format!("{n} ({h}) {sont} sur aucune branche{nb}: {apparaitront} plus dans le graphe.")
        } else {
            let are = if c.lost == 1 { "is" } else { "are" };
            let they = if c.lost == 1 { "it" } else { "they" };
            format!("{n} ({h}) {are} on no branch: {they} will no longer show in the graph.")
        });
    }
    let refused = &ask.refused;
    if !refused.is_empty() {
        let n = refused.len();
        let files = crate::app::modified_files(n);
        details.push(if fr {
            let nt = if n > 1 { "nt" } else { "" };
            format!(
                "{files} ici diffère{nt} sur {x}{nb}: git refuserait le switch. Commitez, \
                 stashez ou abandonnez ces modifications d'abord."
            )
        } else {
            let files = plural(n, "file", "files", "", "");
            let differ = if n == 1 { "differs" } else { "differ" };
            format!(
                "{files} changed here {differ} on {x}: git would refuse the switch. Commit, \
                 stash or discard these changes first."
            )
        });
    } else if ask.carried > 0 {
        let files = crate::app::modified_files(ask.carried);
        details.push(if fr {
            let suit = if ask.carried > 1 {
                "vous suivent"
            } else {
                "vous suit"
            };
            format!(
                "{files} {suit} sur {x} (rien n'est perdu). Pour les laisser ici, \
                 stashez-les ou commitez-les d'abord."
            )
        } else {
            let come = if ask.carried == 1 { "comes" } else { "come" };
            format!(
                "{files} {come} with you to {x} (nothing is lost). To leave them here, \
                 stash or commit them first."
            )
        });
    }
    let action = if c.running {
        i18n::tr("Switching…", "Switch…").to_string()
    } else if !refused.is_empty() {
        i18n::tr("Stash and switch", "Stasher et switcher").to_string()
    } else if c.lost > 0 {
        i18n::tr("Switch anyway", "Switcher quand même").to_string()
    } else if ask.carried > 0 {
        i18n::tr("Switch, keep changes", "Switcher en les emportant").to_string()
    } else if fr {
        format!("Switcher vers {x}")
    } else {
        format!("Switch to {x}")
    };
    let small_link = |label: &str, m: Message| -> Element<'a, Message> {
        button(
            text(label.to_string())
                .size(11)
                .wrapping(Wrapping::WordOrGlyph),
        )
        .padding(Padding::from([4.0, 0.0]))
        .style(theme::button_link)
        .on_press(m)
        .into()
    };
    // One per line: they fit a 180 px sidebar.
    let mut links = column![];
    if !refused.is_empty() {
        // The files in the way, a few of them.
        let shown: Vec<&str> = refused.iter().take(4).map(String::as_str).collect();
        let mut list = shown.join("\n");
        if refused.len() > shown.len() {
            let more = refused.len() - shown.len();
            list.push_str(&if fr {
                format!("\n… et {more} autres")
            } else {
                format!("\n… and {more} more")
            });
        }
        links = links.push(
            text(list)
                .size(11)
                .font(theme::MONO)
                .color(theme::p().text_2)
                .wrapping(Wrapping::WordOrGlyph),
        );
    }
    if c.lost > 0 && !c.running {
        // Keeps the commits: a branch at the detached HEAD first.
        links = links.push(small_link(
            i18n::tr(
                "Create a branch here first",
                "Créer une branche ici d'abord",
            ),
            Message::BranchPopup(PopupMsg::OpenNewThen(c.name.clone())),
        ));
    }
    if ask.carried > 0 || !refused.is_empty() {
        if !c.running && refused.is_empty() {
            links = links.push(stash_switch_link());
        }
        links = links.push(small_link(
            i18n::tr("View changes", "Voir les modifications"),
            Message::OpenChanges,
        ));
    }
    let link = (ask.carried > 0 || !refused.is_empty() || (c.lost > 0 && !c.running))
        .then(|| links.into());
    question_banner(
        Question {
            title,
            details,
            link,
            action,
            confirm: (!c.running && app.switch_refused(&ask.target).is_none()).then_some(
                if refused.is_empty() {
                    Message::ConfirmSwitch
                } else {
                    Message::Stash(StashMsg::AndSwitch)
                },
            ),
            running: c.running,
            danger: c.lost > 0,
        },
        width,
    )
}

/// What an inline question about a branch says and offers.
struct Question<'a> {
    title: String,
    details: Vec<String>,
    /// Shown under the details ("View changes").
    link: Option<Element<'a, Message>>,
    action: String,
    /// Message of the action button (`None`: disabled).
    confirm: Option<Message>,
    /// The action runs: Cancel is disabled.
    running: bool,
    /// Red tint and danger button (a deletion).
    danger: bool,
}

/// Title, details, then Cancel and the action on a line of their own
/// (stacked when the sidebar is too narrow for both). `width`: the
/// sidebar's.
fn question_banner<'a>(q: Question<'a>, width: f32) -> Element<'a, Message> {
    let Question {
        title,
        details,
        link,
        action,
        confirm,
        running,
        danger,
    } = q;
    let mut question = column![
        text(title)
            .size(12)
            .color(theme::p().text)
            .wrapping(Wrapping::WordOrGlyph)
    ]
    .spacing(2)
    .width(Fill);
    for d in details {
        question = question.push(
            text(d)
                .size(11)
                .color(theme::p().text_muted)
                .wrapping(Wrapping::WordOrGlyph),
        );
    }
    if let Some(link) = link {
        question = question.push(link);
    }
    // Inside the banner: the panel minus its paddings and scrollbar, and the
    // banner's own paddings.
    let room = width - 2.0 * 12.0 - 8.0 - 2.0 * 8.0;
    let cancel = i18n::tr("Cancel", "Annuler").to_string();
    let side_by_side = small_button_w(&cancel) + 8.0 + small_button_w(&action) <= room;
    let cancel = banner_button(
        cancel,
        (!running).then_some(Message::CancelDeleteBranch),
        theme::button_secondary,
        room,
    );
    // Primary unless it destroys something (deletion, commits left on no branch).
    let style = if danger {
        theme::button_danger
    } else {
        theme::button_primary
    };
    // No action (a switch git would refuse): Cancel only.
    let confirm = (!action.is_empty()).then(|| banner_button(action, confirm, style, room));
    let tint = if danger {
        theme::p().del
    } else {
        theme::p().link
    };
    let buttons: Element<'a, Message> = if side_by_side {
        let mut r = row![Space::new().width(Fill), cancel]
            .spacing(8)
            .align_y(Alignment::Center);
        if let Some(c) = confirm {
            r = r.push(c);
        }
        r.into()
    } else {
        let mut c = column![cancel]
            .spacing(6)
            .width(Fill)
            .align_x(iced::alignment::Horizontal::Right);
        if let Some(b) = confirm {
            c = c.push(b);
        }
        c.into()
    };
    container(column![question, buttons].spacing(6))
        .padding(Padding::from([6.0, 8.0]))
        .width(Fill)
        .style(theme::filled(theme::alpha(tint, 0.12)))
        .into()
}

/// Refs of `kind` listed in the sidebar (filter and "On origin only").
fn listed<'a>(app: &App, loaded: &'a Loaded, kind: RefKind) -> Vec<(usize, &'a RefInfo)> {
    let filter = app.ref_filter.trim().to_lowercase();
    let keep = |name: &str| filter.is_empty() || name.to_lowercase().contains(&filter);
    let data = &loaded.data;
    data.refs
        .iter()
        .enumerate()
        .filter(|(_, r)| r.kind == kind && keep(&r.name))
        .filter(|(_, r)| !(app.only_origin && kind == RefKind::Local) || on_remote(data, r))
        .collect()
}

/// Indices of the refs listed in the sidebar, top to bottom (what ↑/↓
/// move through).
pub(crate) fn shown_refs(app: &App, loaded: &Loaded) -> Vec<usize> {
    [RefKind::Local, RefKind::Remote, RefKind::Tag]
        .into_iter()
        .flat_map(|kind| listed(app, loaded, kind).into_iter().map(|(i, _)| i))
        .collect()
}

/// Top of the row of ref `index` in the sidebar's scrolled content (no
/// question open above it), or `None` when the row is not listed. Mirrors
/// the layout of `panel`.
pub(crate) fn row_y(app: &App, loaded: &Loaded, index: usize) -> Option<f32> {
    // Padding, filter field, gap, "On origin only", gap.
    let mut y = 16.0 + 28.0 + 16.0 + theme::ITEM_H + 16.0;
    let header = HEADER_H;
    for kind in [RefKind::Local, RefKind::Remote, RefKind::Tag] {
        let items = listed(app, loaded, kind);
        if let Some(pos) = items.iter().position(|(i, _)| *i == index) {
            return Some(y + header + pos as f32 * theme::ITEM_H);
        }
        y += header + items.len() as f32 * theme::ITEM_H + 16.0;
    }
    None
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
        let items = listed(app, loaded, kind);
        let plus = (kind == RefKind::Local).then(|| new_branch_button(loaded));
        let mut col = column![section_header(title, items.len(), plus)];
        for (i, r) in items {
            col = col.push(ref_item(app, loaded, i, r, width));
            if let Some(c) = app
                .branch_confirm
                .as_ref()
                .filter(|c| c.ref_index == i && !c.popup)
            {
                col = col.push(confirm_banner(app, c, width));
            }
        }
        sections = sections.push(col);
    }

    let stashes: Vec<_> = data.stashes.iter().filter(|s| keep(&s.message)).collect();
    let mut col = column![section_header(
        "STASHES".to_string(),
        stashes.len(),
        Some(stash_header_actions(app, !data.stashes.is_empty()))
    )];
    if matches!(app.stash_ask, Some(StashAsk::Clear)) {
        let n = data.stashes.len();
        let what = plural(n, "stash", "stashes", "stash", "stashes");
        col = col.push(crate::ui::stash::sidebar_question(
            app,
            if i18n::is_fr() {
                format!("Supprimer {what}\u{a0}? Ils ne pourront pas être remis.")
            } else {
                format!("Drop {what}? They cannot be put back.")
            },
            "Clear".to_string(),
        ));
    }
    for s in stashes {
        col = col.push(crate::ui::stash::sidebar_row(app, s, width));
        if matches!(&app.stash_ask, Some(StashAsk::Drop(o)) if *o == s.oid)
            && app.stash_selected != Some(s.oid)
        {
            col = col.push(crate::ui::stash::sidebar_question(
                app,
                if i18n::is_fr() {
                    format!(
                        "Supprimer stash@{{{}}}\u{a0}? «\u{a0}Restaurer\u{a0}» reste possible juste après.",
                        s.index
                    )
                } else {
                    format!(
                        "Drop stash@{{{}}}? You can restore it right after.",
                        s.index
                    )
                },
                "Drop".to_string(),
            ));
        }
    }
    sections = sections.push(col).push(Space::new().height(8));

    container(
        scrollable(container(sections).padding(Padding::from([16.0, 12.0])))
            .id(iced::widget::Id::new(crate::app::SIDEBAR_ID))
            .on_scroll(|v| {
                Message::ListScrolled(
                    crate::app::ScrollList::Sidebar,
                    v.absolute_offset().y,
                    v.bounds().height,
                )
            })
            .direction(theme::vertical_scrollbar())
            .style(theme::scroll_style)
            .height(Fill),
    )
    .width(width)
    .height(Fill)
    .style(theme::panel)
    .into()
}

/// "ORIGIN" when every remote branch comes from origin, else "REMOTES".
pub(crate) fn remote_title(loaded: &Loaded) -> String {
    let mut remotes = loaded
        .data
        .refs
        .iter()
        .filter(|r| r.kind == RefKind::Remote)
        .filter_map(|r| r.name.split('/').next());
    match remotes.next() {
        Some(first) if remotes.all(|r| r == first) => first.to_uppercase(),
        _ => i18n::tr("REMOTES", "REMOTES").to_string(),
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
