//! Panel and column sizes the user can change by dragging a divider (saved
//! with the settings, `settings.ini`; a double-click on a divider restores
//! its default, the "Settings" screen restores them all).

use iced::{Point, Size};

use crate::theme;

/// A draggable divider and the size it controls.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Divider {
    /// Right edge of the branches sidebar.
    Sidebar,
    /// Left edge of the detail panel.
    Detail,
    /// Between the commit info and the diff preview, in the detail panel.
    DetailSplit,
    /// Right edge of the file list of the full-window diff.
    DiffFiles,
    /// Right edge of the graph column.
    Graph,
    /// Left edges of the author, commit and date columns (anchored right).
    Author,
    Commit,
    Date,
    /// Top edge of the git console (anchored at the bottom).
    Console,
}

impl Divider {
    /// Whether the divider moves vertically (it splits rows, not columns).
    pub fn vertical(self) -> bool {
        matches!(self, Divider::DetailSplit | Divider::Console)
    }

    /// +1 when moving the divider right / down makes the size bigger, -1 when
    /// it makes it smaller (panels and columns anchored on the right).
    fn direction(self) -> f32 {
        match self {
            Divider::Sidebar | Divider::DiffFiles | Divider::Graph | Divider::DetailSplit => 1.0,
            Divider::Detail
            | Divider::Author
            | Divider::Commit
            | Divider::Date
            | Divider::Console => -1.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sizes {
    /// `None`: a share of the window (see `theme::sidebar_width`).
    pub sidebar: Option<f32>,
    pub detail: Option<f32>,
    /// Height of the commit info and file list above the diff preview;
    /// `None`: a share of the panel.
    pub detail_top: Option<f32>,
    pub diff_files: f32,
    /// `None`: just what the visible lanes need.
    pub graph: Option<f32>,
    pub author: f32,
    pub commit: f32,
    pub date: f32,
    pub console: f32,
}

impl Default for Sizes {
    fn default() -> Self {
        Sizes {
            sidebar: None,
            detail: None,
            detail_top: None,
            diff_files: theme::DIFF_FILES_W,
            graph: None,
            author: theme::COL_AUTHOR,
            commit: theme::COL_COMMIT,
            date: theme::COL_DATE,
            console: theme::CONSOLE_H,
        }
    }
}

impl Sizes {
    pub fn set(&mut self, divider: Divider, value: f32) {
        match divider {
            Divider::Sidebar => self.sidebar = Some(value),
            Divider::Detail => self.detail = Some(value),
            Divider::DetailSplit => self.detail_top = Some(value),
            Divider::DiffFiles => self.diff_files = value,
            Divider::Graph => self.graph = Some(value),
            Divider::Author => self.author = value,
            Divider::Commit => self.commit = value,
            Divider::Date => self.date = value,
            Divider::Console => self.console = value,
        }
    }

    /// Every panel and column back to its default size ("Settings" screen).
    pub(crate) fn reset_all(&mut self) {
        *self = Sizes::default();
    }

    pub fn reset(&mut self, divider: Divider) {
        let default = Sizes::default();
        match divider {
            Divider::Sidebar => self.sidebar = default.sidebar,
            Divider::Detail => self.detail = default.detail,
            Divider::DetailSplit => self.detail_top = default.detail_top,
            Divider::DiffFiles => self.diff_files = default.diff_files,
            Divider::Graph => self.graph = default.graph,
            Divider::Author => self.author = default.author,
            Divider::Commit => self.commit = default.commit,
            Divider::Date => self.date = default.date,
            Divider::Console => self.console = default.console,
        }
    }
}

/// Allowed range of a size, for a `window` (logical px) and, for the detail
/// split, a detail panel `panel_h` px high.
pub fn bounds(divider: Divider, window: Size, panel_h: f32) -> (f32, f32) {
    let (min, max) = match divider {
        Divider::Sidebar => (180.0, 480.0),
        // The list keeps at least 360 px next to the detail panel.
        Divider::Detail => (320.0, window.width - 360.0),
        // The diff preview keeps at least 140 px.
        Divider::DetailSplit => (120.0, panel_h - 140.0),
        Divider::DiffFiles => (200.0, window.width * 0.6),
        Divider::Graph => (40.0, theme::COL_GRAPH_MAX),
        Divider::Author => (60.0, 400.0),
        Divider::Commit => (60.0, 200.0),
        Divider::Date => (70.0, 260.0),
        // Header, prompt and four lines at least; the screen above keeps
        // 220 px between the top bar and the status bar.
        Divider::Console => (
            160.0,
            window.height - theme::TOP_BAR_H - (theme::STATUS_H + 1.0) - theme::DIVIDER_HIT - 220.0,
        ),
    };
    (min, max.max(min))
}

/// A drag in progress: the size when it started and the first cursor position
/// seen (the press itself has no position).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Drag {
    pub divider: Divider,
    pub start: f32,
    pub origin: Option<Point>,
}

/// Size after moving the cursor from `origin` to `pos`, within `(min, max)`.
pub fn dragged(drag: &Drag, origin: Point, pos: Point, (min, max): (f32, f32)) -> f32 {
    let delta = if drag.divider.vertical() {
        pos.y - origin.y
    } else {
        pos.x - origin.x
    };
    (drag.start + drag.divider.direction() * delta).clamp(min, max)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drag(divider: Divider, start: f32) -> Drag {
        Drag {
            divider,
            start,
            origin: None,
        }
    }

    #[test]
    fn drag_direction_and_bounds() {
        let o = Point::new(500.0, 300.0);
        let right = Point::new(540.0, 300.0);
        let wide = (0.0, 1000.0);
        // Left-anchored: moving right grows; right-anchored: moving right shrinks.
        assert_eq!(
            dragged(&drag(Divider::Sidebar, 260.0), o, right, wide),
            300.0
        );
        assert_eq!(
            dragged(&drag(Divider::Detail, 440.0), o, right, wide),
            400.0
        );
        assert_eq!(
            dragged(&drag(Divider::Author, 150.0), o, right, wide),
            110.0
        );
        // Vertical split follows y only.
        let down = Point::new(520.0, 360.0);
        assert_eq!(
            dragged(&drag(Divider::DetailSplit, 300.0), o, down, wide),
            360.0
        );
        // Clamped.
        assert_eq!(
            dragged(&drag(Divider::Sidebar, 260.0), o, right, (180.0, 280.0)),
            280.0
        );
    }

    #[test]
    fn bounds_never_inverted() {
        let tiny = Size::new(300.0, 200.0);
        for d in [
            Divider::Sidebar,
            Divider::Detail,
            Divider::DetailSplit,
            Divider::DiffFiles,
            Divider::Graph,
            Divider::Author,
            Divider::Commit,
            Divider::Date,
            Divider::Console,
        ] {
            let (min, max) = bounds(d, tiny, 100.0);
            assert!(min <= max, "{d:?}");
        }
    }

    #[test]
    fn reset_restores_defaults() {
        let mut s = Sizes::default();
        s.set(Divider::Graph, 200.0);
        s.set(Divider::Date, 90.0);
        assert_eq!(s.graph, Some(200.0));
        s.reset(Divider::Graph);
        s.reset(Divider::Date);
        assert_eq!(s, Sizes::default());
    }

    #[test]
    fn reset_all_restores_every_size() {
        let mut s = Sizes::default();
        for (i, d) in [
            Divider::Sidebar,
            Divider::Detail,
            Divider::DetailSplit,
            Divider::DiffFiles,
            Divider::Graph,
            Divider::Author,
            Divider::Commit,
            Divider::Date,
        ]
        .into_iter()
        .enumerate()
        {
            s.set(d, 123.0 + i as f32);
        }
        assert_ne!(s, Sizes::default());
        s.reset_all();
        assert_eq!(s, Sizes::default());
    }
}
