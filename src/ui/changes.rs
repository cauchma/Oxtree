//! Screen "Modifications": files changed in the working tree (staged and not),
//! their diff, and the commit form.

use iced::keyboard::{Key, key::Named};
use iced::widget::text::{Span, Wrapping};
use iced::widget::{
    Space, button, checkbox, column, container, mouse_area, rich_text, row, scrollable, span,
    stack, text, text_editor, text_input,
};
use iced::{Alignment, Color, Element, Fill, Padding};

use std::collections::BTreeMap;

use crate::app::{App, CHANGE_DIFF_ID, COMMIT_ID, DiffLayout, DiffScroll, Message, ScrollView};
use crate::changes::{Change, ChangeKind};
use crate::commit_rules::{Level, Loaded, Violation};
use crate::format;
use crate::i18n;
use crate::remote::RemoteOp;
use crate::repo::RefKind;
use crate::theme;
use crate::ui::conflicts;
use crate::ui::detail::{Pick, file_diff_body, layout_switch, open_at_button, with_minimap};
use crate::ui::icons::{Icon, file_icon, icon};
use crate::ui::{
    Segment, back_bar, back_button, flat_icon_button, hline, primary_button, segmented, status_bar,
    text_button, tip,
};

const LIST_W: f32 = 400.0;
/// Conventional limit for a commit subject.
const SUBJECT_MAX: usize = 72;
/// Inner padding of the list and the form: the file names, the section titles
/// and the fields start on one line (12 + 8 = 20 = `PAD_X`).
const LIST_PAD: f32 = 12.0;
/// Path text: list width minus paddings, scrollbar, file icon and gap, and
/// status letter and gap. The row's actions, while shown, take `actions_w`.
const PATH_W: f32 = LIST_W - 2.0 * LIST_PAD - 8.0 - 2.0 * 8.0 - 14.0 - 8.0 - STATUS_W - 8.0;
/// One action icon of a row (open, discard, stage), and the gap between two.
const ACTION_W: f32 = theme::CONTROL_S;
const ACTION_GAP: f32 = 2.0;

/// Room the `n` actions of a row take, with the gap before the status letter.
fn actions_w(n: usize) -> f32 {
    if n == 0 {
        0.0
    } else {
        n as f32 * ACTION_W + (n - 1) as f32 * ACTION_GAP + 8.0
    }
}
/// Status letter, right of the name (issue #14).
const STATUS_W: f32 = 12.0;
/// Description field: lines of 18 px.
const BODY_LH: f32 = 18.0;

pub(crate) fn kind_color(kind: ChangeKind) -> Color {
    match kind {
        ChangeKind::Added | ChangeKind::Untracked => theme::p().add,
        ChangeKind::Modified => theme::p().tag,
        ChangeKind::Deleted | ChangeKind::Conflicted => theme::p().del,
        ChangeKind::Renamed => theme::p().link,
    }
}

fn kind_name(kind: ChangeKind) -> &'static str {
    match kind {
        ChangeKind::Added => i18n::tr("Added", "Ajouté"),
        ChangeKind::Modified => i18n::tr("Modified", "Modifié"),
        ChangeKind::Deleted => i18n::tr("Deleted", "Supprimé"),
        ChangeKind::Renamed => i18n::tr("Renamed", "Renommé"),
        ChangeKind::Untracked => i18n::tr("New file (untracked)", "Nouveau fichier (untracked)"),
        ChangeKind::Conflicted => i18n::tr("Conflicted", "En conflit"),
    }
}

fn section_header<'a>(
    title: &str,
    count: usize,
    action: Element<'a, Message>,
) -> Element<'a, Message> {
    row![
        text(format!("{title} ({count})"))
            .size(11)
            .font(theme::SANS_SEMIBOLD)
            .color(theme::p().text_2)
            .wrapping(Wrapping::None)
            .width(Fill),
        action,
    ]
    .height(theme::ITEM_H)
    .align_y(Alignment::Center)
    .padding(Padding::from([0.0, 8.0]))
    .into()
}

/// Link-like action of a section header, text centred in its 24 px.
fn small_action(label: String, msg: Option<Message>) -> Element<'static, Message> {
    button(
        container(
            text(label)
                .size(12)
                .color(if msg.is_some() {
                    theme::p().link
                } else {
                    theme::p().text_muted
                })
                .wrapping(Wrapping::None),
        )
        .height(Fill)
        .center_y(Fill),
    )
    .height(theme::CONTROL_S)
    .padding(Padding::from([0.0, 8.0]))
    .style(theme::button_item(false))
    .on_press_maybe(msg)
    .into()
}

/// A write muted while a commit runs says why on hover.
fn while_committing<'a>(app: &App, e: Element<'a, Message>) -> Element<'a, Message> {
    if app.committing {
        tip(
            e,
            i18n::tr(
                "Committing: wait for it to finish.",
                "Commit en cours\u{a0}: attendez la fin.",
            ),
        )
    } else {
        e
    }
}

/// Colour of a file name, by status, as in VS Code (issue #14): changed in
/// amber, new in green, deleted or conflicted in red.
fn name_color(kind: ChangeKind) -> Color {
    match kind {
        ChangeKind::Renamed => theme::p().text,
        other => kind_color(other),
    }
}

/// Guide line of one folder level of the tree (issue #12).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Guide {
    Hidden,
    /// The cursor is over the list: every level shows its line.
    Soft,
    /// The folder of the selected file: always shown.
    Strong,
}

/// Where a guide line sits in its `INDENT`-wide cell: under the centre of
/// its folder's chevron (6 px gap after the indent, then a 12 px chevron).
const GUIDE_X: f32 = 12.0;

/// The indent of a tree row: one cell per folder level, with its line.
fn guides<'a>(cells: &[Guide]) -> Element<'a, Message> {
    let mut indent = row![];
    for g in cells {
        let color = match g {
            Guide::Hidden => None,
            Guide::Soft => Some(theme::alpha(theme::p().text_muted, 0.6)),
            Guide::Strong => Some(theme::alpha(theme::p().text_muted, 0.9)),
        };
        let line: Element<'a, Message> = match color {
            Some(c) => container(Space::new())
                .width(1)
                .height(Fill)
                .style(theme::filled(c))
                .into(),
            None => Space::new().into(),
        };
        indent = indent.push(container(line).width(INDENT).height(Fill).padding(Padding {
            left: GUIDE_X,
            ..Padding::ZERO
        }));
    }
    indent.into()
}

/// A file of a list: its whole path (`guides: None`), or in the tree view
/// its name only, behind the guide lines of its folders. File-type icon on
/// the left (issue #13), status letter on the right (issue #14).
fn file_row<'a>(
    app: &'a App,
    c: &'a Change,
    staged: bool,
    tree: Option<&[Guide]>,
) -> Element<'a, Message> {
    let selected = app
        .change_sel
        .as_ref()
        .is_some_and(|(p, s)| *p == c.path && *s == staged);
    let actions = if row_active(app, staged, &c.path) || selected {
        file_actions(c, staged)
    } else {
        Vec::new()
    };
    let indent = tree.map_or(0.0, |g| g.len() as f32 * INDENT);
    let chars = ((PATH_W - indent - actions_w(actions.len())) / theme::mono_width(1, 13.0)).floor()
        as usize;
    let shown = match tree {
        // Directories are cut first: the file name stays readable.
        None => format::ellipsize_start(&c.path, chars),
        Some(_) => format::ellipsize(file_name(&c.path), chars),
    };
    let cut = matches!(shown, std::borrow::Cow::Owned(_));
    let path: Element<'a, Message> = text(shown.into_owned())
        .size(13)
        .font(theme::MONO)
        .color(name_color(c.kind))
        .wrapping(Wrapping::None)
        .into();
    let path = if cut {
        tip(path, c.path.as_str())
    } else {
        path
    };
    let mut line = row![
        guides(tree.unwrap_or_default()),
        icon(file_icon(&c.path), 14.0),
        container(path).width(Fill).clip(true),
    ]
    .spacing(8)
    .height(Fill)
    .align_y(Alignment::Center);
    if !actions.is_empty() {
        line = line.push(action_bar(actions, app.committing));
    }
    let line = line.push(tip(
        text(c.kind.letter())
            .size(12)
            .font(theme::MONO_BOLD)
            .color(kind_color(c.kind))
            .width(STATUS_W)
            .align_x(Alignment::Center),
        kind_name(c.kind),
    ));
    let open = button(line)
        .height(theme::ITEM_H)
        .width(Fill)
        .padding(Padding::from([0.0, 8.0]))
        .style(theme::button_item(selected))
        .on_press(Message::ChangeSelect(c.path.clone(), staged));
    with_confirm(
        app,
        hover_zone(open.into(), staged, &c.path),
        staged,
        &c.path,
    )
}

/// Is the cursor over this row of the lists?
fn row_active(app: &App, staged: bool, path: &str) -> bool {
    app.change_row_hover
        .as_ref()
        .is_some_and(|(s, p)| *s == staged && p == path)
}

/// Reports the cursor entering / leaving a row (its actions show meanwhile).
fn hover_zone<'a>(row: Element<'a, Message>, staged: bool, path: &str) -> Element<'a, Message> {
    mouse_area(row)
        .on_enter(Message::ChangeRowHover(staged, path.to_string(), true))
        .on_exit(Message::ChangeRowHover(staged, path.to_string(), false))
        .into()
}

/// One action icon of a row, with its tooltip.
type Action = (Icon, &'static str, Option<Message>);

/// Actions of a file row, as in VS Code: open the file, then discard its
/// changes and stage it (unstaged list), or unstage it (staged list).
fn file_actions(c: &Change, staged: bool) -> Vec<Action> {
    let one = || vec![c.path.clone()];
    // A deleted file has nothing left to open.
    let open = (
        Icon::OpenFile,
        i18n::tr("Open file", "Ouvrir le fichier"),
        (c.kind != ChangeKind::Deleted).then(|| Message::OpenChangedFile(c.path.clone())),
    );
    if staged {
        return vec![
            open,
            (
                Icon::Minus,
                i18n::tr("Unstage", "Unstager"),
                Some(Message::Unstage(one())),
            ),
        ];
    }
    if c.kind == ChangeKind::Conflicted {
        return vec![
            open,
            (
                Icon::Plus,
                i18n::tr(
                    "Mark as resolved (stage file as is)",
                    "Marquer comme résolu (stager le fichier tel qu'il est)",
                ),
                Some(Message::MarkResolved(c.path.clone())),
            ),
        ];
    }
    let discard = if c.kind == ChangeKind::Untracked {
        i18n::tr(
            "Delete file (untracked)",
            "Supprimer le fichier (untracked)",
        )
    } else {
        i18n::tr("Discard changes", "Abandonner les modifications")
    };
    vec![
        open,
        (
            Icon::Discard,
            discard,
            Some(Message::AskDiscard(c.path.clone(), one())),
        ),
        (
            Icon::Plus,
            i18n::tr(
                "Stage (include in next commit)",
                "Stager (inclure dans le prochain commit)",
            ),
            Some(Message::Stage(one())),
        ),
    ]
}

/// The action icons of a row, side by side.
/// While a commit runs (`committing`), the writes (stage, unstage,
/// discard, resolve) stay in place, muted and inactive.
fn action_bar<'a>(actions: Vec<Action>, committing: bool) -> Element<'a, Message> {
    let mut bar = row![].spacing(ACTION_GAP).align_y(Alignment::Center);
    for (glyph, label, msg) in actions {
        let writes = matches!(
            msg,
            Some(
                Message::Stage(_)
                    | Message::Unstage(_)
                    | Message::AskDiscard(..)
                    | Message::MarkResolved(_)
            )
        );
        if committing && writes {
            let muted = match glyph {
                Icon::Plus => Icon::PlusOff,
                Icon::Minus => Icon::MinusOff,
                Icon::Discard => Icon::DiscardOff,
                other => other,
            };
            bar = bar.push(tip(
                button(container(icon(muted, 16.0)).center(Fill))
                    .width(ACTION_W)
                    .height(ACTION_W)
                    .padding(0)
                    .style(theme::button_row_action),
                i18n::tr(
                    "Committing: wait for it to finish.",
                    "Commit en cours\u{a0}: attendez la fin.",
                ),
            ));
            continue;
        }
        // An action that cannot run leaves its place empty (icons stay aligned).
        bar = bar.push(match msg {
            Some(msg) => tip(
                button(container(icon(glyph, 16.0)).center(Fill))
                    .width(ACTION_W)
                    .height(ACTION_W)
                    .padding(0)
                    .style(theme::button_row_action)
                    .on_press(msg),
                label,
            ),
            None => Space::new().width(ACTION_W).height(ACTION_W).into(),
        });
    }
    bar.into()
}

/// A row of the unstaged list whose "discard" waits for a confirmation:
/// the question shows under it.
fn with_confirm<'a>(
    app: &'a App,
    row: Element<'a, Message>,
    staged: bool,
    path: &str,
) -> Element<'a, Message> {
    let Some((_, paths)) = app
        .discard_confirm
        .as_ref()
        .filter(|(p, _)| !staged && p == path)
    else {
        return row;
    };
    let prompt = if i18n::is_fr() {
        let what = if paths.len() == 1 && paths[0] == path {
            format!("« {} »", file_name(path))
        } else {
            format!("{} fichier(s) de « {} »", paths.len(), file_name(path))
        };
        format!("Abandonner les modifications de {what} ?")
    } else if paths.len() == 1 && paths[0] == path {
        format!("Discard changes in \"{}\"?", file_name(path))
    } else {
        format!(
            "Discard changes in {} file{} of \"{}\"?",
            paths.len(),
            if paths.len() == 1 { "" } else { "s" },
            file_name(path)
        )
    };
    let question = column![
        text(prompt).size(12).color(theme::p().text),
        text(i18n::tr(
            "Irreversible: untracked files will be deleted.",
            "Irréversible\u{a0}: les fichiers untracked sont supprimés.",
        ))
        .size(11)
        .color(theme::p().text_muted),
    ]
    .spacing(2)
    .width(Fill);
    let bar = row![
        question,
        text_button(
            i18n::tr("Cancel", "Annuler"),
            theme::CONTROL_S,
            Some(Message::CancelDiscard)
        ),
        text_button(
            i18n::tr("Discard", "Abandonner"),
            theme::CONTROL_S,
            Some(Message::ConfirmDiscard)
        )
        .style(theme::button_danger),
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    column![
        row,
        container(bar)
            .padding(Padding::from([6.0, 8.0]))
            .width(Fill)
            .style(theme::filled(theme::alpha(theme::p().del, 0.12))),
    ]
    .into()
}

/// Indent of one folder level in the tree view.
const INDENT: f32 = 16.0;

fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// A folder of the tree view (issue #9): sub-folders by name, then files.
#[derive(Default)]
struct Folder<'a> {
    dirs: BTreeMap<&'a str, Folder<'a>>,
    files: Vec<&'a Change>,
}

impl<'a> Folder<'a> {
    fn of(changes: &'a [Change]) -> Folder<'a> {
        let mut root = Folder::default();
        for c in changes {
            let mut node = &mut root;
            let mut parts: Vec<&str> = c.path.split('/').collect();
            parts.pop();
            for dir in parts {
                node = node.dirs.entry(dir).or_default();
            }
            node.files.push(c);
        }
        root
    }

    fn count(&self) -> usize {
        self.files.len() + self.dirs.values().map(Folder::count).sum::<usize>()
    }

    /// Paths of the files under it that "+" / "−" can move.
    fn paths(&self, out: &mut Vec<String>) {
        for d in self.dirs.values() {
            d.paths(out);
        }
        out.extend(
            self.files
                .iter()
                .filter(|c| c.kind != ChangeKind::Conflicted)
                .map(|c| c.path.clone()),
        );
    }
}

/// A row of the tree view, before it is drawn: its guide lines depend on
/// where the selected file is, known once every row is listed.
enum Entry<'a> {
    Folder(FolderRow),
    File(&'a Change),
}

struct FolderRow {
    label: String,
    path: String,
    count: usize,
    /// Files "+" / "−" move.
    paths: Vec<String>,
    open: bool,
}

/// Rows of a folder's content, folders first, each with the paths of the
/// folders it is in (`ancestors`, one per level). A chain of folders that
/// only hold one folder shows as one row ("src/ui"), like most editors.
fn tree_entries<'a>(
    app: &App,
    folder: &Folder<'a>,
    prefix: &str,
    ancestors: &mut Vec<String>,
    staged: bool,
    out: &mut Vec<(Entry<'a>, Vec<String>)>,
) {
    for (name, sub) in &folder.dirs {
        let mut label = (*name).to_string();
        let mut node = sub;
        while node.files.is_empty() && node.dirs.len() == 1 {
            let Some((n, s)) = node.dirs.iter().next() else {
                break;
            };
            label = format!("{label}/{n}");
            node = s;
        }
        let path = if prefix.is_empty() {
            label.clone()
        } else {
            format!("{prefix}/{label}")
        };
        let open = !app.collapsed.contains(&(staged, path.clone()));
        let mut paths = Vec::new();
        node.paths(&mut paths);
        out.push((
            Entry::Folder(FolderRow {
                label,
                path: path.clone(),
                count: node.count(),
                paths,
                open,
            }),
            ancestors.clone(),
        ));
        if open {
            ancestors.push(path.clone());
            tree_entries(app, node, &path, ancestors, staged, out);
            ancestors.pop();
        }
    }
    for c in &folder.files {
        out.push((Entry::File(c), ancestors.clone()));
    }
}

/// Files of the lists as shown, top to bottom (staged, then unstaged; in
/// the tree view, folder by folder, without those of closed folders), each
/// with the top of its row in the scrolled lists: what ↑/↓ move through.
/// Mirrors the layout of `file_lists`.
pub(crate) fn shown_files(app: &App) -> Vec<((String, bool), f32)> {
    let Some(ch) = app.changes.as_ref() else {
        return Vec::new();
    };
    let gap = if app.changes_tree { 0.0 } else { 2.0 };
    let mut y = LIST_PAD;
    let mut out = Vec::new();
    for (list, staged) in [(&ch.staged, true), (&ch.unstaged, false)] {
        // Section header.
        y += theme::ITEM_H + gap;
        if staged && list.is_empty() {
            // "Nothing staged": 12 px text, 4 px padding.
            y += 24.0 + gap;
        }
        if app.changes_tree {
            let mut entries = Vec::new();
            tree_entries(
                app,
                &Folder::of(list),
                "",
                &mut Vec::new(),
                staged,
                &mut entries,
            );
            for (e, _) in entries {
                if let Entry::File(c) = e {
                    out.push(((c.path.clone(), staged), y));
                }
                y += theme::ITEM_H + gap;
            }
        } else {
            for c in list {
                out.push(((c.path.clone(), staged), y));
                y += theme::ITEM_H + gap;
            }
        }
        // The 12 px space between the lists.
        y += 12.0 + gap;
    }
    out
}

/// A folder: click to fold / unfold; under the cursor, the actions on all
/// its files (discard and stage, or unstage), as in VS Code.
fn folder_row<'a>(
    app: &'a App,
    f: FolderRow,
    cells: &[Guide],
    staged: bool,
) -> Element<'a, Message> {
    let FolderRow {
        label,
        path,
        count,
        paths,
        open,
    } = f;
    let actions: Vec<Action> = if !row_active(app, staged, &path) || paths.is_empty() {
        Vec::new()
    } else if staged {
        vec![(
            Icon::Minus,
            i18n::tr("Unstage folder", "Unstager le dossier"),
            Some(Message::Unstage(paths)),
        )]
    } else {
        vec![
            (
                Icon::Discard,
                i18n::tr(
                    "Discard folder changes",
                    "Abandonner les modifications du dossier",
                ),
                Some(Message::AskDiscard(path.clone(), paths.clone())),
            ),
            (
                Icon::Plus,
                i18n::tr("Stage folder", "Stager le dossier"),
                Some(Message::Stage(paths)),
            ),
        ]
    };
    // Room for the name: the button minus the indent, the chevron, the
    // folder icon, the gaps, the count and the actions; the start of a long
    // chain is cut.
    let count = count.to_string();
    let room = PATH_W + 14.0 + 8.0 + STATUS_W + 8.0
        - actions_w(actions.len())
        - cells.len() as f32 * INDENT
        - 12.0
        - 14.0
        - 4.0 * 6.0
        - theme::mono_width(count.len(), 11.0);
    let label = format::ellipsize_start(
        &label,
        (room / theme::mono_width(1, 13.0)).floor().max(4.0) as usize,
    )
    .into_owned();
    let mut line = row![
        guides(cells),
        icon(
            if open {
                Icon::Chevron
            } else {
                Icon::ChevronRight
            },
            12.0
        ),
        icon(Icon::Folder, 14.0),
        container(
            text(label)
                .size(13)
                .font(theme::MONO)
                .color(theme::p().text_2)
                .wrapping(Wrapping::None)
        )
        .clip(true),
        text(count)
            .size(11)
            .color(theme::p().text_muted)
            .wrapping(Wrapping::None),
        Space::new().width(Fill),
    ]
    .spacing(6)
    .height(Fill)
    .align_y(Alignment::Center);
    if !actions.is_empty() {
        line = line.push(action_bar(actions, app.committing));
    }
    let head = button(line)
        .height(theme::ITEM_H)
        .width(Fill)
        .padding(Padding::from([0.0, 8.0]))
        .style(theme::button_item(false))
        .on_press(Message::ToggleFolder(staged, path.clone()));
    with_confirm(app, hover_zone(head.into(), staged, &path), staged, &path)
}

/// Rows of one list (staged or not), flat or as a tree.
fn list_rows<'a>(app: &'a App, list: &'a [Change], staged: bool) -> Vec<Element<'a, Message>> {
    if app.changes_tree {
        let mut entries = Vec::new();
        tree_entries(
            app,
            &Folder::of(list),
            "",
            &mut Vec::new(),
            staged,
            &mut entries,
        );
        // The folder of the selected file (if it is in this list): its line
        // always shows (issue #12).
        let active = app
            .change_sel
            .as_ref()
            .filter(|(_, s)| *s == staged)
            .and_then(|(p, _)| {
                entries.iter().find_map(|(e, anc)| match e {
                    Entry::File(c) if c.path == *p => anc.last().cloned(),
                    _ => None,
                })
            });
        entries
            .into_iter()
            .map(|(entry, ancestors)| {
                let cells: Vec<Guide> = ancestors
                    .iter()
                    .map(|a| {
                        if active.as_ref() == Some(a) {
                            Guide::Strong
                        } else if app.changes_list_hover {
                            Guide::Soft
                        } else {
                            Guide::Hidden
                        }
                    })
                    .collect();
                match entry {
                    Entry::Folder(f) => folder_row(app, f, &cells, staged),
                    Entry::File(c) => file_row(app, c, staged, Some(&cells)),
                }
            })
            .collect()
    } else {
        list.iter()
            .map(|c| file_row(app, c, staged, None))
            .collect()
    }
}

/// Header band of the files part, under the commit form: "FILES · n" and
/// the List | Tree control (one control: it is one or the other). On the
/// block header background, between two lines, so the files part reads as
/// a panel of its own.
fn files_band(app: &App) -> Element<'_, Message> {
    // No count while the status is read (not a false "0").
    let count = app
        .changes
        .as_ref()
        // Files, not entries: a partly staged file counts once (as the
        // badge of the top bar).
        .map(|c| format!("· {}", c.count().files))
        .unwrap_or_default();
    let tree = app.changes_tree;
    let view = segmented(
        vec![
            Segment {
                icon: Some(Icon::List),
                label: i18n::tr("List", "Liste"),
                tip: Some(i18n::tr(
                    "Full paths, one under another",
                    "Chemins complets, l'un sous l'autre",
                )),
                active: !tree,
                on_press: Message::SetChangesTree(false),
            },
            Segment {
                icon: Some(Icon::Tree),
                label: i18n::tr("Tree", "Arbre"),
                tip: Some(i18n::tr(
                    "Files grouped by folder",
                    "Fichiers rangés par dossier",
                )),
                active: tree,
                on_press: Message::SetChangesTree(true),
            },
        ],
        theme::CONTROL_S,
    );
    container(
        row![
            text(i18n::tr("FILES", "FICHIERS"))
                .size(11)
                .font(theme::SANS_SEMIBOLD)
                .color(theme::p().text_2)
                .wrapping(Wrapping::None),
            text(count)
                .size(11)
                .color(theme::p().text_muted)
                .wrapping(Wrapping::None)
                .width(Fill),
            view,
        ]
        .spacing(4)
        .align_y(Alignment::Center),
    )
    .padding(Padding::from([0.0, theme::PAD_X]))
    .height(theme::COLUMN_HEADER_H)
    .center_y(theme::COLUMN_HEADER_H)
    .width(Fill)
    .style(theme::block_header)
    .into()
}

fn file_lists(app: &App) -> Element<'_, Message> {
    let Some(ch) = app.changes.as_ref() else {
        return container(text(i18n::tr("Loading…", "Chargement…")).color(theme::p().text_muted))
            .padding(Padding::from([LIST_PAD, 20.0]))
            .height(Fill)
            .into();
    };
    // Tree view: rows touch, so that the guide lines run unbroken.
    let gap = if app.changes_tree { 0.0 } else { 2.0 };
    let mut col = column![].spacing(gap).padding(LIST_PAD);
    if ch.staged.is_empty() && ch.unstaged.is_empty() {
        col = col.push(
            column![
                text(i18n::tr("No changes", "Aucune modification"))
                    .size(14)
                    .font(theme::SANS_SEMIBOLD),
                text(i18n::tr(
                    "Working tree is clean: nothing to commit.",
                    "Le working tree est propre\u{a0}: rien à commiter.",
                ))
                .size(12)
                .color(theme::p().text_muted),
                Space::new().height(8),
                back_button(
                    i18n::tr("Back to graph", "Retour au graphe"),
                    Message::CloseChanges
                ),
            ]
            .spacing(4)
            .padding(Padding::from([4.0, 8.0])),
        );
        return container(col).height(Fill).into();
    }
    col = col.push(section_header(
        i18n::tr(
            "STAGED · in next commit",
            "STAGED · dans le prochain commit",
        ),
        ch.staged.len(),
        while_committing(
            app,
            small_action(
                i18n::tr("Unstage all", "Tout unstager").to_string(),
                (!app.committing && !ch.staged.is_empty())
                    .then(|| Message::Unstage(ch.staged.iter().map(|c| c.path.clone()).collect())),
            ),
        ),
    ));
    if ch.staged.is_empty() {
        col = col.push(
            container(
                text(i18n::tr(
                    "Nothing staged: use \"+\" on a file below.",
                    "Rien de stagé\u{a0}: utilisez «\u{a0}+\u{a0}» sur un fichier ci-dessous.",
                ))
                .size(12)
                .color(theme::p().text_muted),
            )
            .padding(Padding::from([4.0, 8.0])),
        );
    }
    for r in list_rows(app, &ch.staged, true) {
        col = col.push(r);
    }
    col = col.push(Space::new().height(12));
    let stageable: Vec<String> = ch
        .unstaged
        .iter()
        .filter(|c| c.kind != ChangeKind::Conflicted)
        .map(|c| c.path.clone())
        .collect();
    col = col.push(section_header(
        i18n::tr("UNSTAGED", "UNSTAGED"),
        ch.unstaged.len(),
        while_committing(
            app,
            small_action(
                format!(
                    "{} ({})",
                    i18n::tr("Stage all", "Tout stager"),
                    stageable.len()
                ),
                (!app.committing && !stageable.is_empty()).then(|| Message::Stage(stageable)),
            ),
        ),
    ));
    for r in list_rows(app, &ch.unstaged, false) {
        col = col.push(r);
    }
    // The cursor over the lists shows every guide line of the tree (#12).
    mouse_area(
        scrollable(col)
            .id(iced::widget::Id::new(crate::app::CHANGES_LIST_ID))
            .on_scroll(|v| {
                Message::ListScrolled(
                    crate::app::ScrollList::Changes,
                    v.absolute_offset().y,
                    v.bounds().height,
                )
            })
            .direction(theme::vertical_scrollbar())
            .style(theme::scroll_style)
            .height(Fill),
    )
    .on_enter(Message::ChangesListHover(true))
    .on_exit(Message::ChangesListHover(false))
    .into()
}

/// Is HEAD's branch already on the remote (nothing left to push)?
fn head_is_published(app: &App) -> bool {
    app.loaded().is_some_and(|l| {
        l.data.refs.iter().any(|r| {
            r.is_head
                && r.kind == RefKind::Local
                && r.upstream.is_some()
                && r.ahead_behind.is_some_and(|(ahead, _)| ahead == 0)
        })
    })
}

fn commit_form(app: &App) -> Element<'_, Message> {
    let ch = app.changes.as_ref();
    let staged = ch.map_or(0, |c| c.staged.len());
    let busy = ch.is_some_and(|c| c.busy_state);
    let subject_len = app.commit_subject.trim().chars().count();
    let ready = app.can_commit();
    let level = app.commit_level();
    let has_problems = level != Level::Off && !app.violations.is_empty();
    let blocked_by_rules = level == Level::Error && !app.violations.is_empty();
    // What Tab adds to the subject, shown in grey after it (T-017).
    let ghost = app.completion.as_deref().filter(|_| app.subject_focused);
    let hint: &str = if busy {
        i18n::tr(
            "Merge or rebase in progress: finish it first.",
            "Merge ou rebase en cours\u{a0}: terminez-le d'abord.",
        )
    } else if app.switching {
        i18n::tr(
            "Switching branches: wait for it to finish.",
            "Switch de branche en cours\u{a0}: attendez la fin.",
        )
    } else if app.committing {
        i18n::tr("Running hooks and signing…", "Hooks et signature en cours…")
    } else if app.branch_busy || app.remote_busy == Some(RemoteOp::Pull) {
        i18n::tr(
            "An operation is already in progress…",
            "Une opération est déjà en cours…",
        )
    } else if app.commit_subject.trim().is_empty() {
        i18n::tr(
            "Enter a commit message to continue.",
            "Saisissez un message pour pouvoir commiter.",
        )
    } else if ghost.is_some() && app.commit_subject.contains('(') {
        i18n::tr("Tab completes the scope.", "Tab complète la portée.")
    } else if ghost.is_some() {
        i18n::tr("Tab completes the type.", "Tab complète le type.")
    } else if blocked_by_rules {
        i18n::tr(
            "Fix the message, or relax the repository rules.",
            "Corrigez le message, ou assouplissez les règles du dépôt.",
        )
    } else if staged == 0 && !app.amend {
        i18n::tr(
            "Stage at least one file (\"+\" button).",
            "Stagez au moins un fichier (bouton «\u{a0}+\u{a0}»).",
        )
    } else if level == Level::Warning && has_problems {
        i18n::tr(
            "Committing stays possible. Ctrl+Enter to commit",
            "Le commit reste possible. Ctrl+Entrée pour commiter",
        )
    } else {
        i18n::tr("Ctrl+Enter to commit", "Ctrl+Entrée pour commiter")
    };
    // Short window: a 3-line description instead of 4.
    let body_lines = if app.window.height < 640.0 { 3.0 } else { 4.0 };

    let mut col = column![]
        .spacing(8)
        // 16 px under the Commit button: room before the files band.
        .padding(Padding {
            top: LIST_PAD,
            bottom: 16.0,
            left: theme::PAD_X,
            right: theme::PAD_X,
        });
    if let Some(err) = &app.changes_error {
        col = col.push(
            row![
                text(err.clone())
                    .size(12)
                    .color(theme::p().error_text)
                    .width(Fill),
                flat_icon_button("✕", theme::CONTROL_S, Some(Message::DismissChangesError)),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        );
    }
    let rules = ch.and_then(|c| c.rules.rules());
    // Conventional Commits: the placeholder shows the expected shape.
    let placeholder = if rules.is_some_and(|r| r.conventional) && level != Level::Off {
        "type: description"
    } else {
        i18n::tr("Commit message", "Message du commit")
    };
    // 13 px text, 16 px line, 6 px padding: a 28 px field.
    let mut input = text_input(placeholder, &app.commit_subject)
        .id(COMMIT_ID)
        .on_input(Message::SubjectChanged)
        .size(13)
        .line_height(theme::lh(16.0))
        .padding(Padding::from([6.0, 8.0]))
        .style(theme::input(theme::p().link));
    // Enter commits, except when amending: rewriting a commit asks for a click.
    if ready && !app.amend {
        input = input.on_submit(Message::DoCommit);
    }
    // Always a stack, its top layer empty without a completion: the field
    // keeps its state (focus, cursor) when the grey text comes and goes.
    let layer: Element<'_, Message> = match ghost {
        Some(rest) => completion_layer(&app.commit_subject, rest),
        None => Space::new().into(),
    };
    let subject = stack![input, layer];
    // Under the field (issue #15): the way to the rules on the left, the
    // count on the right; then the broken rules. The link and the count stay
    // put when problems come and go.
    let max = rules.and_then(|r| r.subject_max).unwrap_or(SUBJECT_MAX);
    let over_blocks = blocked_by_rules
        && app
            .violations
            .iter()
            .any(|v| matches!(v, Violation::SubjectLength { .. }));
    let counter = text(format!("{subject_len}/{max}"))
        .size(11)
        .font(theme::MONO)
        .wrapping(Wrapping::None)
        .color(if over_blocks {
            theme::p().error_text
        } else if subject_len > max {
            theme::p().tag
        } else {
            theme::p().text_muted
        });
    let meta = row![rules_link(app), Space::new().width(Fill), counter]
        .spacing(8)
        .align_y(Alignment::Center);
    let mut message = column![subject, meta].spacing(2);
    // While a completion is offered, the problems wait (no "missing type"
    // from the first letter on).
    if has_problems && ghost.is_none() {
        message = message.push(problems(app, level == Level::Warning));
    }
    col = col.push(message);
    col = col.push(
        text_editor(&app.commit_body)
            .placeholder(i18n::tr(
                "Description (optional)",
                "Description (optionnelle)",
            ))
            .on_action(Message::BodyAction)
            .key_binding(move |kp| {
                if kp.modifiers.command() && matches!(kp.key.as_ref(), Key::Named(Named::Enter)) {
                    Some(text_editor::Binding::Custom(Message::DoCommit))
                } else {
                    text_editor::Binding::from_key_press(kp)
                }
            })
            .size(13)
            .line_height(theme::lh(BODY_LH))
            .height(body_lines * BODY_LH + 12.0)
            .padding(Padding::from([6.0, 8.0]))
            .style(theme::editor_style),
    );
    col = col.push(
        checkbox(app.amend)
            .label(i18n::tr("Amend last commit", "Amender le dernier commit"))
            .on_toggle_maybe((!app.committing).then_some(|_| Message::ToggleAmend))
            .size(14)
            .spacing(8)
            .text_size(12)
            .text_wrapping(Wrapping::None)
            .style(theme::checkbox_style),
    );
    if app.amend {
        col = col.push(
            text(if head_is_published(app) {
                i18n::tr(
                    "This commit is already on the remote: amending it will require a push --force.",
                    "Ce commit est déjà sur le remote\u{a0}: l'amender obligera à un push --force.",
                )
            } else {
                i18n::tr(
                    "Rewrites the last commit (stage files to add them to it).",
                    "Réécrit le dernier commit (stagez des fichiers pour les y ajouter).",
                )
            })
            .size(12)
            .color(theme::p().tag),
        );
    }
    let label = if app.committing {
        i18n::tr("Committing…", "Commit en cours…").to_string()
    } else if app.amend {
        i18n::tr("Amend commit", "Amender le commit").to_string()
    } else {
        format!("Commit ({staged})")
    };
    // Stash and Commit share the row, half each, labels centred.
    let fixed = |label: String, font, msg: Option<Message>| {
        button(container(text(label).size(13).font(font).wrapping(Wrapping::None)).center(Fill))
            .width(Fill)
            .height(theme::CONTROL_L)
            .padding(0)
            .on_press_maybe(msg)
    };
    let go = fixed(
        label,
        theme::SANS_SEMIBOLD,
        ready.then_some(Message::DoCommit),
    )
    .style(theme::button_primary);
    // Commit or set aside: the other way out of the same changes.
    let blocked = app.stash_blocked();
    let stash = fixed(
        "Stash".to_string(),
        theme::SANS,
        (blocked.is_none() && !app.committing)
            .then_some(Message::Stash(crate::app::StashMsg::OpenForm)),
    )
    .style(theme::button_secondary);
    let stash = tip(
        stash,
        blocked.unwrap_or_else(|| {
            i18n::tr(
                "Stash these changes instead of committing them (Ctrl+Shift+S)",
                "Stasher ces modifications au lieu de les commiter (Ctrl+Maj+S)",
            )
            .to_string()
        }),
    );
    // The hint on its own line (it would wrap next to two buttons), then
    // Stash and Commit side by side, half the width each.
    col = col.push(text(hint).size(12).color(theme::p().text_muted));
    col = col.push(
        row![container(stash).width(Fill), go]
            .spacing(8)
            .align_y(Alignment::Center),
    );
    col.into()
}

/// Laid over the subject field: the typed text, invisible, then in grey
/// what Tab adds, and a "Tab" key on the right. Same font, size and inset
/// as the field, so the grey text follows the typed one; it shows only for
/// a short subject (the start of a type), never scrolled. Text only: clicks
/// go through to the field.
fn completion_layer<'a>(typed: &'a str, rest: &'a str) -> Element<'a, Message> {
    let spans: Vec<Span<'a, (), iced::Font>> = vec![
        span(typed).color(Color::TRANSPARENT),
        span(rest).color(theme::p().dim_text),
    ];
    let key = container(text("Tab").size(11).color(theme::p().text_2))
        .padding(Padding::from([0.0, 5.0]))
        .style(|_: &iced::Theme| container::Style {
            background: Some(theme::p().panel_bg.into()),
            border: iced::Border {
                color: theme::p().control_border,
                width: 1.0,
                radius: 3.0.into(),
            },
            ..container::Style::default()
        });
    container(
        row![
            rich_text(spans)
                .size(13)
                .line_height(theme::lh(16.0))
                .wrapping(Wrapping::None),
            Space::new().width(Fill),
            key,
        ]
        .align_y(Alignment::Center),
    )
    .width(Fill)
    .padding(Padding::from([6.0, 8.0]))
    .into()
}

/// Under the subject, left: the way to the rules editor, saying how the
/// rules apply here (always shown: a first-time user sees where they come
/// from and where to turn them off).
fn rules_link(app: &App) -> Element<'_, Message> {
    let p = theme::p();
    let (label, color, warn) = match app.changes.as_ref().map(|c| &c.rules) {
        Some(Loaded::Invalid(_)) => (
            i18n::tr("Invalid rules file", "Fichier de règles invalide"),
            p.text_2,
            true,
        ),
        Some(Loaded::Rules(r)) => match app.local_enforcement().filter(|l| *l != r.enforcement) {
            Some(Level::Off) => (
                i18n::tr(
                    "Rules turned off on this computer",
                    "Règles désactivées sur cet ordinateur",
                ),
                p.text_muted,
                false,
            ),
            Some(Level::Warning) => (
                i18n::tr(
                    "Rules: warn only (this computer)",
                    "Règles\u{a0}: avertir seulement (cet ordinateur)",
                ),
                p.text_muted,
                false,
            ),
            _ => (
                i18n::tr("Repository rules", "Règles du dépôt"),
                p.link,
                false,
            ),
        },
        _ => (
            i18n::tr("Commit rules", "Règles de commit"),
            p.text_muted,
            false,
        ),
    };
    let mut content = row![].spacing(4).align_y(Alignment::Center);
    if warn {
        content = content.push(icon(
            Icon::Problem {
                warning: true,
                color: p.tag,
            },
            11.0,
        ));
    }
    content = content.push(text(format!("{label} ›")).size(12).wrapping(Wrapping::None));
    button(content)
        .padding(Padding::from([4.0, 0.0]))
        .style(theme::button_text(color))
        .on_press(Message::OpenRules(false))
        .into()
}

/// Problems shown at most under the subject; the others in a tooltip.
const PROBLEMS_SHOWN: usize = 2;

/// Broken rules, subject first, as short lines: a small red mark (circled
/// ✕, blocks) or amber one (triangle, warns) and the text. The first
/// `PROBLEMS_SHOWN` (one in a short window), then "+N" with the others in
/// a tooltip; a list cut short has its whole in a tooltip.
fn problems(app: &App, warning: bool) -> Element<'_, Message> {
    let mark = Icon::Problem {
        warning,
        color: if warning {
            theme::p().tag
        } else {
            theme::p().del
        },
    };
    let shown = if app.window.height < 640.0 {
        1
    } else {
        PROBLEMS_SHOWN
    };
    let mut list = column![].spacing(2).padding(Padding {
        top: 2.0,
        ..Padding::ZERO
    });
    for v in app.violations.iter().take(shown) {
        let words = text(v.text()).size(12).color(theme::p().text_2);
        let words: Element<'_, Message> = match v.detail() {
            Some(all) => tip(words, all),
            None => words.into(),
        };
        list = list.push(
            row![
                // An 11 px mark on the 16 px line of 12 px text.
                container(icon(mark, 11.0)).padding(Padding {
                    top: 3.0,
                    ..Padding::ZERO
                }),
                container(words).width(Fill),
            ]
            .spacing(6)
            .align_y(Alignment::Start),
        );
    }
    let more = app.violations.len().saturating_sub(shown);
    if more > 0 {
        let rest: Vec<String> = app
            .violations
            .iter()
            .skip(shown)
            .map(Violation::text)
            .collect();
        let label = match (i18n::is_fr(), more > 1) {
            (true, false) => "+1 autre".to_string(),
            (true, true) => format!("+{more} autres"),
            (false, _) => format!("+{more} more"),
        };
        list = list.push(
            container(tip(
                text(label).size(11).color(theme::p().text_muted),
                rest.join("\n"),
            ))
            .padding(Padding {
                left: 17.0,
                ..Padding::ZERO
            }),
        );
    }
    list.into()
}

fn diff_pane(app: &App) -> Element<'_, Message> {
    let Some((path, staged)) = app.change_sel.as_ref() else {
        return container(
            text(i18n::tr(
                "Select a file to view its changes.",
                "Sélectionnez un fichier pour voir ses changements.",
            ))
            .color(theme::p().text_muted),
        )
        .padding(16)
        .into();
    };
    // Folder muted, file name in front, like the commit detail. The path is
    // cut on the left first, so the file name always shows and the state
    // label on the right is never covered.
    let state = if *staged {
        i18n::tr(
            "Staged · in next commit",
            "Staged · dans le prochain commit",
        )
    } else {
        i18n::tr("Unstaged", "Unstaged")
    };
    // Minus the state label and the "Unifié | Côte à côte" switch.
    let path_w = app.window.width
        - LIST_W
        - 1.0
        - 2.0 * 16.0
        - 2.0 * 12.0
        - theme::mono_width(state.chars().count(), 12.0)
        - 166.0
        - theme::CONTROL_M
        - 12.0;
    let chars = (path_w / theme::mono_width(1, 12.0)).floor().max(8.0) as usize;
    let shown = format::ellipsize_start(path, chars).into_owned();
    let (dir, name) = match shown.rfind('/') {
        Some(i) => (shown[..=i].to_string(), shown[i + 1..].to_string()),
        None => (String::new(), shown),
    };
    let header = container(
        row![
            container(
                row![
                    text(dir)
                        .size(12)
                        .font(theme::MONO)
                        .color(theme::p().text_muted)
                        .wrapping(Wrapping::None),
                    text(name)
                        .size(12)
                        .font(theme::MONO)
                        .color(theme::p().text)
                        .wrapping(Wrapping::None),
                ]
                .align_y(Alignment::Center),
            )
            .width(Fill)
            .clip(true),
            text(state)
                .size(12)
                .color(theme::p().text_muted)
                .wrapping(Wrapping::None),
            open_at_button(
                app,
                path,
                app.change_diff.as_ref().and_then(|d| d.as_ref().ok()),
            ),
            layout_switch(app),
        ]
        .spacing(12)
        .align_y(Alignment::Center),
    )
    .padding(Padding::from([0.0, 16.0]))
    .height(theme::BAR_H)
    .center_y(theme::BAR_H)
    .width(Fill)
    .style(theme::block_header);
    let message = |t: &'static str, color: Color| -> Element<'_, Message> {
        container(text(t).color(color)).padding(16).into()
    };
    // A conflicted file is not staged line by line: it is resolved (conflict
    // screen, or an editor) and then marked resolved, from the bar above.
    let conflicted = !*staged
        && app.changes.as_ref().is_some_and(|c| {
            c.unstaged
                .iter()
                .any(|x| x.path == *path && x.kind == ChangeKind::Conflicted)
        });
    let body: Element<'_, Message> = match &app.change_diff {
        None => message(
            i18n::tr("Computing diff…", "Calcul du diff…"),
            theme::p().text_muted,
        ),
        Some(Err(e)) => container(text(e.to_string()).color(theme::p().del))
            .padding(16)
            .into(),
        Some(Ok(fd)) if fd.binary => message(
            i18n::tr(
                "Binary file: no text diff.",
                "Fichier binaire : pas de diff texte.",
            ),
            theme::p().text_muted,
        ),
        Some(Ok(fd)) if fd.lines.is_empty() => message(
            i18n::tr("No content changes.", "Aucune modification de contenu."),
            theme::p().text_muted,
        ),
        Some(Ok(fd)) => {
            let pick = Pick {
                picked: &app.line_pick,
                staged: *staged,
                hover: app.pick_hover,
                generation: app.diff_gen,
            };
            let pick = (!conflicted).then_some(&pick);
            let split = app.diff_layout == DiffLayout::Split;
            let diff = with_minimap(
                scrollable(file_diff_body(fd, split, pick))
                    .id(CHANGE_DIFF_ID)
                    .on_scroll(|v| Message::DiffScrolled(DiffScroll::Changes, ScrollView::of(&v)))
                    .direction(theme::vertical_scrollbar())
                    .style(theme::scroll_style)
                    .width(Fill)
                    .height(Fill)
                    .into(),
                Some((fd, split, pick.map(|p| p.picked))),
                app.change_view,
                DiffScroll::Changes,
            );
            if pick.is_some() {
                column![pick_bar(app, *staged), hline(), diff].into()
            } else {
                diff
            }
        }
    };
    let mut pane = column![header, hline()];
    if conflicted {
        pane = pane.push(conflict_bar(app, path)).push(hline());
    }
    pane.push(body).into()
}

/// Above the diff of a conflicted file: how to resolve it, and the button
/// that marks it resolved (stages it as it is). With markers left in the
/// file, that button first asks for a confirmation, here.
fn conflict_bar<'a>(app: &'a App, path: &str) -> Element<'a, Message> {
    let confirm = app.mark_confirm.as_deref() == Some(path);
    // The conflict screen only knows the conflicts of a merge (not those of
    // a rebase, a cherry-pick or a stash).
    let in_merge = app
        .merge
        .as_ref()
        .is_some_and(|m| m.files.iter().any(|f| f.path == path));
    let (message, color) = if confirm {
        (
            i18n::tr(
                "This file still contains conflict markers (<<<<<<< or >>>>>>>). Stage anyway?",
                "Ce fichier contient encore des marqueurs de conflit (<<<<<<< ou >>>>>>>). Le stager quand même\u{a0}?",
            ),
            theme::p().del,
        )
    } else if in_merge {
        (
            i18n::tr(
                "Conflicted file: resolve it block by block, or fix it in your editor then mark as resolved.",
                "Fichier en conflit : résolvez-le bloc par bloc, ou corrigez-le dans votre éditeur puis marquez-le comme résolu.",
            ),
            theme::p().text_2,
        )
    } else {
        (
            i18n::tr(
                "Conflicted file: fix it in your editor (<<<<<<< and >>>>>>> markers), then mark as resolved.",
                "Fichier en conflit : corrigez-le dans votre éditeur (marqueurs <<<<<<< et >>>>>>>), puis marquez-le comme résolu.",
            ),
            theme::p().text_2,
        )
    };
    let mut bar = row![text(message).size(12).color(color).width(Fill)]
        .spacing(8)
        .align_y(Alignment::Center);
    if confirm {
        bar = bar
            .push(text_button(
                i18n::tr("Cancel", "Annuler"),
                theme::CONTROL_S,
                Some(Message::CancelMarkResolved),
            ))
            .push(primary_button(
                i18n::tr("Stage anyway", "Stager quand même"),
                theme::CONTROL_S,
                Some(Message::MarkResolvedAnyway(path.to_string())),
            ));
    } else {
        bar = bar.push(tip(
            text_button(
                i18n::tr("Mark as resolved", "Marquer comme résolu"),
                theme::CONTROL_S,
                Some(Message::MarkResolved(path.to_string())),
            ),
            i18n::tr("Stage file as is", "Stager le fichier tel qu'il est"),
        ));
        if in_merge {
            bar = bar.push(primary_button(
                i18n::tr("Resolve conflicts", "Résoudre les conflits"),
                theme::CONTROL_S,
                Some(Message::ResolveConflict(path.to_string())),
            ));
        }
    }
    container(bar)
        .padding(Padding::from([8.0, 16.0]))
        .width(Fill)
        .into()
}

/// Under the diff header: how to stage part of the file, and the action on
/// the picked lines (issue #2).
fn pick_bar(app: &App, staged: bool) -> Element<'_, Message> {
    let n = app.line_pick.len();
    let mut bar = row![].spacing(8).align_y(Alignment::Center);
    if n == 0 {
        bar = bar.push(
            text(if staged {
                i18n::tr(
                    "Hover a block to unstage it in one click, or click line numbers (Shift+click: range)",
                    "Survolez un bloc pour l'unstager d'un clic, ou cliquez les numéros des lignes (Maj+clic\u{a0}: une plage)",
                )
            } else {
                i18n::tr(
                    "Hover a block to stage it in one click, or click line numbers (Shift+click: range)",
                    "Survolez un bloc pour le stager d'un clic, ou cliquez les numéros des lignes (Maj+clic\u{a0}: une plage)",
                )
            })
            .size(12)
            .color(theme::p().text_muted)
            .width(Fill)
            .wrapping(Wrapping::None),
        );
    } else {
        let (selected_label, apply_label) = if i18n::is_fr() {
            let verb = if staged { "Unstager" } else { "Stager" };
            let lines = if n > 1 { "lignes" } else { "ligne" };
            (
                format!("{n} {lines} sélectionnée{}", if n > 1 { "s" } else { "" }),
                format!("{verb} {n} {lines}"),
            )
        } else {
            let verb = if staged { "Unstage" } else { "Stage" };
            let lines = if n == 1 { "line" } else { "lines" };
            (
                format!("{n} {lines} selected"),
                format!("{verb} {n} {lines}"),
            )
        };
        bar = bar
            .push(
                text(selected_label)
                    .size(12)
                    .color(theme::p().text_2)
                    .wrapping(Wrapping::None),
            )
            .push(tip(
                small_action(
                    i18n::tr("Deselect all", "Tout désélectionner").to_string(),
                    Some(Message::ClearPick),
                ),
                i18n::tr("Esc", "Échap"),
            ))
            .push(Space::new().width(Fill))
            .push(primary_button(
                apply_label,
                theme::CONTROL_S,
                Some(Message::ApplyPicked),
            ));
    }
    container(bar)
        .padding(Padding::from([0.0, 16.0]))
        .height(theme::COLUMN_HEADER_H)
        .center_y(theme::COLUMN_HEADER_H)
        .width(Fill)
        .clip(true)
        .into()
}

pub fn view(app: &App) -> Element<'_, Message> {
    // The message first (as in VS Code): the field typed in stays put when
    // rule problems show under it; the file lists give way below.
    let form = match app.stash_form.as_ref().filter(|f| f.in_changes) {
        Some(f) => container(super::stash::changes_form(
            app,
            f,
            LIST_W - 2.0 * theme::PAD_X,
        ))
        .padding(Padding {
            top: LIST_PAD,
            bottom: 16.0,
            left: theme::PAD_X,
            right: theme::PAD_X,
        })
        .into(),
        None => commit_form(app),
    };
    let left = column![form, hline(), files_band(app), hline(), file_lists(app)]
        .width(LIST_W)
        .height(Fill);
    let body = row![
        container(left).style(theme::panel).height(Fill),
        container(Space::new())
            .width(1)
            .height(Fill)
            .style(theme::divider),
        container(diff_pane(app)).width(Fill).height(Fill),
    ]
    .height(Fill);
    let mut screen = column![
        back_bar(i18n::tr("Changes", "Modifications"), Message::CloseChanges),
        hline()
    ];
    // During a merge, the same banner as on the graph: the way to the
    // conflict screen (and to the merge commit, which is made there).
    if let Some(banner) = conflicts::merge_banner(app) {
        screen = screen.push(banner);
    }
    screen = screen.push(
        container(body)
            .height(super::console::screen_height(app))
            .clip(true),
    );
    // Same status bar as the graph, theme choice included (issue #11), and
    // the git console above it.
    if let Some(loaded) = app.loaded() {
        if app.console.open {
            screen = screen.push(super::console::panel(app, loaded));
        }
        screen = screen.push(hline()).push(status_bar(app, loaded));
    }
    screen.into()
}
