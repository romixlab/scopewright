//! An item of a device dragged by its name: a panel whose parts are unlocked takes it, recorded or not.

use crate::{DraggedField, refused, released_on};
use egui::{Context, DragAndDrop, Id, Rect, Ui};

/// An item of a device under the pointer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeviceItem {
    /// The role of the device; for what is loaded in a slot of it `<role>.<slot>`.
    pub role: String,
    /// The item by name: `output.voltage`, `can[1].enabled`.
    pub path: String,
}

/// An item that has no field to drag: the payload in the place of a [DraggedField].
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct LoneItem {
    pub(crate) item: DeviceItem,
    /// Why no view over time takes it.
    pub(crate) why: &'static str,
}

/// The item of a device under the pointer while one is dragged: by itself, or as the field it is recorded as.
pub fn dragged_item(ctx: &Context) -> Option<DeviceItem> {
    let lone = DragAndDrop::payload::<LoneItem>(ctx).map(|lone| lone.item.clone());
    lone.or_else(|| DragAndDrop::payload::<DraggedField>(ctx)?.item.clone())
}

/// Offers `rect` to the item of a device that is dragged, as [offer](crate::offer) does to a field. Gives the item once it is
/// dropped there.
pub fn offer_item(ui: &Ui, id: Id, rect: Rect, to: (&str, Result<(), &str>)) -> Option<DeviceItem> {
    let item = dragged_item(ui.ctx())?;
    if !released_on(ui, id, rect, to) {
        return None;
    }
    DragAndDrop::clear_payload(ui.ctx());
    Some(item)
}

/// Tells over `rect`, which takes fields alone, why the item that is dragged is none.
pub fn refuse_item(ui: &Ui, id: Id, rect: Rect) {
    if let Some(lone) = DragAndDrop::payload::<LoneItem>(ui.ctx())
        && ui.rect_contains_pointer(rect)
    {
        refused(ui, id, lone.why);
    }
}
