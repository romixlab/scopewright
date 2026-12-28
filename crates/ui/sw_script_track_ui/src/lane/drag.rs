//! Dragging a flag or a bar of the lane: whole, or a bar by one of its ends.

use super::ScriptsLane;
use crate::flags::Spot;
use crate::left::change;
use crate::play::time;
use egui::{CursorIcon, Key, Modifiers, PointerButton, Pos2, Response, Ui, Vec2};
use eventfull_time::Rounding;
use eventfull_timeline::frame::Frame;
use eventfull_view::{Orientation, ViewState, Viewport};
use std::ops::Range;
use sw_api_types::TimeRange;
use sw_capture::Tick;
use sw_script_api::{EntryPlace, ScriptEntryChangeOwned, ScriptEntryInfoOwned};

/// How near an end of a bar the pointer takes the end, in points.
const EDGE_PX: f32 = 6.0;
/// The shortest a drag of an end leaves a bar, in points.
const LEFT_PX: f32 = 1.0;

/// What of a flag or a bar the pointer holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Grip {
    Whole,
    Start,
    End,
}

/// A drag under way, in points along the lane.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Drag {
    grip: Grip,
    /// What stays on the lane: the flag's own place, or where a bar was pressed.
    from: f32,
    by: f32,
}

impl Drag {
    /// How far a whole one goes on a lane `len` points long.
    fn shift(&self, len: f32) -> f32 {
        (self.from + self.by).clamp(0.0, len) - self.from
    }

    /// Where it brings `spot` on a lane `len` points long: an end stops at the other one.
    fn brings(&self, spot: &Spot, len: f32) -> Range<f32> {
        match self.grip {
            Grip::Whole => spot.at + self.shift(len)..spot.to + self.shift(len),
            Grip::Start => (spot.at + self.by).min(spot.to - LEFT_PX).max(0.0)..spot.to,
            Grip::End => spot.at..(spot.to + self.by).max(spot.at + LEFT_PX).min(len),
        }
    }

    /// The place of an entry at `place`, drawn at `spot`, once it is let go of; `tick` is the time at a point of the lane.
    fn place(&self, place: EntryPlace, (spot, len): (&Spot, f32), tick: impl Fn(f32) -> Option<Tick>) -> Option<EntryPlace> {
        let there = self.brings(spot, len);
        let (range, track) = match place {
            EntryPlace::Moment(_) => return Some(EntryPlace::Moment(time(tick(there.start)?))),
            EntryPlace::Stretch(range) => (range, None),
            EntryPlace::OnTrack { track, range } => (range, Some(track)),
            EntryPlace::Unknown(_) => return None,
        };
        let range = self.stretch(range, (&there, len), tick)?;
        // a check stays on its track
        Some(track.map_or(EntryPlace::Stretch(range), |track| EntryPlace::OnTrack { track, range }))
    }

    /// The times of a bar over `range` once it is let go of at `there` on a lane `len` points long; `tick` is the time at a
    /// point of the lane.
    fn stretch(&self, range: TimeRange, (there, len): (&Range<f32>, f32), tick: impl Fn(f32) -> Option<Tick>) -> Option<TimeRange> {
        Some(match self.grip {
            Grip::Whole => {
                // its ends may be off the lane, where no point has a time
                let by = tick(self.from + self.shift(len))?.0.saturating_sub(tick(self.from)?.0);
                let moved = |at: i64| time(Tick(at.saturating_add(by)));
                TimeRange { start: moved(range.start.raw()), end: moved(range.end.raw()) }
            }
            Grip::Start => {
                let last = range.end.raw().saturating_sub(1);
                TimeRange {
                    start: time(Tick(tick(there.start)?.0.min(last))),
                    end: range.end,
                }
            }
            Grip::End => {
                let first = range.start.raw().saturating_add(1);
                TimeRange {
                    start: range.start,
                    end: time(Tick(tick(there.end)?.0.max(first))),
                }
            }
        })
    }
}

/// What a press `along` the lane, `len` points long, takes of `spot`: an end of a bar that is on screen, or all of it.
fn grip(spot: &Spot, along: f32, (len, least): (f32, f32)) -> Grip {
    let is_near = |end: f32| (along - end).abs() <= EDGE_PX;
    if !spot.is_bar(least) {
        Grip::Whole
    } else if spot.at > 0.0 && is_near(spot.at) {
        Grip::Start
    } else if spot.to < len && is_near(spot.to) {
        Grip::End
    } else {
        Grip::Whole
    }
}

/// How far `way` goes along the lane of `frame`.
const fn along(frame: &Frame, way: Vec2) -> f32 {
    match frame.o {
        Orientation::Horizontal => way.x,
        Orientation::Vertical => way.y,
    }
}

/// Shows by the cursor that an end of a bar of `frame` can be dragged.
fn show_resize(ui: &Ui, frame: &Frame) {
    ui.ctx().set_cursor_icon(match frame.o {
        Orientation::Horizontal => CursorIcon::ResizeHorizontal,
        Orientation::Vertical => CursorIcon::ResizeVertical,
    });
}

impl ScriptsLane {
    /// Where along the lane the flag or bar `response` of `entry` at `spot` is dragged to; changes the entry once it is let
    /// go of, and nothing after Esc. `least` is the least room of a flag.
    pub(super) fn dragged(
        &self,
        ui: &Ui,
        (view, frame): (&ViewState, &Frame),
        (response, spot, least): (&Response, &Spot, f32),
        entry: &ScriptEntryInfoOwned,
    ) -> Option<Range<f32>> {
        let place = entry.place.filter(|place| !matches!(place, EntryPlace::Unknown(_)))?;
        if !response.sense.senses_drag() {
            return None;
        }
        let len = frame.len() as f32;
        let point = |pos: Pos2| along(frame, pos - frame.rect.min);
        let id = response.id.with("dragged");
        let hovered = response.hover_pos().map(|pos| grip(spot, point(pos), (len, least)));
        if response.drag_started_by(PointerButton::Primary) {
            let pressed = ui.input(|input| input.pointer.press_origin()).map_or(spot.at, point);
            let from = if matches!(place, EntryPlace::Moment(_)) { spot.at } else { pressed };
            let grip = grip(spot, pressed, (len, least));
            ui.data_mut(|data| data.insert_temp(id, Drag { grip, from, by: 0.0 }));
        }
        let under_way: Option<Drag> = ui.data(|data| data.get_temp(id));
        if under_way.map(|drag| drag.grip).or(hovered).is_some_and(|grip| grip != Grip::Whole) {
            show_resize(ui, frame);
        }
        let mut drag = under_way?;
        if ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape)) {
            ui.data_mut(|data| data.remove::<Drag>(id));
            return None;
        }
        drag.by += along(frame, response.drag_delta());
        if !response.drag_stopped() {
            ui.data_mut(|data| data.insert_temp(id, drag));
            return Some(drag.brings(spot, len));
        }
        ui.data_mut(|data| data.remove::<Drag>(id));
        self.let_go((view, frame), (&drag, spot), (entry, place));
        None
    }

    /// Asks for the place that `drag` brought `entry` to, which was at `place` and drawn at `spot`; nothing where it did not
    /// move.
    fn let_go(
        &self,
        (view, frame): (&ViewState, &Frame),
        (drag, spot): (&Drag, &Spot),
        (entry, place): (&ScriptEntryInfoOwned, EntryPlace),
    ) {
        let Some(vp) = Viewport::new(frame.len()) else { return };
        let tick = |at: f32| view.tick_at_px(at.into(), vp, Rounding::NearestEven).ok();
        let there = drag.place(place, (spot, frame.len() as f32), tick).filter(|_| drag.by.abs() > f32::EPSILON);
        if let Some(there) = there {
            self.ask(change(entry, ScriptEntryChangeOwned::Move(there)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEN: f32 = 1_000.0;
    const LEAST: f32 = 80.0;

    fn spot(at: f32, to: f32) -> Spot {
        Spot { at, to, room: LEN, group: vec![ww_si::Index::new(0)] }
    }

    /// A point is ten ticks.
    #[expect(clippy::unnecessary_wraps, reason = "as the time at a point of a lane is asked for")]
    fn tick(along: f32) -> Option<Tick> {
        Some(Tick(along.round() as i64 * 10))
    }

    fn over(start: i64, end: i64) -> EntryPlace {
        EntryPlace::Stretch(TimeRange { start: time(Tick(start)), end: time(Tick(end)) })
    }

    #[test]
    fn a_bar_is_taken_by_an_end_on_screen_or_whole() {
        let lane = (LEN, LEAST);
        let bar = spot(100.0, 300.0);
        assert_eq!([98.0, 200.0, 297.0].map(|at| grip(&bar, at, lane)), [Grip::Start, Grip::Whole, Grip::End]);
        let cut = spot(0.0, LEN);
        assert_eq!([2.0, 998.0].map(|at| grip(&cut, at, lane)), [Grip::Whole, Grip::Whole], "its ends are off the lane");
        assert_eq!(grip(&spot(100.0, 120.0), 100.0, lane), Grip::Whole, "a short one is a flag");
    }

    #[test]
    fn a_whole_bar_keeps_its_length_also_where_it_is_cut() {
        let drag = Drag { grip: Grip::Whole, from: 200.0, by: -50.0 };
        assert_eq!(drag.place(over(1_000, 3_000), (&spot(100.0, 300.0), LEN), tick), Some(over(500, 2_500)));
        assert_eq!(drag.place(over(-7_000, 3_000), (&spot(0.0, 300.0), LEN), tick), Some(over(-7_500, 2_500)));
    }

    #[test]
    fn an_end_moves_alone_and_stops_at_the_other() {
        let bar = spot(100.0, 300.0);
        let to = |grip, by| Drag { grip, from: 100.0, by }.place(over(1_000, 3_000), (&bar, LEN), tick);
        assert_eq!(to(Grip::Start, 50.0), Some(over(1_500, 3_000)));
        assert_eq!(to(Grip::Start, 900.0), Some(over(2_990, 3_000)));
        assert_eq!(to(Grip::End, 50.0), Some(over(1_000, 3_500)));
        assert_eq!(to(Grip::End, -900.0), Some(over(1_000, 1_010)));
    }

    #[test]
    fn a_flag_stays_on_the_lane() {
        let drag = Drag { grip: Grip::Whole, from: 100.0, by: -500.0 };
        let place = EntryPlace::Moment(time(Tick(1_000)));
        assert_eq!(drag.place(place, (&spot(100.0, 100.0), LEN), tick), Some(EntryPlace::Moment(time(Tick(0)))));
    }
}
