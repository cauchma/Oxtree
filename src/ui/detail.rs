//! Screen "Détail du commit": right panel for the selected commit, and the
//! full-window diff (file list on the left, diff on the right).

use iced::widget::text::Wrapping;
use std::collections::BTreeSet;
use std::ops::Range;

use iced::widget::{
    Space, Stack, button, canvas, column, container, keyed, mouse_area, row, scrollable, text,
};
use iced::{Alignment, Border, Color, Element, Fill, Length, Padding, border};

use crate::app::{
    App, DIFF_FILES_ID, DIFF_ID, DiffLayout, DiffScroll, EditorMsg, Loaded, Message, ScrollView,
};
use crate::changes::{self, Picked};
use crate::format;
use crate::i18n;
use crate::repo::{DiffLine, FileDiff, FileStatus, LineKind};
use crate::sizes::Divider;
use crate::theme;
use crate::ui::icons::{Icon, icon};
use crate::ui::minimap::{MINIMAP_W, Mark, Minimap};
use crate::ui::{back_button, current_size, flat_icon_button, panel_divider, tip};

mod wip;
pub use wip::wip_panel;
pub(crate) use wip::{wip_files, wip_row_y};

/// Lines of diff rendered at most (the widget tree must stay small).
const MAX_RENDERED_LINES: usize = 1500;
/// Diff text: brief 12 px, line height 20 px.
const DIFF_SIZE: f32 = 12.0;
const DIFF_LINE_H: f32 = 20.0;
/// Files listed at most (one button each; huge commits stay responsive).
pub(crate) const MAX_FILES: usize = 500;
/// Width of one +N / −N column of the file list.
const STAT_W: f32 = 44.0;

/// Label and value of the commit metadata. The row grows with the value (a
/// long list of branches wraps); `pad` centres the value's first line on the
/// 24 px label line.
pub(crate) fn meta_row<'a>(
    label: &'a str,
    value: Element<'a, Message>,
    pad: f32,
) -> Element<'a, Message> {
    row![
        container(text(label).size(12).color(theme::p().text_muted))
            .width(90)
            .height(24)
            .center_y(24),
        container(value).width(Fill).padding(Padding {
            top: pad,
            bottom: pad,
            ..Padding::ZERO
        })
    ]
    .spacing(12)
    .align_y(Alignment::Start)
    .into()
}

fn status_color(status: FileStatus) -> Color {
    match status {
        FileStatus::Added => theme::p().add,
        FileStatus::Modified => theme::p().tag,
        FileStatus::Deleted => theme::p().del,
        FileStatus::Renamed => theme::p().link,
    }
}

/// "+N" and "−N" in two right-aligned columns ("binaire" over both).
fn stats<'a>(additions: usize, deletions: usize, binary: bool) -> Element<'a, Message> {
    if binary {
        return text(i18n::tr("binary", "binaire"))
            .size(12)
            .color(theme::p().text_muted)
            .width(2.0 * STAT_W)
            .align_x(Alignment::End)
            .into();
    }
    let muted_if_zero = |n: usize, c: Color| if n == 0 { theme::p().text_muted } else { c };
    row![
        text(format!("+{additions}"))
            .size(12)
            .font(theme::MONO)
            .color(muted_if_zero(additions, theme::p().add))
            .width(STAT_W)
            .align_x(Alignment::End),
        text(format!("−{deletions}"))
            .size(12)
            .font(theme::MONO)
            .color(muted_if_zero(deletions, theme::p().del))
            .width(STAT_W)
            .align_x(Alignment::End),
    ]
    .into()
}

/// Where a diff is shown: under the commit in the detail panel, or in the
/// full-window view.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum DiffIn {
    Panel,
    Full,
}

/// File list of the commit, `box_w` px wide (long paths keep their end). The
/// file whose diff is shown is selected.
pub(crate) fn files_box<'a>(app: &'a App, box_w: f32) -> Element<'a, Message> {
    let Some(detail) = &app.detail else {
        return text(i18n::tr(
            "Computing modified files…",
            "Calcul des fichiers modifiés…",
        ))
        .size(12)
        .color(theme::p().text_muted)
        .into();
    };
    let detail = match detail {
        Ok(d) => d,
        Err(e) => return text(e.to_string()).size(12).color(theme::p().del).into(),
    };
    let (adds, dels) = detail
        .files
        .iter()
        .fold((0, 0), |(a, d), f| (a + f.additions, d + f.deletions));
    let n = detail.files.len();
    let files_title = if i18n::is_fr() {
        let plural = if n > 1 { "s" } else { "" };
        format!("{n} fichier{plural} modifié{plural}")
    } else {
        format!("{n} modified file{}", if n == 1 { "" } else { "s" })
    };
    let header = container(
        row![
            text(files_title)
                .size(12)
                .font(theme::SANS_SEMIBOLD)
                .color(theme::p().text_muted)
                .width(Fill),
            stats(adds, dels, false),
        ]
        .align_y(Alignment::Center),
    )
    .padding(Padding::from([0.0, 12.0]))
    .height(theme::ITEM_H + 4.0)
    .center_y(theme::ITEM_H + 4.0)
    .width(Fill)
    .style(theme::block_header);

    // Path width: box minus padding, status letter, stats and gaps.
    let path_w = box_w - 2.0 * 12.0 - 12.0 - 2.0 * STAT_W - 2.0 * 8.0 - 2.0;
    let path_chars = (path_w / theme::mono_width(1, 12.0)).floor().max(4.0) as usize;
    let mut list = column![header];
    for (i, f) in detail.files.iter().enumerate().take(MAX_FILES) {
        let selected = app.selected_file == Some(i);
        let path = match &f.old_path {
            Some(old) => format!("{old} → {}", f.path),
            None => f.path.clone(),
        };
        let path = format::ellipsize_start(&path, path_chars).into_owned();
        // A stash's untracked file: "U", as in Modifications.
        let untracked = app
            .stash_view
            .as_ref()
            .is_some_and(|v| v.untracked.contains(&f.path));
        let item = row![
            text(if untracked { "U" } else { f.status.letter() })
                .size(12)
                .font(theme::MONO)
                .color(status_color(f.status))
                .width(12),
            container(
                text(path)
                    .size(12)
                    .font(theme::MONO)
                    .wrapping(Wrapping::None)
            )
            .width(Fill)
            .clip(true),
            stats(f.additions, f.deletions, f.binary),
        ]
        .spacing(8)
        .height(Fill)
        .align_y(Alignment::Center);
        list = list.push(
            button(item)
                .height(theme::ITEM_H)
                .padding(Padding::from([0.0, 12.0]))
                .width(Fill)
                .style(theme::button_item(selected))
                .on_press(Message::SelectFile(i)),
        );
    }
    if n > MAX_FILES {
        let more = n - MAX_FILES;
        list = list.push(
            container(
                text(crate::ui::more_files(more))
                    .size(12)
                    .color(theme::p().text_muted),
            )
            .padding(Padding::from([6.0, 12.0])),
        );
    }
    container(list)
        .width(Fill)
        .clip(true)
        .style(theme::bordered_box)
        .into()
}

pub fn panel<'a>(app: &'a App, loaded: &'a Loaded, width: f32) -> Element<'a, Message> {
    let Some(commit) = app.selected else {
        return Space::new().into();
    };
    let info = &loaded.data.commits[commit];

    let copy = tip(
        button(container(icon(Icon::Copy, 14.0)).center(Fill))
            .width(theme::CONTROL_M)
            .height(theme::CONTROL_M)
            .padding(0)
            .style(theme::button_secondary)
            .on_press(Message::CopyHash),
        if app.copied {
            i18n::tr("Copied!", "Copié !")
        } else {
            i18n::tr("Copy hash", "Copier le hash")
        },
    );
    let close = tip(
        flat_icon_button("✕", theme::CONTROL_M, Some(Message::CloseDetail)),
        i18n::tr("Close (Esc)", "Fermer (Échap)"),
    );
    let hash_row = row![
        text(&info.short)
            .size(14)
            .font(theme::MONO_BOLD)
            .color(theme::p().link),
        container(
            text(info.oid.to_string())
                .size(12)
                .font(theme::MONO)
                .color(theme::p().text_muted)
                .wrapping(Wrapping::None)
        )
        .width(Fill)
        .clip(true),
        copy,
        close,
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let body = format::commit_body(&info.message);
    let mut title_block = column![
        text(&info.summary)
            .size(18)
            .font(theme::SANS_SEMIBOLD)
            .color(theme::p().text)
    ]
    .spacing(8);
    if !body.is_empty() {
        title_block = title_block.push(
            text(body)
                .line_height(iced::widget::text::LineHeight::Relative(1.55))
                .color(theme::p().text_2),
        );
    }

    let avatar = container(
        text(format::initials(&info.author))
            .size(10)
            .font(theme::SANS_SEMIBOLD)
            .color(theme::p().avatar_text),
    )
    .width(20)
    .height(20)
    .center(20)
    .style(|_| container::Style {
        background: Some(theme::p().avatar_bg.into()),
        border: iced::Border {
            radius: 10.0.into(),
            ..iced::Border::default()
        },
        ..container::Style::default()
    });
    let author = row![
        avatar,
        text(&info.author).size(12).color(theme::p().text),
        container(
            text(format!("<{}>", info.email))
                .size(12)
                .color(theme::p().text_muted)
                .wrapping(Wrapping::None)
        )
        .width(Fill)
        .clip(true),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let mut parents = row![].spacing(12).align_y(Alignment::Center);
    if info.parents.is_empty() {
        parents = parents.push(
            text(i18n::tr("none (initial commit)", "aucun (commit initial)"))
                .size(12)
                .color(theme::p().text_muted),
        );
    }
    for &p in &info.parents {
        parents = parents.push(tip(
            button(
                text(&loaded.data.commits[p].short)
                    .size(12)
                    .font(theme::MONO),
            )
            .padding(0)
            .style(theme::button_link)
            .on_press(Message::SelectCommit(p)),
            i18n::tr("Go to parent", "Aller au parent"),
        ));
    }

    // Plain text: the branch names are not links.
    let branches: Element<'a, Message> = if app.branches.is_empty() {
        text(i18n::tr("none", "aucune"))
            .size(12)
            .color(theme::p().text_muted)
            .into()
    } else {
        let shown: Vec<&str> = app.branches.iter().take(30).map(String::as_str).collect();
        let more = app.branches.len().saturating_sub(shown.len());
        let mut s = shown.join(", ");
        if more > 0 {
            s.push_str(&format!(" … (+{more})"));
        }
        text(s)
            .size(12)
            .line_height(theme::lh(16.0))
            .font(theme::MONO)
            .color(theme::p().text_2)
            .into()
    };

    // "Create branch here…": under the list, never cut.
    let create = tip(
        button(
            row![
                icon(Icon::Plus, 12.0),
                text(i18n::tr("Create branch here…", "Créer une branche ici…"))
                    .size(12)
                    .wrapping(Wrapping::None),
            ]
            .spacing(4)
            .align_y(Alignment::Center),
        )
        .padding(Padding::from([4.0, 0.0]))
        .style(theme::button_link)
        .on_press(Message::BranchPopup(crate::app::PopupMsg::OpenNew(
            crate::app::NewFrom::Selected,
        ))),
        if i18n::is_fr() {
            format!("Créer une branche sur {} (Ctrl+Maj+N)", info.short)
        } else {
            format!("Create a branch at {} (Ctrl+Shift+N)", info.short)
        },
    );
    let branches: Element<'a, Message> = column![branches, create].into();

    let meta = column![
        meta_row(i18n::tr("Author", "Auteur"), author.into(), 2.0),
        meta_row(
            "Date",
            text(format::full_datetime(info.time, info.offset_minutes))
                .size(12)
                .line_height(theme::lh(16.0))
                .color(theme::p().text)
                .into(),
            4.0
        ),
        meta_row(
            if info.parents.len() > 1 {
                "Parents"
            } else {
                "Parent"
            },
            parents.into(),
            4.0
        ),
        meta_row("Branches", branches, 4.0),
    ]
    .spacing(4);

    let content = column![hash_row, title_block, meta, files_box(app, width - 48.0)].spacing(16);

    // Commit and files on top, the diff of the selected file below: two
    // areas with their own scroll, split by a draggable divider.
    let has_preview = matches!(&app.detail, Some(Ok(d)) if !d.files.is_empty());
    let info = scrollable(container(content).padding(Padding::from([20.0, 24.0])))
        .direction(theme::vertical_scrollbar())
        .style(theme::scroll_style);
    let body: Element<'a, Message> = if has_preview {
        // At most the split height; less when the commit has few files, so
        // that the diff gets the room left.
        column![
            container(info.height(Length::Shrink))
                .max_height(current_size(app, Divider::DetailSplit)),
            panel_divider(app, Divider::DetailSplit),
            diff_pane(app, DiffIn::Panel, width)
        ]
        .into()
    } else {
        info.height(Fill).into()
    };
    container(body)
        .width(width)
        .height(Fill)
        .style(theme::detail_panel)
        .into()
}

/// Full-window diff, left part (`width` px): back button, commit, file list.
pub fn diff_sidebar<'a>(app: &'a App, loaded: &'a Loaded, width: f32) -> Element<'a, Message> {
    let Some(commit) = app.selected else {
        return Space::new().into();
    };
    let info = &loaded.data.commits[commit];
    let back = back_button(i18n::tr("Graph", "Graphe"), Message::CloseDiff);
    let head = column![
        back,
        column![
            text(&info.short)
                .size(12)
                .font(theme::MONO)
                .color(theme::p().link),
            text(&info.summary).size(14).font(theme::SANS_SEMIBOLD),
        ]
        .spacing(4),
    ]
    .spacing(16);
    container(
        column![
            container(head).padding(Padding::from([16.0, 16.0])),
            scrollable(container(files_box(app, width - 32.0)).padding(Padding {
                top: 0.0,
                right: 16.0,
                bottom: 16.0,
                left: 16.0,
            }))
            .id(DIFF_FILES_ID)
            .direction(theme::vertical_scrollbar())
            .style(theme::scroll_style)
            .height(Fill),
        ]
        .height(Fill),
    )
    .width(width)
    .height(Fill)
    .style(theme::panel)
    .into()
}

/// "Open" of a diff header: the file of the working tree, at the first line
/// the diff changes in the new version. Disabled, with the reason, for a
/// file gone from the working tree (checked when the diff loaded) or binary.
pub(super) fn open_at_button<'a>(
    app: &App,
    path: &str,
    diff: Option<&FileDiff>,
) -> Element<'a, Message> {
    let line = diff.and_then(|d| crate::editor::first_changed_line(&d.lines));
    let (msg, label) = if app.editor.missing(path) {
        (
            None,
            i18n::tr(
                "File no longer in working tree",
                "Fichier absent du working tree",
            )
            .to_string(),
        )
    } else if diff.is_some_and(|d| d.binary) {
        (None, i18n::tr("Binary file", "Fichier binaire").to_string())
    } else {
        let label = match line {
            Some(n) if i18n::is_fr() => format!("Ouvrir la version actuelle à la ligne {n}"),
            Some(n) => format!("Open current version at line {n}"),
            None => i18n::tr("Open current version", "Ouvrir la version actuelle").to_string(),
        };
        (
            Some(Message::Editor(EditorMsg::Open(path.to_string(), line))),
            label,
        )
    };
    let glyph = if msg.is_some() {
        Icon::OpenFile
    } else {
        Icon::OpenFileOff
    };
    tip(
        button(container(icon(glyph, 16.0)).center(Fill))
            .width(theme::CONTROL_M)
            .height(theme::CONTROL_M)
            .padding(0)
            .style(theme::button_item(false))
            .on_press_maybe(msg),
        label,
    )
}

/// Header of a diff, `width` px wide: path (folder muted, start cut with "…"
/// when long), totals, previous / next file and, in the panel, "Plein écran".
fn diff_header<'a>(app: &'a App, place: DiffIn, width: f32) -> Element<'a, Message> {
    let Some(Ok(detail)) = &app.detail else {
        return Space::new().height(theme::BAR_H).into();
    };
    let Some((i, file)) = app
        .selected_file
        .and_then(|i| detail.files.get(i).map(|f| (i, f)))
    else {
        return Space::new().height(theme::BAR_H).into();
    };
    // Width left for the path: padding, totals, arrows, the button (panel) or
    // the layout switch (full window).
    let button_w = if place == DiffIn::Panel { 124.0 } else { 196.0 };
    let path_w =
        width - 2.0 * 16.0 - 2.0 * STAT_W - 8.0 - 3.0 * (theme::CONTROL_M + 4.0) - button_w;
    let chars = (path_w / theme::mono_width(1, 12.0)).floor().max(4.0) as usize;
    let shown = format::ellipsize_start(&file.path, chars);
    let (dir, name) = match shown.rsplit_once('/') {
        Some((d, n)) => (format!("{d}/"), n.to_string()),
        None => (String::new(), shown.to_string()),
    };
    let path = row![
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
    ];
    let path: Element<'a, Message> = match &file.old_path {
        Some(old) => tip(
            path,
            format!("{} {old}", i18n::tr("Renamed from", "Renommé depuis")),
        ),
        None => path.into(),
    };
    let last = detail.files.len().saturating_sub(1);
    let diff = match &app.file_diff {
        Some(Ok(fd)) if fd.path == file.path => Some(fd),
        _ => None,
    };
    let mut bar = row![
        container(path).width(Fill).clip(true),
        stats(file.additions, file.deletions, file.binary),
        Space::new().width(8),
        open_at_button(app, &file.path, diff),
        tip(
            flat_icon_button(
                "↑",
                theme::CONTROL_M,
                (i > 0).then(|| Message::SelectFile(i - 1))
            ),
            i18n::tr("Previous file", "Fichier précédent"),
        ),
        tip(
            flat_icon_button(
                "↓",
                theme::CONTROL_M,
                (i < last).then(|| Message::SelectFile(i + 1)),
            ),
            i18n::tr("Next file", "Fichier suivant"),
        ),
    ]
    .spacing(4)
    .align_y(Alignment::Center);
    if place == DiffIn::Full {
        bar = bar.push(container(layout_switch(app)).padding(Padding {
            left: 8.0,
            ..Padding::ZERO
        }));
    }
    // A stash's diff stays in the panel (the full window is a commit's).
    if place == DiffIn::Panel && app.stash_selected.is_none() {
        bar = bar.push(
            container(tip(
                button(
                    row![
                        icon(Icon::Expand, 14.0),
                        text(i18n::tr("Full screen", "Plein écran")).size(12)
                    ]
                    .spacing(6)
                    .height(Fill)
                    .align_y(Alignment::Center),
                )
                .height(theme::CONTROL_M)
                .padding(Padding::from([0.0, 10.0]))
                .style(theme::button_secondary)
                .on_press(Message::OpenDiffFull),
                i18n::tr(
                    "Files on the left, diff on the right. Also: double-click commit or Enter",
                    "Fichiers à gauche, diff à droite. Aussi : double-clic sur le commit ou Entrée",
                ),
            ))
            .padding(Padding {
                left: 8.0,
                ..Padding::ZERO
            }),
        );
    }
    container(bar)
        .padding(Padding::from([0.0, 16.0]))
        .height(theme::BAR_H)
        .center_y(theme::BAR_H)
        .width(Fill)
        .style(theme::block_header)
        .into()
}

/// A line number; `strong` (a picked line): full text colour, bold.
fn line_no<'a>(n: Option<u32>, width: f32, strong: bool) -> Element<'a, Message> {
    text(n.map(|n| n.to_string()).unwrap_or_default())
        .size(DIFF_SIZE)
        .line_height(theme::lh(DIFF_LINE_H))
        .font(if strong {
            theme::MONO_BOLD
        } else {
            theme::MONO
        })
        .color(if strong {
            theme::p().text
        } else {
            theme::p().text_muted
        })
        .width(width)
        .align_x(Alignment::End)
        .into()
}

fn diff_message<'a>(message: &'a str, color: Color) -> Element<'a, Message> {
    container(text(message).color(color))
        .padding(Padding::from([16.0, 16.0]))
        .into()
}

/// Colours of a diff line: line background, gutter, text, sign, sign glyph.
struct LineStyle {
    bg: Option<Color>,
    gutter: Color,
    fg: Color,
    sign_color: Color,
    sign: &'static str,
}

fn line_style(kind: LineKind) -> LineStyle {
    match kind {
        LineKind::Added => LineStyle {
            bg: Some(theme::p().add_bg),
            gutter: theme::p().add_gutter,
            fg: theme::p().text,
            sign_color: theme::p().add,
            sign: "+",
        },
        LineKind::Removed => LineStyle {
            bg: Some(theme::p().del_bg),
            gutter: theme::p().del_gutter,
            fg: theme::p().text,
            sign_color: theme::p().del,
            sign: "−",
        },
        LineKind::Context => LineStyle {
            bg: None,
            gutter: theme::p().panel_bg,
            fg: theme::p().text_2,
            sign_color: theme::p().text_muted,
            sign: " ",
        },
        LineKind::Hunk => LineStyle {
            bg: Some(theme::p().block_header_bg),
            gutter: theme::p().block_header_bg,
            fg: theme::p().text_muted,
            sign_color: theme::p().text_muted,
            sign: " ",
        },
    }
}

fn sign_text<'a>(style: &LineStyle) -> Element<'a, Message> {
    text(style.sign)
        .size(DIFF_SIZE)
        .line_height(theme::lh(DIFF_LINE_H))
        .font(theme::MONO)
        .color(style.sign_color)
        .width(24)
        .align_x(Alignment::Center)
        .into()
}

/// Code of a line: word wrap, cutting inside a word only when it is wider
/// than the pane.
fn code_text<'a>(line: &'a str, color: Color) -> Element<'a, Message> {
    text(line)
        .size(DIFF_SIZE)
        .line_height(theme::lh(DIFF_LINE_H))
        .font(theme::MONO)
        .color(color)
        .width(Fill)
        .wrapping(Wrapping::WordOrGlyph)
        .into()
}

/// Background of a line part: `lead_w` px of panel (the block handles), the
/// tinted gutter `gutter_w` px wide, then the line.
fn line_background<'a>(
    lead_w: f32,
    gutter_w: f32,
    gutter: Color,
    bg: Option<Color>,
) -> Element<'a, Message> {
    let line_bg = container(Space::new()).width(Fill).height(Fill);
    let mut layer = row![];
    if lead_w > 0.0 {
        layer = layer.push(
            container(Space::new())
                .width(lead_w)
                .height(Fill)
                .style(theme::filled(theme::p().panel_bg)),
        );
    }
    layer
        .push(
            container(Space::new())
                .width(gutter_w)
                .height(Fill)
                .style(theme::filled(gutter)),
        )
        .push(match bg {
            Some(bg) => line_bg.style(theme::filled(bg)),
            None => line_bg,
        })
        .width(Fill)
        .into()
}

/// Lines that can be picked, in the "Modifications" diff (issue #2): the
/// picked ones (indices in `FileDiff::lines`) and whether the diff is the
/// staged one (its buttons then unstage).
pub(super) struct Pick<'a> {
    pub picked: &'a BTreeSet<usize>,
    pub staged: bool,
    /// Changed line under the cursor: its block is lit, with its button.
    pub hover: Option<usize>,
    /// `App::diff_gen`: rows are keyed by it (fresh hover state per diff).
    pub generation: u64,
}

/// Column left of the line numbers where the hovered block shows its bar,
/// and the width of that bar.
const HANDLE_W: f32 = 12.0;
const HANDLE_BAR: f32 = 4.0;
/// Compact buttons inside a diff line of `DIFF_LINE_H` ("Stager la
/// section", "Stager ces N lignes").
const SECTION_BUTTON_H: f32 = 16.0;

fn is_change(line: &DiffLine) -> bool {
    matches!(line.kind, LineKind::Added | LineKind::Removed)
}

/// For each of the first `limit` lines, the block of consecutive changed
/// lines it belongs to (`None`: context or "@@" line). One pass.
fn change_runs(lines: &[DiffLine], limit: usize) -> Vec<Option<Range<usize>>> {
    let n = lines.len().min(limit);
    let mut out = vec![None; n];
    let mut i = 0;
    while i < n {
        if !is_change(&lines[i]) {
            i += 1;
            continue;
        }
        let start = i;
        while i < n && is_change(&lines[i]) {
            i += 1;
        }
        for slot in &mut out[start..i] {
            *slot = Some(start..i);
        }
    }
    out
}

/// Handle column of a row: the bar of the hovered block (rounded ends, 3 px
/// margin on the first and last rows), empty otherwise.
fn block_bar<'a>(lit: bool, first: bool, last: bool) -> Element<'a, Message> {
    if !lit {
        return Space::new().width(HANDLE_W).into();
    }
    let radius = match (first, last) {
        (true, true) => border::radius(2.0),
        (true, false) => border::top(2.0),
        (false, true) => border::bottom(2.0),
        (false, false) => border::radius(0.0),
    };
    container(
        container(Space::new())
            .width(HANDLE_BAR)
            .height(Fill)
            .style(move |_| container::Style {
                background: Some(theme::p().link.into()),
                border: Border {
                    radius,
                    ..Border::default()
                },
                ..container::Style::default()
            }),
    )
    .center_x(HANDLE_W)
    .height(Fill)
    .padding(Padding {
        top: if first { 3.0 } else { 0.0 },
        bottom: if last { 3.0 } else { 0.0 },
        ..Padding::ZERO
    })
    .into()
}

/// "Stager ces N lignes" (or "Unstager…"), laid over the right end of the
/// block's first row: it stages the block at once. `None` when the block is
/// cut by the display limit (it is not staged blind).
fn block_button<'a>(
    fd: &FileDiff,
    run: &Range<usize>,
    staged: bool,
) -> Option<Element<'a, Message>> {
    let cut =
        fd.lines.get(run.end).is_some_and(is_change) || (run.end >= fd.lines.len() && fd.truncated);
    let refs: Vec<Picked> = fd
        .lines
        .get(run.clone())?
        .iter()
        .filter_map(changes::picked)
        .collect();
    if cut || refs.is_empty() {
        return None;
    }
    let label = if i18n::is_fr() {
        let verb = if staged { "Unstager" } else { "Stager" };
        match refs.len() {
            1 => format!("{verb} cette ligne"),
            n => format!("{verb} ces {n} lignes"),
        }
    } else {
        let verb = if staged { "Unstage" } else { "Stage" };
        match refs.len() {
            1 => format!("{verb} this line"),
            n => format!("{verb} these {n} lines"),
        }
    };
    Some(
        container(
            button(container(text(label).size(11).wrapping(Wrapping::None)).center_y(Fill))
                .height(SECTION_BUTTON_H)
                .padding(Padding::from([0.0, 6.0]))
                .style(theme::button_secondary)
                .on_press(Message::ApplyLines(refs)),
        )
        .width(Fill)
        .align_x(Alignment::End)
        .padding(Padding {
            top: (DIFF_LINE_H - SECTION_BUTTON_H) / 2.0,
            right: 8.0,
            ..Padding::ZERO
        })
        .into(),
    )
}

/// A row of a block reports the cursor entering / leaving it (`key`: its
/// line). Around the whole row, button included: moving onto the button
/// does not leave the row.
fn hoverable<'a>(row: Element<'a, Message>, key: usize) -> Element<'a, Message> {
    mouse_area(row)
        .on_enter(Message::PickHover(key))
        .on_exit(Message::PickUnhover(key))
        .into()
}

/// Line numbers of a changed line as a button: a click picks the line.
fn gutter_button<'a>(
    numbers: Element<'a, Message>,
    i: usize,
    width: f32,
    picked: bool,
) -> Element<'a, Message> {
    button(numbers)
        .width(width)
        .height(Fill)
        .padding(Padding::from([0.0, 4.0]))
        .style(theme::button_pick_gutter(picked))
        .on_press(Message::PickLine(i))
        .into()
}

/// The changed lines of the block whose header is line `start`; `None` when
/// the block is not shown whole (diff truncated, or past the lines drawn):
/// it is not staged blind.
fn block_refs(fd: &FileDiff, start: usize) -> Option<Vec<Picked>> {
    let mut refs = Vec::new();
    for (i, line) in fd.lines.iter().enumerate().skip(start + 1) {
        if line.kind == LineKind::Hunk {
            return Some(refs);
        }
        if i >= MAX_RENDERED_LINES {
            return None;
        }
        refs.extend(changes::picked(line));
    }
    (!fd.truncated).then_some(refs)
}

/// "@@ … @@" line (a section), `lead_w` px of gutter; with a pick, the
/// button that stages (or unstages) the whole section at once.
fn hunk_row<'a>(
    fd: &'a FileDiff,
    i: usize,
    lead_w: f32,
    pick: Option<&Pick<'_>>,
) -> Element<'a, Message> {
    let style = line_style(LineKind::Hunk);
    let mut content = row![
        Space::new().width(lead_w),
        sign_text(&style),
        code_text(&fd.lines[i].text, style.fg),
    ]
    .align_y(Alignment::Center);
    if let Some(p) = pick {
        let refs = block_refs(fd, i);
        let n = refs.as_ref().map_or(0, Vec::len);
        let (label, hint) = if i18n::is_fr() {
            let lines = if n > 1 {
                "lignes modifiées"
            } else {
                "ligne modifiée"
            };
            if p.staged {
                (
                    "Unstager la section",
                    format!("Unstager maintenant les {n} {lines} de cette section"),
                )
            } else {
                (
                    "Stager la section",
                    format!("Stager maintenant les {n} {lines} de cette section"),
                )
            }
        } else {
            let lines = if n == 1 {
                "changed line"
            } else {
                "changed lines"
            };
            if p.staged {
                (
                    "Unstage hunk",
                    format!("Unstage {n} {lines} in this hunk now"),
                )
            } else {
                ("Stage hunk", format!("Stage {n} {lines} in this hunk now"))
            }
        };
        let hint = if refs.is_none() {
            i18n::tr(
                "Hunk cut off by display limit: stage the whole file",
                "Section coupée par la limite d'affichage\u{a0}: stagez le fichier entier",
            )
            .to_string()
        } else {
            hint
        };
        let refs = refs.filter(|r| !r.is_empty());
        // Compact button: the header keeps the height of a diff line.
        content = content
            .push(tip(
                button(container(text(label).size(11).wrapping(Wrapping::None)).center_y(Fill))
                    .height(SECTION_BUTTON_H)
                    .padding(Padding::from([0.0, 6.0]))
                    .style(theme::button_secondary)
                    .on_press_maybe(refs.map(Message::ApplyLines)),
                hint,
            ))
            .push(Space::new().width(8));
    }
    Stack::new()
        .push(content)
        .push_under(line_background(0.0, lead_w, style.gutter, style.bg))
        .width(Fill)
        .into()
}

/// One row of the side-by-side diff (lines with their index).
#[derive(Debug)]
enum SplitRow<'a> {
    /// "@@ … @@" over both sides.
    Hunk(usize),
    /// Old line on the left, new line on the right (context: the same line).
    Pair(Option<(usize, &'a DiffLine)>, Option<(usize, &'a DiffLine)>),
}

/// Pairs the lines for the side-by-side view: each run of removed lines faces
/// the run of added lines that follows it; the shorter side gets blanks.
fn side_by_side(lines: &[DiffLine]) -> Vec<SplitRow<'_>> {
    type Run<'a> = Vec<(usize, &'a DiffLine)>;
    fn flush<'a>(out: &mut Vec<SplitRow<'a>>, removed: &mut Run<'a>, added: &mut Run<'a>) {
        for i in 0..removed.len().max(added.len()) {
            out.push(SplitRow::Pair(
                removed.get(i).copied(),
                added.get(i).copied(),
            ));
        }
        removed.clear();
        added.clear();
    }
    let mut out = Vec::with_capacity(lines.len());
    let (mut removed, mut added) = (Vec::new(), Vec::new());
    for (i, line) in lines.iter().enumerate() {
        match line.kind {
            LineKind::Removed => {
                // Removed after added: a new block.
                if !added.is_empty() {
                    flush(&mut out, &mut removed, &mut added);
                }
                removed.push((i, line));
            }
            LineKind::Added => added.push((i, line)),
            LineKind::Context => {
                flush(&mut out, &mut removed, &mut added);
                out.push(SplitRow::Pair(Some((i, line)), Some((i, line))));
            }
            LineKind::Hunk => {
                flush(&mut out, &mut removed, &mut added);
                out.push(SplitRow::Hunk(i));
            }
        }
    }
    flush(&mut out, &mut removed, &mut added);
    out
}

/// Width of a line number column for the file's largest line number.
fn line_no_width(fd: &FileDiff) -> f32 {
    let max_no = fd
        .lines
        .iter()
        .flat_map(|l| [l.old_no, l.new_no])
        .flatten()
        .max()
        .unwrap_or(0);
    theme::mono_width(max_no.to_string().len().max(3), DIFF_SIZE) + 8.0
}

/// The loaded diff, or the message to show instead.
fn loaded_diff(app: &App) -> Result<&FileDiff, Element<'_, Message>> {
    diff_state(app.file_diff.as_ref())
}

/// A diff that can be drawn, or the message to show in its place (loading,
/// error, binary, no content change).
fn diff_state(
    diff: Option<&Result<FileDiff, crate::repo::RepoError>>,
) -> Result<&FileDiff, Element<'_, Message>> {
    match diff {
        None => Err(diff_message(
            i18n::tr("Computing diff…", "Calcul du diff…"),
            theme::p().text_muted,
        )),
        Some(Err(e)) => Err(container(text(e.to_string()).color(theme::p().del))
            .padding(16)
            .into()),
        Some(Ok(fd)) if fd.binary => Err(diff_message(
            i18n::tr(
                "Binary file: no text diff.",
                "Fichier binaire : pas de diff texte.",
            ),
            theme::p().text_muted,
        )),
        Some(Ok(fd)) if fd.lines.is_empty() => Err(diff_message(
            i18n::tr("No content changes.", "Aucune modification de contenu."),
            theme::p().text_muted,
        )),
        Some(Ok(fd)) => Ok(fd),
    }
}

/// Unified diff, edge to edge: tinted gutter with both line numbers, sign, code.
fn unified_body<'a>(fd: &'a FileDiff, pick: Option<&Pick<'_>>) -> Element<'a, Message> {
    let no_w = line_no_width(fd);
    let lead = if pick.is_some() { HANDLE_W } else { 0.0 };
    let gutter_w = 2.0 * no_w + 8.0;
    let runs = match pick {
        Some(_) => change_runs(&fd.lines, MAX_RENDERED_LINES),
        None => Vec::new(),
    };
    let hover_run = pick
        .and_then(|p| p.hover)
        .and_then(|h| runs.get(h).cloned().flatten());
    let generation = pick.map_or(0, |p| p.generation);
    let mut col = keyed::Column::new();
    for (i, line) in fd.lines.iter().enumerate().take(MAX_RENDERED_LINES) {
        if line.kind == LineKind::Hunk {
            col = col.push((generation, i), hunk_row(fd, i, lead + gutter_w, pick));
            continue;
        }
        let style = line_style(line.kind);
        let picked = pick.is_some_and(|p| p.picked.contains(&i));
        let run = runs.get(i).cloned().flatten();
        let lit = run.is_some() && run == hover_run;
        let mut content = row![];
        if pick.is_some() {
            content = content.push(block_bar(
                lit,
                run.as_ref().is_some_and(|r| i == r.start),
                run.as_ref().is_some_and(|r| i + 1 == r.end),
            ));
        }
        let numbers = row![
            line_no(line.old_no, no_w, picked),
            line_no(line.new_no, no_w, picked)
        ];
        content = content
            .push(if pick.is_some() && is_change(line) {
                gutter_button(numbers.into(), i, gutter_w, picked)
            } else {
                numbers.padding(Padding::from([0.0, 4.0])).into()
            })
            .push(sign_text(&style))
            .push(code_text(&line.text, style.fg))
            .push(Space::new().width(16));
        // Backgrounds as a layer under the line: it takes the height of the
        // wrapped text, so the gutter stays tinted on every visual line.
        let mut stack = Stack::new()
            .push(content)
            .push_under(line_background(lead, gutter_w, style.gutter, style.bg))
            .width(Fill);
        // The block's button, over its first line while it is hovered.
        if let (Some(p), Some(r)) = (pick, &run)
            && lit
            && i == r.start
            && let Some(b) = block_button(fd, r, p.staged)
        {
            stack = stack.push(b);
        }
        col = col.push(
            (generation, i),
            if run.is_some() {
                hoverable(stack.into(), i)
            } else {
                stack.into()
            },
        );
    }
    col.into()
}

/// One side of a side-by-side row: line number, code, and background (blank
/// side: a darker fill, so that "no line here" reads at a glance).
struct SplitSide<'a> {
    gutter: Element<'a, Message>,
    body: Element<'a, Message>,
    background: Element<'a, Message>,
}

/// A changed line's number is a button when lines can be picked. The gutter
/// and the code are two children of the row (not one nested row): a button
/// stretched to the row's height inside a nested `Fill`-wide row gets a
/// zero height from iced, and its line disappears.
fn split_side<'a>(
    line: Option<(usize, &'a DiffLine)>,
    number: impl Fn(&DiffLine) -> Option<u32>,
    no_w: f32,
    pick: Option<&Pick<'_>>,
) -> SplitSide<'a> {
    let gutter_w = no_w + 8.0;
    match line {
        None => SplitSide {
            gutter: Space::new().width(gutter_w).into(),
            body: Space::new().width(Fill).into(),
            background: line_background(
                0.0,
                gutter_w,
                theme::p().diff_blank_bg,
                Some(theme::p().diff_blank_bg),
            ),
        },
        Some((i, line)) => {
            let style = line_style(line.kind);
            let picked = pick.is_some_and(|p| p.picked.contains(&i));
            let no = line_no(number(line), no_w, picked);
            SplitSide {
                gutter: if pick.is_some() && is_change(line) {
                    gutter_button(no, i, gutter_w, picked)
                } else {
                    container(no)
                        .width(gutter_w)
                        .padding(Padding::from([0.0, 4.0]))
                        .into()
                },
                body: row![
                    sign_text(&style),
                    code_text(&line.text, style.fg),
                    Space::new().width(8)
                ]
                .width(Fill)
                .into(),
                background: line_background(0.0, gutter_w, style.gutter, style.bg),
            }
        }
    }
}

/// Side-by-side diff: old file on the left, new file on the right. With a
/// pick, one block handle on the far left of each row.
fn split_body<'a>(fd: &'a FileDiff, pick: Option<&Pick<'_>>) -> Element<'a, Message> {
    let no_w = line_no_width(fd);
    let lead = if pick.is_some() { HANDLE_W } else { 0.0 };
    let separator = || {
        container(Space::new())
            .width(1)
            .height(Fill)
            .style(theme::divider)
    };
    let rows: Vec<SplitRow<'_>> = side_by_side(&fd.lines)
        .into_iter()
        .take(MAX_RENDERED_LINES)
        .collect();
    // Blocks over the lines drawn (a row can hold a line past
    // MAX_RENDERED_LINES: pairs take two lines).
    let drawn = rows
        .iter()
        .filter_map(|r| match r {
            SplitRow::Hunk(i) => Some(*i),
            SplitRow::Pair(old, new) => [old, new].into_iter().flatten().map(|(i, _)| *i).max(),
        })
        .max()
        .map_or(0, |i| i + 1);
    let runs = match pick {
        Some(_) => change_runs(&fd.lines, drawn),
        None => Vec::new(),
    };
    let run_of = |i: usize| runs.get(i).cloned().flatten();
    // The block of a row: that of its first line (both are in the same one).
    let row_run = |r: Option<&SplitRow<'_>>| match r {
        Some(SplitRow::Pair(old, new)) => old.or(*new).and_then(|(i, _)| run_of(i)),
        _ => None,
    };
    let hover_run = pick
        .and_then(|p| p.hover)
        .and_then(|h| runs.get(h).cloned().flatten());
    let generation = pick.map_or(0, |p| p.generation);
    let mut col = keyed::Column::new();
    for (r, split_row) in rows.iter().enumerate() {
        let element: Element<'_, Message> = match split_row {
            SplitRow::Hunk(i) => hunk_row(fd, *i, lead + no_w + 8.0, pick),
            SplitRow::Pair(old, new) => {
                let run = row_run(Some(split_row));
                let lit = run.is_some() && run == hover_run;
                // First / last row of its block.
                let first = r == 0 || row_run(rows.get(r - 1)) != run;
                let last = row_run(rows.get(r + 1)) != run;
                let left = split_side(*old, |l| l.old_no, no_w, pick);
                let right = split_side(*new, |l| l.new_no, no_w, pick);
                let mut line = row![];
                let mut under = row![];
                if pick.is_some() {
                    line = line.push(block_bar(lit, first, last));
                    under = under.push(
                        container(Space::new())
                            .width(HANDLE_W)
                            .height(Fill)
                            .style(theme::filled(theme::p().panel_bg)),
                    );
                }
                // Both codes fill the same share: the sides stay equal, as
                // their backgrounds below.
                let line = line
                    .push(left.gutter)
                    .push(left.body)
                    .push(Space::new().width(1))
                    .push(right.gutter)
                    .push(right.body);
                let under = under
                    .push(left.background)
                    .push(separator())
                    .push(right.background);
                let mut stack = Stack::new().push(line).push_under(under).width(Fill);
                // The block's button, over its first row while it is hovered.
                if let (Some(p), Some(run)) = (pick, &run)
                    && lit
                    && first
                    && let Some(b) = block_button(fd, run, p.staged)
                {
                    stack = stack.push(b);
                }
                match old.or(*new) {
                    Some((key, _)) if run.is_some() => hoverable(stack.into(), key),
                    _ => stack.into(),
                }
            }
        };
        col = col.push((generation, r), element);
    }
    col.into()
}

/// A text diff, unified or side by side, then a note when it was cut.
pub(super) fn file_diff_body<'a>(
    fd: &'a FileDiff,
    split: bool,
    pick: Option<&Pick<'_>>,
) -> Element<'a, Message> {
    let body = if split {
        split_body(fd, pick)
    } else {
        unified_body(fd, pick)
    };
    if fd.truncated || fd.lines.len() > MAX_RENDERED_LINES {
        column![
            body,
            diff_message(
                i18n::tr("… diff truncated", "… diff tronqué"),
                theme::p().text_muted
            )
        ]
        .into()
    } else {
        body
    }
}

/// The rows of a diff as `file_diff_body` draws them, for the minimap.
fn minimap_marks(fd: &FileDiff, split: bool, picked: Option<&BTreeSet<usize>>) -> Vec<[Mark; 2]> {
    let mark = |line: Option<(usize, &DiffLine)>| match line {
        Some((i, l)) if is_change(l) && picked.is_some_and(|p| p.contains(&i)) => Mark::Picked,
        Some((_, l)) => match l.kind {
            LineKind::Added => Mark::Added,
            LineKind::Removed => Mark::Removed,
            LineKind::Hunk => Mark::Section,
            LineKind::Context => Mark::None,
        },
        None => Mark::None,
    };
    if split {
        side_by_side(&fd.lines)
            .into_iter()
            .take(MAX_RENDERED_LINES)
            .map(|r| match r {
                SplitRow::Hunk(_) => [Mark::Section; 2],
                SplitRow::Pair(old, new) => [mark(old), mark(new)],
            })
            .collect()
    } else {
        fd.lines
            .iter()
            .enumerate()
            .take(MAX_RENDERED_LINES)
            .map(|(i, l)| [mark(Some((i, l))); 2])
            .collect()
    }
}

/// A diff's scroll and, right of it, its minimap once the diff is taller
/// than the pane. The scroll stays the first child either way: its position
/// survives the minimap coming and going.
pub(super) fn with_minimap<'a>(
    scroll: Element<'a, Message>,
    diff: Option<(&FileDiff, bool, Option<&BTreeSet<usize>>)>,
    view: Option<ScrollView>,
    pane: DiffScroll,
) -> Element<'a, Message> {
    let mut layout = row![scroll];
    if let (Some((fd, split, picked)), Some(view)) = (diff, view)
        && view.scrolls()
    {
        layout = layout
            .push(
                container(Space::new())
                    .width(1)
                    .height(Fill)
                    .style(theme::divider),
            )
            .push(
                canvas(Minimap {
                    rows: minimap_marks(fd, split, picked),
                    split,
                    view,
                    pane,
                })
                .width(MINIMAP_W)
                .height(Fill),
            );
    }
    layout.width(Fill).height(Fill).into()
}

/// Diff of the selected file: unified, or side by side in the full window
/// when chosen.
fn diff_body<'a>(app: &'a App, place: DiffIn) -> Element<'a, Message> {
    match loaded_diff(app) {
        Ok(fd) => file_diff_body(
            fd,
            place == DiffIn::Full && app.diff_layout == DiffLayout::Split,
            None,
        ),
        Err(message) => message,
    }
}

/// "Unifié | Côte à côte" switch (full-window diff, Modifications screen):
/// about 166 px wide.
pub(super) fn layout_switch(app: &App) -> Element<'_, Message> {
    let choice = |label: &'static str, layout: DiffLayout| {
        button(container(text(label).size(12)).center_y(Fill))
            .height(theme::CONTROL_M)
            .padding(Padding::from([0.0, 10.0]))
            .style(theme::button_toggle(app.diff_layout == layout))
            .on_press(Message::SetDiffLayout(layout))
    };
    row![
        tip(
            choice(i18n::tr("Unified", "Unifié"), DiffLayout::Unified),
            i18n::tr("Lines stacked vertically", "Lignes l'une sous l'autre"),
        ),
        tip(
            choice(i18n::tr("Side by side", "Côte à côte"), DiffLayout::Split),
            i18n::tr(
                "Old file on the left, new file on the right",
                "Ancien fichier à gauche, nouveau à droite",
            ),
        ),
    ]
    .spacing(4)
    .into()
}

/// Diff of the selected file, `width` px wide: fixed header, then the diff
/// in its own scroll.
pub fn diff_pane<'a>(app: &'a App, place: DiffIn, width: f32) -> Element<'a, Message> {
    let body: Element<'a, Message> = if app.selected_file.is_some() {
        diff_body(app, place)
    } else {
        diff_message(
            i18n::tr("Select a file.", "Sélectionnez un fichier."),
            theme::p().text_muted,
        )
    };
    let split = place == DiffIn::Full && app.diff_layout == DiffLayout::Split;
    let diff = match &app.file_diff {
        Some(Ok(fd)) if app.selected_file.is_some() && !fd.binary => Some((fd, split, None)),
        _ => None,
    };
    column![
        diff_header(app, place, width),
        container(Space::new())
            .width(Fill)
            .height(1)
            .style(theme::divider),
        with_minimap(
            scrollable(body)
                .id(DIFF_ID)
                .on_scroll(|v| Message::DiffScrolled(DiffScroll::Commit, ScrollView::of(&v)))
                .direction(theme::vertical_scrollbar())
                .style(theme::scroll_style)
                .width(Fill)
                .height(Fill)
                .into(),
            diff,
            app.diff_view,
            DiffScroll::Commit,
        ),
    ]
    .width(Fill)
    .height(Fill)
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(kind: LineKind, old_no: Option<u32>, new_no: Option<u32>) -> DiffLine {
        DiffLine {
            kind,
            old_no,
            new_no,
            text: String::new(),
        }
    }

    /// (old line number, new line number) of each pair; hunks as (0, 0).
    fn numbers(rows: &[SplitRow<'_>]) -> Vec<(Option<u32>, Option<u32>)> {
        rows.iter()
            .map(|r| match r {
                SplitRow::Hunk(_) => (Some(0), Some(0)),
                SplitRow::Pair(o, n) => {
                    (o.and_then(|(_, l)| l.old_no), n.and_then(|(_, l)| l.new_no))
                }
            })
            .collect()
    }

    #[test]
    fn change_runs_group_consecutive_changes() {
        use LineKind::*;
        let lines = vec![
            line(Hunk, None, None),
            line(Context, Some(1), Some(1)),
            line(Removed, Some(2), None),
            line(Removed, Some(3), None),
            line(Added, None, Some(2)),
            line(Context, Some(4), Some(3)),
            line(Added, None, Some(4)),
            line(Hunk, None, None),
            line(Removed, Some(9), None),
        ];
        assert_eq!(
            change_runs(&lines, usize::MAX),
            vec![
                None,
                None,
                Some(2..5),
                Some(2..5),
                Some(2..5),
                None,
                Some(6..7),
                None,
                Some(8..9),
            ]
        );
        // A block cut by the limit only covers the lines drawn.
        assert_eq!(
            change_runs(&lines, 4),
            vec![None, None, Some(2..4), Some(2..4)]
        );
        assert!(change_runs(&[], 10).is_empty());
    }

    #[test]
    fn side_by_side_pairs_removed_with_added() {
        use LineKind::*;
        let lines = vec![
            line(Hunk, None, None),
            line(Context, Some(1), Some(1)),
            // Two removed lines replaced by three added ones.
            line(Removed, Some(2), None),
            line(Removed, Some(3), None),
            line(Added, None, Some(2)),
            line(Added, None, Some(3)),
            line(Added, None, Some(4)),
            line(Context, Some(4), Some(5)),
            // Added then removed: two separate blocks.
            line(Added, None, Some(6)),
            line(Removed, Some(5), None),
        ];
        assert_eq!(
            numbers(&side_by_side(&lines)),
            vec![
                (Some(0), Some(0)),
                (Some(1), Some(1)),
                (Some(2), Some(2)),
                (Some(3), Some(3)),
                (None, Some(4)),
                (Some(4), Some(5)),
                (None, Some(6)),
                (Some(5), None),
            ]
        );
    }

    #[test]
    fn side_by_side_empty() {
        assert!(side_by_side(&[]).is_empty());
    }
}
