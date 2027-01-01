//! What is drawn on a plot now, which one is chosen, and the gesture that changes it.

use super::history::History;
use super::item::{Field, Item, Kind};
use super::place::{self, Axes, Part};
use super::{Drawn, DrawnOn, say};
use crate::plot::read::Scene;
use crate::plot::words;
use egui::{Id, Pos2};
use eventfull_dataset_view::Side;
use eventfull_table_api::DRAWN_MAX;
use ww_si::{Count, units};

/// Why nothing can be drawn before the plot is there.
const NO_AXIS: &str = "the plot is not read yet.";

/// The most that may be drawn where a setting allows `items_max`: the contract's own limit holds beside it.
fn most(items_max: Count<units::Item, u16>) -> Count<units::Item, u64> {
    Count::new(u64::from(items_max.get()).min(DRAWN_MAX as u64))
}

/// The axes as the last frame drew them.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Shown {
    pub(super) axes: Axes,
    pub(super) units: say::Units,
}

impl Shown {
    /// The axes of `scene`. Heights stand on the left one, or on the right one where no curve is at the left.
    pub(super) fn of(scene: &Scene) -> Self {
        let plot = &scene.plot;
        let has_left = scene.spec.curves.iter().any(|curve| curve.side == Side::Left);
        let up = plot.right.as_ref().filter(|_| !has_left).unwrap_or(&plot.left);
        Self {
            axes: Axes { across: plot.bottom.values, up: up.values },
            units: say::Units { across: plot.bottom.unit.clone(), up: up.unit.clone() },
        }
    }
}

/// A handle that the pointer holds.
#[derive(Debug, Clone, Copy)]
pub(super) struct Held {
    pub(super) at: usize,
    pub(super) part: Part,
    /// The item as it was when the pointer was at `from`.
    pub(super) item: Item,
    pub(super) from: Pos2,
    /// The axes then: a zoom while the pointer holds it begins the move anew.
    pub(super) axes: Axes,
}

/// What changes the drawing until it lets go.
#[derive(Debug, Clone, Copy)]
pub(super) enum Hold {
    Pointer(Held),
    /// An arrow key that is down.
    Keys,
    /// A field that is dragged.
    Field(Field),
}

/// A gesture: however often it changes the drawing, it is one step to undo.
#[derive(Debug)]
struct Gesture {
    before: Drawn,
    by: Hold,
}

/// What a person draws on a plot.
#[derive(Debug)]
pub(in crate::plot) struct Drawing {
    pub(super) value: Drawn,
    /// What the caller has: what it gave last, or took since. The same again says nothing new, also before it took what
    /// changed here.
    given: Drawn,
    items_max: Count<units::Item, u64>,
    /// Whether it changed since the caller took it.
    is_fresh: bool,
    pub(super) chosen: Option<usize>,
    pub(super) history: History,
    gesture: Option<Gesture>,
    /// `None` until a plot is drawn.
    pub(super) shown: Option<Shown>,
    /// Where along the axis across the menu was opened, in points.
    pub(super) menu_at: Option<f64>,
    /// The handle that had the keyboard in the last frame.
    pub(super) focused: Option<(Id, usize)>,
    /// The handle under the pointer, or held by it.
    pub(super) lit: Option<(usize, Part)>,
    /// The handle round which the ring of the keyboard shows.
    pub(super) ring: Option<(usize, Part)>,
    /// Whether the handle of the chosen one takes the keyboard next, or the plot where none is chosen.
    pub(super) takes_focus: bool,
}

impl Drawing {
    pub(super) fn new(on: DrawnOn) -> Self {
        Self {
            given: on.value.clone(),
            value: on.value,
            items_max: most(on.items_max),
            is_fresh: false,
            chosen: None,
            history: History::default(),
            gesture: None,
            shown: None,
            menu_at: None,
            focused: None,
            lit: None,
            ring: None,
            takes_focus: false,
        }
    }

    /// Forgets the axes: the plot is not drawn, until it is again.
    pub(super) fn forget_axes(&mut self) {
        self.shown = None;
    }

    /// Takes what the caller gives, see [`draw_on`](crate::PlotView::draw_on).
    pub(super) fn set(&mut self, on: DrawnOn) {
        self.items_max = most(on.items_max);
        if on.value == self.given || self.gesture.is_some() {
            return;
        }
        self.given = on.value;
        if self.given != self.value {
            self.value = self.given.clone();
            self.is_fresh = false;
            self.history = History::default();
            self.chosen = self.chosen.filter(|at| *at < self.value.len());
        }
    }

    /// What is drawn, where the caller does not have it yet.
    pub(super) fn take(&mut self) -> Option<Drawn> {
        std::mem::take(&mut self.is_fresh).then(|| {
            // the value before is another one from here on: a caller that gives it again went back
            self.given = self.value.clone();
            self.value.clone()
        })
    }

    pub(super) const fn kind(&self) -> Kind {
        self.value.kind()
    }

    pub(super) const fn items_max(&self) -> Count<units::Item, u64> {
        self.items_max
    }

    /// The one that is chosen.
    pub(super) fn chosen_item(&self) -> Option<(usize, Item)> {
        let at = self.chosen?;
        Some((at, self.value.item(at)?))
    }

    /// Why what is drawn can't be shown and changed on the plot as it is; `None` where it can.
    pub(super) fn refusal(&self) -> Option<String> {
        let Some(shown) = &self.shown else {
            return Some(NO_AXIS.to_owned());
        };
        let here = shown.units.across.symbol();
        if !self.value.is_empty() && self.value.unit() != here {
            return Some(say::other_unit(self.kind(), self.value.unit(), here));
        }
        let broken = self.value.check(here).err()?;
        Some(format!("what is drawn does not hold: {}.", words::said(&broken)))
    }

    /// Why no more can be added; `None` where one can.
    pub(super) fn full(&self) -> Option<String> {
        let there: Count<units::Item, u64> = Count::new(self.value.len() as u64);
        (there.get() >= self.items_max.get()).then(|| say::full(self.kind(), there, self.items_max))
    }

    /// Changes what is drawn with `make`, which says whether it did. What the contract refuses is not taken.
    fn change(&mut self, make: impl FnOnce(&mut Drawn) -> bool) -> bool {
        let unit = self.shown.as_ref().map_or("", |shown| shown.units.across.symbol());
        let mut next = self.value.clone();
        let is_taken = make(&mut next) && next.check(unit).is_ok() && next != self.value;
        if is_taken {
            self.value = next;
            self.is_fresh = true;
        }
        is_taken
    }

    /// [`change`](Self::change) as a step of its own.
    fn step(&mut self, make: impl FnOnce(&mut Drawn) -> bool) -> bool {
        self.end();
        let before = self.value.clone();
        let is_taken = self.change(make);
        if is_taken {
            self.history.record(before);
        }
        is_taken
    }

    /// Puts `item` in the place of the one at `at`: a part of the gesture that goes on, or else a step.
    pub(super) fn put(&mut self, at: usize, item: Item) {
        if self.gesture.is_some() {
            self.change(|drawn| drawn.put(at, item));
        } else {
            self.step(|drawn| drawn.put(at, item));
        }
    }

    /// Adds an item about `at` points along the axis, `half` points to each side, and chooses it. Without a place it
    /// goes into the widest gap.
    pub(super) fn add(&mut self, at: Option<f64>) {
        let Some(shown) = self.shown.clone().filter(|_| self.refusal().is_none() && self.full().is_none()) else {
            return;
        };
        let across = &shown.axes.across;
        let (at, half) = at.map_or_else(|| place::free_place(across, &self.value.items()), |at| (at, place::new_half(across)));
        let Some(item) = place::new_item(self.kind(), across, at, half) else {
            return;
        };
        if self.step(|drawn| drawn.add(item, shown.units.across.symbol())) {
            self.choose(self.value.len().checked_sub(1));
        }
    }

    /// Takes the one at `at` out and chooses the one after it, or the last.
    pub(super) fn remove(&mut self, at: usize) {
        if self.step(|drawn| drawn.remove(at)) {
            self.choose(self.value.len().checked_sub(1).map(|last| at.min(last)));
        }
    }

    /// Takes all of them out, also those of another unit.
    pub(super) fn clear(&mut self) {
        self.end();
        if self.value.is_empty() {
            return;
        }
        let before = self.value.clone();
        self.value.clear();
        self.is_fresh = true;
        self.history.record(before);
        self.choose(None);
    }

    /// Chooses the one at `at` and gives its handle the keyboard.
    pub(super) fn choose(&mut self, at: Option<usize>) {
        self.chosen = at;
        self.takes_focus = true;
    }

    /// Goes a step back.
    pub(super) fn undo(&mut self) {
        self.end();
        let before = self.history.undo(&self.value);
        self.go_to(before);
    }

    /// Goes a step forth again.
    pub(super) fn redo(&mut self) {
        self.end();
        let after = self.history.redo(&self.value);
        self.go_to(after);
    }

    fn go_to(&mut self, value: Option<Drawn>) {
        if let Some(value) = value {
            self.value = value;
            self.is_fresh = true;
            self.chosen = self.chosen.filter(|at| *at < self.value.len());
        }
    }

    /// Begins a gesture, after the end of one that went on.
    pub(super) fn begin(&mut self, by: Hold) {
        self.end();
        self.gesture = Some(Gesture { before: self.value.clone(), by });
    }

    /// Lets go: what the gesture changed is one step.
    pub(super) fn end(&mut self) {
        if let Some(gesture) = self.gesture.take().filter(|gesture| gesture.before != self.value) {
            self.history.record(gesture.before);
        }
    }

    /// Gives back what was drawn before the gesture; whether one went on.
    pub(super) fn give_back(&mut self) -> bool {
        let Some(gesture) = self.gesture.take() else {
            return false;
        };
        if gesture.before != self.value {
            self.value = gesture.before;
            self.is_fresh = true;
        }
        true
    }

    /// What changes the drawing now.
    pub(super) fn hold(&self) -> Option<Hold> {
        self.gesture.as_ref().map(|gesture| gesture.by)
    }

    /// Moves the held handle to where the pointer is: at `to`, against `axes`.
    pub(super) fn drag(&mut self, to: Pos2, axes: Axes) {
        let Some(Hold::Pointer(held)) = self.hold() else {
            return;
        };
        let along = |axes: &Axes| if held.part == Part::Height { axes.up } else { axes.across };
        if along(&held.axes) != along(&axes) {
            if let (Some(item), Some(gesture)) = (self.value.item(held.at), &mut self.gesture) {
                gesture.by = Hold::Pointer(Held { item, from: to, axes, ..held });
            }
            return;
        }
        let by = to - held.from;
        let by = if held.part == Part::Height { -by.y } else { by.x };
        if let Some(item) = place::moved(held.item, held.part, &axes, f64::from(by)) {
            self.put(held.at, item);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;
    use eventfull_dataset::Unit;
    use eventfull_dataset_view::{Scale, ValueAxis, ValueRange};
    use eventfull_table_api::{DrawnRegionsOwned, Region};

    /// Regions on an axis in V.
    fn drawn(ends: &[(f64, f64)]) -> Drawn {
        let regions = ends.iter().map(|&(from, to)| Region { from, to }).collect();
        Drawn::Regions(DrawnRegionsOwned { unit: "V".to_owned(), regions })
    }

    fn on(value: Drawn, items_max: u16) -> DrawnOn {
        DrawnOn { value, items_max: Count::new(items_max) }
    }

    /// 0 to `hi` over 500 points.
    fn axes(hi: f64) -> Axes {
        let axis = |hi, len_px| ValueAxis { scale: Scale::Linear, range: ValueRange { lo: 0.0, hi }, len_px };
        Axes { across: axis(hi, 500.0), up: axis(20.0, 200.0) }
    }

    fn drawing(ends: &[(f64, f64)]) -> Drawing {
        let mut drawing = Drawing::new(on(drawn(ends), 3));
        drawing.shown = Some(Shown {
            axes: axes(10.0),
            units: say::Units { across: Unit::from("V"), up: Unit::from("A") },
        });
        drawing
    }

    fn held(drawing: &Drawing, at: usize, part: Part) -> Hold {
        let item = drawing.value.item(at).expect("it is there");
        Hold::Pointer(Held { at, part, item, from: pos2(100.0, 5.0), axes: axes(10.0) })
    }

    #[test]
    fn a_drag_gives_each_change_once_and_is_one_step() {
        let mut drawing = drawing(&[(2.0, 4.0)]);
        assert_eq!(drawing.take(), None);
        drawing.begin(held(&drawing, 0, Part::Whole));
        drawing.drag(pos2(150.0, 5.0), axes(10.0));
        assert_eq!(drawing.take(), Some(drawn(&[(3.0, 5.0)])));
        assert_eq!(drawing.take(), None);
        drawing.drag(pos2(200.0, 5.0), axes(10.0));
        drawing.end();
        assert_eq!(drawing.take(), Some(drawn(&[(4.0, 6.0)])));
        drawing.undo();
        assert_eq!(drawing.take(), Some(drawn(&[(2.0, 4.0)])));
        assert!(!drawing.history.can_undo());
        drawing.redo();
        assert_eq!(drawing.value, drawn(&[(4.0, 6.0)]));
    }

    #[test]
    fn escape_gives_a_drag_back_without_a_step() {
        let mut drawing = drawing(&[(2.0, 4.0)]);
        drawing.begin(held(&drawing, 0, Part::High));
        drawing.drag(pos2(150.0, 5.0), axes(10.0));
        assert!(drawing.give_back());
        assert_eq!(drawing.value, drawn(&[(2.0, 4.0)]));
        assert!(!drawing.history.can_undo());
        assert!(!drawing.give_back());
    }

    #[test]
    fn a_zoom_in_the_middle_of_a_drag_does_not_make_it_jump() {
        let mut drawing = drawing(&[(2.0, 4.0)]);
        drawing.begin(held(&drawing, 0, Part::Whole));
        drawing.drag(pos2(150.0, 5.0), axes(10.0));
        drawing.drag(pos2(150.0, 5.0), axes(20.0));
        assert_eq!(drawing.value, drawn(&[(3.0, 5.0)]));
        drawing.drag(pos2(175.0, 5.0), axes(20.0));
        assert_eq!(drawing.value, drawn(&[(4.0, 6.0)]));
        drawing.end();
        drawing.undo();
        assert_eq!(drawing.value, drawn(&[(2.0, 4.0)]), "it is still one step");
    }

    #[test]
    fn the_same_value_again_keeps_the_steps_and_the_drag() {
        let start = drawn(&[(2.0, 4.0)]);
        let mut drawing = drawing(&[(2.0, 4.0)]);
        drawing.begin(held(&drawing, 0, Part::Whole));
        drawing.drag(pos2(150.0, 5.0), axes(10.0));
        drawing.set(on(start.clone(), 3));
        assert!(drawing.hold().is_some(), "the caller has not taken the change yet");
        drawing.end();
        let after = drawing.take().expect("it changed");
        drawing.set(on(after.clone(), 3));
        assert_eq!(drawing.value, after);
        assert!(drawing.history.can_undo());
        drawing.set(on(start.clone(), 3));
        assert_eq!(drawing.value, start, "the caller went back");
        assert!(!drawing.history.can_undo());
    }

    #[test]
    fn another_value_waits_for_the_hand_to_let_go() {
        let mut drawing = drawing(&[(2.0, 4.0)]);
        drawing.begin(held(&drawing, 0, Part::Whole));
        drawing.set(on(drawn(&[]), 3));
        assert_eq!(drawing.value.len(), 1);
        drawing.end();
        drawing.set(on(drawn(&[]), 3));
        assert!(drawing.value.is_empty());
    }

    #[test]
    fn a_caller_that_does_not_keep_a_change_is_shown_what_it_has() {
        let start = drawn(&[(2.0, 4.0)]);
        let mut drawing = drawing(&[(2.0, 4.0)]);
        drawing.begin(held(&drawing, 0, Part::Whole));
        drawing.drag(pos2(150.0, 5.0), axes(10.0));
        assert!(drawing.take().is_some());
        drawing.set(on(start.clone(), 3));
        assert_eq!(drawing.value, drawn(&[(3.0, 5.0)]), "the hand has not let go");
        drawing.end();
        drawing.set(on(start.clone(), 3));
        assert_eq!(drawing.value, start);
        assert_eq!(drawing.take(), None, "the caller has it already");
    }

    #[test]
    fn no_more_go_in_than_are_allowed() {
        let mut drawing = drawing(&[]);
        for count in 1..=3 {
            drawing.add(None);
            assert_eq!((drawing.value.len(), drawing.chosen), (count, Some(count - 1)));
        }
        assert!(drawing.full().is_some_and(|why| why.contains("3 is the most")));
        drawing.add(Some(100.0));
        assert_eq!(drawing.value.len(), 3);
        drawing.items_max = Count::new(0);
        assert!(drawing.full().is_some(), "fewer are allowed than there are");
    }

    #[test]
    fn the_contracts_own_limit_holds_beside_that_of_the_setting() {
        assert_eq!(Drawing::new(on(drawn(&[]), u16::MAX)).items_max().get(), DRAWN_MAX as u64);
    }

    #[test]
    fn the_one_after_a_removed_one_is_chosen() {
        let mut drawing = drawing(&[(0.0, 1.0), (2.0, 3.0), (4.0, 5.0)]);
        drawing.remove(1);
        assert_eq!((drawing.value.clone(), drawing.chosen), (drawn(&[(0.0, 1.0), (4.0, 5.0)]), Some(1)));
        drawing.remove(1);
        assert_eq!(drawing.chosen, Some(0));
        drawing.remove(0);
        assert_eq!(drawing.chosen, None);
        for _ in 0..3 {
            drawing.undo();
        }
        assert_eq!(drawing.value.len(), 3);
    }

    #[test]
    fn what_is_of_another_unit_can_only_be_taken_out() {
        let mut drawing = drawing(&[(2.0, 4.0)]);
        if let Some(shown) = &mut drawing.shown {
            shown.units.across = Unit::from("mV");
        }
        let why = drawing.refusal().expect("a reason");
        assert!(why.contains("drawn on an axis in V, and this one is in mV"), "{why}");
        drawing.add(None);
        assert_eq!(drawing.value, drawn(&[(2.0, 4.0)]));
        drawing.clear();
        assert_eq!(drawing.refusal(), None, "nothing drawn goes with every axis");
        drawing.add(None);
        assert_eq!(drawing.value.unit(), "mV");
        drawing.undo();
        drawing.undo();
        assert_eq!(drawing.value, drawn(&[(2.0, 4.0)]));
    }

    #[test]
    fn a_value_that_breaks_the_contract_is_said_and_not_drawn() {
        let drawing = drawing(&[(4.0, 2.0)]);
        assert!(drawing.refusal().is_some_and(|why| why.starts_with("what is drawn does not hold")));
        assert_eq!(Drawing::new(on(drawn(&[]), 3)).refusal().as_deref(), Some(NO_AXIS));
    }
}
