//! The graph of a number that only some items have: a line held from item to item, with nothing where an item has none.

use super::lane::hue;
use egui::{Align2, Color32, Painter, Shape, Stroke};
use eventfull_timeline::frame::Frame;
use eventfull_timeline::lane_view::ViewCx;
use eventfull_timeline::theme::Theme;
use eventfull_view::ViewState;
use eventfull_view::decode::{LayerDecoders, TrackDecoder};
use eventfull_view::series::{
    Between, Channels, CursorReadout, CursorSample, Digits, DigitsFrom, Extents, ItemNumbers, LaneUnit, NumberBlocks, NumberWidth,
    RangeRule, SeriesBudget, SeriesLane, SeriesLaneError, SeriesLaneInput, ValueAxisState, layout_items_into,
};
use sw_api_types::RunId;
use sw_lane_split::Lane;

/// Room before the bounds of the graph, in points.
const TICK_PAD_PX: f32 = 3.0;

/// The graph of one part.
pub(super) struct Graph {
    path: String,
    unit: LaneUnit,
    /// The numbers read so far.
    blocks: NumberBlocks,
    /// The run of each layer that [Self::blocks] are of, and what decodes it.
    runs: Vec<RunId>,
    decoders: Vec<TrackDecoder>,
    drawn: SeriesLane,
    /// Its place in the palette of the lanes; `None` for that of its path.
    hue: Option<usize>,
}

impl Graph {
    /// The graph of the number at `path`, in `unit`.
    pub(super) fn new(path: &str, unit: &str) -> Self {
        Self {
            path: path.to_owned(),
            unit: LaneUnit::new(unit, None),
            blocks: NumberBlocks::default(),
            runs: Vec::new(),
            decoders: Vec::new(),
            drawn: SeriesLane::default(),
            hue: None,
        }
    }

    /// The graph in the colour at the place `hue` of the palette, among others in one lane.
    pub(super) fn in_colour(self, hue: usize) -> Self {
        Self { hue: Some(hue), ..self }
    }

    /// The colour of its line.
    pub(super) fn colour(&self, theme: &Theme) -> Color32 {
        self.hue.map_or_else(|| hue(theme, &self.path), |at| theme.colors.hue(at))
    }

    /// The numbers it last laid out.
    pub(super) fn extents(&self) -> &Extents {
        self.drawn.shown()
    }

    /// Lays out the numbers of `lane`, which `numbers` reads in each run, in `frame` on `axis`. Whether some are left for the
    /// next frame.
    pub(super) fn read(
        &mut self,
        numbers: impl Fn(RunId) -> TrackDecoder,
        lane: &Lane<'_>,
        (cx, view, frame): (&ViewCx<'_>, &ViewState, &Frame),
        axis: &ValueAxisState,
    ) -> Result<bool, SeriesLaneError> {
        if self.runs != lane.runs() {
            self.runs = lane.runs().to_vec();
            self.decoders = self.runs.iter().map(|run| numbers(*run)).collect();
            self.blocks.clear();
        }
        let numbers = ItemNumbers {
            items: lane.layers(),
            decoders: LayerDecoders::Each(&self.decoders),
            path: &self.path,
            between: Between::Held,
            unknown: lane.gaps(),
            rule: RangeRule::default(),
        };
        let input = SeriesLaneInput {
            axis: cx.axis,
            clock: view.clock(),
            map: None,
            orientation: cx.orientation,
            across_px: f64::from(frame.thick()),
            channels: Channels::Overlay,
            unit: self.unit.display(),
            names: &[],
            value: axis,
            cursor: view.cursor(),
            hover: cx.pointer.and_then(|at| at.tick),
            wrap: None,
            digits: Digits::DEFAULT,
            digits_from: DigitsFrom::default(),
            width: NumberWidth::default(),
            readout: CursorReadout::default(),
            end: lane.edge(),
            budget: SeriesBudget::default(),
        };
        layout_items_into(&numbers, &input, &mut self.blocks, &mut self.drawn)?;
        Ok(self.blocks.pending())
    }

    /// Draws what was laid out last.
    pub(super) fn paint(&self, painter: &Painter, theme: &Theme, frame: &Frame) {
        let colour = self.colour(theme);
        for trace in &self.drawn.traces {
            let at = |value: f64| across(trace.map.across(value), frame);
            let points: Vec<_> = self.drawn.points_of(trace).iter().map(|point| frame.pt(point.along, at(point.value))).collect();
            if let [only] = points.as_slice() {
                // an item whose number holds for no time
                painter.circle_filled(*only, theme.sizes.emphasis_px, colour);
            } else {
                painter.add(Shape::line(points, Stroke::new(theme.sizes.emphasis_px, colour)));
            }
        }
        for envelope in &self.drawn.envelopes {
            for column in self.drawn.columns_of(envelope) {
                let (low, high) = (across(envelope.map.across(column.min), frame), across(envelope.map.across(column.max), frame));
                let half = theme.sizes.hairline_px / 2.0;
                let rect = frame.rect(column.along - 0.5, column.along + 0.5, low.min(high) - half, low.max(high) + half);
                painter.rect_filled(rect, 0.0, colour);
            }
        }
        eventfull_timeline::series::paint_over(painter, frame.rect, frame.o, theme, &self.drawn);
    }

    /// Writes the values at the edges of the lane.
    pub(super) fn bounds(&self, painter: &Painter, theme: &Theme, frame: &Frame) {
        let font = theme.tick_font();
        let half = font.size / 2.0;
        for lane in &self.drawn.lanes {
            for tick in self.drawn.ticks_of(lane) {
                let at = across(tick.across, frame).clamp(half, (frame.thick() - half).max(half));
                let text = self.drawn.text(tick.text);
                painter.text(frame.pt(f64::from(TICK_PAD_PX), at), Align2::LEFT_CENTER, text, font.clone(), theme.colors.ink3);
            }
        }
    }

    /// The lowest and the highest number on screen, in words; `None` without one.
    pub(super) fn said(&self) -> Option<String> {
        let (low, high) = self.drawn.shown().whole()?;
        let (low, high) = (low.to_string(), high.to_string());
        let unit = self.unit.symbol();
        let range = if low == high { low } else { format!("{low} to {high}") };
        Some(if unit.is_empty() { range } else { format!("{range} {unit}") })
    }

    /// The number under the pointer with its unit; `None` where there is none.
    pub(super) fn told(&self) -> Option<&str> {
        let value = self.drawn.hover.as_ref().filter(|value| value.at != CursorSample::NoData)?;
        self.drawn.list(value.texts).next()
    }
}

/// `at` points across, held to the lane of `frame`.
#[expect(clippy::cast_possible_truncation, reason = "a place on the screen")]
fn across(at: f64, frame: &Frame) -> f32 {
    (at as f32).clamp(0.0, frame.thick())
}
