//! The Spectrum view's chart with what stands around it: the cursors and the limits passed over it, the tones beside or
//! under it; and what a click, the menu and the frequency pointed at elsewhere do to it.

use crate::chart::Drawn;
use crate::compute::{Lines, Shown};
use crate::look::Look;
use crate::readout;
use crate::toolbar::{self, Act, Now};
use egui::{Rect, UiBuilder, Vec2, vec2};
use sw_linked_ui::frequency::{self, On};
use sw_sound::Spectrum;
use ve_chart::{Hit, Reading, Side};
use ve_chart_ui::{Card, ChartResponse, ChartView};
use ve_theme::Tokens;

/// The width from which the tones are listed beside the chart, in points; under it they are below.
const BESIDE_PX: f32 = 640.0;
/// The width of the list beside the chart, in points.
const LIST_PX: f32 = 310.0;
/// The least height of the chart with the list under it, in points: a lower tile scrolls.
const CHART_MIN_PX: f32 = 180.0;
/// The height of the list and the figures under the chart, in points.
const BELOW_PX: f32 = 260.0;
/// The height the figures and the choice of the channel take of the list's room, in points.
const FIGURES_PX: f32 = 160.0;

/// The chart of what is shown, and what is kept of it from frame to frame.
pub(super) struct Plot<'a> {
    pub(super) shown: &'a Shown,
    /// The number of what is shown.
    pub(super) number: u64,
    pub(super) look: &'a mut Look,
    /// The chart, and what it was made of.
    pub(super) drawn: &'a mut Option<((u64, Look), Drawn)>,
    pub(super) view: &'a mut ChartView,
    /// The frequency of the tone under the pointer in the list, and the one read on the chart.
    pub(super) pointed: &'a mut [Option<f64>; 2],
    /// The frequency and the level the menu was opened at.
    pub(super) menu_at: &'a mut Option<[f64; 2]>,
}

/// Where the chart is, and the list of the tones where it is shown.
#[derive(Clone, Copy)]
struct Rooms {
    chart: Rect,
    list: Option<Rect>,
}

impl Rooms {
    /// In `room`: beside each other, `gap` apart, where it is wide enough, else over each other, higher than the room where
    /// that is low.
    fn of(room: Rect, gap: f32, has_list: bool) -> Self {
        if !has_list {
            return Self { chart: room, list: None };
        }
        if room.width() >= BESIDE_PX {
            let (chart, list) = room.split_left_right_at_x(room.right() - LIST_PX);
            return Self { chart: chart.with_max_x(chart.right() - gap), list: Some(list) };
        }
        let height = (room.height() - BELOW_PX - gap).max(CHART_MIN_PX);
        let chart = Rect::from_min_size(room.min, vec2(room.width(), height));
        let list = Rect::from_min_size(chart.left_bottom() + vec2(0.0, gap), vec2(room.width(), BELOW_PX));
        Self { chart, list: Some(list) }
    }

    /// Both together.
    fn all(self) -> Rect {
        self.list.map_or(self.chart, |list| self.chart.union(list))
    }

    /// Moved by `by`.
    fn moved(self, by: Vec2) -> Self {
        Self {
            chart: self.chart.translate(by),
            list: self.list.map(|list| list.translate(by)),
        }
    }
}

impl Plot<'_> {
    /// Draws it all, as `now` stands; `id` is the view's. How large the chart is and what was asked.
    pub(super) fn ui(&mut self, ui: &mut egui::Ui, now: Now<'_>, id: egui::Id) -> (Vec2, Option<Act>) {
        let (Some(read), Some(lines)) = (&self.shown.read, &self.shown.lines) else {
            return (Vec2::ZERO, None);
        };
        readout::cursors(ui, (&read.spectrum, lines), self.look);
        readout::passed(ui, lines);
        let room = ui.available_rect_before_wrap();
        let rooms = Rooms::of(room, Tokens::of_ui(ui).space.s, !self.look.no_peaks);
        let act = if rooms.all().height() > room.height() + 1.0 {
            let scroll = egui::ScrollArea::vertical().id_salt("spectrum.room");
            let shown = scroll.show(ui, |ui| {
                let (whole, _) = ui.allocate_exact_size(rooms.all().size(), egui::Sense::hover());
                self.parts(ui, rooms.moved(whole.min - room.min), (now, id))
            });
            shown.inner
        } else {
            self.parts(ui, rooms, (now, id))
        };
        (rooms.chart.size(), act)
    }

    /// The chart and the list, each in its room.
    fn parts(&mut self, ui: &mut egui::Ui, rooms: Rooms, (now, id): (Now<'_>, egui::Id)) -> Option<Act> {
        let (Some(read), Some(lines)) = (&self.shown.read, &self.shown.lines) else {
            return None;
        };
        let chart = UiBuilder::new().max_rect(rooms.chart);
        let act = ui.scope_builder(chart, |ui| self.chart(ui, (&read.spectrum, lines), (now, id))).inner;
        self.pointed[0] = rooms.list.and_then(|list| {
            let height = (list.height() - FIGURES_PX).max(BELOW_PX - FIGURES_PX);
            let how = (self.pointed[1], height);
            let list = UiBuilder::new().max_rect(list);
            ui.scope_builder(list, |ui| readout::tones(ui, (lines, self.shown.sound), self.look, how)).inner
        });
        act
    }

    /// The chart; what its menu asked.
    fn chart(&mut self, ui: &mut egui::Ui, of: (&Spectrum, &Lines), (now, id): (Now<'_>, egui::Id)) -> Option<Act> {
        let is_drawn = self.drawn.as_ref().is_some_and(|((number, look), _)| *number == self.number && look == self.look);
        if !is_drawn {
            let drawn = Drawn::of(self.shown, self.look, now.kept);
            *self.drawn = drawn.map(|drawn| ((self.number, self.look.clone()), drawn));
        }
        let (_, drawn) = self.drawn.as_ref()?;
        let on = On::Spectrum(id);
        self.view.link_x(self.pointed[0].or_else(|| frequency::pointed(ui.ctx(), on)));
        let keys = eventfull_timeline::input::input_map(ui.ctx());
        self.view.set_wheel_keys(keys.wheel, keys.strips);
        let shift = ui.input(|input| input.modifiers.shift);
        let fill = |hit: &Hit, card: &mut Card| fill(of, (drawn, self.look), hit, (shift, card));
        let shown = sw_panels::puck::chart(ui, self.view, |ui, view| view.show_with(ui, &drawn.chart, fill));
        let at = self.pointer(&shown);
        frequency::point(ui.ctx(), on, at.map(|at| at[0]));
        self.pointed[1] = shown
            .reading
            .map(|hit| hit.values[0])
            .filter(|_| shown.response.hovered() || shown.response.has_focus());
        let set = shown.clicked.map(|hit| hit.values[0]);
        let empty = at.filter(|_| shown.response.clicked() && !shown.response.double_clicked());
        if let Some(hertz) = set.or(empty.map(|at| at[0])) {
            self.look.cursors[usize::from(shift)] = Some(hertz);
        }
        if shown.response.secondary_clicked() {
            *self.menu_at = at;
        }
        toolbar::menu(&shown.response, self.look, (*self.menu_at, now))
    }

    /// The frequency and the level under the pointer, where it is on the chart.
    fn pointer(&self, shown: &ChartResponse) -> Option<[f64; 2]> {
        let at = shown.response.hover_pos()? - shown.response.rect.min.ceil();
        let pane = self.view.scene().panes().first().filter(|pane| pane.rect.holds(at.into()))?;
        pane.place.value(Side::Left, [f64::from(at.x), f64::from(at.y)])
    }
}

/// Completes the card of the mark `hit`: how a level stands to the kept trace and to cursor A, and what a click does.
fn fill((spectrum, lines): (&Spectrum, &Lines), (drawn, look): (&Drawn, &Look), hit: &Hit, (shift, card): (bool, &mut Card)) {
    card.click = Some(format!("Puts cursor {} here", if shift { "B" } else { "A; with Shift, B" }));
    if let Some(at) = look.cursors.into_iter().flatten().find(|at| hit.row.is_none() && *at == hit.values[0]) {
        // a cursor has no level of its own: that of the line there
        let level = readout::level_at_cursor((spectrum, lines), look.channel, at);
        card.value = level.unwrap_or_default();
        return;
    }
    let Some(channel) = hit.layer.checked_sub(drawn.level).filter(|channel| *channel < lines.level.len()) else {
        return;
    };
    let [hertz, level] = hit.values;
    let mut less =
        |name: &str, other: f64| card.rows.insert(1.min(card.rows.len()), (name.to_owned(), format!("{:+.1} dB", level - other)));
    let cursor = look.cursors[0].and_then(|at| readout::level_at(lines.level.get(channel)?, spectrum, at));
    if let Some(cursor) = cursor {
        less("To cursor A", cursor);
    }
    let kept = lines.kept.get(channel).map(|line| {
        let layer = ve_chart::Layer::new("", ve_chart::Mark::Line(line.clone()), ve_chart::Look::series(0));
        ve_chart::read(&layer, hertz)
    });
    if let Some(Some(Reading::Point { values, .. })) = kept {
        less("To the kept trace", values[1]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;

    #[test]
    fn the_list_is_beside_a_wide_chart_and_under_a_narrow_one() {
        let of = |width, height| Rooms::of(Rect::from_min_size(pos2(10.0, 20.0), vec2(width, height)), 8.0, true);
        let wide = of(900.0, 400.0);
        let list = wide.list.expect("a list");
        assert!(wide.chart.right() < list.left() && list.right() == 910.0 && wide.all().height() == 400.0);
        let narrow = of(400.0, 600.0);
        assert!(narrow.chart.bottom() < narrow.list.expect("a list").top() && narrow.all().height() == 600.0);
        assert_eq!(of(400.0, 200.0).chart.height(), CHART_MIN_PX, "a low one scrolls");
    }
}
