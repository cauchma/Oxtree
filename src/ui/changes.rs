//! Screen "Modifications": files changed in the working tree (staged and not),
//! their diff, and the commit form.

use iced::keyboard::{Key, key::Named};
use iced::widget::text::Wrapping;
use iced::widget::{
    Space, button, checkbox, column, container, mouse_area, row, scrollable, text, text_editor,
    text_input,
};
use iced::{Alignment, Color, Element, Fill, Padding};

use std::collections::BTreeMap;

use crate::app::{App, CHANGE_DIFF_ID, COMMIT_ID, DiffLayout, DiffScroll, Message, ScrollView};
use crate::changes::{Change, ChangeKind};
use crate::format;
use crate::i18n;
use crate::repo::RefKind;
use crate::theme;
use crate::ui::conflicts;
use crate::ui::detail::{Pick, file_diff_body, layout_switch, with_minimap};
use crate::ui::icons::{Icon, file_icon, icon};
use crate::ui::{
    back_bar, back_button, flat_icon_button, hline, primary_button, status_bar, text_button, tip,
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

fn kind_color(kind: ChangeKind) -> Color {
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
        ChangeKind::Untracked => i18n::tr("New file (untracked)", "Nouveau fichier (non suivi)"),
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
                .color(theme::p().link)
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
        line = line.push(action_bar(actions));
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
                i18n::tr("Unstage", "Désindexer"),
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
                    "Marquer comme résolu (indexer le fichier tel qu'il est)",
                ),
                Some(Message::MarkResolved(c.path.clone())),
            ),
        ];
    }
    let discard = if c.kind == ChangeKind::Untracked {
        i18n::tr(
            "Delete file (untracked)",
            "Supprimer le fichier (non suivi)",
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
                "Indexer (inclure dans le prochain commit)",
            ),
            Some(Message::Stage(one())),
        ),
    ]
}

/// The action icons of a row, side by side.
fn action_bar<'a>(actions: Vec<Action>) -> Element<'a, Message> {
    let mut bar = row![].spacing(ACTION_GAP).align_y(Alignment::Center);
    for (glyph, label, msg) in actions {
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
            "Irréversible : les fichiers non suivis sont supprimés.",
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
            i18n::tr("Unstage folder", "Désindexer le dossier"),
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
                i18n::tr("Stage folder", "Indexer le dossier"),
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
        line = line.push(action_bar(actions));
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

/// "Liste | Arbre" switch, above the lists.
fn view_switch(app: &App) -> Element<'_, Message> {
    let choice = |label: &'static str, tree: bool| {
        button(container(text(label).size(12)).center_y(Fill))
            .height(theme::CONTROL_S)
            .padding(Padding::from([0.0, 10.0]))
            .style(theme::button_toggle(app.changes_tree == tree))
            .on_press(Message::SetChangesTree(tree))
    };
    container(
        row![
            text(i18n::tr("FILES", "FICHIERS"))
                .size(11)
                .font(theme::SANS_SEMIBOLD)
                .color(theme::p().text_2)
                .wrapping(Wrapping::None)
                .width(Fill),
            tip(
                choice(i18n::tr("List", "Liste"), false),
                i18n::tr(
                    "Full paths, one under another",
                    "Chemins complets, l'un sous l'autre"
                ),
            ),
            tip(
                choice(i18n::tr("Tree", "Arbre"), true),
                i18n::tr("Files grouped by folder", "Fichiers rangés par dossier"),
            ),
        ]
        .spacing(4)
        .align_y(Alignment::Center),
    )
    .padding(Padding::from([0.0, LIST_PAD + 8.0]))
    .height(theme::BAR_H)
    .center_y(theme::BAR_H)
    .width(Fill)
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
                    "L'arbre de travail est propre : rien à committer.",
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
            "INDEXÉS · dans le prochain commit",
        ),
        ch.staged.len(),
        small_action(
            i18n::tr("Unstage all", "Tout désindexer").to_string(),
            (!ch.staged.is_empty())
                .then(|| Message::Unstage(ch.staged.iter().map(|c| c.path.clone()).collect())),
        ),
    ));
    if ch.staged.is_empty() {
        col = col.push(
            container(
                text(i18n::tr(
                    "Nothing staged: use \"+\" on a file below.",
                    "Rien d'indexé : utilisez « + » sur un fichier ci-dessous.",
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
        i18n::tr("UNSTAGED", "NON INDEXÉS"),
        ch.unstaged.len(),
        small_action(
            format!(
                "{} ({})",
                i18n::tr("Stage all", "Tout indexer"),
                stageable.len()
            ),
            (!stageable.is_empty()).then(|| Message::Stage(stageable)),
        ),
    ));
    for r in list_rows(app, &ch.unstaged, false) {
        col = col.push(r);
    }
    // The cursor over the lists shows every guide line of the tree (#12).
    mouse_area(
        scrollable(col)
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
    let subject_len = app.commit_subject.chars().count();
    let ready = app.can_commit();
    let hint: &str = if busy {
        i18n::tr(
            "Merge or rebase in progress: finish it first.",
            "Fusion ou rebase en cours : terminez-le d'abord.",
        )
    } else if app.commit_subject.trim().is_empty() {
        i18n::tr(
            "Enter a commit message to continue.",
            "Saisissez un message pour pouvoir valider.",
        )
    } else if staged == 0 && !app.amend {
        i18n::tr(
            "Stage at least one file (\"+\" button).",
            "Indexez au moins un fichier (bouton « + »).",
        )
    } else {
        i18n::tr("Ctrl+Enter to commit", "Ctrl+Entrée pour valider")
    };
    // Short window: a 3-line description instead of 4.
    let body_lines = if app.window.height < 640.0 { 3.0 } else { 4.0 };

    let mut col = column![]
        .spacing(8)
        .padding(Padding::from([LIST_PAD, theme::PAD_X]));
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
    // 13 px text, 16 px line, 6 px padding: a 28 px field.
    let mut subject = text_input(
        i18n::tr("Commit message", "Message du commit"),
        &app.commit_subject,
    )
    .id(COMMIT_ID)
    .on_input(Message::SubjectChanged)
    .size(13)
    .line_height(theme::lh(16.0))
    .padding(Padding::from([6.0, 8.0]))
    .style(theme::input(theme::p().link));
    // Enter commits, except when amending: rewriting a commit asks for a click.
    if ready && !app.amend {
        subject = subject.on_submit(Message::DoCommit);
    }
    // The count goes under the field, on the right (issue #15): the field
    // takes the full width, like the description below it.
    col = col.push(
        column![
            subject,
            container(
                text(format!("{subject_len}/{SUBJECT_MAX}"))
                    .size(11)
                    .font(theme::MONO)
                    .wrapping(Wrapping::None)
                    .color(if subject_len > SUBJECT_MAX {
                        theme::p().tag
                    } else {
                        theme::p().text_muted
                    }),
            )
            .width(Fill)
            .align_right(Fill),
        ]
        .spacing(2),
    );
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
            .label(i18n::tr("Amend last commit", "Modifier le dernier commit"))
            .on_toggle(|_| Message::ToggleAmend)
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
                    "Ce commit est déjà sur le remote : le modifier obligera à un push --force.",
                )
            } else {
                i18n::tr(
                    "Rewrites the last commit (stage files to add them to it).",
                    "Réécrit le dernier commit (indexez des fichiers pour les y ajouter).",
                )
            })
            .size(12)
            .color(theme::p().tag),
        );
    }
    let label = if app.amend {
        i18n::tr("Amend commit", "Modifier le commit").to_string()
    } else {
        format!("Commit ({staged})")
    };
    let go = primary_button(label, theme::CONTROL_L, ready.then_some(Message::DoCommit));
    col = col.push(
        row![
            text(hint).size(12).color(theme::p().text_muted).width(Fill),
            go
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    );
    col.into()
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
            "Indexé · dans le prochain commit",
        )
    } else {
        i18n::tr("Unstaged", "Non indexé")
    };
    // Minus the state label and the "Unifié | Côte à côte" switch.
    let path_w = app.window.width
        - LIST_W
        - 1.0
        - 2.0 * 16.0
        - 2.0 * 12.0
        - theme::mono_width(state.chars().count(), 12.0)
        - 166.0;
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
                "Ce fichier contient encore des marqueurs de conflit (<<<<<<< ou >>>>>>>). L'indexer quand même ?",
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
                i18n::tr("Stage anyway", "Indexer quand même"),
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
            i18n::tr("Stage file as is", "Indexer le fichier tel qu'il est"),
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
                    "Survolez un bloc pour le désindexer d'un clic, ou cliquez les numéros des lignes (Maj+clic : une plage)",
                )
            } else {
                i18n::tr(
                    "Hover a block to stage it in one click, or click line numbers (Shift+click: range)",
                    "Survolez un bloc pour l'indexer d'un clic, ou cliquez les numéros des lignes (Maj+clic : une plage)",
                )
            })
            .size(12)
            .color(theme::p().text_muted)
            .width(Fill)
            .wrapping(Wrapping::None),
        );
    } else {
        let (selected_label, apply_label) = if i18n::is_fr() {
            let verb = if staged { "Désindexer" } else { "Indexer" };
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
    let left = column![view_switch(app), file_lists(app), hline(), commit_form(app)]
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
    screen = screen.push(body);
    // Same status bar as the graph, theme choice included (issue #11).
    if let Some(loaded) = app.loaded() {
        screen = screen.push(hline()).push(status_bar(app, loaded));
    }
    screen.into()
}
