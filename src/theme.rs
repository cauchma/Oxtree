//! Colours (one palette per theme), fonts, sizes and widget styles.
//!
//! One scale for the whole app (see docs/DECISIONS.md, "Système visuel"):
//! spacing 4 · 8 · 12 · 16 · 20 · 24, controls 36 / 28 / 24 px, text 11 · 12 ·
//! 13 (default) · 14 · 18, radii 3 (controls) · 4 (labels) · 6 (blocks).

use iced::font::Weight;
use iced::widget::text::LineHeight;
use iced::widget::{button, checkbox, container, pick_list, scrollable, text_editor, text_input};
use std::sync::atomic::{AtomicU8, Ordering};

use iced::{Background, Border, Color, Font, Shadow, Theme, Vector};

use crate::i18n;

pub const fn rgb(hex: u32) -> Color {
    Color {
        r: ((hex >> 16) & 0xFF) as f32 / 255.0,
        g: ((hex >> 8) & 0xFF) as f32 / 255.0,
        b: (hex & 0xFF) as f32 / 255.0,
        a: 1.0,
    }
}

pub fn alpha(c: Color, a: f32) -> Color {
    Color { a: c.a * a, ..c }
}

/// Mix of two colours: `t` = 0 gives `a`, 1 gives `b`.
pub fn mix(a: Color, b: Color, t: f32) -> Color {
    Color {
        r: a.r + (b.r - a.r) * t,
        g: a.g + (b.g - a.g) * t,
        b: a.b + (b.b - a.b) * t,
        a: a.a + (b.a - a.a) * t,
    }
}

/// Colours of a theme (issue #3). Read through `p()`, which gives the
/// palette of the theme chosen by the user.
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub app_bg: Color,
    pub panel_bg: Color,
    pub block_header_bg: Color,
    pub border: Color,
    pub control_border: Color,
    pub control_border_hover: Color,
    pub button_bg: Color,
    pub button_hover_bg: Color,
    pub button_pressed_bg: Color,
    pub hover_bg: Color,
    pub text: Color,
    pub text_2: Color,
    pub text_muted: Color,
    /// Text of rows dimmed by a search or a highlighted branch.
    pub dim_text: Color,
    pub selected_bg: Color,
    pub selected_hover_bg: Color,
    pub selected_border: Color,
    pub scroller: Color,
    pub scroller_hover: Color,
    pub lanes: [Color; 5],
    pub tag: Color,
    pub add: Color,
    /// Added line background and its gutter.
    pub add_bg: Color,
    pub add_gutter: Color,
    pub del: Color,
    pub del_bg: Color,
    pub del_gutter: Color,
    /// Error message text, on `del_gutter`.
    pub error_text: Color,
    /// Side-by-side diff: the side without a line.
    pub diff_blank_bg: Color,
    pub match_bg: Color,
    pub match_text: Color,
    pub primary: Color,
    /// Text on `primary` and on the filled labels (lane colours).
    pub primary_text: Color,
    pub link: Color,
    pub link_hover: Color,
    pub link_pressed: Color,
    pub avatar_bg: Color,
    pub avatar_text: Color,
    /// Shadow of the detail panel.
    pub shadow: Color,
}

/// The themes offered (issue #3), in the order of the menu. `Classic` is
/// the original dark theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemeName {
    #[default]
    Classic,
    Light,
    Minimal,
    HighContrast,
    HcMonokai,
    HcOneDark,
    HcAyu,
    Sand,
    Lavender,
    Slate,
    Nord,
    Forest,
    Gruvbox,
    Monokai,
    Creative,
    France,
    Belgium,
    Matcha,
    Sakura,
}

impl ThemeName {
    pub const ALL: [ThemeName; 19] = [
        ThemeName::Classic,
        ThemeName::Light,
        ThemeName::Minimal,
        ThemeName::HighContrast,
        ThemeName::HcMonokai,
        ThemeName::HcOneDark,
        ThemeName::HcAyu,
        ThemeName::Sand,
        ThemeName::Lavender,
        ThemeName::Slate,
        ThemeName::Nord,
        ThemeName::Forest,
        ThemeName::Gruvbox,
        ThemeName::Monokai,
        ThemeName::Creative,
        ThemeName::France,
        ThemeName::Belgium,
        ThemeName::Matcha,
        ThemeName::Sakura,
    ];

    /// The menu: groups with (English, French) titles, a separator between groups.
    /// Its order is independent of `ALL`: a theme can change family without
    /// changing its place in `ALL` (Matcha and Sakura, appended last, sit in
    /// « Doux »). In « Doux », light themes first, then dark ones;
    /// « Classiques » starts with the default theme.
    pub const GROUPS: [(&'static str, &'static str, &'static [ThemeName]); 4] = [
        (
            "Classics",
            "Classiques",
            &[ThemeName::Classic, ThemeName::Light, ThemeName::Minimal],
        ),
        (
            "High contrast",
            "Haut contraste",
            &[
                ThemeName::HighContrast,
                ThemeName::HcMonokai,
                ThemeName::HcOneDark,
                ThemeName::HcAyu,
            ],
        ),
        (
            "Soft",
            "Doux",
            &[
                ThemeName::Sand,
                ThemeName::Lavender,
                ThemeName::Matcha,
                ThemeName::Sakura,
                ThemeName::Slate,
                ThemeName::Nord,
            ],
        ),
        (
            "Originals",
            "Originaux",
            &[
                ThemeName::Forest,
                ThemeName::Gruvbox,
                ThemeName::Monokai,
                ThemeName::Creative,
                ThemeName::France,
                ThemeName::Belgium,
            ],
        ),
    ];

    /// Name in the settings file.
    pub fn key(self) -> &'static str {
        match self {
            ThemeName::Classic => "classic",
            ThemeName::Light => "light",
            ThemeName::Minimal => "minimal",
            ThemeName::HighContrast => "high-contrast",
            ThemeName::HcMonokai => "high-contrast-monokai",
            ThemeName::HcOneDark => "high-contrast-one-dark",
            ThemeName::HcAyu => "high-contrast-ayu",
            ThemeName::Sand => "sand",
            ThemeName::Lavender => "lavender",
            ThemeName::Slate => "slate",
            ThemeName::Nord => "nord",
            ThemeName::Forest => "forest",
            ThemeName::Gruvbox => "gruvbox",
            ThemeName::Monokai => "monokai",
            ThemeName::Creative => "creative",
            ThemeName::France => "france",
            ThemeName::Belgium => "belgium",
            ThemeName::Matcha => "matcha",
            ThemeName::Sakura => "sakura",
        }
    }

    /// Index in `ALL` (what `CURRENT` stores).
    fn index(self) -> u8 {
        match self {
            ThemeName::Classic => 0,
            ThemeName::Light => 1,
            ThemeName::Minimal => 2,
            ThemeName::HighContrast => 3,
            ThemeName::HcMonokai => 4,
            ThemeName::HcOneDark => 5,
            ThemeName::HcAyu => 6,
            ThemeName::Sand => 7,
            ThemeName::Lavender => 8,
            ThemeName::Slate => 9,
            ThemeName::Nord => 10,
            ThemeName::Forest => 11,
            ThemeName::Gruvbox => 12,
            ThemeName::Monokai => 13,
            ThemeName::Creative => 14,
            ThemeName::France => 15,
            ThemeName::Belgium => 16,
            ThemeName::Matcha => 17,
            ThemeName::Sakura => 18,
        }
    }

    pub fn from_key(key: &str) -> Option<ThemeName> {
        ThemeName::ALL.into_iter().find(|t| t.key() == key)
    }

    /// The themes family by family (`GROUPS`): the order of the status
    /// bar menu and of Settings, that ↑/↓ follow.
    pub fn menu_order() -> Vec<ThemeName> {
        Self::GROUPS
            .iter()
            .flat_map(|(_, _, g)| g.iter().copied())
            .collect()
    }

    /// The theme `delta` places from `self` in `order`, stopping at the ends.
    pub fn step(self, order: &[ThemeName], delta: isize) -> ThemeName {
        let Some(pos) = order.iter().position(|t| *t == self) else {
            return order.first().copied().unwrap_or(self);
        };
        let last = order.len().saturating_sub(1) as isize;
        let next = (pos as isize + delta).clamp(0, last) as usize;
        order.get(next).copied().unwrap_or(self)
    }

    /// Colours of this theme (the menu shows a preview of each).
    pub fn palette(self) -> &'static Palette {
        match self {
            ThemeName::Classic => &CLASSIC,
            ThemeName::Light => &LIGHT,
            ThemeName::Minimal => &MINIMAL,
            ThemeName::HighContrast => &HIGH_CONTRAST,
            ThemeName::HcMonokai => &HC_MONOKAI,
            ThemeName::HcOneDark => &HC_ONE_DARK,
            ThemeName::HcAyu => &HC_AYU,
            ThemeName::Sand => &SAND,
            ThemeName::Lavender => &LAVENDER,
            ThemeName::Slate => &SLATE,
            ThemeName::Nord => &NORD,
            ThemeName::Forest => &FOREST,
            ThemeName::Gruvbox => &GRUVBOX,
            ThemeName::Monokai => &MONOKAI,
            ThemeName::Creative => &CREATIVE,
            ThemeName::France => &FRANCE,
            ThemeName::Belgium => &BELGIUM,
            ThemeName::Matcha => &MATCHA,
            ThemeName::Sakura => &SAKURA,
        }
    }
}

impl std::fmt::Display for ThemeName {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            ThemeName::Classic => i18n::tr("Classic", "Classique"),
            ThemeName::Light => i18n::tr("Light", "Clair"),
            ThemeName::Minimal => "Minimal",
            ThemeName::HighContrast => i18n::tr("High Contrast", "Haut contraste"),
            ThemeName::HcMonokai => i18n::tr("HC Monokai", "Monokai contrasté"),
            ThemeName::HcOneDark => i18n::tr("HC One Dark", "One Dark contrasté"),
            ThemeName::HcAyu => i18n::tr("HC Ayu", "Ayu contrasté"),
            ThemeName::Sand => i18n::tr("Sand", "Sable"),
            ThemeName::Lavender => i18n::tr("Lavender", "Lavande"),
            ThemeName::Slate => i18n::tr("Slate", "Ardoise"),
            ThemeName::Nord => "Nord",
            ThemeName::Forest => i18n::tr("Forest", "Forêt"),
            ThemeName::Gruvbox => "Gruvbox",
            ThemeName::Monokai => "Monokai",
            ThemeName::Creative => i18n::tr("Creative", "Créatif"),
            ThemeName::France => "France",
            ThemeName::Belgium => i18n::tr("Belgium", "Belgique"),
            ThemeName::Matcha => "Matcha",
            ThemeName::Sakura => "Sakura",
        })
    }
}

/// Theme in use: one for the whole process (styles are plain functions, and
/// the views read the colours directly), set by the app on the UI thread.
static CURRENT: AtomicU8 = AtomicU8::new(0);

pub fn set_theme(name: ThemeName) {
    CURRENT.store(name.index(), Ordering::Relaxed);
}

pub fn current_theme() -> ThemeName {
    let i = usize::from(CURRENT.load(Ordering::Relaxed));
    ThemeName::ALL.get(i).copied().unwrap_or_default()
}

/// Palette of the theme in use.
pub fn p() -> &'static Palette {
    current_theme().palette()
}

/// The original dark "terminal" theme.
static CLASSIC: Palette = Palette {
    app_bg: rgb(0x0E1014),
    panel_bg: rgb(0x12151B),
    block_header_bg: rgb(0x161A22),
    border: rgb(0x232833),
    control_border: rgb(0x2B3140),
    control_border_hover: rgb(0x3A4254),
    button_bg: rgb(0x1A1E27),
    button_hover_bg: rgb(0x222733),
    button_pressed_bg: rgb(0x252B38),
    hover_bg: rgb(0x1E2430),
    text: rgb(0xE6E8EE),
    text_2: rgb(0xB4BAC6),
    text_muted: rgb(0x8B93A5),
    // 3.9:1 on app_bg.
    dim_text: rgb(0x6B7280),
    selected_bg: rgb(0x172033),
    selected_hover_bg: rgb(0x1B2740),
    selected_border: rgb(0x2D4A72),
    scroller: rgb(0x2B3140),
    scroller_hover: rgb(0x3A4254),
    lanes: [
        rgb(0xF0883E),
        rgb(0x58A6FF),
        rgb(0x3FB950),
        rgb(0xBC8CFF),
        rgb(0xF778BA),
    ],
    tag: rgb(0xE3B341),
    add: rgb(0x3FB950),
    // Darker than the brief, see DECISIONS.
    add_bg: rgb(0x12281A),
    add_gutter: rgb(0x16301F),
    del: rgb(0xF47067),
    del_bg: rgb(0x2E1A1F),
    del_gutter: rgb(0x3A1D22),
    error_text: rgb(0xFFB3AD),
    diff_blank_bg: rgb(0x0A0C0F),
    match_bg: rgb(0x6B4A12),
    match_text: rgb(0xFFE2A8),
    primary: rgb(0xF0883E),
    primary_text: rgb(0x14100C),
    link: rgb(0x58A6FF),
    link_hover: rgb(0x79B8FF),
    link_pressed: rgb(0x9CCBFF),
    avatar_bg: rgb(0x1F3A5F),
    avatar_text: rgb(0x79B8FF),
    shadow: Color {
        a: 0.4,
        ..Color::BLACK
    },
};

/// Light theme: white background, GitHub-like saturated accents.
static LIGHT: Palette = Palette {
    app_bg: rgb(0xFFFFFF),
    panel_bg: rgb(0xF6F8FA),
    block_header_bg: rgb(0xEEF1F4),
    border: rgb(0xD8DEE4),
    control_border: rgb(0xC9D1D9),
    control_border_hover: rgb(0xAFB8C1),
    button_bg: rgb(0xF6F8FA),
    button_hover_bg: rgb(0xEEF1F4),
    button_pressed_bg: rgb(0xE4E8EC),
    hover_bg: rgb(0xEEF1F4),
    text: rgb(0x1F2328),
    text_2: rgb(0x3D444D),
    text_muted: rgb(0x59636E),
    dim_text: rgb(0x8C959F),
    selected_bg: rgb(0xDDF4FF),
    selected_hover_bg: rgb(0xCCEBFF),
    selected_border: rgb(0x54AEFF),
    scroller: rgb(0xD0D7DE),
    scroller_hover: rgb(0xAFB8C1),
    lanes: [
        rgb(0xD1570F),
        rgb(0x0969DA),
        rgb(0x1A7F37),
        rgb(0x8250DF),
        rgb(0xBF3989),
    ],
    tag: rgb(0x9A6700),
    add: rgb(0x1A7F37),
    add_bg: rgb(0xE6FFEC),
    add_gutter: rgb(0xCCFFD8),
    del: rgb(0xCF222E),
    del_bg: rgb(0xFFEBE9),
    del_gutter: rgb(0xFFD7D5),
    error_text: rgb(0x82071E),
    diff_blank_bg: rgb(0xEEF1F4),
    match_bg: rgb(0xFFE58F),
    match_text: rgb(0x3B2300),
    primary: rgb(0xD1570F),
    primary_text: rgb(0xFFFFFF),
    link: rgb(0x0969DA),
    link_hover: rgb(0x0550AE),
    link_pressed: rgb(0x033D8B),
    avatar_bg: rgb(0xDDF4FF),
    avatar_text: rgb(0x0969DA),
    shadow: Color {
        a: 0.12,
        ..Color::BLACK
    },
};

/// Minimal: neutral greys, colour kept for what carries meaning (branches,
/// additions, deletions), softened.
static MINIMAL: Palette = Palette {
    app_bg: rgb(0x111111),
    panel_bg: rgb(0x151515),
    block_header_bg: rgb(0x1B1B1B),
    border: rgb(0x262626),
    control_border: rgb(0x303030),
    control_border_hover: rgb(0x464646),
    button_bg: rgb(0x191919),
    button_hover_bg: rgb(0x222222),
    button_pressed_bg: rgb(0x282828),
    hover_bg: rgb(0x1F1F1F),
    text: rgb(0xE6E6E6),
    text_2: rgb(0xBDBDBD),
    text_muted: rgb(0x8F8F8F),
    dim_text: rgb(0x6E6E6E),
    selected_bg: rgb(0x232323),
    selected_hover_bg: rgb(0x2A2A2A),
    selected_border: rgb(0x4D4D4D),
    scroller: rgb(0x303030),
    scroller_hover: rgb(0x484848),
    lanes: [
        rgb(0xD9D9D9),
        rgb(0x8FA7C4),
        rgb(0x9BBE9A),
        rgb(0xB9A3D0),
        rgb(0xD0A48F),
    ],
    tag: rgb(0xCDB77E),
    add: rgb(0x8DC08B),
    add_bg: rgb(0x17201A),
    add_gutter: rgb(0x1C291F),
    del: rgb(0xD98C8C),
    del_bg: rgb(0x251919),
    del_gutter: rgb(0x2E1D1D),
    error_text: rgb(0xF0C0C0),
    diff_blank_bg: rgb(0x0B0B0B),
    match_bg: rgb(0x4D4433),
    match_text: rgb(0xF2E6C9),
    primary: rgb(0xE6E6E6),
    primary_text: rgb(0x111111),
    link: rgb(0xB4C6DD),
    link_hover: rgb(0xCDDAEA),
    link_pressed: rgb(0xE1E9F3),
    avatar_bg: rgb(0x262626),
    avatar_text: rgb(0xD0D0D0),
    shadow: Color {
        a: 0.4,
        ..Color::BLACK
    },
};

/// High contrast: black background, white text, light borders and a yellow
/// selection (at least 7:1 for the text).
static HIGH_CONTRAST: Palette = Palette {
    app_bg: rgb(0x000000),
    panel_bg: rgb(0x0A0A0A),
    block_header_bg: rgb(0x161616),
    border: rgb(0x8A8A8A),
    control_border: rgb(0xC8C8C8),
    control_border_hover: rgb(0xFFFFFF),
    button_bg: rgb(0x000000),
    button_hover_bg: rgb(0x262626),
    button_pressed_bg: rgb(0x333333),
    hover_bg: rgb(0x1F1F1F),
    text: rgb(0xFFFFFF),
    text_2: rgb(0xF2F2F2),
    text_muted: rgb(0xD6D6D6),
    dim_text: rgb(0xA6A6A6),
    selected_bg: rgb(0x00336B),
    selected_hover_bg: rgb(0x004489),
    selected_border: rgb(0xFFD400),
    scroller: rgb(0x9A9A9A),
    scroller_hover: rgb(0xFFFFFF),
    lanes: [
        rgb(0xFFA23A),
        rgb(0x5CC8FF),
        rgb(0x4CE36E),
        rgb(0xD9A3FF),
        rgb(0xFF85CF),
    ],
    tag: rgb(0xFFD400),
    add: rgb(0x4CE36E),
    add_bg: rgb(0x00300F),
    add_gutter: rgb(0x004A18),
    del: rgb(0xFF7070),
    del_bg: rgb(0x3D0000),
    del_gutter: rgb(0x5C0000),
    error_text: rgb(0xFFD6D6),
    diff_blank_bg: rgb(0x1C1C1C),
    match_bg: rgb(0x8A6A00),
    match_text: rgb(0xFFFFFF),
    primary: rgb(0xFFB000),
    primary_text: rgb(0x000000),
    link: rgb(0x5CC8FF),
    link_hover: rgb(0x99DDFF),
    link_pressed: rgb(0xCCEEFF),
    avatar_bg: rgb(0x00336B),
    avatar_text: rgb(0xFFFFFF),
    shadow: Color {
        a: 0.6,
        ..Color::BLACK
    },
};

/// Sable: warm light theme, ink on paper; for a bright room.
static SAND: Palette = Palette {
    app_bg: rgb(0xF6F1E7),
    panel_bg: rgb(0xEFE8DA),
    block_header_bg: rgb(0xE8DFCD),
    border: rgb(0xD9CDB6),
    control_border: rgb(0xC4B596),
    control_border_hover: rgb(0xA08F70),
    button_bg: rgb(0xF1EADC),
    button_hover_bg: rgb(0xE9E0CE),
    button_pressed_bg: rgb(0xE0D5BF),
    hover_bg: rgb(0xECE4D4),
    text: rgb(0x2B2620),
    text_2: rgb(0x463E34),
    text_muted: rgb(0x665C4D),
    dim_text: rgb(0x8C8170),
    selected_bg: rgb(0xF0DDB4),
    selected_hover_bg: rgb(0xEBD3A0),
    selected_border: rgb(0xB5832A),
    scroller: rgb(0xD3C6AD),
    scroller_hover: rgb(0xB3A385),
    lanes: [
        rgb(0xB04A0C),
        rgb(0x2A6496),
        rgb(0x4A7324),
        rgb(0x7A4A9E),
        rgb(0xA3305F),
    ],
    tag: rgb(0x805A00),
    add: rgb(0x3A7019),
    add_bg: rgb(0xE3EFD3),
    add_gutter: rgb(0xD3E5BD),
    del: rgb(0xAE2A1F),
    del_bg: rgb(0xF6DCD6),
    del_gutter: rgb(0xEEC8C0),
    error_text: rgb(0x7A1410),
    diff_blank_bg: rgb(0xEAE2D2),
    match_bg: rgb(0xF5D77A),
    match_text: rgb(0x3A2A00),
    primary: rgb(0xB04A0C),
    primary_text: rgb(0xFFFFFF),
    link: rgb(0x2A6496),
    link_hover: rgb(0x1F527E),
    link_pressed: rgb(0x163D5E),
    avatar_bg: rgb(0xE4D9C2),
    avatar_text: rgb(0x5A4A2E),
    shadow: Color {
        a: 0.12,
        ..Color::BLACK
    },
};

/// Lavande: cool light theme, soft violet tints and deep accents.
static LAVENDER: Palette = Palette {
    app_bg: rgb(0xF7F6FC),
    panel_bg: rgb(0xF0EEF9),
    block_header_bg: rgb(0xE8E5F5),
    border: rgb(0xD9D4EC),
    control_border: rgb(0xC2BADD),
    control_border_hover: rgb(0x9F95C6),
    button_bg: rgb(0xF2F0FA),
    button_hover_bg: rgb(0xE9E6F6),
    button_pressed_bg: rgb(0xE0DCF2),
    hover_bg: rgb(0xECE9F8),
    text: rgb(0x241F3A),
    text_2: rgb(0x3B3556),
    text_muted: rgb(0x595379),
    dim_text: rgb(0x8A84A8),
    selected_bg: rgb(0xE2DBFA),
    selected_hover_bg: rgb(0xD7CDF7),
    selected_border: rgb(0x8B6FE0),
    scroller: rgb(0xD2CCE8),
    scroller_hover: rgb(0xADA4D0),
    lanes: [
        rgb(0x6440C4),
        rgb(0xB5175A),
        rgb(0x0A6F6A),
        rgb(0xA35200),
        rgb(0x2C56BA),
    ],
    tag: rgb(0x7F6000),
    add: rgb(0x1B7044),
    add_bg: rgb(0xDFF3E8),
    add_gutter: rgb(0xCBEBDA),
    del: rgb(0xB72D46),
    del_bg: rgb(0xFBE3E8),
    del_gutter: rgb(0xF5CFD7),
    error_text: rgb(0x85142B),
    diff_blank_bg: rgb(0xECE9F6),
    match_bg: rgb(0xFBE29A),
    match_text: rgb(0x3D2C00),
    primary: rgb(0x6440C4),
    primary_text: rgb(0xFFFFFF),
    link: rgb(0x2C56BA),
    link_hover: rgb(0x23479E),
    link_pressed: rgb(0x1A3678),
    avatar_bg: rgb(0xE2DBFA),
    avatar_text: rgb(0x4B2FA0),
    shadow: Color {
        a: 0.1,
        ..Color::BLACK
    },
};

/// Nord: arctic blue-grey (the Nord palette), frost accents, a little
/// brightened for text.
static NORD: Palette = Palette {
    app_bg: rgb(0x2E3440),
    panel_bg: rgb(0x353C4A),
    block_header_bg: rgb(0x3B4252),
    border: rgb(0x4C566A),
    control_border: rgb(0x566075),
    control_border_hover: rgb(0x6E7A91),
    button_bg: rgb(0x3B4252),
    button_hover_bg: rgb(0x434C5E),
    button_pressed_bg: rgb(0x4C566A),
    hover_bg: rgb(0x3B4353),
    text: rgb(0xECEFF4),
    text_2: rgb(0xD8DEE9),
    text_muted: rgb(0xB4BCCB),
    dim_text: rgb(0x8C96A8),
    selected_bg: rgb(0x3E5068),
    selected_hover_bg: rgb(0x465A75),
    selected_border: rgb(0x88C0D0),
    scroller: rgb(0x4C566A),
    scroller_hover: rgb(0x6E7A91),
    lanes: [
        rgb(0xD9927C),
        rgb(0x88C0D0),
        rgb(0xA3BE8C),
        rgb(0xBE99B8),
        rgb(0xEBCB8B),
    ],
    tag: rgb(0xEBCB8B),
    add: rgb(0xA3BE8C),
    add_bg: rgb(0x34433A),
    add_gutter: rgb(0x3B4C40),
    del: rgb(0xE5838B),
    del_bg: rgb(0x45363D),
    del_gutter: rgb(0x523B43),
    error_text: rgb(0xF2C4C8),
    diff_blank_bg: rgb(0x272C36),
    match_bg: rgb(0x6E5A2E),
    match_text: rgb(0xFFF0CC),
    primary: rgb(0x88C0D0),
    primary_text: rgb(0x2E3440),
    link: rgb(0x88C0D0),
    link_hover: rgb(0xA9D3DE),
    link_pressed: rgb(0xC8E3EA),
    avatar_bg: rgb(0x434C5E),
    avatar_text: rgb(0x9FD0DC),
    shadow: Color {
        a: 0.35,
        ..Color::BLACK
    },
};

/// Gruvbox: warm retro dark, cream text and earthy accents.
static GRUVBOX: Palette = Palette {
    app_bg: rgb(0x282828),
    panel_bg: rgb(0x32302F),
    block_header_bg: rgb(0x3C3836),
    border: rgb(0x504945),
    control_border: rgb(0x5C544F),
    control_border_hover: rgb(0x7C6F64),
    button_bg: rgb(0x3C3836),
    button_hover_bg: rgb(0x45403D),
    button_pressed_bg: rgb(0x504945),
    hover_bg: rgb(0x3A3634),
    text: rgb(0xEBDBB2),
    text_2: rgb(0xD5C4A1),
    text_muted: rgb(0xBDAE93),
    dim_text: rgb(0x928374),
    selected_bg: rgb(0x433E3A),
    selected_hover_bg: rgb(0x4E4843),
    selected_border: rgb(0xD79921),
    scroller: rgb(0x504945),
    scroller_hover: rgb(0x7C6F64),
    lanes: [
        rgb(0xFE8019),
        rgb(0x83A598),
        rgb(0xB8BB26),
        rgb(0xD3869B),
        rgb(0xFABD2F),
    ],
    tag: rgb(0xFABD2F),
    add: rgb(0xB8BB26),
    add_bg: rgb(0x34381F),
    add_gutter: rgb(0x3D4223),
    del: rgb(0xFB6A57),
    del_bg: rgb(0x442622),
    del_gutter: rgb(0x522A25),
    error_text: rgb(0xFFC9BF),
    diff_blank_bg: rgb(0x1D2021),
    match_bg: rgb(0x79591A),
    match_text: rgb(0xFBF1C7),
    primary: rgb(0xFE8019),
    primary_text: rgb(0x1D2021),
    link: rgb(0x83A598),
    link_hover: rgb(0xA3BFB4),
    link_pressed: rgb(0xC2D6CE),
    avatar_bg: rgb(0x3C3836),
    avatar_text: rgb(0x9DBBAE),
    shadow: Color {
        a: 0.4,
        ..Color::BLACK
    },
};

/// Forêt: deep green, calm, with sunny accents.
static FOREST: Palette = Palette {
    app_bg: rgb(0x233128),
    panel_bg: rgb(0x293A30),
    block_header_bg: rgb(0x304337),
    border: rgb(0x3D5446),
    control_border: rgb(0x4A6455),
    control_border_hover: rgb(0x668470),
    button_bg: rgb(0x2B3C32),
    button_hover_bg: rgb(0x33473B),
    button_pressed_bg: rgb(0x3B5143),
    hover_bg: rgb(0x2F4136),
    text: rgb(0xEEF5EF),
    text_2: rgb(0xD3E2D6),
    text_muted: rgb(0xADC2B2),
    dim_text: rgb(0x86A08D),
    selected_bg: rgb(0x2F4F45),
    selected_hover_bg: rgb(0x365A4F),
    selected_border: rgb(0x7FC8A9),
    scroller: rgb(0x4A6455),
    scroller_hover: rgb(0x668470),
    lanes: [
        rgb(0xF2A65A),
        rgb(0x7FC8F8),
        rgb(0xA8D672),
        rgb(0xE0A3D8),
        rgb(0xF4D35E),
    ],
    tag: rgb(0xF4D35E),
    add: rgb(0xA8D672),
    add_bg: rgb(0x2F4A2C),
    add_gutter: rgb(0x365532),
    del: rgb(0xF28B82),
    del_bg: rgb(0x4A3333),
    del_gutter: rgb(0x573A3A),
    error_text: rgb(0xFFD3CF),
    diff_blank_bg: rgb(0x1B2620),
    match_bg: rgb(0x6E5A1E),
    match_text: rgb(0xFFF4CC),
    primary: rgb(0xF2A65A),
    primary_text: rgb(0x1B1A12),
    link: rgb(0x7FC8F8),
    link_hover: rgb(0xA6D8FA),
    link_pressed: rgb(0xCBE8FC),
    avatar_bg: rgb(0x304337),
    avatar_text: rgb(0xA8D672),
    shadow: Color {
        a: 0.35,
        ..Color::BLACK
    },
};

/// Monokai contrasté: Monokai's accents, brightened, on a near-black olive;
/// white text.
static HC_MONOKAI: Palette = Palette {
    app_bg: rgb(0x141411),
    panel_bg: rgb(0x1B1B17),
    block_header_bg: rgb(0x24241F),
    border: rgb(0x4A4A40),
    control_border: rgb(0x76766A),
    control_border_hover: rgb(0xA3A394),
    button_bg: rgb(0x1E1E1A),
    button_hover_bg: rgb(0x2A2A24),
    button_pressed_bg: rgb(0x35352E),
    hover_bg: rgb(0x25251F),
    text: rgb(0xFFFFFF),
    text_2: rgb(0xF8F8F2),
    text_muted: rgb(0xD9D9CC),
    dim_text: rgb(0xABAB9C),
    selected_bg: rgb(0x3B3A2E),
    selected_hover_bg: rgb(0x48473A),
    selected_border: rgb(0xE6DB74),
    scroller: rgb(0x76766A),
    scroller_hover: rgb(0xA3A394),
    lanes: [
        rgb(0xFD971F),
        rgb(0x66D9EF),
        rgb(0xA6E22E),
        rgb(0xC4A5FF),
        rgb(0xFF7AA8),
    ],
    tag: rgb(0xE6DB74),
    add: rgb(0xA6E22E),
    add_bg: rgb(0x1F3310),
    add_gutter: rgb(0x294217),
    del: rgb(0xFF7AA8),
    del_bg: rgb(0x3D1220),
    del_gutter: rgb(0x4E182A),
    error_text: rgb(0xFFC9DA),
    diff_blank_bg: rgb(0x0C0C0A),
    match_bg: rgb(0x5A500C),
    match_text: rgb(0xFFFBE0),
    primary: rgb(0xE6DB74),
    primary_text: rgb(0x141411),
    link: rgb(0x66D9EF),
    link_hover: rgb(0x99E8F5),
    link_pressed: rgb(0xC7F3FA),
    avatar_bg: rgb(0x3B3A2E),
    avatar_text: rgb(0xE6DB74),
    shadow: Color {
        a: 0.5,
        ..Color::BLACK
    },
};

/// One Dark contrasté: the One Dark palette, lightened, on a deeper
/// blue-grey; white text.
static HC_ONE_DARK: Palette = Palette {
    app_bg: rgb(0x16181D),
    panel_bg: rgb(0x1C1F25),
    block_header_bg: rgb(0x24282F),
    border: rgb(0x4B5263),
    control_border: rgb(0x6E7688),
    control_border_hover: rgb(0x9BA3B5),
    button_bg: rgb(0x1F2229),
    button_hover_bg: rgb(0x2A2E37),
    button_pressed_bg: rgb(0x343944),
    hover_bg: rgb(0x252931),
    text: rgb(0xFFFFFF),
    text_2: rgb(0xE8EBF0),
    text_muted: rgb(0xC8CDD6),
    dim_text: rgb(0x9CA3B0),
    selected_bg: rgb(0x2B3D5B),
    selected_hover_bg: rgb(0x34496B),
    selected_border: rgb(0x7CC0F7),
    scroller: rgb(0x6E7688),
    scroller_hover: rgb(0x9BA3B5),
    lanes: [
        rgb(0x7CC0F7),
        rgb(0xA8D88C),
        rgb(0xD7A0EA),
        rgb(0xEBAD78),
        rgb(0x6FD0DA),
    ],
    tag: rgb(0xE8C682),
    add: rgb(0xA8D88C),
    add_bg: rgb(0x1F3320),
    add_gutter: rgb(0x29432A),
    del: rgb(0xF38A92),
    del_bg: rgb(0x3D1E22),
    del_gutter: rgb(0x4E272C),
    error_text: rgb(0xFFCDD1),
    diff_blank_bg: rgb(0x101216),
    match_bg: rgb(0x5A4718),
    match_text: rgb(0xFFF5D9),
    primary: rgb(0x7CC0F7),
    primary_text: rgb(0x101216),
    link: rgb(0x7CC0F7),
    link_hover: rgb(0xA3D4FA),
    link_pressed: rgb(0xCAE6FC),
    avatar_bg: rgb(0x2B3D5B),
    avatar_text: rgb(0xB8DEFB),
    shadow: Color {
        a: 0.5,
        ..Color::BLACK
    },
};

/// Ayu contrasté: Ayu Dark's warm accents on an almost black ink; white text.
static HC_AYU: Palette = Palette {
    app_bg: rgb(0x05070A),
    panel_bg: rgb(0x0B0E14),
    block_header_bg: rgb(0x13171F),
    border: rgb(0x3A4150),
    control_border: rgb(0x5D667B),
    control_border_hover: rgb(0x8C95AA),
    button_bg: rgb(0x0D1017),
    button_hover_bg: rgb(0x171C26),
    button_pressed_bg: rgb(0x212734),
    hover_bg: rgb(0x141922),
    text: rgb(0xFFFFFF),
    text_2: rgb(0xECEAE3),
    text_muted: rgb(0xCAC8C0),
    dim_text: rgb(0x9A9893),
    selected_bg: rgb(0x1F2E45),
    selected_hover_bg: rgb(0x27395A),
    selected_border: rgb(0xFFB454),
    scroller: rgb(0x5D667B),
    scroller_hover: rgb(0x8C95AA),
    lanes: [
        rgb(0xFF8F40),
        rgb(0x59C2FF),
        rgb(0xAAD94C),
        rgb(0xD2A6FF),
        rgb(0xFF8A93),
    ],
    tag: rgb(0xE6B450),
    add: rgb(0xAAD94C),
    add_bg: rgb(0x1A2A10),
    add_gutter: rgb(0x233816),
    del: rgb(0xFF8A93),
    del_bg: rgb(0x3A1418),
    del_gutter: rgb(0x4A1A20),
    error_text: rgb(0xFFC9CD),
    diff_blank_bg: rgb(0x020304),
    match_bg: rgb(0x6B4A10),
    match_text: rgb(0xFFF0CC),
    primary: rgb(0xFFB454),
    primary_text: rgb(0x05070A),
    link: rgb(0x59C2FF),
    link_hover: rgb(0x8DD5FF),
    link_pressed: rgb(0xBEE7FF),
    avatar_bg: rgb(0x1F2E45),
    avatar_text: rgb(0x8DD5FF),
    shadow: Color {
        a: 0.55,
        ..Color::BLACK
    },
};

/// Monokai: the editor theme's olive background and bright accents.
/// Ardoise: contrasted without being dark. A mid slate background, white
/// text (10:1), muted text above 6:1 and accents above 4.5:1.
static SLATE: Palette = Palette {
    app_bg: rgb(0x3A4150),
    panel_bg: rgb(0x414858),
    block_header_bg: rgb(0x485062),
    border: rgb(0x5A6478),
    control_border: rgb(0x6C778D),
    control_border_hover: rgb(0x909BB0),
    button_bg: rgb(0x444C5C),
    button_hover_bg: rgb(0x4E5768),
    button_pressed_bg: rgb(0x576173),
    hover_bg: rgb(0x465063),
    text: rgb(0xFFFFFF),
    text_2: rgb(0xE6EBF2),
    text_muted: rgb(0xC9D1DC),
    dim_text: rgb(0xA3ADBD),
    selected_bg: rgb(0x2F5584),
    selected_hover_bg: rgb(0x366094),
    selected_border: rgb(0x8CCBFF),
    scroller: rgb(0x6C778D),
    scroller_hover: rgb(0x909BB0),
    lanes: [
        rgb(0xFFB06B),
        rgb(0x8CCBFF),
        rgb(0x63DB74),
        rgb(0xD9B3FF),
        rgb(0xFF8CC2),
    ],
    tag: rgb(0xF5D06A),
    add: rgb(0x63DB74),
    add_bg: rgb(0x2E4D3A),
    add_gutter: rgb(0x365A44),
    del: rgb(0xFF8A80),
    del_bg: rgb(0x573C43),
    del_gutter: rgb(0x66444C),
    error_text: rgb(0xFFD6D1),
    diff_blank_bg: rgb(0x323845),
    match_bg: rgb(0x806014),
    match_text: rgb(0xFFF3CC),
    primary: rgb(0xFFB06B),
    primary_text: rgb(0x1E1A16),
    link: rgb(0x8CCBFF),
    link_hover: rgb(0xB3DDFF),
    link_pressed: rgb(0xD6EDFF),
    avatar_bg: rgb(0x2F5584),
    avatar_text: rgb(0xD6EBFF),
    shadow: Color {
        a: 0.3,
        ..Color::BLACK
    },
};

static MONOKAI: Palette = Palette {
    app_bg: rgb(0x272822),
    panel_bg: rgb(0x2D2E27),
    block_header_bg: rgb(0x34352D),
    border: rgb(0x3E3D32),
    control_border: rgb(0x49483E),
    control_border_hover: rgb(0x75715E),
    button_bg: rgb(0x34352D),
    button_hover_bg: rgb(0x3E3D32),
    button_pressed_bg: rgb(0x49483E),
    hover_bg: rgb(0x3A3B32),
    text: rgb(0xF8F8F2),
    text_2: rgb(0xCFCFC2),
    text_muted: rgb(0xA8A48C),
    dim_text: rgb(0x8A856F),
    selected_bg: rgb(0x414237),
    selected_hover_bg: rgb(0x4A4B3F),
    selected_border: rgb(0x6E8C91),
    scroller: rgb(0x49483E),
    scroller_hover: rgb(0x75715E),
    lanes: [
        rgb(0xFD971F),
        rgb(0x66D9EF),
        rgb(0xA6E22E),
        rgb(0xAE81FF),
        rgb(0xF92672),
    ],
    tag: rgb(0xE6DB74),
    add: rgb(0xA6E22E),
    add_bg: rgb(0x2F3A1E),
    add_gutter: rgb(0x38461F),
    del: rgb(0xF92672),
    del_bg: rgb(0x3E2230),
    del_gutter: rgb(0x4A2335),
    error_text: rgb(0xFFB8D1),
    diff_blank_bg: rgb(0x1E1F1A),
    match_bg: rgb(0x75611A),
    match_text: rgb(0xFFF4B3),
    primary: rgb(0xFD971F),
    primary_text: rgb(0x1E1F1A),
    link: rgb(0x66D9EF),
    link_hover: rgb(0x8FE5F5),
    link_pressed: rgb(0xB5EFF9),
    avatar_bg: rgb(0x3B4A52),
    avatar_text: rgb(0x66D9EF),
    shadow: Color {
        a: 0.4,
        ..Color::BLACK
    },
};

/// Creative: deep violet night with neon accents.
static CREATIVE: Palette = Palette {
    app_bg: rgb(0x160F2A),
    panel_bg: rgb(0x1C1433),
    block_header_bg: rgb(0x241A40),
    border: rgb(0x33275A),
    control_border: rgb(0x3F3170),
    control_border_hover: rgb(0x5A47A0),
    button_bg: rgb(0x221839),
    button_hover_bg: rgb(0x2C2050),
    button_pressed_bg: rgb(0x34265E),
    hover_bg: rgb(0x2A1E4B),
    text: rgb(0xF3EEFF),
    text_2: rgb(0xD0C4F5),
    text_muted: rgb(0xA394D6),
    dim_text: rgb(0x7D6FAE),
    selected_bg: rgb(0x2E1F5C),
    selected_hover_bg: rgb(0x382670),
    selected_border: rgb(0x7C5CFF),
    scroller: rgb(0x3F3170),
    scroller_hover: rgb(0x5A47A0),
    lanes: [
        rgb(0xFF6AC1),
        rgb(0x5EEAD4),
        rgb(0xFFD166),
        rgb(0x8FA8FF),
        rgb(0xFF8A5B),
    ],
    tag: rgb(0xFFD166),
    add: rgb(0x5EEAD4),
    add_bg: rgb(0x0F2E2E),
    add_gutter: rgb(0x133A39),
    del: rgb(0xFF6A88),
    del_bg: rgb(0x3A1530),
    del_gutter: rgb(0x4A1A3C),
    error_text: rgb(0xFFC2D4),
    diff_blank_bg: rgb(0x100A20),
    match_bg: rgb(0x6A3D8F),
    match_text: rgb(0xFFE3FF),
    primary: rgb(0xFF6AC1),
    primary_text: rgb(0x1A0B24),
    link: rgb(0x8FA8FF),
    link_hover: rgb(0xB0C2FF),
    link_pressed: rgb(0xCDD8FF),
    avatar_bg: rgb(0x3A2A70),
    avatar_text: rgb(0xC9BBFF),
    shadow: Color {
        a: 0.5,
        ..Color::BLACK
    },
};

/// France: deep French navy canvas with tricolore blue, crisp white and red accents.
static FRANCE: Palette = Palette {
    app_bg: rgb(0x0D1629),
    panel_bg: rgb(0x121E36),
    block_header_bg: rgb(0x182745),
    border: rgb(0x25375C),
    control_border: rgb(0x324875),
    control_border_hover: rgb(0x4B69A3),
    button_bg: rgb(0x162440),
    button_hover_bg: rgb(0x1F3154),
    button_pressed_bg: rgb(0x263B64),
    hover_bg: rgb(0x192948),
    text: rgb(0xF5F8FF),
    text_2: rgb(0xCDD8EC),
    text_muted: rgb(0x9BAACA),
    dim_text: rgb(0x7688AD),
    selected_bg: rgb(0x182F5C),
    selected_hover_bg: rgb(0x1F3A70),
    selected_border: rgb(0x6BA6FF),
    scroller: rgb(0x324875),
    scroller_hover: rgb(0x4B69A3),
    lanes: [
        rgb(0x6BA6FF),
        rgb(0xFF7580),
        rgb(0xF2F6FC),
        rgb(0xF0C85A),
        rgb(0x4DD490),
    ],
    tag: rgb(0xF0C85A),
    add: rgb(0x4DD490),
    add_bg: rgb(0x0F2B26),
    add_gutter: rgb(0x13362F),
    del: rgb(0xFF7580),
    del_bg: rgb(0x331726),
    del_gutter: rgb(0x421C2F),
    error_text: rgb(0xFFD0D5),
    diff_blank_bg: rgb(0x09101E),
    match_bg: rgb(0x594112),
    match_text: rgb(0xFFF2CC),
    primary: rgb(0x6BA6FF),
    primary_text: rgb(0x091122),
    link: rgb(0x7AB2FF),
    link_hover: rgb(0x9EC8FF),
    link_pressed: rgb(0xC2DDFF),
    avatar_bg: rgb(0x1E3A6E),
    avatar_text: rgb(0xA6CBFF),
    shadow: Color {
        a: 0.45,
        ..Color::BLACK
    },
};

/// Belgium: the flag's black as the canvas, its yellow for selection,
/// buttons, links and focused fields, its red for avatars and the second
/// lane (deletions stay a softer salmon: red would read as an error).
static BELGIUM: Palette = Palette {
    app_bg: rgb(0x121110),
    panel_bg: rgb(0x181715),
    block_header_bg: rgb(0x211F1C),
    border: rgb(0x332F2A),
    control_border: rgb(0x423D36),
    control_border_hover: rgb(0x5E564C),
    button_bg: rgb(0x1E1C19),
    button_hover_bg: rgb(0x282521),
    button_pressed_bg: rgb(0x322E28),
    hover_bg: rgb(0x23201C),
    text: rgb(0xF5F2EB),
    text_2: rgb(0xD4CEC2),
    text_muted: rgb(0xA8A194),
    dim_text: rgb(0x807A70),
    selected_bg: rgb(0x2E2614),
    selected_hover_bg: rgb(0x3A3019),
    selected_border: rgb(0xF5D033),
    scroller: rgb(0x423D36),
    scroller_hover: rgb(0x5E564C),
    lanes: [
        rgb(0xF5D033),
        rgb(0xF05A62),
        rgb(0x7AB8F5),
        rgb(0xFF9F5A),
        rgb(0x5DD484),
    ],
    tag: rgb(0xF2C938),
    add: rgb(0x5DD484),
    add_bg: rgb(0x172B1C),
    add_gutter: rgb(0x1D3623),
    del: rgb(0xF46B75),
    del_bg: rgb(0x36191D),
    del_gutter: rgb(0x451F24),
    error_text: rgb(0xFFCFD3),
    diff_blank_bg: rgb(0x0B0A09),
    match_bg: rgb(0x5C450E),
    match_text: rgb(0xFFF3C4),
    primary: rgb(0xF5D033),
    primary_text: rgb(0x121110),
    link: rgb(0xF7D84E),
    link_hover: rgb(0xFCE47A),
    link_pressed: rgb(0xFFF0A8),
    avatar_bg: rgb(0x3D1519),
    avatar_text: rgb(0xFF6B73),
    shadow: Color {
        a: 0.45,
        ..Color::BLACK
    },
};

/// Matcha: soft celadon-green light paper with deep botanical jade and warm terracotta accents.
static MATCHA: Palette = Palette {
    app_bg: rgb(0xF4F8F4),
    panel_bg: rgb(0xEBF2EC),
    block_header_bg: rgb(0xE1ECE3),
    border: rgb(0xCCDCCF),
    control_border: rgb(0xB4CAB8),
    control_border_hover: rgb(0x8BA992),
    button_bg: rgb(0xEEF5EF),
    button_hover_bg: rgb(0xE3EDE5),
    button_pressed_bg: rgb(0xD8E5DA),
    hover_bg: rgb(0xE0EBE2),
    text: rgb(0x1A2920),
    text_2: rgb(0x33473A),
    text_muted: rgb(0x4E6456),
    dim_text: rgb(0x718578),
    selected_bg: rgb(0xD7ECDC),
    selected_hover_bg: rgb(0xC9E4D0),
    selected_border: rgb(0x4B9669),
    scroller: rgb(0xC4D6C8),
    scroller_hover: rgb(0x9AB8A0),
    lanes: [
        rgb(0x1D6E45),
        rgb(0xA64214),
        rgb(0x13637A),
        rgb(0x743F94),
        rgb(0xAF2B46),
    ],
    tag: rgb(0x855B00),
    add: rgb(0x1D6E45),
    add_bg: rgb(0xDCF2E2),
    add_gutter: rgb(0xC5E8CF),
    del: rgb(0xB5283B),
    del_bg: rgb(0xF9E0E3),
    del_gutter: rgb(0xF2CAD0),
    error_text: rgb(0x7D1122),
    diff_blank_bg: rgb(0xE8F0E9),
    match_bg: rgb(0xF5DD86),
    match_text: rgb(0x382700),
    primary: rgb(0x1D6E45),
    primary_text: rgb(0xFFFFFF),
    link: rgb(0x13637A),
    link_hover: rgb(0x0D4E61),
    link_pressed: rgb(0x083B4A),
    avatar_bg: rgb(0xD5EBD9),
    avatar_text: rgb(0x175937),
    shadow: Color {
        a: 0.1,
        ..Color::BLACK
    },
};

/// Sakura: warm cherry-blossom blush paper with deep plum ink and indigo accents.
static SAKURA: Palette = Palette {
    app_bg: rgb(0xFDF6F8),
    panel_bg: rgb(0xF6ECF0),
    block_header_bg: rgb(0xEFE2E7),
    border: rgb(0xE3CFD7),
    control_border: rgb(0xD1B6C1),
    control_border_hover: rgb(0xB08D9C),
    button_bg: rgb(0xF9F0F3),
    button_hover_bg: rgb(0xF2E5EA),
    button_pressed_bg: rgb(0xEAD9E0),
    hover_bg: rgb(0xEFDFE6),
    text: rgb(0x2B1A22),
    text_2: rgb(0x47303B),
    text_muted: rgb(0x674D59),
    dim_text: rgb(0x8B727E),
    selected_bg: rgb(0xF6DCE6),
    selected_hover_bg: rgb(0xF0CEDC),
    selected_border: rgb(0xC95D84),
    scroller: rgb(0xDCC6CF),
    scroller_hover: rgb(0xBC9AA8),
    lanes: [
        rgb(0xAD2454),
        rgb(0x24559E),
        rgb(0x1C6E49),
        rgb(0x8C5000),
        rgb(0x6A3FA0),
    ],
    tag: rgb(0x875400),
    add: rgb(0x1C6E49),
    add_bg: rgb(0xDFF3E8),
    add_gutter: rgb(0xC9EBD8),
    del: rgb(0xB8233C),
    del_bg: rgb(0xFCE0E5),
    del_gutter: rgb(0xF6C9D2),
    error_text: rgb(0x800F24),
    diff_blank_bg: rgb(0xF2E7EC),
    match_bg: rgb(0xFAE08C),
    match_text: rgb(0x3D2900),
    primary: rgb(0xAD2454),
    primary_text: rgb(0xFFFFFF),
    link: rgb(0x24559E),
    link_hover: rgb(0x1B4380),
    link_pressed: rgb(0x133263),
    avatar_bg: rgb(0xF5D9E4),
    avatar_text: rgb(0x8F1C44),
    shadow: Color {
        a: 0.1,
        ..Color::BLACK
    },
};

/// Opacity of lanes and labels outside the highlighted branch / search (brief: 0.35–0.4).
pub const DIM: f32 = 0.35;

pub fn lane_color(i: usize) -> Color {
    let lanes = &p().lanes;
    lanes[i % lanes.len()]
}

pub const MONO: Font = Font::with_name("JetBrains Mono");
pub const MONO_BOLD: Font = Font {
    weight: Weight::Bold,
    ..MONO
};
/// Interface text. Windows: Segoe UI, the system font, drawn for the screen
/// at 12-13 px (issue #7: Inter looked soft there, buttons first). Elsewhere:
/// the embedded Inter. Code, paths and hashes stay in JetBrains Mono.
pub const SANS: Font = if cfg!(windows) {
    Font::with_name("Segoe UI")
} else {
    Font::with_name("Inter")
};
pub const SANS_SEMIBOLD: Font = Font {
    weight: Weight::Semibold,
    ..SANS
};

pub const FONT_FILES: [&[u8]; 4] = [
    include_bytes!("../assets/fonts/JetBrainsMono-Regular.ttf"),
    include_bytes!("../assets/fonts/JetBrainsMono-Bold.ttf"),
    include_bytes!("../assets/fonts/Inter-Regular.ttf"),
    include_bytes!("../assets/fonts/Inter-SemiBold.ttf"),
];

/// JetBrains Mono advance width, in em (fixed pitch: 600 / 1000).
pub const MONO_ADVANCE: f32 = 0.6;

/// Width of `chars` characters of JetBrains Mono at `size` px.
pub fn mono_width(chars: usize, size: f32) -> f32 {
    chars as f32 * size * MONO_ADVANCE
}

/// Absolute line height, so that control heights are whole pixels.
pub fn lh(px: f32) -> LineHeight {
    LineHeight::Absolute(px.into())
}

// Text sizes (px).
pub const TEXT_DEFAULT: f32 = 13.0;

// Sizes (px).
pub const ROW_H: f32 = 34.0;
pub const LANE_W: f32 = 18.0;
pub const LANE_X0: f32 = 14.0;
pub const NODE_R: f32 = 5.0;
pub const MERGE_R: f32 = 4.5;
pub const HALO_R: f32 = 8.5;
/// Soft disc behind the node of the hovered row, and how much the node grows.
pub const HOVER_R: f32 = 10.0;
pub const HOVER_GROW: f32 = 1.0;
pub const STROKE: f32 = 2.0;
pub const STROKE_BOLD: f32 = 3.0;
/// Node of the "Uncommitted changes" row (T-015): a dashed ring, "not a
/// commit yet", one px wider than a commit node, in `WIP_DASHES` regular
/// dashes; the line down to HEAD is dashed by `WIP_LINE_DASH`. The merge
/// node of the conflict summary uses the same ring.
pub const WIP_R: f32 = NODE_R + 1.0;
pub const WIP_STROKE: f32 = STROKE;
pub const WIP_DASHES: f32 = 8.0;
pub const WIP_LINE_DASH: [f32; 2] = [2.0 * STROKE, 1.5 * STROKE];

/// Dash and gap of a ring of `radius` px cut in `WIP_DASHES` regular dashes
/// (dash: 55 % of each period). With 8 dashes, a quarter turn is two whole
/// periods: the pattern starts at the top as it does on the right.
pub fn wip_ring_dash(radius: f32) -> [f32; 2] {
    let period = std::f32::consts::TAU * radius / WIP_DASHES;
    [0.55 * period, 0.45 * period]
}
pub const COL_GRAPH: f32 = 80.0;
pub const COL_GRAPH_MAX: f32 = 420.0;
pub const COL_AUTHOR: f32 = 150.0;
pub const COL_COMMIT: f32 = 90.0;
pub const COL_DATE: f32 = 110.0;
pub const COL_GAP: f32 = 16.0;
/// Description width kept before dropping the date, author and hash columns.
pub const DESC_MIN: f32 = 300.0;
pub const PAD_X: f32 = 20.0;
/// Control heights: L (top bar, search), M (filters, small buttons), S (banners).
pub const CONTROL_L: f32 = 36.0;
pub const CONTROL_M: f32 = 28.0;
pub const CONTROL_S: f32 = 24.0;
/// Header bars (column headers, diff header, banner) and the status bar.
pub const COLUMN_HEADER_H: f32 = 32.0;
pub const BAR_H: f32 = 36.0;
pub const STATUS_H: f32 = 28.0;
/// Git console panel, default height.
pub const CONSOLE_H: f32 = 280.0;
/// Top bar (10 px padding around 28 px controls, the height of the project
/// and branch buttons) and search bar (two rows).
pub const TOP_BAR_H: f32 = 48.0;
pub const SEARCH_BAR_H: f32 = 96.0;
/// Hit area of a draggable divider (the line drawn inside is 1 px).
pub const DIVIDER_HIT: f32 = 6.0;
/// Sidebar refs and file rows.
pub const ITEM_H: f32 = 28.0;
pub const RADIUS: f32 = 3.0;
pub const LABEL_RADIUS: f32 = 4.0;
pub const BLOCK_RADIUS: f32 = 6.0;
/// Panel widths: a share of the window, within bounds.
pub const DETAIL_W: (f32, f32) = (400.0, 560.0);
pub const SIDEBAR_W: (f32, f32) = (220.0, 280.0);
pub const DIFF_FILES_W: f32 = 340.0;

/// Detail panel width for a window of `window_w` px (brief: about 440 px).
pub fn detail_width(window_w: f32) -> f32 {
    (window_w * 0.34).clamp(DETAIL_W.0, DETAIL_W.1)
}

/// Sidebar width for a window of `window_w` px (brief: 260–300 px).
pub fn sidebar_width(window_w: f32) -> f32 {
    (window_w * 0.2).clamp(SIDEBAR_W.0, SIDEBAR_W.1)
}

pub fn panel(_: &Theme) -> container::Style {
    container::Style {
        background: Some(p().panel_bg.into()),
        text_color: Some(p().text),
        ..container::Style::default()
    }
}

/// Right-hand detail panel: a soft shadow separates it from the list.
pub fn detail_panel(_: &Theme) -> container::Style {
    container::Style {
        background: Some(p().panel_bg.into()),
        text_color: Some(p().text),
        shadow: Shadow {
            color: p().shadow,
            offset: Vector::new(-1.0, 0.0),
            blur_radius: 8.0,
        },
        ..container::Style::default()
    }
}

pub fn app_bg(_: &Theme) -> container::Style {
    container::Style {
        background: Some(p().app_bg.into()),
        text_color: Some(p().text),
        ..container::Style::default()
    }
}

pub fn bordered_box(_: &Theme) -> container::Style {
    container::Style {
        border: Border {
            color: p().border,
            width: 1.0,
            radius: BLOCK_RADIUS.into(),
        },
        ..container::Style::default()
    }
}

pub fn block_header(_: &Theme) -> container::Style {
    container::Style {
        background: Some(p().block_header_bg.into()),
        text_color: Some(p().text_muted),
        ..container::Style::default()
    }
}

pub fn filled(bg: Color) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(bg.into()),
        ..container::Style::default()
    }
}

/// Ref label: outlined or filled pill.
pub fn label(color: Color, filled: bool) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: filled.then_some(Background::Color(color)),
        border: Border {
            color,
            width: 1.0,
            radius: LABEL_RADIUS.into(),
        },
        text_color: Some(if filled { p().primary_text } else { color }),
        ..container::Style::default()
    }
}

/// Relative luminance of a colour (WCAG 2), alpha ignored.
pub(crate) fn luminance(c: Color) -> f32 {
    let lin = |v: f32| {
        if v <= 0.040_45 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(c.r) + 0.7152 * lin(c.g) + 0.0722 * lin(c.b)
}

/// WCAG 2 contrast ratio of two colours, from 1 to 21.
pub(crate) fn contrast(a: Color, b: Color) -> f32 {
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

/// Least contrast of the count badge text (WCAG AA, normal text).
pub(crate) const BADGE_CONTRAST: f32 = 4.5;
/// Height (and least width) of the count badge.
pub(crate) const BADGE_H: f32 = 16.0;
/// Text size of the count badge.
pub(crate) const BADGE_TEXT: f32 = 11.0;

/// Count badge colours (background, text) in `pal`: amber `tag`, or red
/// `del` when files are conflicted, under `primary_text`. A background too
/// close to the text is moved away from it (towards white under a dark
/// text, black under a light one) just enough to reach `BADGE_CONTRAST`;
/// only Monokai's `del` needs it (see docs/DECISIONS.md).
pub(crate) fn badge_colors(pal: &Palette, conflict: bool) -> (Color, Color) {
    let fg = pal.primary_text;
    let bg = if conflict { pal.del } else { pal.tag };
    if contrast(bg, fg) >= BADGE_CONTRAST {
        return (bg, fg);
    }
    let away = if luminance(fg) < 0.5 {
        Color::WHITE
    } else {
        Color::BLACK
    };
    let bg = (1..=20)
        .map(|i| mix(bg, away, i as f32 * 0.05))
        .find(|c| contrast(*c, fg) >= BADGE_CONTRAST)
        .unwrap_or(away);
    (bg, fg)
}

/// Conflict count of the "Uncommitted changes" row (T-015): `del`, moved
/// away from the row backgrounds of its state (towards white on a dark
/// theme, black on a light one) just enough to read at `BADGE_CONTRAST` on
/// each of them (plain and hovered).
pub(crate) fn wip_conflict_color(pal: &Palette, selected: bool) -> Color {
    let backs = if selected {
        [pal.selected_bg, pal.selected_hover_bg]
    } else {
        [pal.app_bg, pal.hover_bg]
    };
    let readable = |c: Color| backs.iter().all(|b| contrast(c, *b) >= BADGE_CONTRAST);
    if readable(pal.del) {
        return pal.del;
    }
    let away = if luminance(pal.app_bg) < 0.5 {
        Color::WHITE
    } else {
        Color::BLACK
    };
    (1..=20)
        .map(|i| mix(pal.del, away, i as f32 * 0.05))
        .find(|c| readable(*c))
        .unwrap_or(away)
}

/// Count badge (changed files of the "Changes" button): amber, red when
/// files are conflicted.
pub(crate) fn count_badge(conflict: bool) -> impl Fn(&Theme) -> container::Style {
    move |_| {
        let (bg, fg) = badge_colors(p(), conflict);
        container::Style {
            background: Some(bg.into()),
            border: Border {
                radius: LABEL_RADIUS.into(),
                ..Border::default()
            },
            text_color: Some(fg),
            ..container::Style::default()
        }
    }
}

pub fn divider(_: &Theme) -> container::Style {
    container::Style {
        background: Some(p().border.into()),
        ..container::Style::default()
    }
}

pub fn tooltip_box(_: &Theme) -> container::Style {
    container::Style {
        background: Some(p().button_bg.into()),
        border: Border {
            color: p().control_border,
            width: 1.0,
            radius: RADIUS.into(),
        },
        text_color: Some(p().text),
        ..container::Style::default()
    }
}

/// Secondary button (Fetch, Pull, Rechercher, icons).
pub fn button_secondary(_: &Theme, status: button::Status) -> button::Style {
    let (bg, text, border) = match status {
        button::Status::Hovered => (p().button_hover_bg, p().text, p().control_border_hover),
        button::Status::Pressed => (p().button_pressed_bg, p().text, p().control_border_hover),
        button::Status::Disabled => (p().button_bg, alpha(p().text, 0.45), p().control_border),
        button::Status::Active => (p().button_bg, p().text, p().control_border),
    };
    button::Style {
        background: Some(bg.into()),
        text_color: text,
        border: Border {
            color: border,
            width: 1.0,
            radius: RADIUS.into(),
        },
        shadow: Shadow::default(),
        snap: true,
    }
}

/// Primary button (Push). Disabled, it stays a tinted outline so that it does
/// not become the loudest element of the bar.
pub fn button_primary(_: &Theme, status: button::Status) -> button::Style {
    let (bg, text, border) = if status == button::Status::Disabled {
        (
            alpha(p().primary, 0.12),
            alpha(p().primary, 0.7),
            alpha(p().primary, 0.35),
        )
    } else {
        (p().primary, p().primary_text, p().primary)
    };
    button::Style {
        background: Some(bg.into()),
        text_color: text,
        border: Border {
            color: border,
            width: 1.0,
            radius: RADIUS.into(),
        },
        shadow: Shadow::default(),
        snap: true,
    }
}

/// "Cancel" of what runs: outlined in the primary colour, to be found at once.
pub fn button_cancel(theme: &Theme, status: button::Status) -> button::Style {
    let base = button_secondary(theme, status);
    if status == button::Status::Disabled {
        return base;
    }
    button::Style {
        // Nearer to the text colour: small print, readable on light themes.
        text_color: mix(p().primary, p().text, 0.25),
        border: Border {
            color: p().primary,
            ..base.border
        },
        ..base
    }
}

/// Destructive confirmation (delete a worktree): filled in the deletion red.
pub fn button_danger(_: &Theme, status: button::Status) -> button::Style {
    let bg = match status {
        button::Status::Hovered | button::Status::Pressed => mix(p().del, p().text, 0.15),
        button::Status::Disabled => alpha(p().del, 0.4),
        button::Status::Active => p().del,
    };
    button::Style {
        background: Some(bg.into()),
        text_color: p().primary_text,
        border: Border {
            color: bg,
            width: 1.0,
            radius: RADIUS.into(),
        },
        shadow: Shadow::default(),
        snap: true,
    }
}

/// Toolbar toggle (Rechercher): secondary button, "pressed" while active.
pub fn button_toggle(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| {
        if !active {
            return button_secondary(theme, status);
        }
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            background: Some(
                if hovered {
                    p().selected_hover_bg
                } else {
                    p().selected_bg
                }
                .into(),
            ),
            text_color: p().text,
            border: Border {
                color: p().selected_border,
                width: 1.0,
                radius: RADIUS.into(),
            },
            shadow: Shadow::default(),
            snap: true,
        }
    }
}

/// Frame of a segmented control (`ui::segmented`): one light background
/// for all its choices, no border (in a narrow header band, a frame stacked
/// with the band's lines and the chosen cell's outline looked overloaded).
pub fn segmented_frame(_: &Theme) -> container::Style {
    container::Style {
        background: Some(p().button_bg.into()),
        border: Border {
            radius: RADIUS.into(),
            ..Border::default()
        },
        ..container::Style::default()
    }
}

/// One cell of a segmented control: the chosen one filled and outlined in
/// the selection colours (as `button_toggle`), the others flat in the frame.
pub fn button_segment(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        let (background, text_color, border) = if active {
            (
                Some(
                    if hovered {
                        p().selected_hover_bg
                    } else {
                        p().selected_bg
                    }
                    .into(),
                ),
                p().text,
                Border {
                    color: p().selected_border,
                    width: 1.0,
                    radius: RADIUS.into(),
                },
            )
        } else {
            (
                hovered.then(|| p().button_hover_bg.into()),
                if hovered { p().text } else { p().text_2 },
                Border {
                    radius: RADIUS.into(),
                    ..Border::default()
                },
            )
        };
        button::Style {
            background,
            text_color,
            border,
            shadow: Shadow::default(),
            snap: true,
        }
    }
}

/// Filter chip / active toggle.
pub fn button_chip(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        let (bg, border) = if active {
            (
                if hovered {
                    p().selected_hover_bg
                } else {
                    p().selected_bg
                },
                p().selected_border,
            )
        } else if hovered {
            (p().hover_bg, p().control_border)
        } else {
            (Color::TRANSPARENT, p().control_border)
        };
        button::Style {
            background: Some(bg.into()),
            text_color: p().text,
            border: Border {
                color: border,
                width: 1.0,
                radius: RADIUS.into(),
            },
            shadow: Shadow::default(),
            snap: true,
        }
    }
}

/// Flat list item (sidebar, files) and flat icon button (✕).
pub fn button_item(selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        let bg = row_bg(selected, hovered);
        let border = Border {
            color: if selected {
                p().selected_border
            } else {
                Color::TRANSPARENT
            },
            width: if selected { 1.0 } else { 0.0 },
            radius: RADIUS.into(),
        };
        button::Style {
            background: bg.map(Into::into),
            text_color: p().text,
            border,
            shadow: Shadow::default(),
            snap: true,
        }
    }
}

/// Action icon over a list row (open, discard, stage): no background until
/// hovered, then a veil that shows on any row colour.
pub fn button_row_action(_: &Theme, status: button::Status) -> button::Style {
    let bg = match status {
        button::Status::Hovered | button::Status::Pressed => Some(alpha(p().text, 0.12)),
        _ => None,
    };
    button::Style {
        background: bg.map(Into::into),
        text_color: p().text_2,
        border: Border {
            radius: RADIUS.into(),
            ..Border::default()
        },
        shadow: Shadow::default(),
        snap: true,
    }
}

/// Background of a list row: shared by the commit rows, the items and the
/// graph canvas (node outlines must match the row behind them).
pub fn row_bg(selected: bool, hovered: bool) -> Option<Color> {
    match (selected, hovered) {
        (true, true) => Some(p().selected_hover_bg),
        (true, false) => Some(p().selected_bg),
        (false, true) => Some(p().hover_bg),
        (false, false) => None,
    }
}

/// Commit list row.
pub fn button_row(selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            background: row_bg(selected, hovered).map(Into::into),
            text_color: p().text,
            border: if selected {
                Border {
                    color: p().selected_border,
                    width: 1.0,
                    radius: 0.0.into(),
                }
            } else {
                Border::default()
            },
            shadow: Shadow::default(),
            snap: true,
        }
    }
}

/// Text-only button in `color` ("Rules ›" under the commit subject, whose
/// colour says how the rules apply): the link's hover for a link, the main
/// text's for the others.
pub fn button_text(color: Color) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        let text_color = match hovered {
            true if color == p().link => p().link_hover,
            true => p().text,
            false => color,
        };
        button::Style {
            background: None,
            text_color,
            border: Border::default(),
            shadow: Shadow::default(),
            snap: true,
        }
    }
}

/// Text-only button used for links (parents).
pub fn button_link(_: &Theme, status: button::Status) -> button::Style {
    let color = match status {
        button::Status::Hovered => p().link_hover,
        button::Status::Pressed => p().link_pressed,
        _ => p().link,
    };
    button::Style {
        background: None,
        text_color: color,
        border: Border::default(),
        shadow: Shadow::default(),
        snap: true,
    }
}

pub fn input(focused_border: Color) -> impl Fn(&Theme, text_input::Status) -> text_input::Style {
    move |_, status| {
        let border = match status {
            text_input::Status::Focused { .. } => focused_border,
            text_input::Status::Hovered => p().control_border_hover,
            _ => p().control_border,
        };
        text_input::Style {
            background: p().app_bg.into(),
            border: Border {
                color: border,
                width: 1.0,
                radius: RADIUS.into(),
            },
            icon: p().text_muted,
            placeholder: p().text_muted,
            value: p().text,
            selection: alpha(p().link, 0.35),
        }
    }
}

/// `input` holding a value that cannot be used (rules editor, T-017): a red
/// (`del`) border once the field is left, never while typing in it.
pub fn input_invalid(invalid: bool) -> impl Fn(&Theme, text_input::Status) -> text_input::Style {
    move |t, status| {
        let mut style = input(p().link)(t, status);
        if invalid && !matches!(status, text_input::Status::Focused { .. }) {
            style.border.color = p().del;
        }
        style
    }
}

/// Git console prompt: no box, the text sits on the panel.
pub fn console_input(_: &Theme, _: text_input::Status) -> text_input::Style {
    text_input::Style {
        background: Color::TRANSPARENT.into(),
        border: Border::default(),
        icon: p().text_muted,
        placeholder: p().text_muted,
        value: p().text,
        selection: alpha(p().link, 0.35),
    }
}

/// Multi-line field (commit and pull request descriptions), like `input`.
pub fn editor_style(_: &Theme, status: text_editor::Status) -> text_editor::Style {
    let border = match status {
        text_editor::Status::Focused { .. } => p().link,
        text_editor::Status::Hovered => p().control_border_hover,
        _ => p().control_border,
    };
    text_editor::Style {
        background: p().app_bg.into(),
        border: Border {
            color: border,
            width: 1.0,
            radius: RADIUS.into(),
        },
        placeholder: p().text_muted,
        value: p().text,
        selection: alpha(p().link, 0.35),
    }
}

/// Output of the git console: text that can be selected, nothing around it.
pub fn console_output(_: &Theme, _: text_editor::Status) -> text_editor::Style {
    text_editor::Style {
        background: Color::TRANSPARENT.into(),
        border: Border::default(),
        placeholder: p().text_muted,
        value: p().text_2,
        selection: alpha(p().link, 0.35),
    }
}

pub fn pick_list_style(_: &Theme, status: pick_list::Status) -> pick_list::Style {
    let border = match status {
        pick_list::Status::Active => p().control_border,
        pick_list::Status::Hovered => p().control_border_hover,
        pick_list::Status::Opened { .. } => p().selected_border,
    };
    pick_list::Style {
        text_color: p().text,
        placeholder_color: p().text_muted,
        handle_color: p().text_muted,
        background: p().app_bg.into(),
        border: Border {
            color: border,
            width: 1.0,
            radius: RADIUS.into(),
        },
    }
}

/// Button that opens a menu (themes, status bar): drawn like a list, its
/// border highlighted while the menu is open.
pub fn dropdown(open: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let border = if open {
            p().selected_border
        } else if matches!(status, button::Status::Hovered | button::Status::Pressed) {
            p().control_border_hover
        } else {
            p().control_border
        };
        button::Style {
            background: Some(p().app_bg.into()),
            text_color: p().text,
            border: Border {
                color: border,
                width: 1.0,
                radius: RADIUS.into(),
            },
            shadow: Shadow::default(),
            snap: true,
        }
    }
}

/// Floating menu (themes): panel colour, border, and a shadow that lifts it
/// off the screen below.
pub fn menu_box(_: &Theme) -> container::Style {
    container::Style {
        background: Some(p().panel_bg.into()),
        border: Border {
            color: p().control_border,
            width: 1.0,
            radius: BLOCK_RADIUS.into(),
        },
        shadow: Shadow {
            color: p().shadow,
            offset: Vector::new(0.0, 6.0),
            blur_radius: 18.0,
        },
        ..container::Style::default()
    }
}

pub fn checkbox_style(_: &Theme, status: checkbox::Status) -> checkbox::Style {
    let disabled = matches!(status, checkbox::Status::Disabled { .. });
    let (checked, hovered) = match status {
        checkbox::Status::Active { is_checked } | checkbox::Status::Disabled { is_checked } => {
            (is_checked, false)
        }
        checkbox::Status::Hovered { is_checked } => (is_checked, true),
    };
    checkbox::Style {
        background: if checked { p().selected_bg } else { p().app_bg }.into(),
        icon_color: p().link,
        border: Border {
            color: match (checked, hovered) {
                _ if disabled => alpha(p().control_border, 0.5),
                (true, _) => p().selected_border,
                (false, true) => p().control_border_hover,
                (false, false) => p().control_border,
            },
            width: 1.0,
            radius: RADIUS.into(),
        },
        text_color: Some(if disabled { p().text_muted } else { p().text_2 }),
    }
}

/// Line-number gutter of a changed line in the Modifications diff: `None`
/// keeps the green / red gutter; hovered, a blue veil; picked, solid blue.
pub fn pick_gutter(picked: bool, hovered: bool) -> Option<Color> {
    match (picked, hovered) {
        (false, false) => None,
        (false, true) => Some(alpha(p().link, 0.16)),
        (true, false) => Some(mix(p().panel_bg, p().link, 0.32)),
        (true, true) => Some(mix(p().panel_bg, p().link, 0.42)),
    }
}

/// That gutter as a button: it lights up under the cursor.
pub fn button_pick_gutter(picked: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        button::Style {
            background: pick_gutter(picked, hovered).map(Background::Color),
            text_color: p().text,
            border: Border::default(),
            shadow: Shadow::default(),
            snap: true,
        }
    }
}

/// Vertical scrollbar of every list: 8 px wide, 6 px scroller, floating.
pub fn vertical_scrollbar() -> scrollable::Direction {
    scrollable::Direction::Vertical(
        scrollable::Scrollbar::new()
            .width(8)
            .scroller_width(6)
            .margin(2),
    )
}

/// Thin floating scrollbar: no rail, a 6 px scroller that lightens on hover.
pub fn scroll_style(theme: &Theme, status: scrollable::Status) -> scrollable::Style {
    let active = match status {
        scrollable::Status::Hovered {
            is_vertical_scrollbar_hovered,
            ..
        } => is_vertical_scrollbar_hovered,
        scrollable::Status::Dragged {
            is_vertical_scrollbar_dragged,
            ..
        } => is_vertical_scrollbar_dragged,
        scrollable::Status::Active { .. } => false,
    };
    let rail = scrollable::Rail {
        background: None,
        border: Border::default(),
        scroller: scrollable::Scroller {
            background: if active {
                p().scroller_hover
            } else {
                p().scroller
            }
            .into(),
            border: Border {
                radius: RADIUS.into(),
                ..Border::default()
            },
        },
    };
    scrollable::Style {
        vertical_rail: rail,
        horizontal_rail: rail,
        ..scrollable::default(theme, status)
    }
}

pub fn app_theme() -> Theme {
    Theme::custom(
        "oxtree".to_string(),
        iced::theme::Palette {
            background: p().app_bg,
            text: p().text,
            primary: p().link,
            success: p().add,
            warning: p().tag,
            danger: p().del,
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_groups_list_every_theme_once() {
        let mut flat: Vec<ThemeName> = ThemeName::GROUPS
            .iter()
            .flat_map(|(_, _, g)| g.iter().copied())
            .collect();
        assert_eq!(flat.len(), ThemeName::ALL.len());
        flat.sort_by_key(|t| t.index());
        assert_eq!(flat, ThemeName::ALL);
    }

    #[test]
    fn step_stops_at_the_ends() {
        let order = ThemeName::menu_order();
        let first = order[0];
        let last = order[order.len() - 1];
        assert_eq!(first.step(&order, -1), first);
        assert_eq!(last.step(&order, 1), last);
        assert_eq!(first.step(&order, 1), order[1]);
    }

    #[test]
    fn soft_family_holds_matcha_and_sakura() {
        let (_, _, soft) = ThemeName::GROUPS
            .iter()
            .find(|(_, fr, _)| *fr == "Doux")
            .copied()
            .expect("a « Doux » family");
        assert_eq!(
            soft,
            [
                ThemeName::Sand,
                ThemeName::Lavender,
                ThemeName::Matcha,
                ThemeName::Sakura,
                ThemeName::Slate,
                ThemeName::Nord,
            ]
        );
    }

    #[test]
    fn contrast_matches_wcag() {
        assert!((contrast(Color::BLACK, Color::WHITE) - 21.0).abs() < 0.01);
        assert!((contrast(rgb(0x77_7777), rgb(0xFF_FFFF)) - 4.48).abs() < 0.01);
    }

    #[test]
    fn wip_conflicts_are_readable_on_every_row_background() {
        for t in ThemeName::ALL {
            let pal = t.palette();
            for (name, selected, bg) in [
                ("app", false, pal.app_bg),
                ("hover", false, pal.hover_bg),
                ("selected", true, pal.selected_bg),
                ("selected hover", true, pal.selected_hover_bg),
            ] {
                let ratio = contrast(wip_conflict_color(pal, selected), bg);
                assert!(ratio >= BADGE_CONTRAST, "{t}: {name} {ratio:.2}");
            }
        }
    }

    #[test]
    fn wip_ring_has_regular_dashes() {
        let [dash, gap] = wip_ring_dash(WIP_R);
        let turn = (dash + gap) * WIP_DASHES;
        assert!((turn - std::f32::consts::TAU * WIP_R).abs() < 1e-3);
        assert!((dash / (dash + gap) - 0.55).abs() < 1e-4);
    }

    #[test]
    fn badge_text_is_readable_in_every_theme() {
        for t in ThemeName::ALL {
            let pal = t.palette();
            // The amber badge keeps the palette's own colours.
            let ratio = contrast(pal.primary_text, pal.tag);
            assert!(ratio >= BADGE_CONTRAST, "{t}: tag {ratio:.2}");
            assert_eq!(badge_colors(pal, false), (pal.tag, pal.primary_text));
            let (bg, fg) = badge_colors(pal, true);
            let ratio = contrast(bg, fg);
            assert!(ratio >= BADGE_CONTRAST, "{t}: conflict {ratio:.2}");
            // `del` is adjusted only where it is too close to the text:
            // Monokai's pink (4.38:1).
            let raw = contrast(pal.primary_text, pal.del) >= BADGE_CONTRAST;
            assert_eq!(raw, bg == pal.del, "{t}");
            assert_eq!(raw, t != ThemeName::Monokai, "{t}");
        }
    }

    /// Commit rule problems: a red (`del`) or amber (`tag`) mark next to
    /// the Commit button, and the red border of a field; graphics that must
    /// reach 3:1 (WCAG 1.4.11) on the panel and in the field.
    #[test]
    fn rule_marks_are_visible_in_every_theme() {
        for t in ThemeName::ALL {
            let pal = t.palette();
            for (name, c) in [("del", pal.del), ("tag", pal.tag)] {
                for (bg_name, bg) in [("panel", pal.panel_bg), ("field", pal.app_bg)] {
                    let ratio = contrast(bg, c);
                    assert!(ratio >= 3.0, "{t}: {name} on {bg_name} {ratio:.2}");
                }
            }
        }
    }

    #[test]
    fn theme_index_is_its_place_in_all() {
        for (i, t) in ThemeName::ALL.into_iter().enumerate() {
            assert_eq!(usize::from(t.index()), i, "{t}");
            set_theme(t);
            assert_eq!(current_theme(), t);
        }
        set_theme(ThemeName::Classic);
    }
}
