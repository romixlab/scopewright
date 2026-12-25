//! The tools of a window and the menu beside a drawing, headless through `egui_kittest`: widgets found by their label, keys
//! and pointer as a person's.

mod comment;
mod menu;
mod tools;

use egui::{Event, Modifiers, PointerButton, Pos2};
use egui_kittest::Harness;

/// The primary button goes down or up at `pos`, in a frame of its own.
fn button<S>(h: &mut Harness<'_, S>, pos: Pos2, pressed: bool) {
    h.event(Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    });
    h.step();
}

/// A drag along `line`, a frame for each step.
fn drag<S>(h: &mut Harness<'_, S>, line: &[Pos2]) {
    let (Some(first), Some(last)) = (line.first(), line.last()) else {
        return;
    };
    h.event(Event::PointerMoved(*first));
    h.step();
    button(h, *first, true);
    for at in line {
        h.event(Event::PointerMoved(*at));
        h.step();
    }
    button(h, *last, false);
}

/// A click at `pos`.
fn click<S>(h: &mut Harness<'_, S>, pos: Pos2) {
    drag(h, &[pos]);
}
