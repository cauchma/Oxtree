//! Stashes in the detail panel: the "Stash changes" form, and a stash
//! (its files, the diff of one, its actions).

use iced::widget::text::{LineHeight, Wrapping};
use iced::widget::{Space, button, checkbox, column, container, row, scrollable, text, text_input};
use iced::{Alignment, Element, Fill, Length, Padding};

use crate::app::{
    App, Loaded, Message, STASH_BRANCH_ID, STASH_MESSAGE_ID, StashAsk, StashForm, StashMsg,
    push_opts, stash_ref,
};
use crate::branch;
use crate::format;
use crate::i18n;
use crate::repo::{RefKind, StashInfo};
use crate::sizes::Divider;
use crate::stash;
use crate::theme;
use crate::ui::icons::{Icon, icon};
use crate::ui::{current_size, flat_icon_button, panel_divider, primary_button, text_button, tip};

use super::detail::{DiffIn, diff_pane, files_box, meta_row};

fn stash_msg(m: StashMsg) -> Message {
    Message::Stash(m)
}

fn title_row<'a>(label: String, close: Message, compact: bool) -> Element<'a, Message> {
    // Compact (Changes screen): a 14 px title, its ✕ on the fields' edge.
    let (size, close_h) = if compact {
        (14, theme::CONTROL_S)
    } else {
        (18, theme::CONTROL_M)
    };
    row![
        text(label)
            .size(size)
            .font(theme::SANS_SEMIBOLD)
            .color(theme::p().text)
            .width(Fill),
        tip(
            flat_icon_button("✕", close_h, Some(close)),
            i18n::tr("Close (Esc)", "Fermer (Échap)"),
        ),
    ]
    .spacing(8)
    .align_y(Alignment::Center)
    .into()
}

fn small_check<'a>(
    label: String,
    on: bool,
    hint: &'a str,
    msg: Option<fn(bool) -> StashMsg>,
) -> Element<'a, Message> {
    tip(
        checkbox(on)
            .label(label)
            .on_toggle_maybe(msg.map(|m| move |v| stash_msg(m(v))))
            .size(14)
            .spacing(8)
            .text_size(12)
            .style(theme::checkbox_style),
        hint,
    )
}

/// The "Stash changes" form, in the detail panel of the graph.
pub fn form_panel<'a>(app: &'a App, form: &'a StashForm, width: f32) -> Element<'a, Message> {
    let content = form_content(app, form, width - 48.0, false);
    container(
        scrollable(container(content).padding(Padding::from([20.0, 24.0])))
            .direction(theme::vertical_scrollbar())
            .style(theme::scroll_style)
            .height(Fill),
    )
    .width(width)
    .height(Fill)
    .style(theme::detail_panel)
    .into()
}

/// The same form in the Changes screen, in place of the commit form
/// (`width`: what is inside its margins). Shorter: no explanation, and
/// the file list scrolls past a few rows (the lists below show them all).
pub(crate) fn changes_form<'a>(
    app: &'a App,
    form: &'a StashForm,
    width: f32,
) -> Element<'a, Message> {
    form_content(app, form, width, true).into()
}

/// What both forms hold; `width` is the room for it.
fn form_content<'a>(
    app: &'a App,
    form: &'a StashForm,
    width: f32,
    compact: bool,
) -> iced::widget::Column<'a, Message> {
    let pal = theme::p();
    let fr = i18n::is_fr();
    let files = app.stash_files();
    let staged = app.staged_paths();
    let opts = push_opts(form, &files);

    let mut head = column![title_row(
        i18n::tr("Stash changes", "Stasher les modifications").to_string(),
        stash_msg(StashMsg::CloseForm),
        compact,
    )]
    .spacing(8);
    if !compact {
        head = head.push(
            text(i18n::tr(
                "Saves your changes aside and cleans the working tree: switch tasks, \
                 then pop them back here or on another branch.",
                "Met vos modifications de côté et nettoie le working tree\u{a0}: \
                 changez de tâche, puis faites un pop ici ou sur une autre branche.",
            ))
            .line_height(LineHeight::Relative(1.55))
            .color(pal.text_2),
        );
    }

    // Compact: the commit subject's field (28 px, placeholder only).
    let mut message = column![].spacing(6);
    if !compact {
        message = message.push(
            text(i18n::tr("Message (optional)", "Message (facultatif)"))
                .size(12)
                .color(pal.text_muted),
        );
    }
    let field = text_input(
        if compact {
            i18n::tr("Stash message (optional)", "Message du stash (facultatif)")
        } else {
            i18n::tr("WIP on the current branch…", "WIP sur la branche courante…")
        },
        &form.message,
    )
    .id(iced::widget::Id::new(STASH_MESSAGE_ID))
    .on_input(|m| stash_msg(StashMsg::FormMessage(m)))
    .on_submit(stash_msg(StashMsg::Push))
    .size(13);
    let field = if compact {
        field
            .line_height(theme::lh(16.0))
            .padding(Padding::from([6.0, 8.0]))
    } else {
        field
            .line_height(theme::lh(18.0))
            .padding(Padding::from([7.0, 10.0]))
    };
    let message = message.push(field.style(theme::input(pal.link)));

    // One row per changed file: ticked ones are saved.
    let path_chars = ((width - 24.0 - 14.0 - 12.0 - 90.0 - 24.0) / theme::mono_width(1, 12.0))
        .floor()
        .max(4.0) as usize;
    let mut list = column![].spacing(0);
    let ticked = |path: &String, untracked: bool| {
        let skipped = (untracked && !form.untracked) || (form.staged && !staged.contains(path));
        (skipped, !skipped && !form.excluded.contains(path))
    };
    // Counted over all files, past the ones listed too.
    let chosen = files.iter().filter(|(p, u)| ticked(p, *u).1).count();
    for (path, untracked) in files.iter().take(super::detail::MAX_FILES) {
        let is_staged = staged.contains(path);
        let (skipped, on) = ticked(path, *untracked);
        let note = if *untracked && !form.untracked {
            i18n::tr("untracked: left", "untracked\u{a0}: laissé")
        } else if form.staged && !is_staged {
            i18n::tr("not staged: left", "non stagé\u{a0}: laissé")
        } else if is_staged && form.keep_index {
            i18n::tr("staged · also stays", "stagé · reste aussi")
        } else if is_staged {
            i18n::tr("staged", "stagé")
        } else if *untracked {
            "untracked"
        } else {
            ""
        };
        let p = path.clone();
        let mut check = checkbox(on).size(14).style(theme::checkbox_style);
        if !skipped && !form.staged {
            check = check.on_toggle(move |v| stash_msg(StashMsg::FormFile(p.clone(), v)));
        }
        let color = if on { pal.text } else { pal.text_muted };
        list = list.push(
            container(
                row![
                    check,
                    container(
                        text(format::ellipsize_start(path, path_chars).into_owned())
                            .size(12)
                            .font(theme::MONO)
                            .color(color)
                            .wrapping(Wrapping::None)
                    )
                    .width(Fill)
                    .clip(true),
                    text(note)
                        .size(11)
                        .color(pal.text_muted)
                        .wrapping(Wrapping::None),
                ]
                .spacing(10)
                .align_y(Alignment::Center),
            )
            .height(theme::ITEM_H)
            .center_y(theme::ITEM_H)
            .padding(Padding::from([0.0, 12.0])),
        );
    }
    let files_box: Element<'a, Message> = if files.is_empty() {
        text(i18n::tr(
            "No local change to stash.",
            "Aucune modification locale à stasher.",
        ))
        .size(12)
        .color(pal.text_muted)
        .into()
    } else if compact {
        // A few rows, then it scrolls: the lists below stay in sight.
        container(
            scrollable(list)
                .direction(theme::vertical_scrollbar())
                .style(theme::scroll_style),
        )
        .max_height(5.0 * theme::ITEM_H + 2.0)
        .width(Fill)
        .style(theme::bordered_box)
        .into()
    } else {
        container(list)
            .width(Fill)
            .style(theme::bordered_box)
            .into()
    };

    let options = column![
        small_check(
            if fr {
                "Inclure les fichiers untracked".into()
            } else {
                "Include untracked files".into()
            },
            form.untracked && !form.staged,
            if form.staged {
                i18n::tr(
                    "Not with --staged: untracked files are never staged",
                    "Pas avec --staged\u{a0}: un fichier untracked n'est jamais stagé",
                )
            } else {
                i18n::tr(
                    "-u: new files go into the stash too (otherwise they stay in the folder)",
                    "-u\u{a0}: les nouveaux fichiers partent aussi (sinon ils restent dans le dossier)",
                )
            },
            (!form.staged).then_some(StashMsg::FormUntracked as fn(bool) -> StashMsg),
        ),
        small_check(
            i18n::tr(
                "Keep staged changes in the working tree",
                "Garder les modifications stagées dans le working tree",
            )
            .into(),
            form.keep_index,
            i18n::tr(
                "--keep-index: what is staged is saved and also stays, ready to commit \
                 (unticks \"only staged\")",
                "--keep-index\u{a0}: ce qui est stagé est sauvé et reste aussi, prêt à commiter \
                 (décoche «\u{a0}seulement stagées\u{a0}»)",
            ),
            Some(StashMsg::FormKeepIndex),
        ),
        small_check(
            i18n::tr(
                "Stash only staged changes",
                "Seulement les modifications stagées"
            )
            .into(),
            form.staged,
            i18n::tr(
                "--staged: only what is staged goes; the rest stays (unticks \"keep staged\")",
                "--staged\u{a0}: seul ce qui est stagé part\u{a0}; le reste ne bouge pas \
                 (décoche «\u{a0}garder\u{a0}»)",
            ),
            Some(StashMsg::FormStaged),
        ),
    ]
    .spacing(8);

    let command = format!("git {}", opts.args().join(" "));
    let command = container(
        text(command)
            .size(11)
            .font(theme::MONO)
            .color(pal.text_muted)
            .wrapping(Wrapping::WordOrGlyph),
    )
    .padding(Padding::from([6.0, 10.0]))
    .width(Fill)
    .style(theme::bordered_box);

    let blocked = app.stash_blocked();
    let label = if app.branch_busy {
        i18n::tr("Stashing…", "Stash…").to_string()
    } else if chosen == 0 {
        i18n::tr("Nothing to stash", "Rien à stasher").to_string()
    } else {
        let n = format::plural(chosen, "file", "files", "fichier", "fichiers");
        if fr {
            format!("Stasher {n}")
        } else {
            format!("Stash {n}")
        }
    };
    // Compact: the height of the Commit button it stands in for.
    let ctl = if compact {
        theme::CONTROL_L
    } else {
        theme::CONTROL_M
    };
    let go = primary_button(
        label,
        ctl,
        (chosen > 0 && blocked.is_none()).then(|| stash_msg(StashMsg::Push)),
    );
    let go: Element<'a, Message> = match blocked {
        Some(reason) => tip(go, reason),
        // Compact: the command in the tooltip, not in the form.
        None if compact => tip(
            go,
            format!(
                "git {}\n{}",
                opts.args().join(" "),
                i18n::tr("Enter in the message field", "Entrée dans le champ message")
            ),
        ),
        None => tip(
            go,
            i18n::tr("Enter in the message field", "Entrée dans le champ message"),
        ),
    };
    let actions = row![
        Space::new().width(Fill),
        text_button(
            i18n::tr("Cancel", "Annuler"),
            ctl,
            Some(stash_msg(StashMsg::CloseForm))
        )
        .style(theme::button_secondary),
        go,
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    if compact {
        column![head, message, files_box, options, actions].spacing(12)
    } else {
        column![head, message, files_box, options, command, actions].spacing(16)
    }
}

/// A question under the actions of a stash (drop, branch name).
fn question<'a>(
    title: String,
    detail: Option<Element<'a, Message>>,
    action: String,
    confirm: Option<Message>,
    danger: bool,
    running: bool,
) -> Element<'a, Message> {
    let tint = if danger {
        theme::p().del
    } else {
        theme::p().link
    };
    let mut col = column![
        text(title)
            .size(12)
            .color(theme::p().text)
            .wrapping(Wrapping::WordOrGlyph)
    ]
    .spacing(8);
    if let Some(d) = detail {
        col = col.push(d);
    }
    col = col.push(
        row![
            Space::new().width(Fill),
            text_button(
                i18n::tr("Cancel", "Annuler"),
                theme::CONTROL_S,
                (!running).then(|| stash_msg(StashMsg::CancelAsk))
            )
            .style(theme::button_secondary),
            text_button(action, theme::CONTROL_S, confirm).style(if danger {
                theme::button_danger
            } else {
                theme::button_primary
            }),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    );
    container(col)
        .padding(Padding::from([8.0, 10.0]))
        .width(Fill)
        .style(theme::filled(theme::alpha(tint, 0.12)))
        .into()
}

/// The stash shown in the detail panel.
pub fn panel<'a>(app: &'a App, loaded: &'a Loaded, width: f32) -> Element<'a, Message> {
    let Some(info) = app.stash_selected.and_then(|o| app.stash_info(o)) else {
        return Space::new().into();
    };
    let pal = theme::p();
    let fr = i18n::is_fr();
    let (branch_name, _) = stash::split_message(&info.message);
    let name = stash_ref(info);

    let hash_row = row![
        icon(Icon::Stash, 14.0),
        text(name.clone())
            .size(14)
            .font(theme::MONO_BOLD)
            .color(pal.link),
        container(
            text(info.oid.to_string())
                .size(12)
                .font(theme::MONO)
                .color(pal.text_muted)
                .wrapping(Wrapping::None)
        )
        .width(Fill)
        .clip(true),
        tip(
            flat_icon_button("✕", theme::CONTROL_M, Some(Message::CloseDetail)),
            i18n::tr("Close (Esc)", "Fermer (Échap)"),
        ),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let title = text(shown_words(&info.message))
        .size(18)
        .font(theme::SANS_SEMIBOLD)
        .color(pal.text);

    let mono = |s: String| -> Element<'a, Message> {
        text(s)
            .size(12)
            .line_height(theme::lh(16.0))
            .font(theme::MONO)
            .color(pal.text)
            .into()
    };
    let base: Element<'a, Message> = match info.base {
        Some(i) => {
            let c = &loaded.data.commits[i];
            row![
                tip(
                    button(text(c.short.clone()).size(12).font(theme::MONO))
                        .padding(0)
                        .style(theme::button_link)
                        .on_press(Message::SelectCommit(i)),
                    i18n::tr("Go to this commit", "Aller à ce commit"),
                ),
                container(
                    text(c.summary.clone())
                        .size(12)
                        .color(pal.text_muted)
                        .wrapping(Wrapping::None)
                )
                .width(Fill)
                .clip(true),
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .into()
        }
        None => mono(info.base_short.clone()),
    };
    let mut meta = column![].spacing(4);
    // A message git did not write ("On x:"): no branch to say.
    if let Some(b) = branch_name {
        meta = meta.push(meta_row(
            i18n::tr("Branch", "Branche"),
            mono(b.to_string()),
            4.0,
        ));
    }
    let meta = meta.extend([
        meta_row(i18n::tr("Based on", "Basé sur"), base, 4.0),
        meta_row(
            "Date",
            text(format::full_datetime(info.time, info.offset_minutes))
                .size(12)
                .line_height(theme::lh(16.0))
                .color(pal.text)
                .into(),
            4.0,
        ),
    ]);

    let blocked = app.stash_blocked();
    let enabled = |m: StashMsg| blocked.is_none().then(|| stash_msg(m));
    let reason = blocked.clone().unwrap_or_default();
    let with_tip = |b: button::Button<'a, Message>, hint: &'a str| -> Element<'a, Message> {
        if reason.is_empty() {
            tip(b, hint)
        } else {
            tip(b, reason.clone())
        }
    };
    let actions = row![
        with_tip(
            primary_button("Pop", theme::CONTROL_M, enabled(StashMsg::Pop(info.oid))),
            i18n::tr(
                "Bring the changes back and drop the stash (git stash pop)",
                "Remettre les modifications et supprimer le stash (git stash pop)",
            ),
        ),
        with_tip(
            text_button("Apply", theme::CONTROL_M, enabled(StashMsg::Apply(info.oid)))
                .style(theme::button_secondary),
            i18n::tr(
                "Bring the changes back and keep the stash (git stash apply)",
                "Remettre les modifications et garder le stash (git stash apply)",
            ),
        ),
        with_tip(
            text_button(
                i18n::tr("Branch…", "Branche…"),
                theme::CONTROL_M,
                enabled(StashMsg::AskBranch(info.oid))
            )
            .style(theme::button_secondary),
            i18n::tr(
                "New branch at the stash's base, with the changes on it (git stash branch)",
                "Nouvelle branche à la base du stash, avec les modifications dessus (git stash branch)",
            ),
        ),
        Space::new().width(Fill),
        with_tip(
            text_button(
                "Drop…",
                theme::CONTROL_M,
                enabled(StashMsg::AskDrop(info.oid))
            )
            .style(theme::button_danger),
            i18n::tr("Delete this stash (git stash drop)", "Supprimer ce stash (git stash drop)"),
        ),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let mut top = column![hash_row, title, meta, actions].spacing(14);
    match &app.stash_ask {
        Some(StashAsk::Drop(o)) if *o == info.oid => {
            top = top.push(question(
                if fr {
                    format!("Supprimer {name}{}?", '\u{a0}')
                } else {
                    format!("Drop {name}?")
                },
                Some(
                    text(i18n::tr(
                        "Its changes go with it; you can restore it right after.",
                        "Ses modifications partent avec lui\u{a0}; «\u{a0}Restaurer\u{a0}» reste \
                         possible juste après.",
                    ))
                    .size(12)
                    .color(pal.text_2)
                    .into(),
                ),
                "Drop".to_string(),
                blocked.is_none().then(|| stash_msg(StashMsg::ConfirmAsk)),
                true,
                app.branch_busy,
            ));
        }
        Some(StashAsk::Branch { oid, name: typed }) if *oid == info.oid => {
            let trimmed = typed.trim();
            let exists = loaded
                .data
                .refs
                .iter()
                .any(|r| r.kind == RefKind::Local && r.name == trimmed);
            let problem = if trimmed.is_empty() {
                None
            } else if exists {
                Some(if fr {
                    format!("La branche {trimmed} existe déjà")
                } else {
                    format!("Branch {trimmed} already exists")
                })
            } else {
                branch::name_problem(trimmed).map(|p| p.message(trimmed))
            };
            let ok = !trimmed.is_empty() && problem.is_none() && blocked.is_none();
            let mut field = column![
                text_input(i18n::tr("branch name", "nom de branche"), typed)
                    .id(iced::widget::Id::new(STASH_BRANCH_ID))
                    .on_input(|n| stash_msg(StashMsg::BranchName(n)))
                    .on_submit_maybe(ok.then(|| stash_msg(StashMsg::ConfirmAsk)))
                    .font(theme::MONO)
                    .size(12)
                    .line_height(theme::lh(16.0))
                    .padding(Padding::from([6.0, 8.0]))
                    .style(theme::input(pal.link)),
            ]
            .spacing(4);
            if let Some(p) = problem {
                field = field.push(text(p).size(11).color(pal.del));
            }
            // git switches with the local changes: said, as before a switch.
            let carried = app.change_count.map_or(0, |c| c.files);
            if carried > 0 {
                let files = crate::app::modified_files(carried);
                field = field.push(
                    text(if fr {
                        let suit = if carried > 1 {
                            "vous suivent"
                        } else {
                            "vous suit"
                        };
                        format!("{files} {suit} sur la nouvelle branche.")
                    } else {
                        let come = if carried == 1 { "comes" } else { "come" };
                        format!("{files} {come} with you to the new branch.")
                    })
                    .size(12)
                    .color(pal.text_2),
                );
            }
            top = top.push(question(
                if fr {
                    format!(
                        "Créer une branche sur {}, switcher dessus et y faire un pop de {name}",
                        info.base_short
                    )
                } else {
                    format!(
                        "Create a branch at {}, switch to it and pop {name} there",
                        info.base_short
                    )
                },
                Some(field.into()),
                i18n::tr("Create branch", "Créer la branche").to_string(),
                ok.then(|| stash_msg(StashMsg::ConfirmAsk)),
                false,
                app.branch_busy,
            ));
        }
        Some(StashAsk::Restore(path)) => {
            top = top.push(question(
                if fr {
                    format!("Remplacer vos modifications locales de {path} par la version du stash\u{a0}?")
                } else {
                    format!("Replace your local changes to {path} with the stash's version?")
                },
                Some(
                    text(i18n::tr(
                        "They cannot be put back.",
                        "Elles ne pourront pas être remises.",
                    ))
                    .size(12)
                    .color(pal.text_2)
                    .into(),
                ),
                i18n::tr("Replace", "Remplacer").to_string(),
                blocked.is_none().then(|| stash_msg(StashMsg::ConfirmAsk)),
                true,
                app.branch_busy,
            ));
        }
        _ => {}
    }

    // The file whose diff shows: back in the working tree alone.
    let selected_path = match (&app.detail, app.selected_file) {
        (Some(Ok(d)), Some(i)) => d.files.get(i).map(|f| f.path.clone()),
        _ => None,
    };
    let mut files = column![files_box(app, width - 48.0)].spacing(8);
    if let Some(path) = selected_path {
        let shown = format::ellipsize_start(
            &path,
            ((width - 48.0 - 140.0) / theme::mono_width(1, 12.0)).max(8.0) as usize,
        )
        .into_owned();
        let label = if fr {
            format!("Restaurer {shown}")
        } else {
            format!("Restore {shown}")
        };
        files = files.push(tip(
            button(
                row![
                    icon(Icon::Stash, 12.0),
                    text(label).size(12).wrapping(Wrapping::None),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            )
            .padding(Padding::from([2.0, 0.0]))
            .style(theme::button_link)
            .on_press_maybe(
                blocked
                    .is_none()
                    .then(|| stash_msg(StashMsg::Restore(path))),
            ),
            i18n::tr(
                "Write this file's version from the stash into the working tree (the stash stays)",
                "Écrire la version du stash de ce fichier dans le working tree (le stash reste)",
            ),
        ));
    }

    let content = column![top, files].spacing(16);
    let has_preview = matches!(&app.detail, Some(Ok(d)) if !d.files.is_empty());
    let info_area = scrollable(container(content).padding(Padding::from([20.0, 24.0])))
        .direction(theme::vertical_scrollbar())
        .style(theme::scroll_style);
    let body: Element<'a, Message> = if has_preview {
        column![
            container(info_area.height(Length::Shrink))
                .max_height(current_size(app, Divider::DetailSplit)),
            panel_divider(app, Divider::DetailSplit),
            diff_pane(app, DiffIn::Panel, width)
        ]
        .into()
    } else {
        info_area.height(Fill).into()
    };
    container(body)
        .width(width)
        .height(Fill)
        .style(theme::detail_panel)
        .into()
}

/// A stash row of the sidebar: marker, words, and on hover Pop, Apply, ✕.
pub(crate) fn sidebar_row<'a>(app: &'a App, s: &'a StashInfo, width: f32) -> Element<'a, Message> {
    let pal = theme::p();
    let (branch_name, words) = stash::split_message(&s.message);
    let selected = app.stash_selected == Some(s.oid);
    let asked = matches!(&app.stash_ask, Some(StashAsk::Drop(o)) if *o == s.oid);
    let hover = app.stash_hover == Some(s.oid) || selected || asked;
    let blocked = app.stash_blocked();
    let actions_w = if hover { theme::CONTROL_S + 2.0 } else { 0.0 };
    let index = format!("{{{}}}", s.index);
    let index_w = theme::mono_width(index.chars().count(), 12.0) + 8.0;
    let chars = ((width - 2.0 * 12.0 - 8.0 - 2.0 * 8.0 - 16.0 - 8.0 - index_w - actions_w)
        / theme::mono_width(1, 13.0))
    .floor()
    .max(4.0) as usize;
    let words_shown = shown_words(&s.message);
    let shown = format::ellipsize(&words_shown, chars).into_owned();
    let mut item = row![
        container(icon(Icon::Stash, 12.0)).width(16),
        text(index)
            .size(12)
            .font(theme::MONO)
            .color(pal.text_muted)
            .wrapping(Wrapping::None),
        container(
            text(shown)
                .size(13)
                .font(theme::MONO)
                .color(pal.text_2)
                .wrapping(Wrapping::None)
        )
        .width(Fill)
        .clip(true),
    ]
    .spacing(8)
    .height(Fill)
    .align_y(Alignment::Center);
    if hover {
        let act = |glyph: &'a str, m: StashMsg, hint: &'a str| -> Element<'a, Message> {
            let b = flat_icon_button(
                glyph,
                theme::CONTROL_S,
                blocked.is_none().then(|| stash_msg(m)),
            )
            .style(theme::button_row_action);
            match &blocked {
                Some(r) => tip(b, r.clone()),
                None => tip(b, hint),
            }
        };
        // ✕ only, as on branches (Pop and Apply: in the panel).
        item = item.push(act("✕", StashMsg::AskDrop(s.oid), "Drop… (git stash drop)"));
    }
    let when = format::relative_date(s.time, s.offset_minutes, app.now);
    let hint = match branch_name {
        Some(b) => format!("stash@{{{}}} · {b} · {when}\n{words}", s.index),
        None => format!("stash@{{{}}} · {when}\n{words}", s.index),
    };
    let row_button = button(item)
        .height(theme::ITEM_H)
        .width(Fill)
        .padding(Padding {
            top: 0.0,
            right: if hover { 4.0 } else { 8.0 },
            bottom: 0.0,
            left: 8.0,
        })
        .style(theme::button_item(selected))
        .on_press(stash_msg(StashMsg::Select(s.oid)));
    iced::widget::mouse_area(crate::ui::tip_slow(row_button, hint))
        .on_enter(stash_msg(StashMsg::RowHover(s.oid, true)))
        .on_exit(stash_msg(StashMsg::RowHover(s.oid, false)))
        .into()
}

/// Inline question of the sidebar about a stash (drop) or all (clear).
pub(crate) fn sidebar_question<'a>(
    app: &'a App,
    title: String,
    action: String,
) -> Element<'a, Message> {
    question(
        title,
        None,
        action,
        app.stash_blocked()
            .is_none()
            .then(|| stash_msg(StashMsg::ConfirmAsk)),
        true,
        app.branch_busy,
    )
}

/// A stash's words as shown: an auto-stash says where it was left for.
fn shown_words(message: &str) -> String {
    match stash::auto_target(message) {
        Some(to) if i18n::is_fr() => format!("→ {to} (stash auto)"),
        Some(to) => format!("→ {to} (auto-stash)"),
        None => stash::split_message(message).1.to_string(),
    }
}
