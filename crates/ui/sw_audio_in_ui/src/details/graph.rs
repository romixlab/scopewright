//! The graph of a sound card's clock error over the recording.

use crate::look;
use egui::{Pos2, Rect, Sense, Shape, Stroke, Ui, WidgetType, pos2, vec2};
use eventfull_audio_in::{ClockPoint, ClockReadingOwned};
use exact_units::Nanos;
use sw_audio_in::words;
use ve_theme::{Tip, Tokens};

/// What the graph is called.
const GRAPH: &str = "Graph of the clock's error";
/// Height of the graph, in points.
const GRAPH_HEIGHT: f32 = 72.0;
/// Height of the line of times under it, in points.
const TIMES_HEIGHT: f32 = 14.0;

/// Where the graph's values lie on screen.
struct Scale {
    rect: Rect,
    low: f64,
    high: f64,
    span: Nanos<u64>,
}

impl Scale {
    /// The scale of `points` in `rect`, with room for the error of each; `None` without points.
    fn of(points: &[ClockPoint], rect: Rect) -> Option<Self> {
        let last = points.last()?;
        let (low, high) = points.iter().fold((f64::MAX, f64::MIN), |(low, high), point| {
            let (ppm, error) = (point.ppm.get(), point.ppm_error.get());
            (low.min(ppm - error), high.max(ppm + error))
        });
        let room = ((high - low) * 0.1).max(1.0);
        Some(Self {
            rect,
            low: low - room,
            high: high + room,
            span: Nanos::new(last.after.get().max(1)),
        })
    }

    /// Where `ppm` at `after` lies.
    fn at(&self, after: Nanos<u64>, ppm: f64) -> Pos2 {
        // spirit-level: allow(exact-units-in-bodies) a value to a pixel: plain floats are the graph's scale
        let along = (after.get() as f64 / self.span.get() as f64) as f32;
        let up = ((ppm - self.low) / (self.high - self.low)) as f32;
        pos2(self.rect.left() + self.rect.width() * along, self.rect.bottom() - self.rect.height() * up)
    }
}

/// The clock's error over the recording: a line in the band of how far it can be off, and when it became trusted.
pub(super) fn graph(ui: &mut Ui, clock: &ClockReadingOwned) {
    let t = Tokens::of_ui(ui);
    let (outer, response) = ui.allocate_exact_size(vec2(ui.available_width(), GRAPH_HEIGHT + TIMES_HEIGHT), Sense::hover());
    let rect = Rect::from_min_size(outer.min, vec2(outer.width(), GRAPH_HEIGHT));
    let Some(scale) = Scale::of(&clock.history, rect) else {
        return;
    };
    let painter = ui.painter();
    painter.rect_filled(rect, t.radius.s, t.colors.surface_raised);
    let band = t.colors.accent.gamma_multiply(0.25);
    for pair in clock.history.windows(2) {
        let [a, b] = pair else {
            continue;
        };
        let quad = vec![
            scale.at(a.after, a.ppm.get() + a.ppm_error.get()),
            scale.at(b.after, b.ppm.get() + b.ppm_error.get()),
            scale.at(b.after, b.ppm.get() - b.ppm_error.get()),
            scale.at(a.after, a.ppm.get() - a.ppm_error.get()),
        ];
        painter.add(Shape::convex_polygon(quad, band, Stroke::NONE));
    }
    let line = clock.history.iter().map(|point| scale.at(point.after, point.ppm.get())).collect();
    painter.add(Shape::line(line, Stroke::new(t.stroke.thick, t.colors.accent)));
    if let Some(since) = clock.trusted_since {
        let x = scale.at(Nanos::new(since.get().min(scale.span.get())), scale.low).x;
        painter.vline(x, rect.y_range(), Stroke::new(t.stroke.thin, t.colors.text_muted));
    }
    graph_marks(ui, &scale);
    look::name(&response, WidgetType::Image, GRAPH);
    let trusted = clock
        .trusted_since
        .map_or_else(String::new, |since| format!(" The upright line at {}: trusted from there.", clock_time(since)));
    Tip::new(GRAPH)
        .text(format!("Line: the error over the recording, in ppm. Band: how far it can be off.{trusted}"))
        .show(response);
}

/// The graph's highest and lowest value in its corners, and its times under it.
fn graph_marks(ui: &Ui, scale: &Scale) {
    let t = Tokens::of_ui(ui);
    let small = egui::TextStyle::Small.resolve(ui.style());
    let (rect, below) = (scale.rect, scale.rect.bottom() + TIMES_HEIGHT / 2.0);
    let marks = [
        (
            rect.left_top() + vec2(t.space.xs, 0.0),
            egui::Align2::LEFT_TOP,
            format!("{} ppm", words::signed(scale.high, 0)),
        ),
        (
            rect.left_bottom() + vec2(t.space.xs, 0.0),
            egui::Align2::LEFT_BOTTOM,
            format!("{} ppm", words::signed(scale.low, 0)),
        ),
        (pos2(rect.left(), below), egui::Align2::LEFT_CENTER, "0:00".to_owned()),
        (pos2(rect.right(), below), egui::Align2::RIGHT_CENTER, clock_time(scale.span)),
    ];
    for (at, align, text) in marks {
        ui.painter().text(at, align, text, small.clone(), t.colors.text_muted);
    }
}

/// A time since the recording's start as minutes and seconds: `2:30`.
pub(super) fn clock_time(since: Nanos<u64>) -> String {
    // spirit-level: allow(exact-units-in-bodies) whole seconds of the span, for the words
    let seconds = since.get() / 1_000_000_000;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}
