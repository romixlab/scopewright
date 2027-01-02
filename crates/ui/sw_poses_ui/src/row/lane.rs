//! The lane of a timeline that shows the row: as many pictures as fit, each with its left edge at its moment, and "no pose" where a
//! joint has no value.

use super::{RowViewer, Shot};
use egui::{Align2, ColorImage, Rect, Stroke, StrokeKind, TextureHandle, TextureOptions, Ui, pos2, vec2};
use eventfull_time::{Rounding, Tick, TickSpan};
use eventfull_timeline::card::Card;
use eventfull_timeline::lane_view::{LaneView, ViewAt, ViewCx, ViewHit, ViewPlace};
use eventfull_timeline::theme::Theme;
use eventfull_view::{Orientation, ViewState};
use std::collections::BTreeMap;
use std::sync::Arc;
use sw_api_types::{SessionTime, TrackId};
use ww_si::Nanos;

/// How thick the lane is, in points, before a person sizes it: across it runs the height of a picture, or its width where time runs
/// down.
const THICK: f32 = 72.0;
const THICK_DOWN: f32 = 96.0;
/// The width of a picture over its height.
const ASPECT: f32 = 4.0 / 3.0;
/// The least a picture takes along the lane, in points.
const ALONG_LEAST: f32 = 16.0;
/// Nanoseconds in a second.
const SECOND: f64 = 1e9;

/// A picture on the lane.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Cell {
    at: SessionTime,
    /// Points along the lane from its start to the left edge of the picture.
    along: f32,
}

/// The time from a picture to the next, in nanoseconds, where each takes `along` points of `s_per_px` seconds: rounded up to two
/// digits, so that a window that moves shows the pictures it has.
fn step_of(along: f32, s_per_px: f64) -> i64 {
    let exact = (f64::from(along) * s_per_px * SECOND).max(1.0);
    let power = 10_f64.powf(exact.log10().floor() - 1.0);
    // a cast of a float saturates
    ((exact / power).ceil() * power).ceil().max(1.0) as i64
}

/// The moments of `cells` in order, without one that has no room after the one before it, where each takes `width` points.
fn with_room(mut cells: Vec<Cell>, width: f32) -> Vec<Cell> {
    cells.sort_by_key(|cell| cell.at);
    let mut end = f32::NEG_INFINITY;
    cells.retain(|cell| {
        let has_room = cell.along >= end - 0.5;
        if has_room {
            end = cell.along + width;
        }
        has_room
    });
    cells
}

/// The pictures that fit on the lane, each `width` points along it. Their moments lie on a grid of the session's time.
fn cells(cx: &ViewCx<'_>, view: &ViewState, width: f32) -> Vec<Cell> {
    let step = step_of(width, cx.axis.s_per_px());
    let mut cells: Vec<Cell> = Vec::new();
    let mut from = 0.0;
    while from < cx.axis.len_px() {
        let tick = view.window().tick_at(view.clock(), cx.axis.offset_at(from), Rounding::Floor);
        from += f64::from(width);
        let Ok(tick) = tick else { continue };
        let at = Tick(tick.0.div_euclid(step).saturating_mul(step));
        let Some(offset) = cx.axis.offset_of(view.clock(), at) else {
            continue;
        };
        let start = cx.axis.start();
        let along = if offset.get() < start.get() {
            // its picture began left of the window: what is left of it shows
            (offset - start).get() / cx.axis.s_per_px()
        } else {
            cx.axis.along_clamped(offset)
        };
        let at = SessionTime::new(Nanos::new(at.0));
        if along > -f64::from(width) && cells.iter().all(|cell| cell.at != at) {
            cells.push(Cell { at, along: along as f32 });
        }
    }
    with_room(cells, width)
}

/// The row on one timeline.
pub(super) struct RowLane {
    viewer: RowViewer,
    name: String,
    after: Option<TrackId>,
    /// The pictures of the last frame, each `width` points along the lane.
    cells: Vec<Cell>,
    width: f32,
    /// The pictures on the GPU of the window of this context.
    textures: BTreeMap<SessionTime, (Arc<ColorImage>, TextureHandle)>,
    ctx: Option<egui::Context>,
}

impl RowLane {
    pub(super) fn new(viewer: RowViewer, set: &str, after: Option<TrackId>) -> Self {
        Self {
            viewer,
            name: format!("{set}: robot"),
            after,
            cells: Vec::new(),
            width: 0.0,
            textures: BTreeMap::new(),
            ctx: None,
        }
    }

    /// Leaves on the GPU what the lane shows in the window of `ctx`.
    fn tidy(&mut self, ctx: &egui::Context) {
        if self.ctx.as_ref() != Some(ctx) {
            self.textures.clear();
            self.ctx = Some(ctx.clone());
        }
        let cells = &self.cells;
        self.textures.retain(|at, _| cells.iter().any(|cell| cell.at == *at));
    }

    /// The picture `image` of a moment on the GPU of `ctx`.
    fn texture(&mut self, ctx: &egui::Context, (at, image): (SessionTime, &Arc<ColorImage>)) -> &TextureHandle {
        if self.textures.get(&at).is_some_and(|(had, _)| !Arc::ptr_eq(had, image)) {
            self.textures.remove(&at);
        }
        let load = || (Arc::clone(image), ctx.load_texture("robot.row", Arc::clone(image), TextureOptions::LINEAR));
        &self.textures.entry(at).or_insert_with(load).1
    }

    /// Draws what is known of `cell` in `room`.
    fn cell(&mut self, ui: &Ui, theme: &Theme, (cell, room): (Cell, Rect)) {
        let (painter, colors) = (ui.painter(), &theme.colors);
        let say = |text: &str| painter.text(room.center(), Align2::CENTER_CENTER, text, theme.label_font(), colors.ink3);
        match self.viewer.shot(cell.at) {
            Some(Shot { picture: Some(image), .. }) => {
                let texture = self.texture(ui.ctx(), (cell.at, &image)).id();
                let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                // spirit-level: allow(ui-colour-literal) white shows the picture as it was drawn, in every theme
                painter.image(texture, room, whole, egui::Color32::WHITE);
            }
            Some(_) => {
                say("no pose");
            }
            None if self.viewer.failed().is_some() => {
                say("not drawn");
            }
            None => {
                say("\u{2026}");
            }
        }
        painter.rect_stroke(room, 0.0, Stroke::new(theme.sizes.hairline_px, colors.line), StrokeKind::Inside);
    }
}

/// The room of a picture on the lane of `cx` that begins `along` it and takes `width` points.
fn room_of(cx: &ViewCx<'_>, along: f32, width: f32) -> Rect {
    match cx.orientation {
        Orientation::Horizontal => Rect::from_min_size(pos2(cx.rect.left() + along, cx.rect.top()), vec2(width, cx.rect.height())),
        Orientation::Vertical => Rect::from_min_size(pos2(cx.rect.left(), cx.rect.top() + along), vec2(cx.rect.width(), width)),
    }
}

impl LaneView for RowLane {
    fn name(&self) -> &str {
        &self.name
    }

    fn place(&self) -> ViewPlace {
        ViewPlace { after: self.after, ..ViewPlace::default() }
    }

    fn across_px(&self, _theme: &Theme, o: Orientation) -> f32 {
        match o {
            Orientation::Horizontal => THICK,
            Orientation::Vertical => THICK_DOWN,
        }
    }

    fn strip(&self) -> bool {
        true
    }

    fn paint(&mut self, ui: &mut Ui, cx: &ViewCx<'_>, view: &mut ViewState) {
        self.width = match cx.orientation {
            Orientation::Horizontal => cx.rect.height() * ASPECT,
            Orientation::Vertical => cx.rect.width() / ASPECT,
        };
        self.width = self.width.max(ALONG_LEAST);
        self.cells = cells(cx, view, self.width);
        self.viewer.want(self.cells.iter().map(|cell| cell.at).collect(), ui.ctx());
        self.tidy(ui.ctx());
        for cell in self.cells.clone() {
            self.cell(ui, cx.theme, (cell, room_of(cx, cell.along, self.width)));
        }
        if let Some(why) = self.viewer.failed() {
            let at = cx.rect.left_center() + vec2(8.0, 0.0);
            let words = format!("The robot is not drawn: {why}");
            ui.painter().text(at, Align2::LEFT_CENTER, words, cx.theme.ui_font(), cx.theme.colors.ink);
        }
    }

    fn head_tip(&self, ui: &mut Ui, theme: &Theme) {
        let mut card = Card::new(ui, theme);
        card.text("The robot in small pictures. The left edge of each stands at the time of its pose.");
        card.text("\"no pose\": a joint has no value at that time. The button \"Row\" of the Robot view takes the lane away.");
    }

    fn hit(&self, _cx: &ViewCx<'_>, at: ViewAt) -> Option<ViewHit> {
        let is_under = |cell: &&Cell| (cell.along..cell.along + self.width).contains(&at.along);
        let cell = self.cells.iter().rev().find(is_under)?;
        let tick = Tick(cell.at.raw());
        let lines = match self.viewer.shot(cell.at) {
            Some(shot) => shot.joints.iter().map(|(name, value)| format!("{name}: {value}")).collect(),
            None => vec!["Not drawn yet".to_owned()],
        };
        Some(ViewHit {
            span: TickSpan::new(tick, tick),
            title: format!("{} at {}", self.name, sw_panels::clock::text(cell.at)),
            lines,
            ..ViewHit::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_step_is_as_long_as_a_picture_and_at_most_a_tenth_longer() {
        assert_eq!(step_of(100.0, 0.01), 1_000_000_000, "a round one stays");
        assert_eq!(step_of(96.0, 0.0123), 1_200_000_000);
        assert_eq!(step_of(96.0, 1e-12), 1, "a nanosecond at least");
        for s_per_px in [3.3e-6, 0.000_7, 0.019, 1.7, 420.0] {
            let (exact, step) = (96.0 * s_per_px * SECOND, step_of(96.0, s_per_px) as f64);
            assert!(step >= exact * 0.999_999 && step <= exact * 1.1 + 1.0, "{step} for {exact}");
        }
    }

    #[test]
    fn a_picture_without_room_after_the_one_before_is_left_out() {
        let cell = |second: i64, along| Cell { at: SessionTime::new(Nanos::new(second)), along };
        let kept = with_room(vec![cell(3, 110.0), cell(1, -20.0), cell(2, 80.0), cell(4, 200.0)], 100.0);
        assert_eq!(kept, [cell(1, -20.0), cell(2, 80.0), cell(4, 200.0)]);
    }
}
