//! The names of fields in the pinned cards of items (TL-383): each can be dragged, and has the menu of a field.
//!
//! The timeline draws the cards and tells where they are. A name in one is found by its text, and a widget of its own lies
//! over it.

use super::{FieldLanes, fields_of};
use egui::{Area, Context, CursorIcon, Id, Order, Rect, Response, Role, Sense, Shape, Ui, WidgetInfo};
use eventfull_timeline::widget::Timeline;
use std::sync::Arc;
use sw_api_types::{FieldRefOwned, TrackId};
use sw_capture::eventfull_store::{LaneTrack, Store};
use sw_commands::Commands;
use sw_fields_ui::{self as field, DraggedField, FieldKind, Put};
use sw_lane_split::{Field, Fields};
use sw_panels::Api;
use ve_theme::{Tip, Tokens};
use ww_api::prelude::MaxLen;

/// A name of a field in a card.
struct Name {
    rect: Rect,
    /// The card it is in.
    card: Rect,
    field: DraggedField,
}

/// The texts in `card` with where each is seen.
fn texts(ctx: &Context, card: Rect) -> Vec<(Rect, String)> {
    let layers: Vec<_> = ctx.memory(|memory| memory.layer_ids().filter(|layer| layer.order == Order::Tooltip).collect());
    ctx.graphics(|graphics| {
        let drawn = layers.iter().filter_map(|layer| graphics.get(*layer)).flat_map(|layer| layer.all_entries());
        let texts = drawn.filter_map(|entry| match &entry.shape {
            Shape::Text(text) => {
                let rect = text.visual_bounding_rect().intersect(entry.clip_rect);
                (rect.is_positive() && card.contains_rect(rect)).then(|| (rect, text.galley.text().to_owned()))
            }
            _ => None,
        });
        texts.collect()
    })
}

/// The field of `fields` that a card calls `name`: by its whole path, or by its last name where only one has that.
fn named<'f>(fields: &'f Fields, name: &str) -> Option<&'f Field> {
    if name.is_empty() {
        return None;
    }
    fields.get(name).or_else(|| {
        let mut ending = fields.list.iter().filter(|field| field.path.rsplit('.').next() == Some(name));
        ending.next().filter(|_| ending.next().is_none())
    })
}

/// `field` of `track`, whose lane is called `lane`, to drag; `None` for a path longer than a command takes.
fn dragged(track: TrackId, field: &Field, lane: &str) -> Option<DraggedField> {
    Some(DraggedField {
        field: FieldRefOwned::Track { track, path: MaxLen::new(field.path.clone()).ok()? },
        name: super::lane::field_name(lane, &field.path),
        kind: if field.is_number() {
            FieldKind::Number(field.unit.clone())
        } else {
            FieldKind::Words
        },
        item: None,
    })
}

/// The widget over `name`, the one numbered `at`.
fn over(ui: &Ui, name: &Name, at: usize) -> Response {
    let id = Id::unique("sw-card-field").with(ui.scope_id()).with(at);
    let area = Area::new(id).order(Order::Tooltip).fixed_pos(name.rect.min).constrain(false).fade_in(false);
    let shown = area.show(ui.ctx(), |ui| {
        let (rect, response) = ui.allocate_exact_size(name.rect.size(), Sense::click_and_drag());
        if response.hovered() {
            let tokens = Tokens::of_ui(ui);
            ui.painter().hline(rect.x_range(), rect.bottom(), (tokens.stroke.medium, tokens.colors.accent));
            ui.ctx().set_cursor_icon(CursorIcon::Grab);
        }
        response
    });
    // a click on the card lifts it over its names
    ui.ctx().move_to_top(shown.response.layer_id);
    let response = shown.inner;
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, name.field.name.as_str()));
    let about =
        "A field of the item. Drag it onto a lane, past the last lane, or onto an axis of an XY view. A click offers the same in a menu.";
    Tip::new(name.field.name.as_str()).text(about).show(response)
}

impl FieldLanes {
    /// Lets the person drag the fields named in the pinned cards of `timeline`, just drawn.
    pub(crate) fn cards(&mut self, ui: &Ui, (commands, store, api): (&Commands, &Store, Option<&Api>), timeline: &Timeline) {
        let mut chosen: Option<(DraggedField, Put)> = None;
        for (at, name) in self.names(ui.ctx(), (commands, store), timeline).iter().enumerate() {
            let response = over(ui, name, at);
            field::pick_up(&response, || Some(name.field.clone()));
            let fields = std::slice::from_ref(&name.field);
            chosen = chosen.or(field::menu_beside(&response, name.card, (commands.focused(), fields)));
        }
        if let Some(chosen) = chosen {
            self.puts.send(ui.ctx(), api, chosen);
        }
    }

    /// The names of fields in the pinned cards of `timeline`.
    fn names(&mut self, ctx: &Context, (commands, store): (&Commands, &Store), timeline: &Timeline) -> Vec<Name> {
        let tracks = Arc::clone(timeline.tracks());
        let mut names = Vec::new();
        for card in timeline.pinned_cards() {
            let Some(rect) = card.rect.filter(|_| card.track.project.is_none()) else {
                continue;
            };
            // a card over a graph is of the items that hold its numbers
            let track = tracks.field(card.track).map_or(card.track.track, |field| field.of.track);
            let Some(facts) = tracks.get(LaneTrack::of(track)) else { continue };
            let Some(fields) = fields_of(&mut self.known, (commands, store, &tracks), track) else {
                continue;
            };
            names.extend(texts(ctx, rect).into_iter().filter_map(|(seen, text)| {
                let field = dragged(track, named(&fields, &text)?, &facts.display)?;
                Some(Name { rect: seen, card: rect, field })
            }));
        }
        names
    }
}
