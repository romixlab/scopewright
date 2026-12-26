//! What the pointer and the keyboard do with the handles.

use super::item::Item;
use super::place::{self, Axes, Handle, Part};
use super::say;
use super::state::{Drawing, Held, Hold, Shown};
use crate::plot::read::Scene;
use egui::{
    Context, CursorIcon, EventFilter, Id, Key, KeyboardShortcut, Modifiers, PointerButton, Popup, Pos2, Response, Sense, SetOpenCommand,
    Ui, ViewportId, WidgetInfo, WidgetType,
};
use ve_theme::{Tip, shows_focus};

/// The keys of the steps, while the plot has the keyboard. The project's own undo does not see them then.
pub(super) const UNDO: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::Z);
pub(super) const REDO: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::Z);
const REDO_TOO: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::Y);
/// How many points an arrow key moves a handle with Shift.
const FAR: f32 = 10.0;

/// A handle of a frame as egui has it.
type Taken = (Handle, Response);

/// The id of the handle of `part` of the item `at` on the plot `area`.
fn id_of(area: Id, at: usize, part: Part) -> Id {
    area.with(("drawn", at, part))
}

/// Where the last pass is kept in which a plot of the window `viewport` had the keyboard.
fn keys_id(viewport: ViewportId) -> Id {
    Id::new("sw_data_ui::drawing_keys").with(viewport)
}

/// Whether a plot that a person draws on has the keyboard in the window `ctx` draws, so that Ctrl+Z is its own: known from
/// this pass or the one before.
pub fn drawing_has_keys(ctx: &Context) -> bool {
    // asked for before the lock: the window's id is behind the same one
    let id = keys_id(ctx.viewport_id());
    let last: Option<u64> = ctx.data(|data| data.get_temp(id));
    last.is_some_and(|last| last.saturating_add(1) >= ctx.cumulative_pass_nr())
}

/// How far `key` was pressed to move, in points; nothing else sees the presses then.
fn pressed(ui: &Ui, key: Key) -> f32 {
    ui.input_mut(|i| {
        let far = i.count_and_consume_key(Modifiers::SHIFT, key);
        let near = i.count_and_consume_key(Modifiers::NONE, key);
        far as f32 * FAR + near as f32
    })
}

impl Drawing {
    /// Escape gives back what a gesture changed. Call it before the fields and the handles are drawn.
    pub(super) fn escape(&mut self, ui: &Ui) {
        if self.hold().is_some() && ui.input(|i| i.key_pressed(Key::Escape)) && self.give_back() {
            ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        }
    }

    /// Lays the handles over `area`, where `scene` is drawn, and takes what the pointer and the keyboard do with them.
    pub(super) fn hands(&mut self, ui: &Ui, area: &Response, scene: &Scene) {
        let shown = Shown::of(scene);
        let axes = shown.axes;
        self.shown = Some(shown);
        self.step_keys(ui, area);
        if area.clicked() || area.drag_started() {
            area.request_focus();
        }
        (self.lit, self.ring) = (None, None);
        let mut opens_menu = false;
        if self.refusal().is_none() {
            let taken = self.lay(ui, area, &axes);
            self.follow_focus(ui, area, &taken);
            opens_menu = self.pointer(ui, area, &axes, &taken);
            self.light(ui, area, &taken);
            self.keyboard(ui, &axes, &taken);
            self.tip(ui, area, taken);
        } else {
            self.focused = None;
        }
        self.settle(ui);
        self.menu(ui, area, opens_menu);
    }

    /// Undo and redo, while the plot or one of its handles has the keyboard.
    fn step_keys(&mut self, ui: &Ui, area: &Response) {
        let focused = ui.memory(|memory| memory.focused());
        let is_own = focused.is_some_and(|id| id == area.id || self.focused.is_some_and(|(own, _)| own == id));
        if !is_own {
            return;
        }
        let pass = ui.ctx().cumulative_pass_nr();
        let id = keys_id(ui.ctx().viewport_id());
        ui.ctx().data_mut(|data| data.insert_temp(id, pass));
        // the one with Shift first: the other matches it too
        let took = |key: &KeyboardShortcut| ui.input_mut(|i| i.consume_shortcut(key));
        if took(&REDO) || took(&REDO_TOO) {
            self.redo();
        } else if took(&UNDO) {
            self.undo();
        }
    }

    /// Puts each handle on the plot, in the order Tab goes through them.
    fn lay(&self, ui: &Ui, area: &Response, axes: &Axes) -> Vec<Taken> {
        let Some(units) = self.shown.as_ref().map(|shown| &shown.units) else {
            return Vec::new();
        };
        let handles = place::handles(&self.value, axes, self.chosen);
        let laid = handles.into_iter().filter_map(|handle| {
            let item = self.value.item(handle.at)?;
            let rect = handle.rect.translate(area.rect.min.to_vec2());
            let response = ui.interact(rect, id_of(area.id, handle.at, handle.part), Sense::click_and_drag());
            response.widget_info(|| {
                let label = say::handle(self.kind(), &handle, item, units);
                WidgetInfo::selected(WidgetType::Other, true, self.chosen == Some(handle.at), label)
            });
            Some((handle, response))
        });
        laid.collect()
    }

    /// Gives the keyboard to the one that was chosen, and chooses the one that Tab went to.
    fn follow_focus(&mut self, ui: &Ui, area: &Response, taken: &[Taken]) {
        let whole = |at: usize| taken.iter().find(|(handle, _)| handle.at == at && handle.part == Part::Whole);
        if std::mem::take(&mut self.takes_focus) {
            self.chosen.and_then(whole).map_or(area, |(_, response)| response).request_focus();
        }
        let focused = ui.memory(|memory| memory.focused());
        let own = taken.iter().find(|(_, response)| Some(response.id) == focused);
        if own.is_none() && focused.is_some() && self.focused.map(|(id, _)| id) == focused {
            // the handle that had the keyboard is gone, by an undo or a zoom
            let at = self.focused.map(|(_, at)| at);
            at.and_then(whole).map_or(area, |(_, response)| response).request_focus();
        }
        if let Some((handle, _)) = own {
            self.chosen = Some(handle.at);
        }
        self.focused = own.map(|(handle, response)| (response.id, handle.at));
        self.ring = own.filter(|(_, response)| shows_focus(response)).map(|(handle, _)| (handle.at, handle.part));
    }

    /// Presses, drags and clicks on the handles; whether the menu is to open. Where handles lie over each other,
    /// [`place::hit`] says which one a press takes, not the order in which they were laid.
    fn pointer(&mut self, ui: &Ui, area: &Response, axes: &Axes, taken: &[Taken]) -> bool {
        let handles: Vec<_> = taken.iter().map(|(handle, _)| *handle).collect();
        let under = |at: Pos2, chosen| place::hit(&handles, at - area.rect.min.to_vec2(), chosen);
        let (origin, latest) = ui.input(|i| (i.pointer.press_origin(), i.pointer.latest_pos()));
        let mut opens_menu = false;
        for (own, response) in taken {
            if response.drag_started_by(PointerButton::Primary) {
                let from = origin.unwrap_or(response.rect.center());
                let handle = under(from, self.chosen).unwrap_or(*own);
                self.grab(ui, area.id, &handle, from, axes);
            }
            let pressed_at = response.interact_pointer_pos();
            if response.clicked() && pressed_at.is_none() {
                // by a key or a screen reader: it means this handle, wherever the pointer rests
                self.chosen = Some(own.at);
                response.request_focus();
                continue;
            }
            let Some(at) = pressed_at.or(latest) else {
                continue;
            };
            if response.clicked() {
                let next = place::next_under(&handles, at - area.rect.min.to_vec2(), self.chosen).unwrap_or(own.at);
                let part = under(at, Some(next)).filter(|handle| handle.at == next).map_or(Part::Whole, |handle| handle.part);
                self.chosen = Some(next);
                ui.memory_mut(|memory| memory.request_focus(id_of(area.id, next, part)));
            } else if response.secondary_clicked() {
                self.chosen = under(at, self.chosen).or(Some(*own)).map(|handle| handle.at);
                opens_menu = true;
            }
        }
        if let (Some(to), Some(Hold::Pointer(_))) = (latest, self.hold()) {
            self.drag(area.rect.clamp(to), *axes);
        }
        opens_menu
    }

    /// Lights the handle that the pointer holds, or that a press would take.
    fn light(&mut self, ui: &Ui, area: &Response, taken: &[Taken]) {
        let is_over = taken.iter().any(|(_, response)| response.hovered());
        let at = ui.input(|i| i.pointer.latest_pos()).filter(|_| is_over);
        let handles: Vec<_> = taken.iter().map(|(handle, _)| *handle).collect();
        let under = at.and_then(|at| place::hit(&handles, at - area.rect.min.to_vec2(), self.chosen));
        self.lit = match self.hold() {
            Some(Hold::Pointer(held)) => Some((held.at, held.part)),
            _ => under.map(|handle| (handle.at, handle.part)),
        };
    }

    /// Takes hold of `handle` with the pointer, which was pressed at `from`.
    fn grab(&mut self, ui: &Ui, area: Id, handle: &Handle, from: Pos2, axes: &Axes) {
        let Handle { at, part, .. } = *handle;
        let Some(item) = self.value.item(at) else {
            return;
        };
        self.chosen = Some(at);
        self.begin(Hold::Pointer(Held { at, part, item, from, axes: *axes }));
        ui.memory_mut(|memory| memory.request_focus(id_of(area, at, part)));
    }

    /// The keys of the handle that has the keyboard.
    fn keyboard(&mut self, ui: &Ui, axes: &Axes, taken: &[Taken]) {
        let Some((handle, response)) = taken.iter().find(|(_, response)| response.has_focus()) else {
            return;
        };
        let is_height = handle.part == Part::Height;
        let keeps = EventFilter {
            horizontal_arrows: !is_height,
            vertical_arrows: is_height,
            // Escape gives a drag back, and otherwise leaves the handle
            escape: self.hold().is_some(),
            ..EventFilter::default()
        };
        ui.memory_mut(|memory| memory.set_focus_lock_filter(response.id, keeps));
        if matches!(self.hold(), Some(Hold::Pointer(_))) {
            return;
        }
        if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Delete)) {
            self.remove(handle.at);
            ui.ctx().request_repaint();
            return;
        }
        let (less, more) = if is_height {
            (Key::ArrowDown, Key::ArrowUp)
        } else {
            (Key::ArrowLeft, Key::ArrowRight)
        };
        let by = pressed(ui, more) - pressed(ui, less);
        let moved = |item: Item| place::moved(item, handle.part, axes, f64::from(by));
        if let Some(item) = self.value.item(handle.at).filter(|_| by != 0.0).and_then(moved) {
            if !matches!(self.hold(), Some(Hold::Keys)) {
                self.begin(Hold::Keys);
            }
            self.put(handle.at, item);
        }
    }

    /// Ends a gesture whose button or key is up, also where the handle is gone.
    fn settle(&mut self, ui: &Ui) {
        let arrows = [Key::ArrowLeft, Key::ArrowRight, Key::ArrowUp, Key::ArrowDown];
        let goes_on = match self.hold() {
            Some(Hold::Pointer(_)) => ui.input(|i| i.pointer.any_down()),
            Some(Hold::Keys) => self.focused.is_some() && ui.input(|i| arrows.into_iter().any(|key| i.key_down(key))),
            // the field itself lets go
            Some(Hold::Field(_)) | None => return,
        };
        if !goes_on {
            self.end();
        }
    }

    /// The tooltip and the cursor of the handle under the pointer.
    fn tip(&self, ui: &Ui, area: &Response, taken: Vec<Taken>) {
        let Some((at, part)) = self.lit else {
            return;
        };
        ui.ctx().set_cursor_icon(match part {
            Part::Whole => CursorIcon::Grab,
            Part::Low | Part::High => CursorIcon::ResizeHorizontal,
            Part::Height => CursorIcon::ResizeVertical,
        });
        let Some((units, item)) = self.shown.as_ref().map(|shown| &shown.units).zip(self.value.item(at)) else {
            return;
        };
        let id = id_of(area.id, at, part);
        let lit = taken.iter().find(|(_, response)| response.id == id).map(|(handle, _)| *handle);
        let hovered = taken.into_iter().find(|(_, response)| response.hovered());
        if let (Some(handle), Some((_, response))) = (lit, hovered) {
            let name = say::handle(self.kind(), &handle, item, units);
            Tip::new(name).text(say::does(self.kind(), &handle)).show(response);
        }
    }

    /// The menu of a secondary click, on a handle or anywhere in the plot.
    fn menu(&mut self, ui: &Ui, area: &Response, opens: bool) {
        if opens || area.secondary_clicked() {
            let at = ui.input(|i| i.pointer.latest_pos());
            self.menu_at = at.map(|at| f64::from(at.x - area.rect.left()));
        }
        let menu = Popup::context_menu(area);
        let menu = if opens {
            menu.open_memory(SetOpenCommand::Bool(true))
        } else {
            menu
        };
        menu.show(|ui| self.menu_ui(ui));
    }

    /// What the line under the plot says while a handle is held or pointed at.
    pub(super) fn says(&self) -> Option<String> {
        let at = match self.hold() {
            Some(Hold::Keys | Hold::Field(_)) => self.chosen,
            _ => self.lit.map(|(at, _)| at),
        };
        let at = at?;
        Some(say::item(self.kind(), at, self.value.item(at)?, &self.shown.as_ref()?.units))
    }
}
