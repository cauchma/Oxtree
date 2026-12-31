//! Draws the graph of the visible commit rows in a single canvas.
//!
//! One canvas for all the rows (laid over them with `stack`) keeps the lanes
//! continuous: with one canvas per row, fractional scale factors left a dark
//! seam at every row boundary. The canvas never captures the mouse, so clicks
//! and hover go to the rows below; it only reads the cursor to paint the
//! node of the hovered row (bigger, on a soft disc of its lane colour) and
//! its outline with the background of that row.

use std::collections::HashSet;

use iced::mouse;
use iced::widget::canvas::{self, Frame, Geometry, LineDash, Path, Stroke};
use iced::{Color, Point, Rectangle, Renderer, Size, Theme};

use crate::graph::{Row, Segment};
use crate::theme::{self, alpha, lane_color};

/// Branch emphasis: segments between commits of `chain` (or into `fork`) are bold.
pub struct Emphasis<'a> {
    pub chain: &'a HashSet<usize>,
    pub fork: Option<usize>,
    /// Also at full strength: the merge target's tip (merge bar open).
    pub also: Option<usize>,
}

/// One displayed row of the list.
pub struct LayerRow<'a> {
    pub index: usize,
    pub row: &'a Row,
    pub selected: bool,
    /// Opacity of the row (search dimming).
    pub opacity: f32,
}

/// The "Uncommitted changes" row (T-015), always first in the list.
pub struct WipNode {
    /// Top of its row in canvas coordinates: 0 when built, negative when
    /// scrolled above the built rows (its line is then cut by the clip).
    pub top: f32,
    /// Centre of HEAD's node in canvas coordinates, if HEAD is displayed
    /// (possibly below the built rows); no line without it.
    pub head_y: Option<f32>,
    /// Its lane (`Graph::wip_lane`).
    pub lane: usize,
    /// Lane colour index of HEAD.
    pub color: usize,
    pub selected: bool,
    pub opacity: f32,
    /// Its row is built (drawn, hoverable).
    pub built: bool,
}

pub struct GraphLayer<'a> {
    pub rows: Vec<LayerRow<'a>>,
    /// Canvas row of `rows[0]`: 1 when the "Uncommitted changes" row is
    /// built above it.
    pub first_slot: usize,
    pub wip: Option<WipNode>,
    pub head: Option<usize>,
    /// Left edge of the graph column and its width, in canvas coordinates.
    pub x0: f32,
    pub width: f32,
    /// Only draw the nodes (rows filtered out around them).
    pub node_only: bool,
    pub emphasis: Option<Emphasis<'a>>,
}

fn lane_x(lane: usize) -> f32 {
    theme::LANE_X0 + lane as f32 * theme::LANE_W
}

impl GraphLayer<'_> {
    /// (colour, width) for a segment of a row drawn at `opacity`.
    fn style(&self, seg: &Segment, opacity: f32) -> (Color, f32) {
        let base = lane_color(seg.color);
        match &self.emphasis {
            None => (alpha(base, opacity), theme::STROKE),
            Some(e) => {
                let on = e.chain.contains(&seg.from)
                    && (e.chain.contains(&seg.to) || e.fork == Some(seg.to));
                if on {
                    (base, theme::STROKE_BOLD)
                } else {
                    (alpha(base, theme::DIM), theme::STROKE)
                }
            }
        }
    }

    fn node_emphasized(&self, index: usize) -> bool {
        match &self.emphasis {
            None => true,
            Some(e) => e.chain.contains(&index) || e.fork == Some(index) || e.also == Some(index),
        }
    }

    fn draw_edges(&self, frame: &mut Frame, r: &LayerRow<'_>, top: f32) {
        let h = theme::ROW_H;
        let mid = top + h / 2.0;
        let bottom = top + h;
        let row = r.row;
        let x = |lane: usize| self.x0 + lane_x(lane);
        // Line opacity follows the row only without a highlighted branch.
        let opacity = if self.emphasis.is_some() {
            1.0
        } else {
            r.opacity
        };
        let stroke =
            |(color, width): (Color, f32)| Stroke::default().with_color(color).with_width(width);

        for seg in &row.passing {
            frame.stroke(
                &Path::line(
                    Point::new(x(seg.lane), top),
                    Point::new(x(seg.lane), bottom),
                ),
                stroke(self.style(seg, opacity)),
            );
        }
        if let Some(seg) = &row.top {
            frame.stroke(
                &Path::line(Point::new(x(row.lane), top), Point::new(x(row.lane), mid)),
                stroke(self.style(seg, opacity)),
            );
        }
        for seg in &row.converging {
            let (xs, xe) = (x(seg.lane), x(row.lane));
            let path = Path::new(|b| {
                b.move_to(Point::new(xs, top));
                b.bezier_curve_to(
                    Point::new(xs, bottom - 24.0),
                    Point::new(xe, bottom - 28.0),
                    Point::new(xe, mid),
                );
            });
            frame.stroke(&path, stroke(self.style(seg, opacity)));
        }
        for seg in &row.outgoing {
            let (xs, xe) = (x(row.lane), x(seg.lane));
            let path = if seg.lane == row.lane {
                Path::line(Point::new(xs, mid), Point::new(xs, bottom))
            } else {
                // Design: control points at (x_start, 28) and (x_end, 24) for a 34 px row.
                Path::new(|b| {
                    b.move_to(Point::new(xs, mid));
                    b.bezier_curve_to(
                        Point::new(xs, top + 28.0),
                        Point::new(xe, top + 24.0),
                        Point::new(xe, bottom),
                    );
                })
            };
            frame.stroke(&path, stroke(self.style(seg, opacity)));
        }
    }

    /// Dashed line from the "Uncommitted changes" node down to HEAD's, on its
    /// own lane (`graph::layout` keeps it free above HEAD), curving into
    /// HEAD's row like a branch when that lane is not HEAD's. One path for
    /// every built row: the dashes run on without a break. Never bold.
    fn draw_wip_line(&self, frame: &mut Frame, w: &WipNode) {
        let Some(head_y) = w.head_y else {
            return;
        };
        let (x, head_x) = (self.x0 + lane_x(w.lane), self.x0 + lane_x(0));
        let from = w.top + theme::ROW_H / 2.0 + theme::WIP_R + 1.0;
        if head_y <= from {
            return;
        }
        let path = if w.lane == 0 {
            Path::line(Point::new(x, from), Point::new(x, head_y))
        } else {
            // Same curve as a converging branch (`draw_edges`).
            let top = head_y - theme::ROW_H / 2.0;
            let bottom = head_y + theme::ROW_H / 2.0;
            Path::new(|b| {
                b.move_to(Point::new(x, from));
                b.line_to(Point::new(x, top));
                b.bezier_curve_to(
                    Point::new(x, bottom - 24.0),
                    Point::new(head_x, bottom - 28.0),
                    Point::new(head_x, head_y),
                );
            })
        };
        frame.stroke(
            &path,
            Stroke {
                line_dash: LineDash {
                    segments: &theme::WIP_LINE_DASH,
                    offset: 0,
                },
                ..Stroke::default()
                    .with_color(alpha(lane_color(w.color), w.opacity))
                    .with_width(theme::WIP_STROKE)
            },
        );
    }

    /// Hollow dashed ring of the "Uncommitted changes" row.
    fn draw_wip_node(frame: &mut Frame, x: f32, w: &WipNode, hovered: bool) {
        let color = alpha(lane_color(w.color), w.opacity);
        let center = Point::new(x, w.top + theme::ROW_H / 2.0);
        let background = theme::row_bg(w.selected, hovered).unwrap_or(theme::p().app_bg);
        let grow = if hovered {
            frame.fill(&Path::circle(center, theme::HOVER_R), alpha(color, 0.22));
            theme::HOVER_GROW
        } else {
            0.0
        };
        let radius = theme::WIP_R + grow;
        // Hollow up to the ring only: the hover disc shows in its gaps.
        frame.fill(
            &Path::circle(center, radius - theme::WIP_STROKE / 2.0),
            background,
        );
        let dash = theme::wip_ring_dash(radius);
        frame.stroke(
            &Path::circle(center, radius),
            Stroke {
                line_dash: LineDash {
                    segments: &dash,
                    offset: 0,
                },
                ..Stroke::default()
                    .with_color(color)
                    .with_width(theme::WIP_STROKE)
            },
        );
    }

    fn draw_node(&self, frame: &mut Frame, r: &LayerRow<'_>, top: f32, hovered: bool) {
        let row = r.row;
        let emphasized = self.node_emphasized(r.index);
        let node_alpha = if self.emphasis.is_some() && !emphasized {
            theme::DIM
        } else {
            r.opacity
        };
        let color = alpha(lane_color(row.color), node_alpha);
        let center = Point::new(self.x0 + lane_x(row.lane), top + theme::ROW_H / 2.0);
        let bold = self.emphasis.is_some() && emphasized;
        // Outline in the colour actually behind the node (hover, selection).
        let background = theme::row_bg(r.selected, hovered).unwrap_or(theme::p().app_bg);
        // Hovered row: a soft disc of the lane colour behind the node, the
        // background outline keeping a gap between the two.
        let grow = if hovered {
            frame.fill(&Path::circle(center, theme::HOVER_R), alpha(color, 0.22));
            theme::HOVER_GROW
        } else {
            0.0
        };
        if self.head == Some(r.index) {
            frame.stroke(
                &Path::circle(center, theme::HALO_R),
                Stroke::default()
                    .with_color(alpha(color, 0.35))
                    .with_width(theme::STROKE),
            );
        }
        if row.is_merge {
            // Ring with a tinted inside: a background-coloured hole read as a gap.
            let radius = theme::MERGE_R + grow;
            frame.fill(&Path::circle(center, radius + 1.0), background);
            frame.fill(&Path::circle(center, radius), alpha(color, 0.2));
            frame.stroke(
                &Path::circle(center, radius),
                Stroke::default()
                    .with_color(color)
                    .with_width(theme::STROKE),
            );
        } else {
            let radius = grow
                + if bold {
                    theme::NODE_R + 0.5
                } else {
                    theme::NODE_R
                };
            // Node of radius r with a 2 px outline of the background colour.
            frame.fill(&Path::circle(center, radius + 1.0), background);
            frame.fill(&Path::circle(center, radius - 1.0), color);
        }
    }
}

impl<Message> canvas::Program<Message> for GraphLayer<'_> {
    type State = ();

    fn draw(
        &self,
        _: &(),
        renderer: &Renderer,
        _: &Theme,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        let hovered = cursor
            .position_in(bounds)
            .map(|p| (p.y / theme::ROW_H).floor() as usize);
        // Lanes beyond the column (very wide histories) are cut at its edge.
        let clip = Rectangle::new(
            Point::ORIGIN,
            Size::new(self.x0 + self.width, bounds.height),
        );
        let slot = |i: usize| self.first_slot + i;
        frame.with_clip(clip, |frame| {
            if !self.node_only {
                for (i, r) in self.rows.iter().enumerate() {
                    self.draw_edges(frame, r, slot(i) as f32 * theme::ROW_H);
                }
                if let Some(w) = &self.wip {
                    self.draw_wip_line(frame, w);
                }
            }
            // Nodes after every edge, so that no line crosses a node.
            if let Some(w) = self.wip.as_ref().filter(|w| w.built) {
                Self::draw_wip_node(frame, self.x0 + lane_x(w.lane), w, hovered == Some(0));
            }
            for (i, r) in self.rows.iter().enumerate() {
                self.draw_node(
                    frame,
                    r,
                    slot(i) as f32 * theme::ROW_H,
                    hovered == Some(slot(i)),
                );
            }
        });
        vec![frame.into_geometry()]
    }
}
