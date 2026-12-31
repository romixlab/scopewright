//! Which timeline or chart a 3D mouse moves (TL-247): one in all windows.
//!
//! The app reads the device and gives each frame what the puck asks ([give]). A timeline and a chart each have a [Seat]:
//! it says where it is drawn ([Seat::drawn]) and takes the motion while the puck is its own ([Seat::take]). A chart of
//! `ve_chart_ui` does both in [chart].
//!
//! The puck goes to the one clicked, scrolled over or used with the keys last in the window with the focus. A click on
//! the header of a tile turns to what the tile shows. Until one was used it is the timeline's, or without one the first
//! chart's, so a window with one chart needs no click. Which of several timelines is the active one is eventfull's rule:
//! here they are one side, the charts the other.
//!
//! The input of a pass is read once, before the first seat asks, against where each was drawn last: the order they are
//! drawn in never decides. A window keeps its seats in its own memory.

use egui::{Context, Event, Id, LayerId, Pos2, Rect, Stroke, Ui, Vec2};
use std::fmt::Debug;
use std::hash::Hash;
use sw_across::Across;
use ve_chart_ui::{ChartResponse, ChartView, Motion};
use ve_theme::Tokens;

/// Most seats a window remembers; past it the one drawn longest ago goes.
const SEATS_MAX: usize = 64;
/// The width of the line over the one that has the puck, that of eventfull's line over the active timeline.
const LINE_PX: f32 = 2.0;

/// What a 3D mouse asks the content to do now, per second, the device's mapping applied: vhrd_egui ve_spacemouse's
/// `Nav`, without the turns that a timeline and a chart have no use for.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Puck {
    /// The content's motion in screen points per second, x right and y down.
    pub pan_px_per_s: Vec2,
    /// The content's growth, log scale per second: positive zooms in.
    pub zoom_per_s: f32,
}

/// The puck given for a frame, one for the app's windows: the app gives it only while it has the focus.
#[derive(Default)]
struct Given {
    puck: Option<Puck>,
    /// Whether one was ever given: before, no line says whose it is.
    was_given: bool,
}

/// Gives the timelines and charts what the puck asks of this frame, and wakes the window that takes it. The app calls it
/// before they draw.
pub fn give(ctx: &Context, puck: Puck) {
    Across::of(ctx).change(|given: &mut Given| *given = Given { puck: Some(puck), was_given: true });
}

/// Forgets what the app gave and nobody took. The app calls it before it gives a frame's puck.
pub fn forget(ctx: &Context) {
    Across::of(ctx).with(|given: &mut Given| given.puck = None);
}

/// What the app gave for this frame and nobody took yet.
pub fn given(ctx: &Context) -> Option<Puck> {
    Across::of(ctx).with(|given: &mut Given| given.puck)
}

/// What a seat is of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    Chart,
    Timeline,
}

/// A timeline or a chart that a puck can move.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Seat {
    id: Id,
    kind: Kind,
}

/// A seat as it was drawn last.
#[derive(Clone, Copy, Debug)]
struct Taker {
    seat: Seat,
    /// What of it shows on screen, and the layer it is on.
    rect: Rect,
    layer: LayerId,
    /// The pass it was drawn in.
    pass: u64,
    /// Its place among the uses, the last one the highest; 0 before the first.
    used: u64,
}

/// The seats of one window, in the order they were first drawn.
#[derive(Clone, Debug, Default)]
struct Takers {
    all: Vec<Taker>,
    /// How many uses there were.
    uses: u64,
    /// The pass whose input was read last.
    read: Option<u64>,
    /// The widget that had the keyboard then.
    keyboard: Option<Id>,
    /// The pass in which the click on a tile's header was taken.
    turned: Option<u64>,
}

/// The input of a pass, as far as it says which seat is used.
struct Used {
    /// The widget with the keyboard, and where it is.
    keyboard: Option<Id>,
    keyboard_at: Option<(Pos2, LayerId)>,
    /// Whether a key was pressed that is no shortcut.
    is_typed: bool,
    /// Where it was pressed and scrolled.
    pointed: Vec<(Pos2, LayerId)>,
}

impl Used {
    fn of(ctx: &Context) -> Self {
        let keyboard = ctx.memory(egui::Memory::focused);
        let keyboard_at = keyboard.and_then(|id| ctx.read_response(id)).map(|r| (r.rect.center(), r.layer_id));
        let (is_typed, places) = ctx.input(|i| {
            let is_plain = |keys: &egui::Modifiers| !keys.command && !keys.ctrl;
            let is_key = |e: &Event| matches!(e, Event::Key { pressed: true, modifiers, .. } if is_plain(modifiers));
            let over = i.pointer.latest_pos();
            let place = |e: &Event| match e {
                Event::PointerButton { pos, pressed: true, .. } => Some(*pos),
                Event::MouseWheel { .. } | Event::Zoom(_) => over,
                _ => None,
            };
            (i.events.iter().any(is_key), i.events.iter().filter_map(place).collect::<Vec<_>>())
        });
        let pointed = places.into_iter().filter_map(|at| Some((at, ctx.layer_id_at(at)?))).collect();
        Self { keyboard, keyboard_at, is_typed, pointed }
    }
}

impl Takers {
    /// Those drawn in the pass before `pass`, or already in it.
    fn shown(&self, pass: u64) -> impl DoubleEndedIterator<Item = &Taker> {
        self.all.iter().filter(move |taker| taker.pass.saturating_add(1) >= pass)
    }

    /// The one that has the puck in this window: the one used last, else a timeline, else the first drawn.
    fn holder(&self, pass: u64) -> Option<Seat> {
        // of equals `max_by_key` gives the last, and the first drawn is meant
        let from_last = self.shown(pass).rev();
        from_last.max_by_key(|taker| (taker.used, taker.seat.kind)).map(|taker| taker.seat)
    }

    /// Whether `seat` has the puck in this window. A timeline has it with every other: eventfull says which is active.
    fn holds(&self, seat: Seat, pass: u64) -> bool {
        self.holder(pass)
            .is_none_or(|holder| holder == seat || (holder.kind, seat.kind) == (Kind::Timeline, Kind::Timeline))
    }

    /// The seat drawn at `at` on `layer`.
    fn at(&self, pass: u64, (at, layer): (Pos2, LayerId)) -> Option<Seat> {
        self.shown(pass)
            .find(|taker| taker.layer == layer && taker.rect.contains(at))
            .map(|taker| taker.seat)
    }

    /// Makes `seat` the one used last.
    fn touch(&mut self, seat: Seat) {
        if let Some(taker) = self.all.iter_mut().find(|taker| taker.seat == seat) {
            self.uses = self.uses.saturating_add(1);
            taker.used = self.uses;
        }
    }

    /// Takes in what the input of `pass` used.
    fn read(&mut self, pass: u64, used: &Used) {
        let has_moved = self.keyboard != used.keyboard;
        self.keyboard = used.keyboard;
        let typed_in = match used.keyboard {
            Some(_) if has_moved || used.is_typed => used.keyboard_at.and_then(|at| self.at(pass, at)),
            // keys that no widget has are the active timeline's
            None if used.is_typed => {
                let timelines = self.shown(pass).filter(|taker| taker.seat.kind == Kind::Timeline);
                timelines.max_by_key(|taker| taker.used).map(|taker| taker.seat)
            }
            _ => None,
        };
        let pointed: Vec<_> = used.pointed.iter().filter_map(|at| self.at(pass, *at)).collect();
        typed_in.into_iter().chain(pointed).for_each(|seat| self.touch(seat));
    }

    /// Says that `seat` is drawn in `rect` on `layer` in `pass`.
    fn draw(&mut self, seat: Seat, (rect, layer): (Rect, LayerId), pass: u64) {
        if let Some(taker) = self.all.iter_mut().find(|taker| taker.seat == seat) {
            (taker.rect, taker.layer, taker.pass) = (rect, layer, pass);
            return;
        }
        if self.all.len() >= SEATS_MAX
            && let Some(oldest) = (0..self.all.len()).min_by_key(|at| self.all.get(*at).map(|taker| taker.pass))
        {
            self.all.remove(oldest);
        }
        self.all.push(Taker { seat, rect, layer, pass, used: 0 });
    }

    /// Whether a line says that `seat` has the puck: another one is shown that could have it. Of several timelines
    /// eventfull marks the active one itself.
    fn is_marked(&self, seat: Seat, pass: u64) -> bool {
        let timelines = self.shown(pass).filter(|taker| taker.seat.kind == Kind::Timeline).count();
        let is_theirs = seat.kind == Kind::Timeline && timelines > 1;
        !is_theirs && self.shown(pass).count() > 1 && self.holder(pass) == Some(seat)
    }
}

/// Runs `f` on the seats of the window `ctx` draws, with the pass's input read; `f` must not call `ctx`.
fn with<R>(ctx: &Context, f: impl FnOnce(&mut Takers, u64) -> R) -> R {
    let key = Id::unique(("sw_panels::puck", ctx.viewport_id()));
    let pass = ctx.cumulative_pass_nr();
    let is_read = ctx.data_mut(|data| data.get_temp_mut_or_default::<Takers>(key).read == Some(pass));
    // asked before the data is locked: it asks the context too
    let used = (!is_read && is_focused(ctx)).then(|| Used::of(ctx));
    ctx.data_mut(|data| {
        let takers = data.get_temp_mut_or_default::<Takers>(key);
        takers.read = Some(pass);
        if let Some(used) = used {
            takers.read(pass, &used);
        }
        f(takers, pass)
    })
}

fn is_focused(ctx: &Context) -> bool {
    ctx.input(|i| i.focused)
}

impl Seat {
    /// The seat of the timeline that `name` tells from every other.
    pub fn timeline(name: impl Hash + Debug) -> Self {
        let id = Id::unique(("sw_panels::puck::timeline", name));
        Self { id, kind: Kind::Timeline }
    }

    /// The seat of the chart whose marks have the id `id` ([ChartView::id_in]).
    pub const fn chart(id: Id) -> Self {
        Self { id, kind: Kind::Chart }
    }

    /// Takes what the puck asks of this frame, while it is this one's: a chart that then does not move leaves it to
    /// nobody. A timeline asks only while it is the active one.
    pub fn take(self, ctx: &Context) -> Option<Puck> {
        if !is_focused(ctx) || !with(ctx, |takers, pass| takers.holds(self, pass)) {
            return None;
        }
        // a window that shows it is woken by the next one given
        Across::of(ctx).show(ctx, |given: &mut Given| given.puck.take())
    }

    /// Says that it is drawn in `rect` of `ui` in this frame, and marks it while the puck is its own: with a line along
    /// its top, once a puck was used and where another could have it.
    pub fn drawn(self, ui: &Ui, rect: Rect) {
        let ctx = ui.ctx();
        let place = (rect.intersect(ui.clip_rect()), ui.layer_id());
        let is_turned_to = crate::tile::header_clicked(ctx);
        let is_marked = with(ctx, |takers, pass| {
            takers.draw(self, place, pass);
            // of several in one tile the first
            if is_turned_to && takers.turned != Some(pass) {
                takers.turned = Some(pass);
                takers.touch(self);
            }
            takers.is_marked(self, pass)
        });
        if is_marked && is_focused(ctx) && Across::of(ctx).with(|given: &mut Given| given.was_given) {
            let line = Stroke::new(LINE_PX, Tokens::of_ui(ui).colors.accent);
            let top = rect.top() + LINE_PX / 2.0;
            ui.painter().with_clip_rect(place.0).hline(rect.x_range(), top, line);
        }
    }
}

/// Shows `view` in `ui` by `show`, one of its own ways to show a chart, and lets the 3D mouse move it while the puck is
/// its own.
pub fn chart(ui: &mut Ui, view: &mut ChartView, show: impl FnOnce(&mut Ui, &mut ChartView) -> ChartResponse) -> ChartResponse {
    let seat = Seat::chart(view.id_in(ui));
    if let Some(Puck { pan_px_per_s, zoom_per_s }) = seat.take(ui.ctx()) {
        view.steer(Motion { pan_px_per_s, zoom_per_s });
    }
    let shown = show(ui, view);
    seat.drawn(ui, shown.response.rect);
    shown
}

#[cfg(test)]
mod tests {
    use super::{Kind, Puck, Seat, forget, give, given};
    use egui::{Context, Event, Id, Key, Modifiers, PointerButton, Pos2, RawInput, Rect, pos2, vec2};

    const PUSH: Puck = Puck { pan_px_per_s: vec2(10.0, 0.0), zoom_per_s: 0.0 };

    fn chart(name: &str) -> Seat {
        Seat::chart(Id::unique(name))
    }

    /// The place `at` of seats side by side, each 100 points wide.
    fn place(at: usize) -> Rect {
        Rect::from_min_size(pos2(at as f32 * 100.0, 0.0), vec2(90.0, 90.0))
    }

    /// Draws `seats` side by side in a frame with `events`, the puck pushed: which of them took it.
    fn frame(ctx: &Context, seats: &[Seat], events: Vec<Event>) -> Option<usize> {
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(800.0, 100.0));
        let input = RawInput {
            screen_rect: Some(screen),
            focused: true,
            events,
            ..RawInput::default()
        };
        let mut took = None;
        let mut drawn = ctx.run_ui(input, |ui| {
            forget(ui.ctx());
            give(ui.ctx(), PUSH);
            for (at, seat) in seats.iter().enumerate() {
                if seat.take(ui.ctx()).is_some() {
                    took = Some(at);
                }
                seat.drawn(ui, place(at));
            }
        });
        drawn.textures_delta.clear();
        took
    }

    fn press(at: usize) -> Vec<Event> {
        let pos = place(at).center();
        let button = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        vec![Event::PointerMoved(pos), button(true), button(false)]
    }

    #[test]
    fn the_only_chart_needs_no_click() {
        let (ctx, seats) = (Context::default(), [chart("a")]);
        for _ in 0..3 {
            assert_eq!(frame(&ctx, &seats, Vec::new()), Some(0));
        }
    }

    #[test]
    fn a_timeline_has_it_until_a_chart_is_used_and_again_after() {
        let (ctx, seats) = (Context::default(), [chart("a"), chart("b"), Seat::timeline(1)]);
        frame(&ctx, &seats, Vec::new());
        assert_eq!(frame(&ctx, &seats, Vec::new()), Some(2), "nothing was used yet");
        assert_eq!(frame(&ctx, &seats, press(1)), Some(1), "in the frame of the click");
        assert_eq!(frame(&ctx, &seats, Vec::new()), Some(1));
        assert_eq!(frame(&ctx, &seats, press(0)), Some(0));
        assert_eq!(frame(&ctx, &seats, press(2)), Some(2));
        assert_eq!(frame(&ctx, &seats, press(5)), Some(2), "a click beside them all");
        frame(&ctx, &seats, press(1));
        let key = Event::Key {
            key: Key::Space,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        assert_eq!(frame(&ctx, &seats, vec![key]), Some(2), "a key that no widget has is the timeline's");
    }

    #[test]
    fn one_that_closes_leaves_it_to_the_one_before() {
        let (ctx, seats) = (Context::default(), [chart("a"), chart("b"), chart("c")]);
        frame(&ctx, &seats, Vec::new());
        frame(&ctx, &seats, press(1));
        frame(&ctx, &seats, press(2));
        let left = &seats[..2];
        frame(&ctx, left, Vec::new());
        assert_eq!(frame(&ctx, left, Vec::new()), Some(1));
    }

    #[test]
    fn a_window_without_the_focus_takes_nothing() {
        let (ctx, seat) = (Context::default(), chart("a"));
        let input = RawInput { focused: false, ..RawInput::default() };
        give(&ctx, PUSH);
        let mut drawn = ctx.run_ui(input, |ui| {
            assert_eq!(seat.take(ui.ctx()), None);
            seat.drawn(ui, place(0));
        });
        drawn.textures_delta.clear();
        assert_eq!(given(&ctx), Some(PUSH), "it is there for the window that has it");
    }

    #[test]
    fn two_timelines_are_one_side() {
        let (ctx, seats) = (Context::default(), [Seat::timeline(1), Seat::timeline(2)]);
        assert_ne!(seats[0], seats[1]);
        assert_eq!(seats[1].kind, Kind::Timeline);
        frame(&ctx, &seats, press(0));
        // eventfull asks for the active one alone; here the first that asks has it
        assert_eq!(frame(&ctx, &seats[1..], Vec::new()), Some(0));
    }
}
