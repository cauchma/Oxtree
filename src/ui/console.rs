//! Git console panel: header, output, completion list and prompt. Docked
//! above the status bar, or filling the window (`Console::full`).

use std::ops::Range;
use std::sync::Arc;

use iced::advanced::text::highlighter::Format;
use iced::widget::text::Highlighter;
use iced::widget::text::{Span, Wrapping};
use iced::widget::{
    Space, button, column, container, mouse_area, rich_text, row, scrollable, span, stack, text,
    text_editor, text_input,
};
use iced::{Alignment, Color, Element, Fill, Length, Padding};

use super::icons::{Icon, icon};
use super::{flat_icon_button, hline, panel_divider, tip, tip_above};
use crate::app::{App, CONSOLE_ID, CONSOLE_OUT_ID, Loaded, Message, RunMsg};
use crate::cancel::Running;
use crate::changes::ChangeKind;
use crate::console::{self, Kind, LineKind};
use crate::i18n;
use crate::repo::HeadState;
use crate::sizes::Divider;
use crate::theme;

/// Output and prompt text size (px).
const SIZE: f32 = 13.0;
/// Items of the completion list shown at once, at most (fewer when the
/// docked panel is short: the list never goes past its top).
const POPUP_ROWS: usize = 8;
/// Height of one line of the output and of the prompt.
const LINE_H: f32 = 20.0;
const POPUP_ROW_H: f32 = 24.0;
const POPUP_W: f32 = 560.0;
/// Side padding of the header, the output and the prompt (as the other
/// 36 px headers).
const PAD: f32 = 16.0;
/// Kind badge of a completion item.
const BADGE_W: f32 = 44.0;

/// The panel, with its resize handle when docked.
pub fn panel<'a>(app: &'a App, loaded: &'a Loaded) -> Element<'a, Message> {
    let c = &app.console;
    let body = column![
        header(app),
        hline(),
        output_area(app, loaded),
        prompt(app, loaded)
    ];
    let body = container(body)
        .width(Fill)
        .height(Fill)
        .style(theme::filled(theme::p().diff_blank_bg));
    // A click anywhere in the panel (not on a button) puts the cursor in
    // the prompt.
    let body = mouse_area(body)
        .on_press(Message::ConsoleFocus)
        .on_release(Message::ConsoleRelease);
    if c.full {
        return body.into();
    }
    column![
        panel_divider(app, Divider::Console),
        container(body).height(super::current_size(app, Divider::Console)),
    ]
    .into()
}

fn header<'a>(app: &'a App) -> Element<'a, Message> {
    let c = &app.console;
    // Plain caption, not an outlined pill: those are refs in this app.
    let only = text(i18n::tr(
        "GIT ONLY · NOT A SYSTEM SHELL",
        "GIT UNIQUEMENT · PAS UN SHELL SYSTÈME",
    ))
    .size(11)
    .font(theme::SANS_SEMIBOLD)
    .color(theme::p().text_muted)
    .wrapping(Wrapping::None);
    let square = |content: Element<'a, Message>, msg: Message, active: bool| {
        button(container(content).center(Fill))
            .width(theme::CONTROL_S)
            .height(theme::CONTROL_S)
            .padding(0)
            .style(theme::button_item(active))
            .on_press(msg)
    };
    let full = tip(
        square(
            icon(if c.full { Icon::Collapse } else { Icon::Expand }, 14.0).into(),
            Message::ConsoleFull,
            c.full,
        ),
        if c.full {
            i18n::tr("Dock at the bottom (Esc)", "Ancrer en bas (Échap)")
        } else {
            i18n::tr("Full screen", "Plein écran")
        },
    );
    let clear = tip(
        flat_icon_button("⌫", theme::CONTROL_S, Some(Message::ConsoleClear)),
        i18n::tr("Clear the output (Ctrl+L)", "Effacer la sortie (Ctrl+L)"),
    );
    let close = tip(
        flat_icon_button("✕", theme::CONTROL_S, Some(Message::ToggleConsole)),
        i18n::tr("Close (Ctrl+`)", "Fermer (Ctrl+²)"),
    );
    let bar = row![
        icon(Icon::Terminal(theme::p().primary), 14.0),
        text(i18n::tr("Git console", "Console Git"))
            .size(13)
            .font(theme::SANS_SEMIBOLD)
            .wrapping(Wrapping::None),
        only,
        Space::new().width(Fill),
        clear,
        full,
        close,
    ]
    .spacing(12)
    .align_y(Alignment::Center);
    container(bar)
        .padding(Padding::from([0.0, PAD]))
        .height(theme::BAR_H)
        .center_y(theme::BAR_H)
        .width(Fill)
        .style(theme::panel)
        .into()
}

/// Output, and the completion list floating over its bottom.
fn output_area<'a>(app: &'a App, loaded: &'a Loaded) -> Element<'a, Message> {
    let c = &app.console;
    // A read-only editor: the output can be selected and copied (Ctrl+C).
    let settings = OutColors {
        version: c.view_version,
        theme: theme::current_theme(),
        kinds: c.view_kinds.clone(),
    };
    let lines = text_editor(&c.view)
        .on_action(Message::ConsoleOut)
        .highlight_with::<OutHighlighter>(settings, |color, _| Format {
            color: Some(*color),
            font: None,
        })
        .font(theme::MONO)
        .size(SIZE)
        .line_height(theme::lh(LINE_H))
        // No bottom padding: the prompt's own top padding is the gap.
        .padding(Padding::from([8.0, PAD]).bottom(0.0))
        .height(Length::Shrink)
        .style(theme::console_output);
    // In a column: the scrollable hands its content a minimum height (the
    // whole view), which a lone editor would take and then add its padding
    // to, always overflowing (scrollbar, first lines scrolled away).
    let out = scrollable(column![lines])
        .id(CONSOLE_OUT_ID)
        .direction(theme::vertical_scrollbar())
        .style(theme::scroll_style)
        .width(Fill)
        .height(Fill);
    match popup(app, loaded) {
        Some(p) => stack![out, p].into(),
        None => out.into(),
    }
}

fn popup<'a>(app: &'a App, loaded: &'a Loaded) -> Option<Element<'a, Message>> {
    let c = &app.console;
    if c.run_shown().is_some() {
        return None;
    }
    let p = c.popup.as_ref().filter(|p| p.items.len() > 1)?;
    let rows = popup_rows(app).min(p.items.len());
    let first = (p.sel + 1)
        .saturating_sub(rows)
        .min(p.items.len().saturating_sub(rows));
    let mut list = column![].spacing(0).padding(4);
    for (i, item) in p.items.iter().enumerate().skip(first).take(rows) {
        let matched = p.typed.len().min(item.value.len());
        let matched = if item.value.starts_with(&p.typed) {
            matched
        } else {
            0
        };
        let badge = container(
            text(item.kind.label())
                .size(10)
                .font(theme::MONO_BOLD)
                .wrapping(Wrapping::None),
        )
        .width(BADGE_W)
        .center_x(BADGE_W)
        .padding(Padding::from([1.0, 4.0]))
        .style(theme::label(kind_color(item.kind), false));
        // One text, two spans: the typed part and the rest share a baseline.
        let spans: Vec<Span<'a, (), iced::Font>> = vec![
            span(&item.value[..matched])
                .font(theme::MONO_BOLD)
                .color(theme::p().primary),
            span(&item.value[matched..]).color(theme::p().text),
        ];
        let label = rich_text(spans)
            .size(SIZE)
            .font(theme::MONO)
            .line_height(theme::lh(16.0))
            .wrapping(Wrapping::None);
        let line = row![
            badge,
            container(label).width(Fill).clip(true),
            text(item.desc.as_str())
                .size(12)
                .line_height(theme::lh(16.0))
                .color(theme::p().text_muted)
                .wrapping(Wrapping::None),
        ]
        .spacing(10)
        // The whole height of the row: centred in it, not at its top.
        .height(Fill)
        .align_y(Alignment::Center);
        list = list.push(
            button(line)
                .width(Fill)
                .height(POPUP_ROW_H)
                .padding(Padding::from([0.0, 8.0]))
                .style(theme::button_item(p.sel == i))
                .on_press(Message::ConsolePick(i)),
        );
    }
    let count = format!("{} / {}", p.sel + 1, p.items.len());
    let footer = row![
        text(i18n::tr(
            "Tab accept · ↑↓ or ⇧Tab choose · Esc close",
            "Tab accepter · ↑↓ ou ⇧Tab choisir · Échap fermer",
        ))
        .size(11)
        .color(theme::p().text_muted)
        .wrapping(Wrapping::None),
        Space::new().width(Fill),
        text(count)
            .size(11)
            .font(theme::MONO)
            .color(theme::p().text_muted),
    ];
    let mut boxed_col = column![list];
    if rows >= 4 {
        boxed_col = boxed_col
            .push(hline())
            .push(container(footer).padding(Padding::from([5.0, 10.0])));
    }
    let boxed = container(boxed_col).width(POPUP_W).style(theme::menu_box);
    // Under the word being completed.
    let chars = prompt_label(loaded).chars().count() + 3 + c.input[..p.start].chars().count();
    // From the list's edge to the value: border, padding, row padding,
    // badge and gap.
    let to_value = 1.0 + 4.0 + 8.0 + BADGE_W + 10.0;
    let left = (PAD + theme::mono_width(chars, SIZE) - to_value)
        .min(app.window.width - POPUP_W - 8.0)
        .max(PAD);
    Some(
        container(boxed)
            .width(Fill)
            .height(Fill)
            .align_bottom(Fill)
            .padding(Padding::ZERO.left(left).bottom(4.0))
            .into(),
    )
}

/// In place of the prompt while a command lasts (another would be refused):
/// "Cancel" where the user has just typed. As high as the prompt.
fn running_line<'a>(run: &Running) -> Element<'a, Message> {
    let state = if run.stuck() {
        i18n::tr("git does not stop", "git ne s'arrête pas")
    } else if run.stopping() {
        i18n::tr("cancelling…", "annulation…")
    } else {
        i18n::tr("running", "en cours")
    };
    let line = row![
        super::cancel_button(run, RunMsg::CancelConsole),
        super::spinner::spinner(12.0, theme::p().tag),
        text(format!("{state} · {}", run.clock()))
            .size(12)
            .font(theme::MONO)
            .color(theme::p().tag)
            .wrapping(Wrapping::None),
    ]
    .spacing(12)
    .align_y(Alignment::Center);
    container(line)
        .padding(Padding::from([6.0, PAD]).bottom(8.0))
        .width(Fill)
        .into()
}

fn prompt<'a>(app: &'a App, loaded: &'a Loaded) -> Element<'a, Message> {
    let c = &app.console;
    if let Some(run) = c.run_shown() {
        return running_line(run);
    }
    let input = text_input(
        i18n::tr("git status, git switch ⇥", "git status, git switch ⇥"),
        &c.input,
    )
    .id(CONSOLE_ID)
    .on_input(Message::ConsoleInput)
    .on_submit(Message::ConsoleSubmit)
    .size(SIZE)
    .font(theme::MONO)
    .line_height(theme::lh(LINE_H))
    .padding(0)
    .style(theme::console_input);
    // Always a stack, its top layer empty without a suggestion: the field
    // keeps its state (focus, cursor) when the grey text comes and goes.
    let ghost: Element<'a, Message> = match c.ghost() {
        Some(rest) => ghost_layer(&c.input, rest),
        None => Space::new().into(),
    };
    let mut line = row![
        mono(prompt_label(loaded), theme::p().add),
        mono(" › ".into(), theme::p().primary),
        stack![input, ghost],
    ]
    .align_y(Alignment::Center);
    if console::not_git(&c.input) {
        line = line.push(tip_above(
            container(
                text(i18n::tr("Only git commands run here", "Seules les commandes git sont lancées ici"))
                    .size(11)
                    .wrapping(Wrapping::None),
            )
            .padding(Padding::from([2.0, 8.0]))
            .style(|_: &iced::Theme| container::Style {
                background: Some(theme::p().del_gutter.into()),
                text_color: Some(theme::p().error_text),
                border: iced::Border {
                    radius: theme::RADIUS.into(),
                    ..iced::Border::default()
                },
                ..container::Style::default()
            }),
            i18n::tr(
                "This console is not a system shell. Use your terminal for other commands.",
                "Cette console n'est pas un shell système. Utilisez votre terminal pour les autres commandes.",
            ),
        ));
    }
    container(line.spacing(0))
        .padding(Padding::from([8.0, PAD]).bottom(10.0))
        .width(Fill)
        .into()
}

/// Colours of the output, line by line from their kind. The settings
/// compare by version and theme: a rebuilt output or a new theme recolours.
#[derive(Clone)]
struct OutColors {
    version: u64,
    theme: theme::ThemeName,
    kinds: Arc<Vec<LineKind>>,
}

impl PartialEq for OutColors {
    fn eq(&self, other: &Self) -> bool {
        self.version == other.version && self.theme == other.theme
    }
}

/// Colours each line of the output from its kind; the prompt lines in
/// three parts (`repo (branch)`, `›`, the command).
struct OutHighlighter {
    kinds: Arc<Vec<LineKind>>,
    /// Next line to colour.
    line: usize,
}

impl Highlighter for OutHighlighter {
    type Settings = OutColors;
    type Highlight = Color;
    type Iterator<'a> = std::vec::IntoIter<(Range<usize>, Color)>;

    fn new(settings: &Self::Settings) -> Self {
        OutHighlighter {
            kinds: settings.kinds.clone(),
            line: 0,
        }
    }

    fn update(&mut self, settings: &Self::Settings) {
        self.kinds = settings.kinds.clone();
        self.line = 0;
    }

    fn change_line(&mut self, line: usize) {
        self.line = self.line.min(line);
    }

    fn highlight_line(&mut self, line: &str) -> Self::Iterator<'_> {
        let kind = self.kinds.get(self.line).copied().unwrap_or(LineKind::Out);
        self.line += 1;
        let p = theme::p();
        let spans = match kind {
            LineKind::Prompt => match line.find("› ") {
                Some(i) => {
                    let sign = i + "›".len();
                    vec![
                        (0..i, p.text_muted),
                        (i..sign, p.primary),
                        (sign..line.len(), p.text),
                    ]
                }
                None => vec![(0..line.len(), p.text)],
            },
            LineKind::Err => vec![(0..line.len(), p.error_text)],
            LineKind::Warn => vec![(0..line.len(), p.tag)],
            LineKind::Hint => vec![(0..line.len(), p.text_muted)],
            LineKind::Out => vec![(0..line.len(), p.text_2)],
        };
        spans.into_iter()
    }

    fn current_line(&self) -> usize {
        self.line
    }
}

/// Laid over the prompt: the typed text, invisible, then in grey what Tab
/// adds, and a "Tab" key on the right (as the commit subject does). Same
/// font, size and line height as the field. Text only: clicks go through.
fn ghost_layer<'a>(typed: &'a str, rest: &'a str) -> Element<'a, Message> {
    let spans: Vec<Span<'a, (), iced::Font>> = vec![
        span(typed).color(Color::TRANSPARENT),
        span(rest).color(theme::p().dim_text),
    ];
    let key = container(
        text("Tab")
            .size(11)
            .color(theme::p().text_2)
            .wrapping(Wrapping::None),
    )
    .padding(Padding::from([0.0, 5.0]))
    .style(theme::tooltip_box);
    row![
        rich_text(spans)
            .size(SIZE)
            .font(theme::MONO)
            .line_height(theme::lh(LINE_H))
            .wrapping(Wrapping::None),
        Space::new().width(Fill),
        key,
    ]
    .width(Fill)
    .align_y(Alignment::Center)
    .into()
}

/// Rows of the completion list that fit above the prompt.
fn popup_rows(app: &App) -> usize {
    let panel = if app.console.full {
        app.window.height - theme::TOP_BAR_H - theme::STATUS_H
    } else {
        super::current_size(app, Divider::Console)
    };
    // Header and its rule, the prompt (8 + 20 + 10), the list's padding,
    // rule and footer, a margin.
    let room = panel - (theme::BAR_H + 1.0) - 38.0 - 8.0 - 26.0 - 8.0;
    ((room / POPUP_ROW_H).floor() as usize).clamp(2, POPUP_ROWS)
}

/// `repo (branch)`, before the prompt sign.
pub fn prompt_label(loaded: &Loaded) -> String {
    let branch = match &loaded.data.head {
        HeadState::Branch { name, .. } | HeadState::Unborn { name } => name.clone(),
        HeadState::Detached { .. } => "HEAD".to_string(),
    };
    format!("{} ({branch})", loaded.repo_name)
}

fn mono<'a>(s: String, color: Color) -> Element<'a, Message> {
    text(s)
        .size(SIZE)
        .font(theme::MONO)
        .color(color)
        .line_height(theme::lh(LINE_H))
        .into()
}

fn kind_color(kind: Kind) -> Color {
    let p = theme::p();
    match kind {
        Kind::Branch => p.link,
        Kind::RemoteBranch | Kind::Remote => p.primary,
        Kind::Tag => p.tag,
        Kind::File(Some(ChangeKind::Untracked | ChangeKind::Added)) => p.add,
        Kind::File(Some(ChangeKind::Deleted | ChangeKind::Conflicted)) => p.del,
        Kind::File(Some(_)) => p.primary,
        Kind::Flag | Kind::Console => p.text_muted,
        Kind::Command | Kind::File(None) | Kind::Dir | Kind::Rev => p.text_2,
    }
}

/// Status bar toggle: a small `>_ git` button, built as the language and
/// theme buttons of that bar (same height, style and centring).
pub fn status_toggle(app: &App) -> Element<'_, Message> {
    let open = app.console.open;
    let color = if open {
        theme::p().text
    } else {
        theme::p().text_muted
    };
    let chip = button(
        row![
            icon(Icon::Terminal(color), 12.0),
            text("git")
                .size(12)
                .font(theme::MONO_BOLD)
                .color(color)
                .wrapping(Wrapping::None),
        ]
        .spacing(4)
        .height(Fill)
        .align_y(Alignment::Center),
    )
    .height(22)
    .padding(Padding::from([0.0, 8.0]))
    .style(theme::dropdown(open))
    .on_press(Message::ToggleConsole);
    tip_above(
        chip,
        if open {
            i18n::tr(
                "Hide the git console (Ctrl+`)",
                "Masquer la console Git (Ctrl+²)",
            )
        } else {
            i18n::tr("Git console (Ctrl+`)", "Console Git (Ctrl+²)")
        },
    )
}

/// Height the docked console takes (0 when closed or full window).
pub fn docked_height(app: &App) -> f32 {
    if app.console.open && !app.console.full {
        super::current_size(app, Divider::Console) + theme::DIVIDER_HIT
    } else {
        0.0
    }
}

/// Height of the screen above the console: all of it, or nothing when the
/// console fills the window (the screen stays in the tree: its scroll
/// positions are kept).
pub fn screen_height(app: &App) -> Length {
    if app.console.open && app.console.full {
        Length::Fixed(0.0)
    } else {
        Fill
    }
}
