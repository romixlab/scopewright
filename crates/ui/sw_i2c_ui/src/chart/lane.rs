//! One register of the chart (I2C-6): its name, the lowest and the highest value of the last minute, and the values as
//! a line that breaks where a read gave none.

use super::read::{Lane, SHOWN, Value, missed, reads_between};
use crate::named::name;
use egui::{Align, Layout, RichText, Sense, Shape, Stroke, Ui, WidgetType, lerp, pos2, remap, vec2};
use sw_i2c::watch::{in_unit_of, unit_of};
use sw_regmap::{ChipRegister, ChipValue};
use ve_theme::{Tip, UiExt as _};
use ww_si::units::Item;
use ww_si::{Count, Millis, Nanos};

/// Height of a lane's line, in points.
const HEIGHT: f32 = 40.0;
/// Digits after the point of a value whose register is not known.
const DIGITS: usize = 3;
/// More of the times between two reads than this between two values is a gap.
const GAP: f64 = 1.5;

/// How a lane is shown.
pub(super) struct Look<'a> {
    /// The register's name, without its bus and chip.
    pub(super) name: &'a str,
    /// The register in the chip's map; `None` while the map is not read or has it no more.
    pub(super) register: Option<&'a ChipRegister>,
    /// The time between two reads.
    pub(super) every: Millis<u32>,
    /// The right edge.
    pub(super) now: Nanos<i64>,
    /// Whether it is the register picked in the table.
    pub(super) is_picked: bool,
}

impl Look<'_> {
    /// `number` of the lane as the register counts, with its digits.
    fn text(&self, number: f64) -> String {
        let digits = match self.register.map(|register| &register.value) {
            Some(ChipValue::Number(scale)) => usize::from(scale.decimals),
            Some(ChipValue::Bits(_)) => 0,
            None => DIGITS,
        };
        let number = self.register.map_or(number, |register| in_unit_of(register, number));
        format!("{number:.digits$}")
    }

    /// The unit its values are shown in, a space before it; empty for a plain number.
    fn unit(&self, lane: &Lane) -> String {
        match self.register.map_or(lane.unit.as_str(), unit_of) {
            "" => String::new(),
            unit => format!(" {unit}"),
        }
    }
}

/// The lowest and the highest number of `values`; `None` for none.
fn extent(values: &[Value]) -> Option<(f64, f64)> {
    let first = values.first()?.number;
    let wider = |(low, high): (f64, f64), value: &Value| (low.min(value.number), high.max(value.number));
    Some(values.iter().fold((first, first), wider))
}

/// `values` cut where a read gave none.
fn stretches(values: &[Value], every: Millis<u32>) -> impl Iterator<Item = &[Value]> {
    values.chunk_by(move |a, b| reads_between(a.at, b.at, every) <= GAP)
}

/// Draws `lane` as `look` says; how many values it shows and how many reads gave none.
pub(super) fn draw(ui: &mut Ui, lane: &Lane, look: &Look<'_>) -> (Count<Item, u64>, Count<Item, u64>) {
    let from = look.now.get().saturating_sub(SHOWN.get());
    let first = lane.values.partition_point(|value| value.at.get() < from);
    let values = &lane.values[first..];
    let unit = look.unit(lane);
    let told = extent(values).map(|(low, high)| (look.text(low), look.text(high)));
    ui.horizontal(|ui| {
        let title = RichText::new(look.name);
        ui.label(if look.is_picked { title.strong() } else { title });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| match &told {
            Some((low, high)) => ui.label(format!("{low} to {high}{unit}")),
            None => ui.muted_label("no value yet"),
        });
    });
    let missed = missed(values, look.every, look.now);
    plot(ui, values, look);
    let about = match &told {
        Some((low, high)) => format!(
            "Lowest {low}, highest {high}{unit} in the last 60 s. {} readings, {} missed. The same lane stands on the timeline.",
            values.len(),
            missed.get()
        ),
        None => "No read gave a value yet. The I2C lane of the bus shows how each ended.".to_owned(),
    };
    let area = ui.min_rect();
    let hover = ui.interact(area.intersect(ui.clip_rect()), ui.id().with("lane"), Sense::hover());
    name(&hover, WidgetType::Image, &format!("Chart of {}", look.name));
    Tip::new(look.name).text(about).show(hover);
    (Count::new(values.len() as u64), missed)
}

/// The line of `values` over the last minute, the lowest at the bottom and the highest at the top.
fn plot(ui: &mut Ui, values: &[Value], look: &Look<'_>) {
    let t = ui.tokens();
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), HEIGHT), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, f32::from(t.radius.s), t.colors.wash);
    let Some((low, high)) = extent(values) else { return };
    let inner = rect.shrink(t.space.xs);
    let place = |value: &Value| {
        let age = look.now.get().saturating_sub(value.at.get()) as f64 / SHOWN.get() as f64;
        // a lane that never changed is a line in the middle
        let height = if high > low {
            remap(value.number, low..=high, 0.0..=1.0)
        } else {
            0.5
        };
        pos2(lerp(inner.right()..=inner.left(), age as f32), lerp(inner.bottom()..=inner.top(), height as f32))
    };
    let width = if look.is_picked { t.stroke.thick } else { t.stroke.medium };
    for stretch in stretches(values, look.every) {
        if let [alone] = stretch {
            painter.circle_filled(place(alone), width, t.colors.accent);
        } else {
            let line = stretch.iter().map(place).collect();
            painter.add(Shape::line(line, Stroke::new(width, t.colors.accent)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn values(millis: &[i64]) -> Vec<Value> {
        let value = |&millis: &i64| Value { at: Nanos::new(millis * 1_000_000), number: millis as f64 };
        millis.iter().map(value).collect()
    }

    #[test]
    fn a_line_breaks_where_a_read_gave_no_value() {
        let values = values(&[0, 100, 205, 400, 700, 800]);
        let lengths: Vec<_> = stretches(&values, Millis::new(100)).map(<[Value]>::len).collect();
        assert_eq!(lengths, [3, 1, 2]);
    }

    #[test]
    fn the_lowest_and_the_highest_are_found() {
        assert_eq!(extent(&values(&[300, 100, 200])), Some((100.0, 300.0)));
        assert_eq!(extent(&[]), None);
    }
}
