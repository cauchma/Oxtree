//! Small vector icons drawn with `canvas` (no image or SVG dependency).

use iced::mouse;
use iced::widget::canvas::{self, Frame, Geometry, Path, Stroke};
use iced::widget::{Canvas, canvas as make_canvas};
use iced::{Color, Point, Rectangle, Renderer, Size, Theme};

use crate::theme;

#[derive(Debug, Clone, Copy)]
pub enum Icon {
    /// oxtree logo: three nodes and a branch.
    Logo,
    /// Two overlapping rectangles.
    Copy,
    /// Filled (local) or hollow (remote) dot.
    Dot {
        color: Color,
        filled: bool,
    },
    /// Tag diamond.
    Tag,
    /// Stash box.
    Stash,
    /// Branch symbol for the current branch button.
    Branch,
    /// Two arrows, top one right, bottom one left: swap (merge bar).
    Swap(Color),
    /// Inverted "Y" with an arrow: two lines joining into one (merge), in
    /// that colour (muted when disabled).
    Merge(Color),
    /// Magnifier (circle and handle): search, in that colour.
    Search(Color),
    /// Window with a left panel (show/hide the branches pane).
    Sidebar,
    /// Four corners pointing out (full-window diff).
    Expand,
    /// Small "v": opens a list (project switcher).
    Chevron,
    /// Arrow to the left: back to the graph.
    Back,
    /// Small ">": a folded folder.
    ChevronRight,
    /// Folder outline (tree of changed files).
    Folder,
    /// Small "^": opens a menu upwards (themes, status bar).
    ChevronUp,
    /// Tick: the current item of a menu.
    Check,
    /// A page with a folded corner, tinted by file type (`file_icon`).
    File(Color),
    /// Page with an arrow going out of it: open the file (VS Code's
    /// "Open File").
    OpenFile,
    /// `OpenFile` muted: the file cannot be opened.
    OpenFileOff,
    /// Arrow turning back to the left: discard the changes.
    Discard,
    /// `Discard`, `Plus`, `Minus` muted: not now (a commit runs).
    DiscardOff,
    PlusOff,
    MinusOff,
    /// "+": stage.
    Plus,
    /// "−": unstage.
    Minus,
    /// A page with a "+" over a "−": the working tree changes (the
    /// "Changes" button and the "Uncommitted changes" row), in that colour.
    Changes(Color),
    /// Files one under another (List of the Changes screen).
    List(Color),
    /// Files grouped by folder (Tree of the Changes screen).
    Tree(Color),
    /// Cog wheel: the "Settings" screen.
    Gear,
    /// A broken commit rule: a circled ✕ (error) or a triangle with "!"
    /// (warning), in `color`: the shape tells them apart, not the hue.
    Problem {
        warning: bool,
        color: Color,
    },
    /// Prompt ">_" (git console), in that colour.
    Terminal(Color),
    /// Four corners pointing in (leave full window).
    Collapse,
}

/// Icon of a file of the changed files list, by type (issue #13): one hue
/// per family, those of the languages' usual colours (GitHub, editors).
pub fn file_icon(path: &str) -> Icon {
    let name = path.rsplit('/').next().unwrap_or(path).to_ascii_lowercase();
    let ext = name.rsplit_once('.').map_or("", |(_, e)| e);
    let hex = match (name.as_str(), ext) {
        ("cargo.lock" | "package-lock.json" | "yarn.lock", _) | (_, "lock") => 0x8B_8B8B,
        ("dockerfile", _) => 0x38_4D54,
        (_, "rs") => 0xDE_A584,
        (_, "md" | "markdown" | "txt" | "rst") => 0x51_9ABA,
        (_, "toml" | "ini" | "cfg" | "conf" | "iss") => 0x9C_6F4F,
        (_, "json" | "jsonc") => 0xCB_CB41,
        (_, "yml" | "yaml") => 0xCB_4B4B,
        (_, "js" | "mjs" | "cjs" | "jsx") => 0xE8_D44D,
        (_, "ts" | "tsx") => 0x31_78C6,
        (_, "py") => 0x35_72A5,
        (_, "html" | "htm" | "xml") => 0xE3_4C26,
        (_, "css" | "scss" | "sass" | "less") => 0xA0_74C4,
        (_, "sh" | "bash" | "zsh" | "ps1" | "bat" | "cmd") => 0x89_E051,
        (_, "c" | "h" | "cpp" | "hpp" | "cc") => 0x55_8BD0,
        (_, "cs") => 0x5C_9E5A,
        (_, "java" | "kt") => 0xB0_7219,
        (_, "go") => 0x00_ADD8,
        (_, "png" | "jpg" | "jpeg" | "gif" | "svg" | "ico" | "webp" | "bmp") => 0xC0_6FB8,
        (_, "ttf" | "otf" | "woff" | "woff2") => 0xD4_8A3A,
        _ => return Icon::File(theme::p().text_muted),
    };
    Icon::File(theme::rgb(hex))
}

impl<Message> canvas::Program<Message> for Icon {
    type State = ();

    fn draw(
        &self,
        _: &(),
        renderer: &Renderer,
        _: &Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        let s = bounds.width.min(bounds.height) / 24.0;
        let p = |x: f32, y: f32| Point::new(x * s, y * s);
        let stroke = |c: Color, w: f32| Stroke::default().with_color(c).with_width(w * s);
        match *self {
            Icon::Logo => {
                let c = theme::p().primary;
                frame.stroke(&Path::circle(p(6.0, 5.0), 2.5 * s), stroke(c, 2.0));
                frame.stroke(&Path::circle(p(6.0, 19.0), 2.5 * s), stroke(c, 2.0));
                frame.stroke(&Path::circle(p(18.0, 9.0), 2.5 * s), stroke(c, 2.0));
                frame.stroke(&Path::line(p(6.0, 7.5), p(6.0, 16.5)), stroke(c, 2.0));
                let curve = Path::new(|b| {
                    b.move_to(p(18.0, 11.5));
                    b.bezier_curve_to(p(18.0, 15.5), p(12.0, 14.5), p(6.0, 16.5));
                });
                frame.stroke(&curve, stroke(c, 2.0));
            }
            Icon::Branch => {
                // Same shape as the logo (trunk + branch joining it), in the
                // interface colour: two dots and a line read as ":".
                let c = theme::p().text_2;
                frame.stroke(&Path::circle(p(6.0, 5.0), 2.5 * s), stroke(c, 2.0));
                frame.stroke(&Path::circle(p(6.0, 19.0), 2.5 * s), stroke(c, 2.0));
                frame.stroke(&Path::circle(p(18.0, 8.0), 2.5 * s), stroke(c, 2.0));
                frame.stroke(&Path::line(p(6.0, 7.5), p(6.0, 16.5)), stroke(c, 2.0));
                let curve = Path::new(|b| {
                    b.move_to(p(18.0, 10.5));
                    b.bezier_curve_to(p(18.0, 14.5), p(12.0, 13.5), p(6.0, 15.5));
                });
                frame.stroke(&curve, stroke(c, 2.0));
            }
            Icon::Swap(c) => {
                frame.stroke(&Path::line(p(5.0, 8.0), p(19.0, 8.0)), stroke(c, 2.0));
                let top = Path::new(|b| {
                    b.move_to(p(15.0, 4.0));
                    b.line_to(p(19.0, 8.0));
                    b.line_to(p(15.0, 12.0));
                });
                frame.stroke(&top, stroke(c, 2.0));
                frame.stroke(&Path::line(p(19.0, 16.0), p(5.0, 16.0)), stroke(c, 2.0));
                let bottom = Path::new(|b| {
                    b.move_to(p(9.0, 12.0));
                    b.line_to(p(5.0, 16.0));
                    b.line_to(p(9.0, 20.0));
                });
                frame.stroke(&bottom, stroke(c, 2.0));
            }
            Icon::Merge(c) => {
                let lines = Path::new(|b| {
                    b.move_to(p(6.0, 4.0));
                    b.line_to(p(12.0, 12.0));
                    b.move_to(p(18.0, 4.0));
                    b.line_to(p(12.0, 12.0));
                    b.line_to(p(12.0, 20.0));
                });
                frame.stroke(&lines, stroke(c, 2.0));
                let head = Path::new(|b| {
                    b.move_to(p(9.0, 17.0));
                    b.line_to(p(12.0, 20.0));
                    b.line_to(p(15.0, 17.0));
                });
                frame.stroke(&head, stroke(c, 2.0));
            }
            Icon::Search(c) => {
                // Handle from the circle edge (11 + 6.5 / √2) to the corner.
                frame.stroke(&Path::circle(p(11.0, 11.0), 6.5 * s), stroke(c, 2.0));
                frame.stroke(&Path::line(p(15.6, 15.6), p(20.5, 20.5)), stroke(c, 2.0));
            }
            Icon::Chevron => {
                let v = Path::new(|b| {
                    b.move_to(p(6.0, 9.0));
                    b.line_to(p(12.0, 15.0));
                    b.line_to(p(18.0, 9.0));
                });
                frame.stroke(&v, stroke(theme::p().text_muted, 2.0));
            }
            Icon::ChevronRight => {
                let v = Path::new(|b| {
                    b.move_to(p(9.0, 6.0));
                    b.line_to(p(15.0, 12.0));
                    b.line_to(p(9.0, 18.0));
                });
                frame.stroke(&v, stroke(theme::p().text_muted, 2.0));
            }
            Icon::ChevronUp => {
                let v = Path::new(|b| {
                    b.move_to(p(6.0, 15.0));
                    b.line_to(p(12.0, 9.0));
                    b.line_to(p(18.0, 15.0));
                });
                frame.stroke(&v, stroke(theme::p().text_muted, 2.0));
            }
            Icon::Check => {
                let v = Path::new(|b| {
                    b.move_to(p(5.0, 12.5));
                    b.line_to(p(10.0, 17.5));
                    b.line_to(p(19.0, 7.0));
                });
                frame.stroke(&v, stroke(theme::p().link, 2.4));
            }
            Icon::Folder => {
                let f = Path::new(|b| {
                    b.move_to(p(3.0, 6.0));
                    b.line_to(p(9.0, 6.0));
                    b.line_to(p(11.0, 8.0));
                    b.line_to(p(21.0, 8.0));
                    b.line_to(p(21.0, 19.0));
                    b.line_to(p(3.0, 19.0));
                    b.close();
                });
                frame.stroke(&f, stroke(theme::p().text_muted, 1.6));
            }
            Icon::File(c) => {
                let page = Path::new(|b| {
                    b.move_to(p(5.0, 3.0));
                    b.line_to(p(14.0, 3.0));
                    b.line_to(p(19.0, 8.0));
                    b.line_to(p(19.0, 21.0));
                    b.line_to(p(5.0, 21.0));
                    b.close();
                });
                frame.fill(&page, theme::alpha(c, 0.22));
                frame.stroke(&page, stroke(c, 1.8));
                let fold = Path::new(|b| {
                    b.move_to(p(14.0, 3.0));
                    b.line_to(p(14.0, 8.0));
                    b.line_to(p(19.0, 8.0));
                });
                frame.stroke(&fold, stroke(c, 1.5));
            }
            Icon::OpenFile | Icon::OpenFileOff => {
                let c = if matches!(self, Icon::OpenFileOff) {
                    theme::p().text_muted
                } else {
                    theme::p().text_2
                };
                // Page open on its right side, the arrow leaving through it.
                let page = Path::new(|b| {
                    b.move_to(p(17.0, 8.0));
                    b.line_to(p(17.0, 3.0));
                    b.line_to(p(4.0, 3.0));
                    b.line_to(p(4.0, 21.0));
                    b.line_to(p(17.0, 21.0));
                    b.line_to(p(17.0, 16.0));
                });
                frame.stroke(&page, stroke(c, 1.8));
                frame.stroke(&Path::line(p(9.0, 12.0), p(21.0, 12.0)), stroke(c, 1.8));
                let head = Path::new(|b| {
                    b.move_to(p(17.0, 8.0));
                    b.line_to(p(21.0, 12.0));
                    b.line_to(p(17.0, 16.0));
                });
                frame.stroke(&head, stroke(c, 1.8));
            }
            Icon::Discard | Icon::DiscardOff => {
                let c = if matches!(self, Icon::DiscardOff) {
                    theme::p().text_muted
                } else {
                    theme::p().text_2
                };
                // From the head, left, then a half turn down to the tail.
                let arc = Path::new(|b| {
                    b.move_to(p(5.0, 9.0));
                    b.line_to(p(14.0, 9.0));
                    b.bezier_curve_to(p(21.0, 9.0), p(21.0, 19.0), p(14.0, 19.0));
                    b.line_to(p(8.0, 19.0));
                });
                frame.stroke(&arc, stroke(c, 1.8));
                let head = Path::new(|b| {
                    b.move_to(p(9.0, 5.0));
                    b.line_to(p(5.0, 9.0));
                    b.line_to(p(9.0, 13.0));
                });
                frame.stroke(&head, stroke(c, 1.8));
            }
            Icon::List(c) => {
                // Three rows, each a dot and a line: files one under another.
                let line = stroke(c, 2.2).with_line_cap(canvas::LineCap::Round);
                for y in [6.0, 12.0, 18.0] {
                    frame.fill(&Path::circle(p(4.5, y), 1.4 * s), c);
                    frame.stroke(&Path::line(p(9.0, y), p(20.0, y)), line);
                }
            }
            Icon::Tree(c) => {
                // A folder line, its trunk, and two entries set in under it.
                let line = stroke(c, 2.2).with_line_cap(canvas::LineCap::Round);
                frame.stroke(&Path::line(p(3.5, 5.0), p(14.0, 5.0)), line);
                frame.stroke(&Path::line(p(6.5, 5.0), p(6.5, 18.0)), line);
                for y in [11.5, 18.0] {
                    frame.stroke(&Path::line(p(6.5, y), p(10.0, y)), line);
                    frame.stroke(&Path::line(p(13.0, y), p(20.5, y)), line);
                }
            }
            Icon::Problem { warning, color } => {
                if warning {
                    let t = Path::new(|b| {
                        b.move_to(p(12.0, 3.5));
                        b.line_to(p(21.5, 20.0));
                        b.line_to(p(2.5, 20.0));
                        b.close();
                    });
                    frame.stroke(&t, stroke(color, 1.8));
                    frame.stroke(&Path::line(p(12.0, 9.5), p(12.0, 14.5)), stroke(color, 2.0));
                    frame.fill(&Path::circle(p(12.0, 17.2), 1.2 * s), color);
                } else {
                    frame.stroke(&Path::circle(p(12.0, 12.0), 9.0 * s), stroke(color, 1.8));
                    frame.stroke(&Path::line(p(8.5, 8.5), p(15.5, 15.5)), stroke(color, 2.0));
                    frame.stroke(&Path::line(p(15.5, 8.5), p(8.5, 15.5)), stroke(color, 2.0));
                }
            }
            Icon::Plus | Icon::Minus | Icon::PlusOff | Icon::MinusOff => {
                let c = if matches!(self, Icon::PlusOff | Icon::MinusOff) {
                    theme::p().text_muted
                } else {
                    theme::p().text_2
                };
                frame.stroke(&Path::line(p(5.0, 12.0), p(19.0, 12.0)), stroke(c, 1.8));
                if matches!(self, Icon::Plus | Icon::PlusOff) {
                    frame.stroke(&Path::line(p(12.0, 5.0), p(12.0, 19.0)), stroke(c, 1.8));
                }
            }
            Icon::Changes(c) => {
                let page = Path::new(|b| {
                    b.move_to(p(5.0, 3.0));
                    b.line_to(p(14.0, 3.0));
                    b.line_to(p(19.0, 8.0));
                    b.line_to(p(19.0, 21.0));
                    b.line_to(p(5.0, 21.0));
                    b.close();
                });
                frame.stroke(&page, stroke(c, 1.8));
                frame.stroke(&Path::line(p(9.0, 10.0), p(15.0, 10.0)), stroke(c, 1.8));
                frame.stroke(&Path::line(p(12.0, 7.0), p(12.0, 13.0)), stroke(c, 1.8));
                frame.stroke(&Path::line(p(9.0, 17.0), p(15.0, 17.0)), stroke(c, 1.8));
            }
            Icon::Gear => {
                let c = theme::p().text_2;
                let center = p(12.0, 12.0);
                // Ring, hub hole, and eight short, wide teeth (filled
                // trapezoids) set on the ring: a cog, not a sun.
                frame.stroke(&Path::circle(center, 6.0 * s), stroke(c, 2.6));
                frame.stroke(&Path::circle(center, 2.2 * s), stroke(c, 1.8));
                for k in 0..8u8 {
                    let (sin, cos) = (f32::from(k) * std::f32::consts::FRAC_PI_4).sin_cos();
                    // Along the radius (u) and across it (v).
                    let at = |r: f32, w: f32| p(12.0 + r * cos - w * sin, 12.0 + r * sin + w * cos);
                    let tooth = Path::new(|b| {
                        b.move_to(at(6.5, -2.1));
                        b.line_to(at(10.0, -1.5));
                        b.line_to(at(10.0, 1.5));
                        b.line_to(at(6.5, 2.1));
                        b.close();
                    });
                    frame.fill(&tooth, c);
                }
            }
            Icon::Back => {
                let c = theme::p().text_2;
                frame.stroke(&Path::line(p(19.0, 12.0), p(5.0, 12.0)), stroke(c, 2.0));
                let head = Path::new(|b| {
                    b.move_to(p(11.0, 6.0));
                    b.line_to(p(5.0, 12.0));
                    b.line_to(p(11.0, 18.0));
                });
                frame.stroke(&head, stroke(c, 2.0));
            }
            Icon::Sidebar => {
                let c = theme::p().text_2;
                frame.stroke(
                    &Path::rounded_rectangle(
                        p(3.0, 4.0),
                        Size::new(18.0 * s, 16.0 * s),
                        (2.0 * s).into(),
                    ),
                    stroke(c, 2.0),
                );
                frame.stroke(&Path::line(p(9.0, 4.0), p(9.0, 20.0)), stroke(c, 2.0));
            }
            Icon::Expand => {
                let c = theme::p().text_2;
                let corner = |a: (f32, f32), b: (f32, f32), d: (f32, f32)| {
                    Path::new(|p_| {
                        p_.move_to(p(a.0, a.1));
                        p_.line_to(p(b.0, b.1));
                        p_.line_to(p(d.0, d.1));
                    })
                };
                for path in [
                    corner((4.0, 10.0), (4.0, 4.0), (10.0, 4.0)),
                    corner((14.0, 4.0), (20.0, 4.0), (20.0, 10.0)),
                    corner((20.0, 14.0), (20.0, 20.0), (14.0, 20.0)),
                    corner((10.0, 20.0), (4.0, 20.0), (4.0, 14.0)),
                ] {
                    frame.stroke(&path, stroke(c, 2.0));
                }
            }
            Icon::Terminal(c) => {
                let chevron = Path::new(|b| {
                    b.move_to(p(5.0, 7.0));
                    b.line_to(p(10.0, 12.0));
                    b.line_to(p(5.0, 17.0));
                });
                frame.stroke(&chevron, stroke(c, 2.2));
                frame.stroke(&Path::line(p(12.0, 17.0), p(19.0, 17.0)), stroke(c, 2.2));
            }
            Icon::Collapse => {
                let c = theme::p().text_2;
                let corner = |a: (f32, f32), b: (f32, f32), d: (f32, f32)| {
                    Path::new(|p_| {
                        p_.move_to(p(a.0, a.1));
                        p_.line_to(p(b.0, b.1));
                        p_.line_to(p(d.0, d.1));
                    })
                };
                for path in [
                    corner((4.0, 10.0), (10.0, 10.0), (10.0, 4.0)),
                    corner((14.0, 4.0), (14.0, 10.0), (20.0, 10.0)),
                    corner((20.0, 14.0), (14.0, 14.0), (14.0, 20.0)),
                    corner((10.0, 20.0), (10.0, 14.0), (4.0, 14.0)),
                ] {
                    frame.stroke(&path, stroke(c, 2.0));
                }
            }
            Icon::Copy => {
                let c = theme::p().text_2;
                frame.stroke(
                    &Path::rounded_rectangle(
                        p(9.0, 9.0),
                        Size::new(12.0 * s, 12.0 * s),
                        (2.0 * s).into(),
                    ),
                    stroke(c, 2.0),
                );
                let back = Path::new(|b| {
                    b.move_to(p(5.0, 15.0));
                    b.line_to(p(5.0, 5.0));
                    b.line_to(p(15.0, 5.0));
                });
                frame.stroke(&back, stroke(c, 2.0));
            }
            Icon::Dot { color, filled } => {
                let center = frame.center();
                if filled {
                    frame.fill(&Path::circle(center, 8.0 * s), color);
                } else {
                    frame.stroke(&Path::circle(center, 7.0 * s), stroke(color, 3.0));
                }
            }
            Icon::Tag => {
                let c = theme::p().tag;
                let diamond = Path::new(|b| {
                    b.move_to(p(3.0, 3.0));
                    b.line_to(p(12.0, 3.0));
                    b.line_to(p(21.0, 12.0));
                    b.line_to(p(12.0, 21.0));
                    b.line_to(p(3.0, 12.0));
                    b.close();
                });
                frame.stroke(&diamond, stroke(c, 2.5));
            }
            Icon::Stash => {
                let c = theme::p().text_muted;
                frame.stroke(
                    &Path::rounded_rectangle(
                        p(3.0, 4.0),
                        Size::new(18.0 * s, 16.0 * s),
                        (2.0 * s).into(),
                    ),
                    stroke(c, 2.0),
                );
                frame.stroke(&Path::line(p(3.0, 10.0), p(21.0, 10.0)), stroke(c, 2.0));
            }
        }
        vec![frame.into_geometry()]
    }
}

pub fn icon<Message: 'static>(icon: Icon, size: f32) -> Canvas<Icon, Message> {
    make_canvas(icon).width(size).height(size)
}
