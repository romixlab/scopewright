//! The markers' lane: a chip per marker with its shape, kind, name and author, a count chip for what the rows cannot
//! hold, and a line at each marker's time over the lanes it is on.

use super::{Go, Mark, Shared, glyph_rect, group_label, lock, look, menu, tooltip};
use egui::{Align2, Painter, Rect, Role, Sense, Stroke, StrokeKind, Ui, WidgetInfo, vec2};
use eventfull_timeline::card::Card;
use eventfull_timeline::cut;
use eventfull_timeline::frame::{Frame, PixelGrid};
use eventfull_timeline::lane_view::{LaneView, ViewCx, ViewPlace};
use eventfull_timeline::theme::Theme;
use eventfull_view::{Orientation, ViewState};
use std::sync::Arc;
use sw_capture::TickSpan;
use ve_theme::Tokens;
use ve_theme::icons::{Icon, IconImage};

/// Rows of chips the lane has room for unless a person sizes it.
const ROWS: f32 = 3.0;
/// Room over the first row of chips and under the last, in points.
const LANE_PAD_PX: f32 = 2.0;
/// The lane's width where time runs down, in points: a chip's words run across it.
const COLUMN_PX: f32 = 150.0;
/// Room about a chip's shape and words, in points.
const CHIP_PAD_PX: f32 = 4.0;
/// The shortest chip that still tells what it is, in points along time; where time runs down, a line of text.
const CHIP_MIN_PX: f32 = 84.0;

/// The markers of a project as a view lane.
pub(super) struct MarksLane {
    /// In order of time.
    all: Arc<[Mark]>,
    /// How many more the project holds that are not on the session's timeline.
    unplaced: usize,
    left: Shared,
}

/// A chip of the lane: along it from `start` with room for `room` points, in row `row`, for the markers `group`.
#[derive(Debug, PartialEq)]
struct Chip {
    start: f32,
    room: f32,
    row: usize,
    group: Vec<usize>,
}

/// The chips of `places`, each a marker and how far along it starts, in order, on a lane of `rows` rows `len` points
/// long: none shorter than `least`, and a marker without room joins the last chip.
fn chips(places: &[(usize, f32)], (rows, len, least): (usize, f32, f32)) -> Vec<Chip> {
    let mut out: Vec<Chip> = Vec::new();
    // the last chip of each row
    let mut last: Vec<Option<usize>> = vec![None; rows.max(1)];
    for &(n, at) in places {
        let start = at.min(len - least).max(0.0);
        let begun = |held: Option<usize>| held.and_then(|i| out.get(i)).map(|chip: &Chip| chip.start);
        let free = last
            .iter_mut()
            .enumerate()
            .filter(|(_, held)| begun(**held).is_none_or(|before| before + least <= start));
        // the row whose last chip began first: it leaves that chip the most room
        let first = free.min_by(|(_, a), (_, b)| begun(**a).unwrap_or(-1.0).total_cmp(&begun(**b).unwrap_or(-1.0)));
        if let Some((row, held)) = first {
            let before = held.replace(out.len());
            if let Some(before) = before.and_then(|i| out.get_mut(i)) {
                before.room = start - before.start;
            }
            out.push(Chip { start, room: len - start, row, group: vec![n] });
        } else if let Some(chip) = out.last_mut() {
            chip.group.push(n);
        }
    }
    out
}

impl MarksLane {
    pub(super) fn new(all: Arc<[Mark]>, unplaced: usize, left: Shared) -> Self {
        Self { all, unplaced, left }
    }

    /// The markers whose time is on the axis, each with how far along it starts.
    fn places(&self, cx: &ViewCx<'_>, view: &ViewState) -> Vec<(usize, f32)> {
        let on_axis = |(n, mark): (usize, &Mark)| Some((n, along(cx, view, mark.hull)?.0 as f32));
        self.all.iter().enumerate().filter_map(on_axis).collect()
    }

    /// Draws `chip` of the lane at `frame`, with rows `row_px` points thick, and takes the pointer on it.
    fn chip(&self, ui: &Ui, theme: &Theme, (frame, row_px): (&Frame, f32), chip: &Chip) {
        let marks: Vec<&Mark> = chip.group.iter().filter_map(|&n| self.all.get(n)).collect();
        let Some(first) = marks.first() else { return };
        let author_icon = if marks.len() == 1 { Some(first.author_icon) } else { None };
        let text = match marks[..] {
            [mark] => mark.label(),
            _ => format!("\u{d7}{}", marks.len()),
        };
        let font = theme.label_font();
        let words = ui.painter().layout_no_wrap(text.clone(), font.clone(), theme.colors.ink).size().x;
        let shapes = if author_icon.is_some() { 2.0 } else { 1.0 };
        let wanted = shapes * (look::GLYPH_PX + CHIP_PAD_PX) + words + 2.0 * CHIP_PAD_PX + 1.0;
        let across = LANE_PAD_PX + chip.row as f32 * row_px;
        let rect = match frame.o {
            Orientation::Horizontal => frame.rect(
                chip.start.into(),
                (chip.start + wanted.min(chip.room - 1.0)).into(),
                across + 1.0,
                across + row_px - 1.0,
            ),
            Orientation::Vertical => {
                frame.rect(chip.start.into(), (chip.start + row_px - 1.0).into(), 1.0, (wanted + 1.0).min(frame.thick() - 1.0))
            }
        };
        let kind = look::first_kind(marks.iter().copied());
        let response = ui.interact(rect, ui.scope_id().with(("sw-marker-chip", first.id)), Sense::click());
        response.widget_info(|| WidgetInfo::labeled(Role::Button, true, group_label(&marks)));
        let (painter, corner) = (ui.painter(), theme.sizes.corner_px);
        painter.rect_filled(rect, corner, theme.colors.raised);
        let edge = if response.hovered() {
            theme.sizes.emphasis_px
        } else {
            theme.sizes.hairline_px
        };
        painter.rect_stroke(rect, corner, Stroke::new(edge, look::colour(theme, kind)), StrokeKind::Inside);
        let (glyph, mut rest) = look::split(rect, CHIP_PAD_PX);
        look::glyph(painter, theme, glyph, kind);
        if let Some(icon) = author_icon {
            let at;
            (at, rest) = look::split(rest.with_min_x(rest.left() - CHIP_PAD_PX), CHIP_PAD_PX);
            IconImage::new(Icon::Glyph(icon)).ink(theme.colors.ink2).paint(painter, &Tokens::of_ui(ui), at);
        }
        let (shown, _) = cut::fit(painter, &text, &font, rest.width() - CHIP_PAD_PX);
        painter.text(rest.left_center(), Align2::LEFT_CENTER, shown, font, theme.colors.ink);
        menu::of_marks(&response, &marks, &self.left);
        if response.on_hover_ui(|ui| tooltip(ui, theme, &marks)).clicked() {
            lock(&self.left).go = Go::to(&marks);
        }
    }

    /// A line at the start and the end of each marker: over every lane for a time, on its own lane for one on a track,
    /// where a stretch is ruled off along the lane's edge too.
    fn lines(&self, painter: &Painter, cx: &ViewCx<'_>, view: &ViewState) {
        let whole = [(None, cx.lanes_area)];
        let bodies: Vec<_> = cx.lanes.iter().map(|(lane, body)| (Some(lane.track), *body)).collect();
        for mark in self.all.iter() {
            let line = Stroke::new(cx.theme.sizes.hairline_px, look::colour(cx.theme, mark.kind).gamma_multiply(0.7));
            for (span, on) in &mark.spots {
                let Some((start, end)) = along(cx, view, *span) else { continue };
                let (from, to) = (view.visible().map(|v| span.start() >= v.start()), view.visible().map(|v| span.end() <= v.end()));
                let lanes = if on.is_some() { bodies.as_slice() } else { &whole };
                for (_, body) in lanes.iter().filter(|(track, _)| track == on) {
                    let frame = Frame {
                        rect: *body,
                        o: cx.orientation,
                        k: 1.0,
                        pixels: PixelGrid::POINTS,
                    };
                    let across = |at: f64| [frame.sharp(at, 0.0), frame.sharp(at, frame.thick())];
                    if from == Ok(true) {
                        painter.line_segment(across(start), line);
                    }
                    if span.end() > span.start() {
                        if to == Ok(true) {
                            painter.line_segment(across(end), line);
                        }
                        painter.rect_filled(frame.rect(start, end, 0.0, cx.theme.sizes.emphasis_px), 0.0, line.color);
                    }
                }
            }
        }
    }
}

/// Points along the axis of `cx` from the start to the end of `span`, held to it; `None` when it is off the axis.
pub(crate) fn along(cx: &ViewCx<'_>, view: &ViewState, span: TickSpan) -> Option<(f64, f64)> {
    let start = cx.axis.offset_of(view.clock(), span.start())?;
    let end = cx.axis.offset_of(view.clock(), span.end())?;
    let is_off = end.get() < cx.axis.start().get() || start.get() > cx.axis.end().get();
    (!is_off).then(|| (cx.axis.along_clamped(start), cx.axis.along_clamped(end)))
}

impl LaneView for MarksLane {
    fn name(&self) -> &'static str {
        "Markers"
    }

    fn place(&self) -> ViewPlace {
        ViewPlace { pinned: true, ..ViewPlace::default() }
    }

    fn across_px(&self, theme: &Theme, o: Orientation) -> f32 {
        match o {
            Orientation::Horizontal => ROWS * theme.sizes.comment_row_px + 2.0 * LANE_PAD_PX,
            Orientation::Vertical => COLUMN_PX,
        }
    }

    fn takes_pointer(&self) -> bool {
        true
    }

    fn paint(&mut self, ui: &mut Ui, cx: &ViewCx<'_>, view: &mut ViewState) {
        let (theme, row_px) = (cx.theme, cx.theme.sizes.comment_row_px);
        let frame = Frame {
            rect: cx.rect,
            o: cx.orientation,
            k: 1.0,
            pixels: PixelGrid::POINTS,
        };
        let edge = [frame.pt(0.0, frame.thick()), frame.pt(frame.len(), frame.thick())];
        ui.painter().line_segment(edge, Stroke::new(theme.sizes.hairline_px, theme.colors.line));
        // the lines go over the other lanes, past this lane's own clip
        self.lines(&Painter::new(ui.ctx().clone(), ui.layer_id(), cx.lanes_area), cx, view);
        let (rows, least) = match cx.orientation {
            Orientation::Horizontal => (((frame.thick() - 2.0 * LANE_PAD_PX) / row_px) as usize, CHIP_MIN_PX),
            Orientation::Vertical => (1, row_px),
        };
        let places = self.places(cx, view);
        for chip in chips(&places, (rows, frame.len() as f32, least)) {
            self.chip(ui, theme, (&frame, row_px), &chip);
        }
        if places.is_empty() && cx.orientation == Orientation::Horizontal {
            let hint = match self.all.len() {
                0 => "No marker on this timeline".to_owned(),
                n => format!("No marker in this window, {n} outside: the overview shows them"),
            };
            let at = cx.rect.left_center() + vec2(8.0, 0.0);
            ui.painter().text(at, Align2::LEFT_CENTER, hint, theme.ui_font(), theme.colors.ink3);
        }
    }

    fn head_tip(&self, ui: &mut Ui, theme: &Theme) {
        let mut card = Card::new(ui, theme);
        card.text(&format!("{} markers, {} not on this timeline", self.all.len() + self.unplaced, self.unplaced));
        card.text(
            "Each with its kind, name and author; a robot is an agent. The ruler and the overview show them too. A click goes there, a right click changes one.",
        );
        card.line("disc: Note   pennant: Flag   ribbon: Bookmark   triangle: Issue");
    }

    fn overview(&mut self, painter: &Painter, theme: &Theme, (rect, o): (Rect, Orientation), run: TickSpan) {
        let (start, len) = (run.start().0 as f64, (run.end().0 as f64 - run.start().0 as f64).max(1.0));
        let room = super::along(rect.size().to_pos2(), o);
        let places: Vec<_> = self
            .all
            .iter()
            .enumerate()
            .map(|(n, mark)| (n, ((mark.hull.start().0 as f64 - start) / len) as f32 * room))
            .filter(|(_, at)| (0.0..=room).contains(at))
            .collect();
        let mut left = lock(&self.left);
        left.overview.clear();
        for (at, group) in look::groups(&places) {
            let shape = glyph_rect(rect, at, o);
            look::glyph(painter, theme, shape, look::first_kind(group.iter().filter_map(|&n| self.all.get(n))));
            left.overview.push((shape, group));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Chip, chips};

    #[test]
    fn chips_take_a_free_row_shorten_for_the_next_and_the_rest_is_counted() {
        let places = [(0, 0.0), (1, 10.0), (2, 20.0), (3, 100.0), (4, 990.0)];
        let made = chips(&places, (2, 1_000.0, 80.0));
        let chip = |start, room, row, group: &[usize]| Chip { start, room, row, group: group.to_vec() };
        assert_eq!(
            made,
            [
                chip(0.0, 100.0, 0, &[0]),
                chip(10.0, 910.0, 1, &[1, 2]),
                chip(100.0, 900.0, 0, &[3]),
                chip(920.0, 80.0, 1, &[4]),
            ],
            "the third has no room and joins the second; the last starts early enough to be read"
        );
    }
}
