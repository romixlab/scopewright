//! The buttons and the list of what is drawn for the bar over the plot, the fields of the chosen one for the line under it,
//! and the menu of the plot with the same acts.

use super::hands::{REDO, UNDO};
use super::item::{Field, Kind};
use super::place;
use super::say;
use super::state::{Drawing, Hold};
use crate::controls::{Act as Does, Fold, Group, Item as ToolItem, Level, Tool, picture};
use crate::plot::words::first_upper;
use crate::rows;
use egui::{Align, Button, Context, DragValue, Layout, Role, ScrollArea, Ui, WidgetInfo, vec2};
use std::ops::RangeInclusive;
use sw_recipe_ui::{ListIn, list_area};
use ve_theme::Tip;

/// The narrowest a menu is, in points.
const WIDTH: f32 = 220.0;
/// How wide the field of a number is, in points: it stays so while the number changes.
const FIELD: f32 = 96.0;

/// What a button or a line of the menu does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Act {
    Add,
    /// Adds one where the menu was opened.
    AddHere,
    Remove,
    RemoveAll,
    /// Gives a band a height.
    SetHeight,
    /// Leaves the height of a band to be found.
    FindHeight,
    Undo,
    Redo,
}

/// A line of the row or the menu; whether it was clicked. One with a reason `off` is disabled and says it.
fn offered(ui: &mut Ui, button: Button<'_>, name: &str, off: Option<String>, does: String) -> bool {
    let button = ui.add_enabled(off.is_none(), button);
    Tip::new(name).text(does).off_because(off).show(button).clicked()
}

/// The numbers `field` takes, where `other` is that of the other end of a region. A width that is none is refused
/// later: it does not become the least one there is.
fn limits(field: Field, other: Option<f64>) -> RangeInclusive<f64> {
    match (field, other) {
        (Field::From, Some(to)) => f64::MIN..=to,
        (Field::To, Some(from)) => from..=f64::MAX,
        _ => f64::MIN..=f64::MAX,
    }
}

impl Drawing {
    /// The buttons of the bar over the plot.
    pub(in crate::plot) fn group(&self, ctx: &Context) -> Group {
        let item = |tool, act, picture| {
            let item = ToolItem::new((tool, Does::Press), picture, self.name_of(act), self.does(ctx, act));
            item.off_because(self.off(act))
        };
        let (there, most) = (self.value.len(), self.items_max().get());
        let name = format!("{}: {there} of {most}", first_upper(self.kind().many()));
        let does = "Lists all of them, also those outside the shown span. A click chooses one: the arrow keys move it then. \
                    Remove all is here too.";
        let list = ToolItem::new((Tool::ListDrawn, Does::Menu), picture::DRAWN, name, does);
        let items = vec![
            item(Tool::AddDrawn, Act::Add, picture::ADD_DRAWN),
            list.number(there.to_string(), most.to_string()),
            item(Tool::RemoveDrawn, Act::Remove, picture::REMOVE),
            item(Tool::UndoDrawn, Act::Undo, picture::UNDO),
            item(Tool::RedoDrawn, Act::Redo, picture::REDO),
        ];
        Group::new("drawn", items).folds(Fold {
            name: "Drawing",
            picture: picture::DRAWN,
            about: "Opens what adds, lists and removes what is drawn, and its undo.",
            from: Level::Case,
        })
    }

    /// Does what `tool` stands for, if it is one of [Self::group].
    pub(in crate::plot) fn pick(&mut self, tool: Tool) {
        let act = match tool {
            Tool::AddDrawn => Act::Add,
            Tool::RemoveDrawn => Act::Remove,
            Tool::UndoDrawn => Act::Undo,
            Tool::RedoDrawn => Act::Redo,
            _ => return,
        };
        self.act(act);
    }

    /// The line of the chosen one: why it cannot be changed, then its numbers. It scrolls where it has no room, so the
    /// plot over it stays as high as it is.
    pub(super) fn fields_line(&mut self, ui: &mut Ui) {
        let size = vec2(ui.available_width(), ui.spacing().interact_size.y);
        ui.allocate_ui_with_layout(size, Layout::left_to_right(Align::Center), |ui| {
            ScrollArea::horizontal().id_salt("drawn-fields").auto_shrink([false, true]).show(ui, |ui| {
                ui.horizontal(|ui| {
                    if let Some(why) = self.refusal().filter(|_| self.shown.is_some()) {
                        ui.label(first_upper(&why));
                    }
                    for &field in self.kind().fields() {
                        self.field(ui, field);
                    }
                    if self.kind() == Kind::Band {
                        self.found_height(ui);
                    }
                });
            });
        });
    }

    /// What the menu of the plot has.
    pub(super) fn menu_ui(&mut self, ui: &mut Ui) {
        ui.set_min_width(WIDTH);
        self.offer(ui, Act::AddHere);
        self.offer(ui, Act::Remove);
        if self.kind() == Kind::Band {
            self.offer(ui, Act::SetHeight);
            self.offer(ui, Act::FindHeight);
        }
        ui.separator();
        self.offer(ui, Act::Undo);
        self.offer(ui, Act::Redo);
    }

    /// The button of `act`, disabled with the reason where it can't be done.
    fn offer(&mut self, ui: &mut Ui, act: Act) {
        let name = self.name_of(act);
        let does = self.does(ui.ctx(), act);
        if offered(ui, Button::new(name.as_str()), &name, self.off(act), does) {
            self.act(act);
        }
    }

    fn name_of(&self, act: Act) -> String {
        let one = self.kind().one();
        match act {
            Act::Add => format!("Add {one}"),
            Act::AddHere => format!("Add a {one} here"),
            Act::Remove => format!("Remove {one}"),
            Act::RemoveAll => "Remove all".to_owned(),
            Act::SetHeight => "Set a height".to_owned(),
            Act::FindHeight => "Find the height by itself".to_owned(),
            Act::Undo => "Undo drawing".to_owned(),
            Act::Redo => "Redo drawing".to_owned(),
        }
    }

    fn does(&self, ctx: &Context, act: Act) -> String {
        let (one, many) = (self.kind().one(), self.kind().many());
        let step = |goes: &str, key| {
            let key = ctx.format_shortcut(key);
            format!("{goes} {key} does the same while the plot has the keyboard. The undo of the project is another.")
        };
        match act {
            Act::Add => format!("Puts a {one} into the widest gap of what is shown. A secondary click in the plot adds one there."),
            Act::AddHere => format!("Puts a {one} where the menu was opened."),
            Act::Remove => format!("Takes the chosen {one} out. Delete does the same on its handle."),
            Act::RemoveAll => format!("Takes all {many} out."),
            Act::SetHeight => "Gives the chosen band a height, which a handle and a field change.".to_owned(),
            Act::FindHeight => "Leaves the height of the chosen band to whatever uses it.".to_owned(),
            Act::Undo => step("Takes back the last change of what is drawn.", &UNDO),
            Act::Redo => step("Makes the change again that was taken back.", &REDO),
        }
    }

    /// Why `act` can't be done now; `None` where it can.
    fn off(&self, act: Act) -> Option<String> {
        let no_step = |can: bool, why: &str| (!can).then(|| why.to_owned());
        match act {
            Act::Add | Act::AddHere => self.refusal().or_else(|| self.full()),
            Act::Remove => self.none_chosen(),
            Act::RemoveAll => no_step(!self.value.is_empty(), "nothing is drawn."),
            Act::SetHeight => self.none_chosen().or_else(|| no_step(!self.has_height(), "the band has a height.")),
            Act::FindHeight => self.none_chosen().or_else(|| no_step(self.has_height(), "it is found by itself.")),
            Act::Undo => no_step(self.history.can_undo(), "nothing was changed here."),
            Act::Redo => no_step(self.history.can_redo(), "nothing was taken back."),
        }
    }

    /// Why nothing can be done with the chosen one; `None` where there is one.
    fn none_chosen(&self) -> Option<String> {
        self.refusal().or_else(|| {
            let is_none = self.chosen_item().is_none();
            is_none.then(|| format!("no {} is chosen. Click a handle, or choose one in the list.", self.kind().one()))
        })
    }

    /// Whether the chosen one has a height of its own.
    fn has_height(&self) -> bool {
        self.chosen_item().is_some_and(|(_, item)| item.get(Field::Height).is_some())
    }

    fn act(&mut self, act: Act) {
        match act {
            Act::Add => self.add(None),
            Act::AddHere => self.add(self.menu_at),
            Act::Remove => {
                if let Some(at) = self.chosen {
                    self.remove(at);
                }
            }
            Act::RemoveAll => self.clear(),
            Act::SetHeight => {
                // the middle of the axis is in sight
                let up = self.shown.as_ref().map(|shown| shown.axes.up);
                self.set_height(up.map(|up| up.value(up.len_px / 2.0)));
            }
            Act::FindHeight => self.set_height(None),
            Act::Undo => self.undo(),
            Act::Redo => self.redo(),
        }
    }

    /// Gives the chosen band `height`, `None` for one found by itself.
    fn set_height(&mut self, height: Option<f64>) {
        if let Some((at, item)) = self.chosen_item() {
            if let Some(item) = item.with_height(height) {
                self.put(at, item);
            }
        }
    }

    /// The list of all, also those outside the shown span, and Remove all. One that is chosen gets the keyboard, and its
    /// handle waits at the edge of the plot.
    pub(in crate::plot) fn list_menu(&mut self, ui: &mut Ui) {
        ui.set_min_width(WIDTH);
        if self.value.is_empty() {
            ui.label("Nothing is drawn yet.");
        }
        let height = ui.spacing().interact_size.y;
        list_area(ui, ListIn::Menu).show_rows(ui, height, self.value.len(), |ui, rows| {
            for at in rows {
                self.line(ui, at);
            }
        });
        ui.separator();
        self.offer(ui, Act::RemoveAll);
    }

    /// The one at `at` in the list.
    fn line(&mut self, ui: &mut Ui, at: usize) {
        let off = self.refusal();
        let (Some(shown), Some(item)) = (&self.shown, self.value.item(at)) else {
            ui.label(first_upper(&say::name(self.kind(), at)));
            return;
        };
        let name = if off.is_some() {
            // its numbers are not of this axis
            first_upper(&say::name(self.kind(), at))
        } else {
            say::item(self.kind(), at, item, &shown.units)
        };
        let is_beyond = off.is_none() && !place::is_in_view(item, &shown.axes.across);
        let text = if is_beyond { format!("{name} (outside)") } else { name.clone() };
        let button = Button::selectable(self.chosen == Some(at), text);
        if offered(ui, button, &name, off, "Chooses it and gives it the keyboard.".to_owned()) {
            self.choose(Some(at));
        }
    }

    /// The field of a number of the chosen one, with the unit of its axis.
    fn field(&mut self, ui: &mut Ui, field: Field) {
        let off = self.none_chosen();
        let chosen = self.chosen_item().filter(|_| off.is_none());
        let now = chosen.and_then(|(_, item)| item.get(field));
        let off = off.or_else(|| now.is_none().then(|| "it is found by itself. Untick that first.".to_owned()));
        let (unit, step) = self.scale_of(field, now);
        let none = if chosen.is_some() { "by itself" } else { "–" };
        let other = chosen.and_then(|(_, item)| item.get(if field == Field::From { Field::To } else { Field::From }));
        let written = now.map_or_else(|| none.to_owned(), |now| format!("{}{unit}", say::exact(now)));
        let spacing = ui.spacing();
        let width = (rows::button_text(ui, &written) + 2.0 * spacing.button_padding.x).max(FIELD);
        let size = vec2(width, spacing.interact_size.y);
        let mut value = now.unwrap_or(0.0);
        let drag = DragValue::new(&mut value)
            .speed(step)
            .range(limits(field, other))
            .update_while_editing(false)
            .custom_formatter(|value, _| if now.is_some() { say::exact(value) } else { none.to_owned() })
            .suffix(if now.is_some() { unit } else { String::new() });
        // a field half typed in is not for another item
        let salt = ("drawn-field", chosen.map(|(at, _)| at), field);
        let name = format!("{} of the {}", field.name(), self.kind().one());
        let shown = ui.push_id(salt, |ui| {
            ui.horizontal(|ui| {
                ui.label(field.name());
                let response = ui.add_enabled_ui(off.is_none(), |ui| ui.add_sized(size, drag)).inner;
                response.widget_info(|| WidgetInfo::labeled(Role::SpinButton, response.enabled(), name.as_str()));
                let does = "Drag it, or click it and type a number. Enter takes it, Escape leaves it as it was.";
                Tip::new(name.as_str()).text(does).off_because(off).show(response).dragged()
            })
        });
        let is_dragged = shown.inner.inner;
        self.take_number(field, now.filter(|now| *now != value).map(|_| value), is_dragged);
    }

    /// Takes what `field` changed the chosen one to, if it did. A drag of the field is one step.
    fn take_number(&mut self, field: Field, changed: Option<f64>, is_dragged: bool) {
        let is_held = matches!(self.hold(), Some(Hold::Field(held)) if held == field);
        if is_dragged && !is_held && changed.is_some() {
            self.begin(Hold::Field(field));
        }
        if let (Some(value), Some((at, item))) = (changed, self.chosen_item()) {
            if let Some(item) = item.with(field, value) {
                self.put(at, item);
            }
        }
        if is_held && !is_dragged {
            self.end();
        }
    }

    /// The unit after the number `now` of `field`, and how much a point of a drag changes it.
    fn scale_of(&self, field: Field, now: Option<f64>) -> (String, f64) {
        let Some(shown) = &self.shown else {
            return (String::new(), 1.0);
        };
        let (axes, units) = (&shown.axes, &shown.units);
        let (axis, unit) = if field == Field::Height {
            (&axes.up, &units.up)
        } else {
            (&axes.across, &units.across)
        };
        // a width is a distance: what a point is worth is asked where the band is
        let middle = || self.chosen_item().and_then(|(_, item)| item.get(Field::Middle));
        let about = if field == Field::Width { middle() } else { now };
        let symbol = sw_panels::shown_name(unit.symbol());
        let suffix = if symbol.is_empty() { symbol } else { format!(" {symbol}") };
        (suffix, about.map_or(1.0, |about| place::step(axis, about)))
    }

    /// The box that says whether the height of the chosen band is found by itself.
    fn found_height(&mut self, ui: &mut Ui) {
        let off = self.none_chosen();
        let was = off.is_none() && !self.has_height();
        let mut is_found = was;
        let name = "Height found by itself";
        let tick = ui.add_enabled(off.is_none(), egui::Checkbox::new(&mut is_found, name));
        let does = "Ticked, whatever uses the band finds its height. Without it the band has the height of the field.";
        Tip::new(name).text(does).off_because(off).show(tick);
        if is_found != was {
            self.act(if is_found { Act::FindHeight } else { Act::SetHeight });
        }
    }
}
