//! The fields of what is recorded, for the widgets that name a track, or an item of a device: a value is dragged as the
//! track it is recorded on.

use crate::item::LoneItem;
use crate::{DeviceItem, DraggedField, Puts, click_menu};
use egui::{Context, CursorIcon, DragAndDrop, Id, Popup, Response};
use std::sync::{Mutex, MutexGuard, PoisonError};
use sw_api::sw_api_types::TrackId;
use sw_commands::{Commands, TrackFields};
use sw_panels::Api;

/// Why an item of a device has no field yet.
const NOT_RECORDED: &str = "It is not recorded in this project: record it first, then it has a track to show.";
/// Why a track has no field.
const NO_FIELD: &str = "Its track has no field that a view shows, or nothing recorded yet.";
/// Why an item is not dragged as a whole.
const SEVERAL: &str = "It has several fields: click it and choose one, or drag one from the Inspector.";

/// The fields of `track` of the project shown, whose lane is called `name`, that a view can show.
pub fn of_recorded(commands: &Commands, track: TrackId, name: &str) -> Vec<DraggedField> {
    match commands.track_fields(track) {
        TrackFields::Items(fields) => fields.iter().map(|info| DraggedField::of_track(track, info, name)).collect(),
        TrackFields::Samples(1) => vec![DraggedField::of_samples(track, name, None)],
        TrackFields::Samples(channels) => (0..channels).map(|channel| DraggedField::of_samples(track, name, Some(channel))).collect(),
        TrackFields::None => Vec::new(),
    }
}

/// The fields of the item at `path` of the device under `role`, or why it has none.
fn of_item(commands: &Commands, (role, path): (&str, &str)) -> Result<Vec<DraggedField>, &'static str> {
    let (track, name) = commands.recorded_from(role, path).ok_or(NOT_RECORDED)?;
    let fields = of_recorded(commands, track, &name);
    if fields.is_empty() { Err(NO_FIELD) } else { Ok(fields) }
}

/// The one of `fields` to drag: the one at `field`, else the only one.
fn one(mut fields: Vec<DraggedField>, field: Option<&str>) -> Result<DraggedField, &'static str> {
    if let Some(found) = field.and_then(|field| fields.iter().position(|own| own.path() == Some(field))) {
        return Ok(fields.swap_remove(found));
    }
    match fields.pop() {
        Some(only) if fields.is_empty() => Ok(only),
        Some(_) => Err(SEVERAL),
        None => Err(NO_FIELD),
    }
}

/// Lets the person drag the item `of` a device, a role and a path, by `response`, which senses drags: as its value at `field`
/// there, else the one it has. Where it has none, the item goes along alone: a panel takes it, and a lane says why it does not.
pub fn pick_up_item(response: &Response, commands: &Commands, of: (&str, &str), field: Option<&str>) {
    if response.drag_started() {
        let item = DeviceItem { role: of.0.to_owned(), path: of.1.to_owned() };
        match of_item(commands, of).and_then(|fields| one(fields, field)) {
            Ok(field) => DragAndDrop::set_payload(&response.ctx, DraggedField { item: Some(item), ..field }),
            Err(why) => DragAndDrop::set_payload(&response.ctx, LoneItem { item, why }),
        }
    }
    let is_carried =
        DragAndDrop::has_payload_of_type::<DraggedField>(&response.ctx) || DragAndDrop::has_payload_of_type::<LoneItem>(&response.ctx);
    if response.dragged() && is_carried {
        response.ctx.set_cursor_icon(CursorIcon::Grabbing);
    }
}

/// The fields of the items a view of a device names, each to drag and with the menu of a field.
pub struct DeviceFields {
    commands: Commands,
    api: Api,
    kept: Mutex<Kept>,
}

/// What stays between two frames.
#[derive(Default)]
struct Kept {
    /// The menu that opened last, and its fields.
    open: Option<(Id, Vec<DraggedField>)>,
    puts: Puts,
}

impl DeviceFields {
    /// For a view that sends its commands over `api`, of the project that `commands` show.
    pub fn new(commands: Commands, api: Api) -> Self {
        Self { commands, api, kept: Mutex::default() }
    }

    fn kept(&self) -> MutexGuard<'_, Kept> {
        self.kept.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Tells in a notice why a command was refused. Called each frame.
    pub fn frame(&self, ctx: &Context) {
        self.kept().puts.frame(ctx);
    }

    /// Lets the person drag the item `of` a device that has no track, by its label `response`, which senses drags.
    pub fn plain_label(&self, response: &Response, of: (&str, &str)) {
        pick_up_item(response, &self.commands, of, None);
    }

    /// Lets the person drag the item `of` a device, a role and a path, by its label `response`, which senses clicks and
    /// drags. A click opens the menu of its fields.
    pub fn label(&self, response: &Response, of: (&str, &str)) {
        pick_up_item(response, &self.commands, of, None);
        let menu = Popup::default_response_id(response);
        let mut kept = self.kept();
        if response.clicked() || response.secondary_clicked() {
            kept.open = Some((menu, of_item(&self.commands, of).unwrap_or_default()));
        }
        let Some((_, fields)) = kept.open.as_ref().filter(|(open, _)| *open == menu) else {
            return;
        };
        if let Some(chosen) = click_menu(response, self.commands.focused(), fields) {
            kept.puts.send(&response.ctx, Some(&self.api), chosen);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_item_with_several_fields_is_dragged_by_the_one_named() {
        let fields = || {
            (0..2)
                .map(|channel| DraggedField::of_samples(TrackId(1), "Sound", Some(channel)))
                .collect::<Vec<_>>()
        };
        assert_eq!(one(fields(), Some("1")).expect("named").path(), Some("1"));
        assert_eq!(one(fields(), None), Err(SEVERAL));
        assert_eq!(one(fields()[..1].to_vec(), None).expect("the only one").path(), Some("0"));
        assert_eq!(one(Vec::new(), None), Err(NO_FIELD));
    }
}
