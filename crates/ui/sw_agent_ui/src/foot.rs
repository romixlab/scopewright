//! The row at the bottom edge of an agent's tile while there is something to act on: a call that waits for the person
//! (AI-29), a connection that failed (AI-30). It never lies over the terminal's rows: the terminal gives it room.
//!
//! A program draws all of its screen anew for each new size. So the row comes and goes at once, without an animation, calls
//! in a row share one stay of it, and it only grows while it stays.
//!
//! It appears while the person may be typing, or about to click the terminal. So its buttons sleep for [SLEEP] first,
//! and a click on the row leaves the keyboard where it was.

use egui::{Context, Id, Pos2, Rect, ScrollArea, Ui, UiBuilder};
use sw_panels::window_time;
use ve_theme::UiExt as _;
use ww_si::Millis;

/// How long the buttons sleep after they appear: a click meant for the terminal does nothing.
const SLEEP: Millis<u32> = Millis::new(500);

/// How long the row stays after the last thing to act on: the next call finds it there.
const STAY: Millis<u64> = Millis::new(1_000);

/// The most of the tile's height that the row takes; what is higher scrolls in it.
const SHARE_MAX: f32 = 0.6;

/// A change of the row's height below this is rounding, points.
const SAME_HEIGHT_POINTS: f32 = 0.5;

/// The row at the bottom of one tile.
#[derive(Default)]
pub(crate) struct Foot {
    /// When there was something to act on last, on the window's clock; `None` while there is no row.
    needed: Option<Millis<u64>>,
    /// The height of its content, the highest of this stay, points.
    height: f32,
    /// What had the keyboard when the row was clicked.
    keyboard: Option<Id>,
}

impl Foot {
    /// Draws `add` in the row at the bottom of `room` while it `is_needed`, and holds the row for [STAY] after that; the
    /// room that is left above it.
    pub(crate) fn show(&mut self, ui: &mut Ui, room: Rect, is_needed: bool, add: impl FnOnce(&mut Ui)) -> Rect {
        self.give_keyboard_back(ui.ctx());
        if !self.stays(ui.ctx(), is_needed) {
            *self = Self::default();
            return room;
        }
        let height_max = room.height() * SHARE_MAX;
        let top = room.bottom() - self.height.min(height_max);
        let row = Rect::from_min_max(Pos2::new(room.left(), top), room.max);
        self.keep_keyboard(ui, row);
        let mut child = ui.new_child(UiBuilder::new().id_salt("sw_agent_ui::foot").max_rect(row));
        child.shrink_clip_rect(row);
        let scroll = ScrollArea::vertical().id_salt("sw_agent_ui::foot").auto_shrink(false);
        let shown = scroll.show(&mut child, |ui| {
            if is_needed {
                add(ui);
            } else {
                ui.muted_label("Nothing waits for you any more");
            }
        });
        let height = shown.content_size.y;
        if height > self.height + SAME_HEIGHT_POINTS {
            self.height = height;
            // Drawn again before it shows: the program is told the size with the whole row, and no other one first.
            ui.ctx().request_discard("the row under an agent's terminal grew");
        }
        Rect::from_min_max(room.min, Pos2::new(room.right(), top))
    }

    /// Notes what has the keyboard when the pointer is pressed or let go on `row`: egui takes it away then.
    fn keep_keyboard(&mut self, ui: &Ui, row: Rect) {
        let is_clicked = ui.input(|i| i.pointer.any_pressed() || i.pointer.any_released());
        if is_clicked && ui.rect_contains_pointer(row) {
            self.keyboard = ui.memory(|memory| memory.focused());
            ui.ctx().request_repaint();
        }
    }

    /// Gives the keyboard back to what had it before the click on the row, unless something else took it.
    fn give_keyboard_back(&mut self, ctx: &Context) {
        let Some(id) = self.keyboard.take() else { return };
        ctx.memory_mut(|memory| {
            if memory.focused().is_none() {
                memory.request_focus(id);
            }
        });
    }

    /// Whether the row is there now.
    fn stays(&mut self, ctx: &Context, is_needed: bool) -> bool {
        let now = window_time(ctx);
        if is_needed {
            self.needed = Some(now);
            return true;
        }
        let Some(needed) = self.needed else { return false };
        let rest = STAY.saturating_sub(now.saturating_sub(needed));
        if rest == Millis::new(0) {
            return false;
        }
        ctx.request_repaint_after(rest.into());
        true
    }
}

/// What the buttons are about, and since when they show.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Front<K> {
    about: K,
    /// When it took this place, on the window's clock.
    since: Millis<u64>,
    /// The pass it was drawn in last.
    pass: u64,
}

/// Puts `about` at the `front`; whether its buttons still sleep. They sleep again after another one was there, and after a
/// pass without them, as when their tile was behind another tab.
pub(crate) fn sleeps<K: Copy + PartialEq>(front: &mut Option<Front<K>>, about: K, ctx: &Context) -> bool {
    let (now, pass) = (window_time(ctx), ctx.cumulative_pass_nr());
    let known = front.filter(|front| front.about == about && pass.wrapping_sub(front.pass) <= 1);
    let since = known.map_or(now, |front| front.since);
    *front = Some(Front { about, since, pass });
    let rest = Millis::<u64>::new(SLEEP.get().into()).saturating_sub(now.saturating_sub(since));
    let asleep = rest > Millis::new(0);
    if asleep {
        ctx.request_repaint_after(rest.into());
    }
    asleep
}
