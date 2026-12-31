//! The details of the entry picked: in the window's Inspector where it has one, else in a place at the right of the page,
//! and the keyboard between them and the list.
//!
//! The Inspector draws before the page. A click in it is kept for the page, which draws later in the same frame, and an answer
//! that arrived is taken by whichever of the two draws first.

use super::DataPanel;
use crate::acts::Act;
use crate::finder::Place;
use crate::settings::Said;
use crate::{detail, empty};
use egui::{Context, EventFilter, FocusDirection, Id, Key, Modifiers, Rect, Role, Sense, Stroke, StrokeKind, Ui, WidgetInfo, vec2};
use sw_api::sw_data_api::EntryInfoOwned;
use sw_panels::inspected::Inspected;
use ve_theme::Tokens;

/// What the details are called by a screen reader while they have the keyboard.
const DETAILS: &str = "Details of the entry picked";

/// What the page tells the window's Inspector.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Tells {
    /// An entry was picked. The panel stays as it is.
    Picked,
    /// Something is asked or said in the details: the panel opens.
    Needed,
}

/// How the details were drawn last, and what they wait for.
#[derive(Default)]
pub(super) struct Drawn {
    /// The pass of egui they were drawn in.
    pass: Option<u64>,
    /// Something in them has the keyboard.
    has_focus: bool,
    /// The keyboard goes to them once they are drawn.
    enters: bool,
    /// What was clicked in the Inspector, for the page.
    act: Option<Act>,
    /// What the Inspector is to be told.
    tells: Option<Tells>,
}

/// What holds the keyboard while the list has it.
pub(super) fn list_id() -> Id {
    Id::unique("sw_data_ui.list.keys")
}

/// What holds the keyboard while the details have it, and none of their controls.
fn details_id() -> Id {
    Id::unique("sw_data_ui.details.keys")
}

/// What stands after the last control of the details and hands the keyboard back to the list.
fn end_id() -> Id {
    Id::unique("sw_data_ui.details.end")
}

/// Where Tab is to go in this frame. The press is taken: what gets the keyboard by it does not see it too.
fn tab(ui: &Ui) -> Option<FocusDirection> {
    ui.input_mut(|input| {
        if input.consume_key(Modifiers::SHIFT, Key::Tab) {
            Some(FocusDirection::Previous)
        } else {
            input.consume_key(Modifiers::NONE, Key::Tab).then_some(FocusDirection::Next)
        }
    })
}

fn focus(ui: &Ui, id: Id) {
    ui.memory_mut(|memory| memory.request_focus(id));
}

/// Keeps the arrows and, where `tab`, Tab for what has the keyboard as `id`.
fn keep_keys(ui: &Ui, id: Id, tab: bool) {
    let filter = EventFilter { vertical_arrows: true, tab, ..EventFilter::default() };
    ui.memory_mut(|memory| memory.set_focus_lock_filter(id, filter));
}

/// Draws nothing after the last control of the details: Tab from there goes to the list, and back from behind it to that
/// control.
fn end(ui: &Ui, room: Rect) {
    let id = end_id();
    let came = ui.memory(|memory| memory.has_focus(id).then(|| memory.focused_via()).flatten());
    match came {
        Some(FocusDirection::Previous) => ui.memory_mut(|memory| memory.move_focus(FocusDirection::Previous)),
        Some(_) => focus(ui, list_id()),
        None => {}
    }
    let line = Rect::from_min_size(room.left_bottom(), vec2(room.width(), 1.0));
    ui.interact(line, id, Sense::focusable_noninteractive());
}

impl Inspected for DataPanel {
    fn ui(&mut self, ui: &mut Ui) {
        self.poll(ui.ctx());
        self.edited(ui.ctx());
        self.poll_picked(ui.ctx());
        let act = self.details_ui(ui);
        self.details.act = act.or(self.details.act.take());
    }
}

impl DataPanel {
    /// Whether there is something for the Inspector to show: an entry picked, or something asked or said.
    pub(super) fn has_details(&self) -> bool {
        self.entry_picked().is_some() || self.editor.has_to_say()
    }

    /// What the Inspector is to be told since the last call.
    pub(super) fn take_tells(&mut self) -> Option<Tells> {
        self.details.tells.take()
    }

    /// What was clicked in the Inspector since the last frame of the page.
    pub(super) fn take_clicked(&mut self) -> Option<Act> {
        self.details.act.take()
    }

    pub(super) fn tell(&mut self, tells: Tells) {
        // a pick by hand keeps the keyboard where it is
        self.details.enters = false;
        if self.details.tells != Some(Tells::Needed) {
            self.details.tells = Some(tells);
        }
    }

    /// Tells the Inspector where something in the details asks for the person since the last frame.
    pub(super) fn tell_needs(&mut self) {
        let (editor, inspector) = (self.editor.take_need(), self.inspector.take_need());
        if editor || inspector {
            self.tell(Tells::Needed);
        }
    }

    /// Brings the details into sight, and the keyboard to them.
    pub(super) fn enter_details(&mut self) {
        self.tell(Tells::Needed);
        self.details.enters = true;
    }

    /// Reads what is known of the entry picked.
    pub(super) fn poll_picked(&mut self, ctx: &Context) {
        let picked = self.entry_picked().cloned();
        let place = self.shown.as_ref().map_or_else(|| Place::default().asked(), |shown| shown.place.asked());
        self.inspector.poll(ctx, picked.as_ref().map(|entry| (entry, &place)));
    }

    /// Draws the place for the details at the page in `ui`; in a page without a middle the starts stand there until there is
    /// an entry to look at.
    pub(super) fn place_ui(&mut self, ui: &mut Ui, has_middle: bool) -> Option<Act> {
        if !has_middle && self.is_empty_project() && !self.editor.is_open() {
            empty::ui(ui)
        } else {
            self.details_ui(ui)
        }
    }

    /// Draws the details into the room of `ui`; what was clicked or pressed there.
    fn details_ui(&mut self, ui: &mut Ui) -> Option<Act> {
        let room = ui.available_rect_before_wrap();
        self.details.pass = Some(ui.ctx().cumulative_pass_nr());
        let keyed = self.details_keys(ui, room);
        let picked = self.entry_picked().cloned();
        let (none, here) = (Said::default(), Place::default());
        let (said, place) = self.shown.as_ref().map_or((&none, &here), |shown| (&shown.settings, &shown.place));
        let all: Vec<&EntryInfoOwned> = self.shown.as_ref().map(|shown| shown.picked(&self.picks)).unwrap_or_default();
        let of = picked.as_ref().map(|entry| detail::Of { entry, all: &all, place, said });
        let clicked = detail::ui(ui, &mut self.editor, &mut self.inspector, of);
        end(ui, room);
        self.details.has_focus = is_within(ui, room);
        clicked.or(keyed)
    }

    /// Takes the keys while the details have the keyboard: those of the list work here too, Shift+Tab goes back to the list, and
    /// so does Escape from any of their controls.
    fn details_keys(&mut self, ui: &Ui, room: Rect) -> Option<Act> {
        let id = details_id();
        let focused = ui.memory(|memory| memory.focused());
        let is_held = focused == Some(id);
        if core::mem::take(&mut self.details.enters) {
            focus(ui, id);
        } else if focused.is_none() && self.details.has_focus && ui.input(|input| input.key_pressed(Key::Escape)) {
            // egui took the keyboard from the control as it saw the key
            focus(ui, list_id());
        } else if is_held {
            match tab(ui) {
                Some(FocusDirection::Previous) => focus(ui, list_id()),
                // to what is drawn next: the first control
                Some(on) => ui.memory_mut(|memory| memory.move_focus(on)),
                None => {}
            }
        }
        let held = ui.interact(room, id, Sense::focusable_noninteractive());
        held.widget_info(|| WidgetInfo::labeled(Role::Group, true, DETAILS));
        if !is_held {
            return None;
        }
        keep_keys(ui, id, true);
        let tokens = Tokens::of_ui(ui);
        let ring = Stroke::new(tokens.stroke.thin, tokens.colors.focus);
        ui.painter().rect_stroke(room, tokens.radius.s, ring, StrokeKind::Outside);
        self.key(ui)
    }

    /// Moves the pick by the keyboard while the list has it, or is entered: the arrows, Home and End; Enter opens. Tab goes to
    /// the details of the entry picked where they are in sight, else to the next control.
    pub(super) fn keys(&mut self, ui: &Ui, is_entered: bool) -> Option<Act> {
        let id = list_id();
        let is_held = ui.memory(|memory| memory.has_focus(id));
        let leads = self.details_in_sight(ui.ctx()) && self.entry_picked().is_some();
        let tab = if is_held && leads { tab(ui) } else { None };
        if tab == Some(FocusDirection::Previous) {
            // asked before the list takes its turn, so what is drawn before it gets the keyboard
            ui.memory_mut(|memory| memory.move_focus(FocusDirection::Previous));
        }
        ui.interact(ui.available_rect_before_wrap(), id, Sense::focusable_noninteractive());
        if is_entered {
            focus(ui, id);
        } else if !is_held {
            return None;
        }
        keep_keys(ui, id, leads);
        if tab == Some(FocusDirection::Next) {
            focus(ui, details_id());
            return None;
        }
        self.key(ui)
    }

    /// Does what the key pressed in this frame does with the pick.
    fn key(&mut self, ui: &Ui) -> Option<Act> {
        let key = [Key::ArrowDown, Key::ArrowUp, Key::Home, Key::End, Key::Enter]
            .into_iter()
            .find(|&key| ui.input(|input| input.key_pressed(key)))?;
        if key == Key::Enter {
            return self.picks.main().is_some().then_some(Act::Open);
        }
        self.picks.step(key, &super::open_paths(&self.groups, &self.look));
        self.reveals = true;
        self.tell(Tells::Picked);
        None
    }

    /// Whether the details of this page were drawn in this pass of egui or the one before it.
    fn details_in_sight(&self, ctx: &Context) -> bool {
        self.details.pass.is_some_and(|pass| pass + 1 >= ctx.cumulative_pass_nr())
    }

    /// Whether a paste by the keyboard is the page's: no window asks something, and no field, and no tile, has the keyboard.
    pub(super) fn has_keys(&self, ui: &Ui) -> bool {
        let is_typed = ui.ctx().text_edit_focused();
        let in_details = self.details.has_focus && self.details_in_sight(ui.ctx()) && !is_typed;
        ui.memory(|memory| memory.top_modal_layer().is_none() && memory.focused().is_none_or(|id| id == list_id() || in_details))
    }
}

/// Whether what has the keyboard was drawn in `room` of `ui`.
fn is_within(ui: &Ui, room: Rect) -> bool {
    let Some(focused) = ui.memory(|memory| memory.focused()) else {
        return false;
    };
    let Some(held) = ui.ctx().read_response(focused) else {
        return false;
    };
    focused != list_id() && held.layer_id == ui.layer_id() && held.rect.intersects(room)
}
