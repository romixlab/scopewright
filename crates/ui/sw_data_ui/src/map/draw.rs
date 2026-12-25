//! A map on the screen: its room, its axes, the picture, the line of a cut and the scale of colours.

use super::{Way, picture, words};
use egui::emath::GuiRounding as _;
use egui::text::{LayoutJob, TextWrapping};
use egui::{Align2, Color32, CornerRadius, FontId, Mesh, Painter, Pos2, Rect, Sense, Shape, Stroke, StrokeKind};
use egui::{TextureId, Ui, Vec2, WidgetInfo, WidgetType, pos2, vec2};
use eventfull_dataset::Unit;
use eventfull_dataset_view::{ColourFit, Map, MapSpec, Size, ValueRange};
use eventfull_view::heatmap::ColourMap;
use ve_theme::{Tip, Tokens, paint_disabled_hatch};

/// The room beside the map for the texts of its ticks, in digits.
const TICK_DIGITS: f32 = 8.0;
/// The room for the texts of the scale of colours, in digits.
const SCALE_DIGITS: f32 = 12.0;
/// The least room the picture is drawn in, in digits and in lines of text.
const LEAST: Vec2 = vec2(10.0, 4.0);
/// The steps the scale of colours is drawn in.
const SCALE_STEPS: usize = 64;

/// How a map is written: its font, its colour and how large a digit is.
pub(super) struct Pen {
    font: FontId,
    colour: Color32,
    pub(super) digit: Vec2,
}

impl Pen {
    pub(super) fn of(ui: &Ui, t: &Tokens) -> Self {
        let font = t.type_scale.caption.font_id();
        let digit = ui.painter().layout_no_wrap("0".to_owned(), font.clone(), t.colors.text_muted).size();
        Self { font, colour: t.colors.text_muted, digit }
    }

    /// Writes `text` on one line at `at`, cut at `width`; the room it took.
    fn write(&self, painter: &Painter, (at, align): (Pos2, Align2), text: String, width: f32) -> Rect {
        let mut job = LayoutJob::simple_singleline(text, self.font.clone(), self.colour);
        job.wrap = TextWrapping::truncate_at_width(width.max(0.0));
        let galley = painter.layout_job(job);
        let rect = align.anchor_size(at, galley.size());
        painter.galley(rect.min, galley, self.colour);
        rect
    }
}

/// Where the parts of a map lie in its room.
#[derive(Debug, Clone, Copy)]
pub(super) struct Parts {
    /// The picture.
    pub(super) area: Rect,
    /// The scale of colours.
    pub(super) scale: Rect,
}

impl Parts {
    /// The parts in `room`; `None` where the picture would be too small to read.
    pub(super) fn of(room: Rect, pen: &Pen, t: &Tokens, pixels_per_point: f32) -> Option<Self> {
        let (digit, gap) = (pen.digit, t.space.xs);
        let beside = digit.y + digit.x * SCALE_DIGITS + 3.0 * gap;
        let area = Rect::from_min_max(
            room.min + vec2(digit.x * TICK_DIGITS + gap, digit.y + gap),
            room.max - vec2(beside, 2.0 * digit.y + 2.0 * gap),
        );
        let area = area.round_to_pixels(pixels_per_point);
        if !(area.width() >= LEAST.x * digit.x && area.height() >= LEAST.y * digit.y) {
            return None;
        }
        let left = area.right() + 2.0 * gap;
        let scale = Rect::from_min_max(pos2(left, area.top()), pos2(left + digit.y, area.bottom()));
        Some(Self { area, scale })
    }

    /// The room of the picture, in points.
    pub(super) fn size(&self) -> Size {
        Size {
            width: f64::from(self.area.width()),
            height: f64::from(self.area.height()),
        }
    }
}

/// What is drawn of a map in one frame.
pub(super) struct Drawing<'a> {
    pub(super) map: &'a Map,
    /// What the map was read for: it names the axes.
    pub(super) spec: &'a MapSpec,
    pub(super) texture: TextureId,
    /// Where the texture lies; it may reach out of the picture's room.
    pub(super) placed: Rect,
    /// The way the cut runs, and how far it is from the low end of the other axis, in points.
    pub(super) cut: Option<(Way, f64)>,
}

impl Drawing<'_> {
    /// Draws the picture, its axes and the cut. The number of shapes does not grow with the cells.
    pub(super) fn paint(&self, ui: &Ui, parts: &Parts, pen: &Pen, t: &Tokens) {
        let area = parts.area;
        let inside = ui.painter().with_clip_rect(area);
        inside.rect_filled(area, CornerRadius::ZERO, t.colors.surface);
        if self.map.missing.get() > 0 {
            // the picture is clear where a cell is missing, so the hatch shows there alone
            paint_disabled_hatch(&inside, t, area.intersect(self.placed), CornerRadius::ZERO, &[]);
        }
        let whole = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
        // spirit-level: allow(ui-colour-literal) a white tint leaves the colours of the picture as they are
        inside.image(self.texture, self.placed, whole, Color32::WHITE);
        if let Some((way, at)) = self.cut {
            let line = match way {
                Way::Across => {
                    let y = area.bottom() - at as f32;
                    [pos2(area.left(), y), pos2(area.right(), y)]
                }
                Way::Up => {
                    let x = area.left() + at as f32;
                    [pos2(x, area.top()), pos2(x, area.bottom())]
                }
            };
            // a line in the ground's colour under it: it is seen on every colour of the map
            inside.line_segment(line, Stroke::new(t.stroke.medium + 2.0 * t.stroke.thin, t.colors.bg));
            inside.line_segment(line, Stroke::new(t.stroke.medium, t.colors.accent));
        }
        let edge = Stroke::new(t.stroke.thin, t.colors.line_strong);
        ui.painter().rect_stroke(area, CornerRadius::ZERO, edge, StrokeKind::Outside);
        self.axes(ui.painter(), area, pen, t);
    }

    fn axes(&self, painter: &Painter, area: Rect, pen: &Pen, t: &Tokens) {
        let (gap, stroke) = (t.space.xs, Stroke::new(t.stroke.thin, t.colors.line_strong));
        let mut free = f32::NEG_INFINITY;
        for tick in &self.map.across.ticks {
            let x = area.left() + tick.at as f32;
            if !area.x_range().contains(x) {
                continue;
            }
            painter.line_segment([pos2(x, area.bottom()), pos2(x, area.bottom() + gap)], stroke);
            let half = tick.text.chars().count() as f32 * pen.digit.x / 2.0;
            if x - half > free {
                let at = (pos2(x, area.bottom() + gap), Align2::CENTER_TOP);
                free = pen.write(painter, at, tick.text.clone(), area.width()).right() + pen.digit.x;
            }
        }
        let mut last = f32::INFINITY;
        for tick in &self.map.up.ticks {
            let y = area.top() + tick.at as f32;
            if !area.y_range().contains(y) {
                continue;
            }
            painter.line_segment([pos2(area.left() - gap, y), pos2(area.left(), y)], stroke);
            if (last - y).abs() >= pen.digit.y {
                last = y;
                let at = (pos2(area.left() - gap, y), Align2::RIGHT_CENTER);
                pen.write(painter, at, tick.text.clone(), pen.digit.x * TICK_DIGITS);
            }
        }
        let across = words::titled(&self.spec.across, &self.map.across.unit);
        let beneath = pos2(area.center().x, area.bottom() + 2.0 * gap + pen.digit.y);
        pen.write(painter, (beneath, Align2::CENTER_TOP), across, area.width());
        let up = words::titled(&self.spec.up, &self.map.up.unit);
        let above = pos2(area.left() - pen.digit.x * TICK_DIGITS, area.top() - gap);
        // the name of the numbers has the other half of the line
        pen.write(painter, (above, Align2::LEFT_BOTTOM), up, area.width() / 2.0);
    }
}

/// The scale of colours beside a map.
pub(super) struct ColourScale<'a> {
    pub(super) colours: ColourMap,
    /// What the numbers are, with their unit.
    pub(super) title: String,
    pub(super) unit: &'a Unit,
    /// The numbers at the ends of the colours.
    pub(super) range: ValueRange,
    /// How the ends were found.
    pub(super) fit: ColourFit,
}

impl ColourScale<'_> {
    /// Draws a bar from the least number at its foot to the greatest at its head, both written beside it.
    pub(super) fn paint(&self, ui: &Ui, rect: Rect, pen: &Pen, t: &Tokens) {
        let (painter, range) = (ui.painter(), self.range);
        let one = range.lo == range.hi;
        let mut mesh = Mesh::default();
        let step = rect.height() / SCALE_STEPS as f32;
        for at in 0..SCALE_STEPS {
            let share = if one { 0.5 } else { (at as f64 + 0.5) / SCALE_STEPS as f64 };
            let foot = rect.bottom() - at as f32 * step;
            let part = Rect::from_min_max(pos2(rect.left(), foot - step), pos2(rect.right(), foot));
            mesh.add_colored_rect(part, picture::colour(self.colours, share));
        }
        painter.add(Shape::mesh(mesh));
        let edge = Stroke::new(t.stroke.thin, t.colors.line_strong);
        painter.rect_stroke(rect, CornerRadius::ZERO, edge, StrokeKind::Outside);
        let (right, width) = (rect.right() + t.space.xs, pen.digit.x * SCALE_DIGITS);
        let text = |v: f64| words::with_unit(&words::number(v), self.unit);
        pen.write(painter, (pos2(right, rect.top()), Align2::LEFT_TOP), text(range.hi), width);
        if !one {
            pen.write(painter, (pos2(right, rect.bottom()), Align2::LEFT_BOTTOM), text(range.lo), width);
        }
        let above = pos2(right + width, rect.top() - t.space.xs);
        let room = (above.x - ui.max_rect().left()) / 2.0;
        pen.write(painter, (above, Align2::RIGHT_BOTTOM), self.title.clone(), room);
        self.told(ui, rect);
    }

    /// Names the bar for a screen reader, and says in its card how its ends were found.
    fn told(&self, ui: &Ui, rect: Rect) {
        let ends = words::span((self.range.lo, self.range.hi), self.unit);
        let response = ui.interact(rect, ui.id().with("map-scale"), Sense::hover());
        response.widget_info(|| WidgetInfo::labeled(WidgetType::Image, true, format!("Colours: {ends}")));
        let about = match self.fit {
            ColourFit::All => "From the least number of the map to the greatest.".to_owned(),
            ColourFit::Quantiles { low, high } => {
                let percent = |share: f64| words::number((share * 1e4).round() / 1e2);
                format!(
                    "{} % of the cells lie below, {} % above. They have the colour of that end.",
                    percent(low.get()),
                    percent(1.0 - high.get())
                )
            }
        };
        Tip::new("Colours").value(ends).text(about).show(response);
    }
}
