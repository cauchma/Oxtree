//! A small turning arc: an operation runs.

use std::f32::consts::TAU;
use std::time::{Duration, Instant};

use iced::widget::canvas::{self, Canvas, Frame, Geometry, LineCap, Path, Stroke};
use iced::{Color, Element, Event, Radians, Rectangle, Renderer, Theme, mouse, window};

/// One turn.
const TURN: Duration = Duration::from_millis(900);
/// Time between two images: smooth enough for its size, and light.
const FRAME: Duration = Duration::from_millis(33);

struct Spinner(Color);

/// It asks for its own redraws while shown: no message, no timer in `App`.
pub(super) fn spinner<'a, M: 'a>(size: f32, color: Color) -> Element<'a, M> {
    Canvas::new(Spinner(color)).width(size).height(size).into()
}

/// Start of the arc, `elapsed` after the first image.
fn angle(elapsed: Duration) -> f32 {
    (elapsed.as_secs_f32() / TURN.as_secs_f32()).fract() * TAU
}

impl<M> canvas::Program<M> for Spinner {
    /// First image, and the current one.
    type State = Option<(Instant, Instant)>;

    fn update(
        &self,
        state: &mut Self::State,
        event: &Event,
        _: Rectangle,
        _: mouse::Cursor,
    ) -> Option<canvas::Action<M>> {
        let Event::Window(window::Event::RedrawRequested(now)) = event else {
            return None;
        };
        let start = state.map_or(*now, |(start, _)| start);
        *state = Some((start, *now));
        Some(canvas::Action::request_redraw_at(*now + FRAME))
    }

    fn draw(
        &self,
        state: &Self::State,
        renderer: &Renderer,
        _: &Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        let width = 1.5;
        let radius = bounds.width.min(bounds.height) / 2.0 - width / 2.0;
        let from = state.map_or(0.0, |(start, now)| {
            angle(now.saturating_duration_since(start))
        });
        let arc = Path::new(|b| {
            b.arc(canvas::path::Arc {
                center: frame.center(),
                radius,
                start_angle: Radians(from),
                end_angle: Radians(from + TAU * 0.7),
            });
        });
        frame.stroke(
            &arc,
            Stroke::default()
                .with_color(self.0)
                .with_width(width)
                .with_line_cap(LineCap::Round),
        );
        vec![frame.into_geometry()]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_turns_and_comes_back() {
        assert!(angle(Duration::ZERO).abs() < 1e-3);
        assert!((angle(TURN / 2) - TAU / 2.0).abs() < 1e-3);
        assert!(angle(TURN * 3 + TURN / 4) < TAU / 3.0);
    }
}
