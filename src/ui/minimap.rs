//! Minimap of a long diff, right of its scroll: one mark per changed row
//! (green added, red removed, blue picked, a thin grey line per section) and a
//! frame around the part on screen. A click or a drag scrolls the diff there,
//! so does the wheel.
//!
//! Rows are spread evenly over the strip: a wrapped line counts as one row,
//! close enough for a map.

use iced::mouse;
use iced::widget::canvas::{self, Frame, Geometry, Path, Stroke};
use iced::{Point, Rectangle, Renderer, Size, Theme};

use crate::app::{DiffScroll, Message, ScrollView};
use crate::theme;

/// Width of the strip.
pub(super) const MINIMAP_W: f32 = 14.0;
/// The frame of the visible part is never thinner than this.
const MIN_FRAME_H: f32 = 8.0;
/// A mark is never thinner than this (one changed line in a long file).
const MIN_MARK_H: f32 = 2.0;
/// Wheel: pixels per line (as the scroll of iced).
const WHEEL_LINE: f32 = 60.0;

/// What a row shows on one side.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Mark {
    None,
    Added,
    Removed,
    Picked,
    Section,
}

pub(super) struct Minimap {
    /// The rows of the diff as drawn: (left, right) marks. Unified view: the
    /// same mark twice.
    pub rows: Vec<[Mark; 2]>,
    /// Side by side: each half of the strip is a side.
    pub split: bool,
    pub view: ScrollView,
    pub pane: DiffScroll,
}

/// A drag in progress: distance from the top of the frame to the cursor.
#[derive(Default)]
pub(super) struct Drag {
    grab: Option<f32>,
}

impl Minimap {
    /// Top and height of the frame, in px of a strip `h` px high.
    fn frame(&self, h: f32) -> (f32, f32) {
        let content = self.view.content.max(1.0);
        let fh = (self.view.height / content * h).clamp(MIN_FRAME_H.min(h), h);
        let top = (self.view.offset / content * h).clamp(0.0, h - fh);
        (top, fh)
    }

    /// Scroll offset that puts the top of the frame at `top` px of the strip.
    fn offset_at(&self, top: f32, h: f32) -> f32 {
        let max = (self.view.content - self.view.height).max(0.0);
        if h <= 0.0 {
            return 0.0;
        }
        (top / h * self.view.content).clamp(0.0, max)
    }

    fn scroll_to(&self, y: f32) -> canvas::Action<Message> {
        canvas::Action::publish(Message::MinimapScroll(self.pane, y)).and_capture()
    }
}

fn color(mark: Mark) -> Option<iced::Color> {
    match mark {
        Mark::None => None,
        Mark::Added => Some(theme::p().add),
        Mark::Removed => Some(theme::p().del),
        Mark::Picked => Some(theme::p().link),
        Mark::Section => Some(theme::alpha(theme::p().text_muted, 0.45)),
    }
}

impl canvas::Program<Message> for Minimap {
    type State = Drag;

    fn update(
        &self,
        state: &mut Drag,
        event: &canvas::Event,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Option<canvas::Action<Message>> {
        let h = bounds.height;
        if h <= 0.0 {
            return None;
        }
        match event {
            canvas::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                let p = cursor.position_in(bounds)?;
                let (top, fh) = self.frame(h);
                // On the frame: drag it from where it was grabbed; elsewhere:
                // centre it on the click.
                let grab = if (top..=top + fh).contains(&p.y) {
                    p.y - top
                } else {
                    fh / 2.0
                };
                state.grab = Some(grab);
                Some(self.scroll_to(self.offset_at(p.y - grab, h)))
            }
            // The drag goes on outside the strip, until the button is released.
            canvas::Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                let grab = state.grab?;
                let y = cursor.position()?.y - bounds.y;
                Some(self.scroll_to(self.offset_at(y - grab, h)))
            }
            canvas::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                state.grab.take().map(|_| canvas::Action::capture())
            }
            canvas::Event::Mouse(mouse::Event::WheelScrolled { delta }) => {
                cursor.position_in(bounds)?;
                let dy = match delta {
                    mouse::ScrollDelta::Lines { y, .. } => y * WHEEL_LINE,
                    mouse::ScrollDelta::Pixels { y, .. } => *y,
                };
                let max = (self.view.content - self.view.height).max(0.0);
                Some(self.scroll_to((self.view.offset - dy).clamp(0.0, max)))
            }
            _ => None,
        }
    }

    fn draw(
        &self,
        state: &Drag,
        renderer: &Renderer,
        _: &Theme,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        let (w, h) = (bounds.width, bounds.height);
        frame.fill_rectangle(Point::ORIGIN, bounds.size(), theme::p().app_bg);
        let row_h = h / self.rows.len().max(1) as f32;
        // (x, width) of each side; unified: the whole strip, once.
        let sides: &[(usize, f32, f32)] = if self.split {
            &[(0, 2.0, w / 2.0 - 3.0), (1, w / 2.0 + 1.0, w / 2.0 - 3.0)]
        } else {
            &[(0, 3.0, w - 6.0)]
        };
        for &(side, x, width) in sides {
            // A run of rows with the same mark is one rectangle.
            let mut start = 0;
            while start < self.rows.len() {
                let mark = self.rows[start][side];
                let mut end = start + 1;
                while end < self.rows.len() && self.rows[end][side] == mark {
                    end += 1;
                }
                if let Some(c) = color(mark) {
                    let (y, mh) = if mark == Mark::Section {
                        // A section is a hairline across the strip.
                        (start as f32 * row_h, 1.0)
                    } else {
                        (
                            start as f32 * row_h,
                            ((end - start) as f32 * row_h).max(MIN_MARK_H),
                        )
                    };
                    frame.fill_rectangle(Point::new(x, y), Size::new(width, mh), c);
                }
                start = end;
            }
        }
        // The part on screen; stronger while hovered or dragged.
        let (top, fh) = self.frame(h);
        let active = state.grab.is_some() || cursor.is_over(bounds);
        let rect = Path::rectangle(Point::new(0.5, top + 0.5), Size::new(w - 1.0, fh - 1.0));
        frame.fill(
            &rect,
            theme::alpha(theme::p().text, if active { 0.16 } else { 0.10 }),
        );
        frame.stroke(
            &rect,
            Stroke::default().with_width(1.0).with_color(theme::alpha(
                theme::p().text,
                if active { 0.5 } else { 0.3 },
            )),
        );
        vec![frame.into_geometry()]
    }

    fn mouse_interaction(
        &self,
        state: &Drag,
        bounds: Rectangle,
        cursor: mouse::Cursor,
    ) -> mouse::Interaction {
        if state.grab.is_some() {
            mouse::Interaction::Grabbing
        } else if cursor.is_over(bounds) {
            mouse::Interaction::Pointer
        } else {
            mouse::Interaction::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(offset: f32, height: f32, content: f32) -> Minimap {
        Minimap {
            rows: Vec::new(),
            split: false,
            view: ScrollView {
                offset,
                height,
                content,
            },
            pane: DiffScroll::Changes,
        }
    }

    #[test]
    fn frame_follows_the_scroll() {
        // 1000 px of diff, 250 on screen, strip of 100 px: a 25 px frame.
        let m = map(0.0, 250.0, 1000.0);
        assert_eq!(m.frame(100.0), (0.0, 25.0));
        let m = map(750.0, 250.0, 1000.0);
        assert_eq!(m.frame(100.0), (75.0, 25.0));
        // Very long diff: the frame keeps a visible height.
        let m = map(0.0, 100.0, 100_000.0);
        assert_eq!(m.frame(100.0).1, MIN_FRAME_H);
    }

    #[test]
    fn offset_is_kept_within_the_content() {
        let m = map(0.0, 250.0, 1000.0);
        assert_eq!(m.offset_at(50.0, 100.0), 500.0);
        assert_eq!(m.offset_at(-10.0, 100.0), 0.0);
        assert_eq!(m.offset_at(95.0, 100.0), 750.0);
    }
}
