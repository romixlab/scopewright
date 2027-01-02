//! The parts that show more than the value now: a chart, and the last values of an item as a list.

use crate::draw::{Drawing, Room};
use crate::parts::{Bound, Part, item_of, model_of};
use crate::seats::Seat;
use egui::{ScrollArea, Ui, vec2};
use std::collections::VecDeque;
use sw_api::sw_layouts_api::{PANEL_LANE_SPAN_MAX, PanelLaneLook, PanelLaneScale};
use sw_lane_ui::PanelLane;
use sw_live::LiveItem;
use sw_panel_files::fit::{self, Fit};
use sw_panel_files::{KindOwned, NodeOwned, PanelOwned, number};
use sw_panels::LaneLooks;
use ve_device::{Kind, Lane, Number, Value};
use ve_theme::UiExt as _;
use ve_theme::props::hint;
use ww_si::units::{Item, Sample};
use ww_si::{Count, Millis};

/// Most samples of a stream in its chart.
const SAMPLES_MAX: Count<Sample, u16> = Count::new(512);
/// The least width of a chart, which has the rest of its row, and its height.
const CHART: egui::Vec2 = vec2(160.0, 56.0);
/// How many of the last values are in sight; the others are scrolled to.
const ROWS: u8 = 8;
/// The height of one of them.
const ROW: f32 = 20.0;

/// The last samples of a stream, for its chart.
#[derive(Debug, Default)]
pub(crate) struct History {
    samples: VecDeque<f32>,
    /// How many values of the item were taken.
    seen: Count<Item, u64>,
}

impl History {
    /// Takes the values that `seat` sent of `path` since the last call.
    pub(crate) fn follow(&mut self, seat: &Seat, path: &str, fit: &Fit) {
        let (Some(device), Some(model), Some(place)) = (&seat.device, &seat.model, &fit.place) else {
            return;
        };
        let items = device.model();
        let came = items.came(path);
        if came == self.seen {
            return;
        }
        if came < self.seen {
            // the device was reached anew and counts from the start
            *self = Self::default();
        }
        for value in items.after(path, self.seen) {
            let Ok(value) = place.read(value.bytes(), model) else {
                continue;
            };
            self.samples
                .extend(fit::charted_numbers(&value, &place.ty, model).into_iter().map(|number| number as f32));
        }
        let over = self.samples.len().saturating_sub(usize::from(SAMPLES_MAX.get()));
        drop(self.samples.drain(..over));
        self.seen = came;
    }

    /// The lowest and the highest sample, zero between them.
    fn reach(&self) -> (f32, f32) {
        let finite = self.samples.iter().copied().filter(|sample| sample.is_finite());
        let (low, high) = finite.fold((0.0_f32, 0.0_f32), |(low, high), sample| (low.min(sample), high.max(sample)));
        if low < high { (low, high) } else { (low, low + 1.0) }
    }
}

/// Gives each chart of `panel` the span its text asks for, where the person did not choose one. `before` is the panel
/// of the text before, whose spans were given and not chosen.
pub(crate) fn give_spans(panel: &PanelOwned, before: Option<&PanelOwned>, looks: &LaneLooks) {
    for node in &panel.nodes {
        let Some(span) = span_of(panel, node) else { continue };
        let name = lane_name(node);
        let now = looks.get(&name).span;
        let given = before.and_then(|before| {
            let node = before.nodes.iter().find(|old| old.id == node.id)?;
            span_of(before, node)
        });
        if now == LaneLooks::default().get(&name).span || Some(now) == given {
            looks.set(&name, PanelLaneLook { span, scale: PanelLaneScale::FromZero });
        }
    }
}

/// The span that the chart `node` of `panel` asks for, no longer than a lane may be.
fn span_of(panel: &PanelOwned, node: &NodeOwned) -> Option<Millis<u32>> {
    let KindOwned::Chart { span: Some(span), .. } = &node.kind else {
        return None;
    };
    let most = f64::from(PANEL_LANE_SPAN_MAX.get());
    Some(Millis::new((number::time(panel, span)?.get() * 1_000.0).clamp(1.0, most) as u32))
}

/// What the lane of `node` is called: its looks are kept under it, so it is not shared.
fn lane_name(node: &NodeOwned) -> String {
    format!("{} ({})", node.label, node.id)
}

impl Drawing<'_> {
    /// The last seconds of an item. A property has the small lane of every device panel; a stream, whose values no
    /// property holds, its last samples.
    pub(crate) fn chart(&mut self, ui: &mut Ui, (node, part): (&NodeOwned, &Part), room: Room) {
        let from = self.view.sources();
        let state = self.view.state(node, part);
        let height = match room {
            Room::Cell { height } => height.max(CHART.y),
            Room::Column | Room::Row => CHART.y,
        };
        let size = vec2(ui.available_width().max(CHART.x), height);
        let item = item_of(node, from).and_then(|(seat, path)| Some((seat.device.as_ref()?, path)));
        match (item, &part.bound) {
            (Some((device, path)), Bound::Item(fit)) if !fit.is_stream => {
                let item = LiveItem { role: device.place().role.clone(), name: path.to_owned() };
                let refused = device.missing(path);
                let name = lane_name(node);
                let lane = PanelLane::new(&name, &item).about(&part.about).size(size).refused(refused);
                let lane = match fit.place.as_ref().and_then(|place| place.field.as_deref()) {
                    Some(field) => lane.field(field),
                    None => lane,
                };
                lane.show(ui, device.lanes());
            }
            _ => {
                let samples: Vec<f32> = part.history.samples.iter().copied().collect();
                let (bottom, top) = part.history.reach();
                let lane = Lane::new(&node.label, &part.about).trace(Kind::Data, &samples, top).bottom(bottom);
                ui.add(lane.size(size).state(state));
            }
        }
    }

    /// The last values of an item, the newest first.
    pub(crate) fn table(&mut self, ui: &mut Ui, node: &NodeOwned, part: &Part) {
        let from = self.view.sources();
        let state = self.view.state(node, part);
        let (Bound::Item(fit), Some((seat, path)), Some(model)) = (&part.bound, item_of(node, from), model_of(node, from)) else {
            ui.add(Value::new(&node.label, &part.about, Number::text(None::<String>, "")).state(state));
            return;
        };
        let (Some(device), Some(place)) = (&seat.device, &fit.place) else {
            return;
        };
        let values: Vec<_> = device.model().after(path, Count::new(0)).collect();
        ui.vertical(|ui| {
            if values.is_empty() {
                hint(ui, state.why().unwrap_or("No value came yet."));
                return;
            }
            ui.muted_label(format!("the last {} values, the newest first", values.len()));
            let area = ScrollArea::vertical()
                .id_salt(&node.id)
                .max_height(f32::from(ROWS) * ROW)
                .auto_shrink([false, true]);
            area.show_rows(ui, ROW, values.len(), |ui, rows| {
                for value in values.iter().rev().skip(rows.start).take(rows.len()) {
                    let text = match place.read(value.bytes(), model) {
                        Ok(value) => fit::text_of(&value, fit, None, model),
                        Err(why) => why,
                    };
                    ui.label(format!("{text} {}", part.symbol));
                }
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::History;

    #[test]
    fn a_chart_reaches_to_zero_and_has_a_height() {
        let of = |samples: &[f32]| History { samples: samples.iter().copied().collect(), ..History::default() }.reach();
        assert_eq!(of(&[]), (0.0, 1.0));
        assert_eq!(of(&[2.0, 5.0]), (0.0, 5.0));
        assert_eq!(of(&[-2.0, f32::NAN, 5.0]), (-2.0, 5.0));
    }
}
