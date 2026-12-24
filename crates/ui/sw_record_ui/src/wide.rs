//! The panel from [WIDE_FROM] on: the list beside a large level of the input selected in it, with its set-up.

use crate::drawn::Drawn;
use crate::model::{Ask, Key};
use crate::{list, meter, row, setup, trouble, verdict};
use egui::{
    Align, CursorIcon, Frame, Layout, Margin, Rect, Response, RichText, ScrollArea, Sense, Shape, Stroke, StrokeKind, Ui, UiBuilder,
    WidgetInfo, WidgetType, pos2,
};
use std::fmt::Debug;
use std::hash::Hash;
use sw_api::sw_session_api::{SourceInfoOwned, SourceKind};
use ve_theme::{Tip, UiExt as _, shows_focus};

/// The width from which the panel is wide, in points.
pub const WIDE_FROM: f32 = 720.0;

/// The width of the list in the wide panel, in points: a row reads as it does in the narrow one.
const LIST_WIDTH: f32 = 344.0;

/// What the name above the large level says in its tooltip.
const SELECTED: &str = "The input selected in the list. Click another one there to show it here";

/// What the wide view remembers between two frames, beside the selection.
#[derive(Debug, Default)]
pub(crate) struct Wide {
    /// The inputs in the order the wide view listed them last: where the selection goes when its input is gone.
    order: Vec<Key>,
    /// Whether the list is drawn beside the large level now.
    beside: bool,
    /// The input a way in opened, until its row is drawn and scrolled into view.
    bring: Option<Key>,
}

impl Wide {
    /// Whether the list is drawn beside the large level now: a row then leaves its set-up out, which stands there.
    pub(crate) const fn beside(&self) -> bool {
        self.beside
    }

    /// Notes that a way in selected `input`: its row scrolls into view, and it keeps the selection until it is listed,
    /// also when the list held it before.
    pub(crate) fn opened(&mut self, input: Key) {
        self.order.clear();
        self.bring = Some(input);
    }
}

/// Draws the list and, beside it, the large level and the set-up of the selected input; what the person asked for.
pub(crate) fn wide(ui: &mut Ui, drawn: &mut Drawn<'_>) -> Option<Ask> {
    let source = selected(drawn);
    let (left, right) = columns(ui);
    let listed = column(ui, "inputs", left, |ui| {
        drawn.view.wide.beside = true;
        let ask = list::list(ui, drawn);
        drawn.view.wide.beside = false;
        ask
    });
    // each input is scrolled by itself, so one just selected starts at its level
    let salt = ("selected", source.map(|source| (source.source.role.0.as_str(), source.source.path.as_str())));
    let large = column(ui, salt, right, |ui| source.and_then(|source| large(ui, drawn, source)));
    listed.or(large)
}

/// Draws the row of `source` in the list, as `row` draws it. In the wide view a click anywhere on it, or Enter with the
/// keyboard on it, selects the input, and the selected one is marked. The narrow panel draws the row alone. In both the
/// row of an input that a way in opened scrolls into view.
pub(crate) fn selectable(
    ui: &mut Ui,
    drawn: &mut Drawn<'_>,
    source: &SourceInfoOwned,
    row: impl FnOnce(&mut Ui, &mut Drawn<'_>) -> Option<Ask>,
) -> Option<Ask> {
    let id = (source.source.role.0.as_str(), source.source.path.as_str());
    if !drawn.view.wide.beside {
        let drawn_row = ui.push_id(id, |ui| row(ui, drawn));
        bring(drawn, source, &drawn_row.response);
        return drawn_row.inner;
    }
    let tokens = ui.tokens();
    let selected = drawn.view.selected.as_ref().is_some_and(|key| names(key, source));
    let ground = ui.painter().add(Shape::Noop);
    let margin = Frame::new().inner_margin(Margin::from(tokens.space.s));
    // the row senses clicks behind its own controls, so a tick or a button in it still gets its click
    let drawn_row = ui.scope_builder(UiBuilder::new().id_salt(id).sense(Sense::click()), |ui| {
        let framed = margin.show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            row(ui, drawn)
        });
        framed.inner
    });
    bring(drawn, source, &drawn_row.response);
    let response = drawn_row.response.on_hover_cursor(CursorIcon::PointingHand);
    let label = format!("Show {} beside the list", source.name.as_str());
    response.widget_info(|| WidgetInfo::selected(WidgetType::SelectableLabel, true, selected, &label));
    let rect = response.rect;
    if selected {
        let edge = Rect::from_min_max(rect.min, pos2(rect.left() + tokens.stroke.thick, rect.bottom()));
        let marked = [
            Shape::rect_filled(rect, tokens.radius.m, tokens.colors.selection),
            Shape::rect_filled(edge, 0.0, tokens.colors.primary),
        ];
        ui.painter().set(ground, Shape::Vec(marked.into()));
    }
    if shows_focus(&response) {
        let ring = Stroke::new(tokens.stroke.medium, tokens.colors.focus);
        ui.painter().rect_stroke(rect, tokens.radius.m, ring, StrokeKind::Inside);
    }
    // a click on a control of the row selects its input too
    let within = response.contains_pointer() && ui.input(|input| input.pointer.primary_clicked());
    if (response.clicked() || within) && !selected {
        drawn.view.selected = Some(Key::of(&source.source));
        ui.ctx().request_repaint();
    }
    drawn_row.inner
}

/// Scrolls `row`, that of `source`, into view once if a way in opened the input.
fn bring(drawn: &mut Drawn<'_>, source: &SourceInfoOwned, row: &Response) {
    if drawn.view.wide.bring.take_if(|key| names(key, source)).is_some() {
        row.scroll_to_me(Some(Align::Min));
    }
}

/// The large level of `source`, what is wrong with it, and its set-up, always open. As in its row, an input that
/// is not heard has an empty scale, and a setting has neither scale nor set-up.
fn large(ui: &mut Ui, drawn: &mut Drawn<'_>, source: &SourceInfoOwned) -> Option<Ask> {
    let (role, path) = (source.source.role.0.as_str(), source.source.path.as_str());
    let drawn_large = ui.push_id((role, path), |ui| {
        let tokens = ui.tokens();
        let name = RichText::new(source.name.as_str())
            .font(tokens.type_scale.title.font_id())
            .color(tokens.colors.title);
        Tip::new(source.name.as_str()).value(drawn.shown.called(role)).text(SELECTED).show(ui.label(name));
        row::summary(ui, drawn, source);
        let mut ask = None;
        if list::is_input(drawn.shown, source) {
            ask = meter::meter(ui, drawn, source, meter::Size::Large);
        }
        if row::has_level(drawn, source) {
            verdict::verdict(ui, drawn, source);
        }
        ask = ask.or(trouble::trouble(ui, drawn, source));
        if list::is_input(drawn.shown, source) {
            ui.add_space(tokens.space.m);
            ask = ask.or(setup::set_up(ui, drawn, source));
        }
        ask
    });
    drawn_large.inner
}

/// The places of the list and of the selected input in the room left, with a line between them.
fn columns(ui: &mut Ui) -> (Rect, Rect) {
    let tokens = ui.tokens();
    let room = ui.available_rect_before_wrap();
    let list_end = room.left() + LIST_WIDTH;
    let line = list_end + tokens.space.m;
    ui.painter().vline(line, room.y_range(), Stroke::new(tokens.stroke.thin, tokens.colors.line));
    let left = Rect::from_min_max(room.min, pos2(list_end, room.bottom()));
    let right = Rect::from_min_max(pos2(line + tokens.space.l, room.top()), room.max);
    (left, right)
}

/// Draws `add` in `place`, scrolled apart from every column with another `salt`.
fn column<R>(ui: &mut Ui, salt: impl Hash + Debug, place: Rect, add: impl FnOnce(&mut Ui) -> R) -> R {
    let builder = UiBuilder::new().id_salt(salt).max_rect(place).layout(Layout::top_down(Align::Min));
    let scrolled = ui.scope_builder(builder, |ui| ScrollArea::vertical().auto_shrink(false).show(ui, add).inner);
    scrolled.inner
}

/// The input the wide view shows large. The first one is selected while none was; one that was listed and is gone hands
/// the selection to the next. One that was never listed keeps it: a way in opened it and its device still connects.
fn selected<'a>(drawn: &mut Drawn<'a>) -> Option<&'a SourceInfoOwned> {
    let sources = &drawn.shown.sources;
    let find = |key: &Key| sources.iter().find(|source| names(key, source));
    let view = &mut *drawn.view;
    let source = view.selected.as_ref().and_then(find).or_else(|| {
        let next = next(&view.wide.order, view.selected.as_ref(), &selectable_keys(sources))?;
        let source = find(&next);
        if view.selected.as_ref().is_none_or(|gone| view.wide.order.contains(gone)) {
            view.selected = Some(next);
        }
        source
    });
    let order = &mut view.wide.order;
    if order.len() != sources.len() || !order.iter().zip(sources).all(|(key, source)| names(key, source)) {
        *order = sources.iter().map(|source| Key::of(&source.source)).collect();
    }
    source
}

/// The inputs the selection can go to by itself: not a setting or a state, unless there is nothing else.
fn selectable_keys(sources: &[SourceInfoOwned]) -> Vec<Key> {
    let inputs = sources.iter().filter(|source| source.kind != SourceKind::Property);
    let keys: Vec<Key> = inputs.map(|source| Key::of(&source.source)).collect();
    if keys.is_empty() {
        sources.iter().map(|source| Key::of(&source.source)).collect()
    } else {
        keys
    }
}

/// Where the selection goes from `gone`: to the first of `listed` that stood after it in `order`, else to the nearest
/// before it, else to the first of `listed`.
fn next(order: &[Key], gone: Option<&Key>, listed: &[Key]) -> Option<Key> {
    let at = gone.and_then(|gone| order.iter().position(|key| key == gone));
    let near = at.and_then(|at| {
        let (before, after) = order.split_at(at);
        after.iter().chain(before.iter().rev()).find(|key| listed.contains(key))
    });
    near.or_else(|| listed.first()).cloned()
}

/// Whether `key` is the key of `source`.
fn names(key: &Key, source: &SourceInfoOwned) -> bool {
    key.role == source.source.role.0.as_str() && key.path == source.source.path.as_str()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(paths: &[&str]) -> Vec<Key> {
        let key = |path: &&str| Key { role: "dut".to_owned(), path: (*path).to_owned() };
        paths.iter().map(key).collect()
    }

    /// The path the selection goes to from `gone`.
    fn after(order: &[&str], gone: &str, listed: &[&str]) -> Option<String> {
        next(&keys(order), keys(&[gone]).first(), &keys(listed)).map(|key| key.path)
    }

    #[test]
    fn the_selection_goes_to_the_input_that_stood_after_the_gone_one() {
        let to = after(&["a", "b", "c", "d"], "b", &["a", "c", "d"]);
        assert_eq!(to.as_deref(), Some("c"), "the next one in the list");
    }

    #[test]
    fn inputs_that_went_together_are_skipped() {
        let to = after(&["a", "b", "c", "d"], "b", &["d"]);
        assert_eq!(to.as_deref(), Some("d"), "a and c went with b");
    }

    #[test]
    fn the_last_input_hands_the_selection_to_the_one_before_it() {
        let to = after(&["a", "b", "c"], "c", &["a", "b"]);
        assert_eq!(to.as_deref(), Some("b"), "nothing stood after it, and b is nearest");
    }

    #[test]
    fn without_a_selection_the_first_input_is_shown() {
        let first = next(&[], None, &keys(&["a", "b"])).map(|key| key.path);
        assert_eq!(first.as_deref(), Some("a"), "the first of the list");
        assert_eq!(next(&keys(&["a"]), None, &[]), None, "no input, no selection");
    }
}
