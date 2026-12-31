//! What the parts of the tree draw with, and how it draws the slots of a device without knowing what stands in them.

use crate::question::Guard;
use crate::request::Ask;
use crate::state::{Places, Settings};
use crate::watching::Lives;
use egui::{Id, Ui};
use sw_panels::field::DeviceFields;
use sw_tree::Path;
use ww_self::{ApiBundleOwned, ApiItemOwned};

/// What the drawing of one frame reads and changes.
pub(crate) struct Draw<'a> {
    pub(crate) model: &'a ApiBundleOwned,
    pub(crate) settings: &'a mut Settings,
    pub(crate) places: &'a mut Places,
    pub(crate) lives: &'a Lives,
    pub(crate) asks: &'a mut Vec<Ask>,
    /// Whether calls ask, and the policy.
    pub(crate) guard: &'a Guard,
    /// The id the folds of the view's traits are kept under.
    pub(crate) base: Id,
    /// The slot of the device whose API this is, by its name there: "hub", "ext.cast". `None` for the device's own.
    pub(crate) slot: Option<&'a str>,
    /// The fields of what is recorded of the device, and the entry of the session's devices it is; `None` for a view that
    /// reads no project.
    pub(crate) fields: Option<(&'a DeviceFields, &'a str)>,
    /// The slots of the device; `None` while they are drawn themselves.
    pub(crate) slots: Option<&'a mut dyn SlotParts>,
}

impl Draw<'_> {
    /// Draws the slot `item` at `path`, or each slot of the array it is.
    pub(crate) fn mount(&mut self, ui: &mut Ui, item: &ApiItemOwned, path: &Path) {
        // each part draws with the settings of this one, so its slots are taken out while they are drawn
        if let Some(slots) = self.slots.take() {
            slots.mount(self, ui, item, path);
            self.slots = Some(slots);
        }
    }

    /// Names the slots of the device that are not reached.
    pub(crate) fn left_out(&self, ui: &mut Ui) {
        if let Some(slots) = &self.slots {
            slots.left_out(ui, self.base);
        }
    }
}

/// The slots of a device as its tree draws them.
pub(crate) trait SlotParts {
    /// Draws the slot `item` at `path`, or each slot of the array it is.
    fn mount(&mut self, draw: &mut Draw<'_>, ui: &mut Ui, item: &ApiItemOwned, path: &Path);

    /// Names the slots that are not reached, each with the reason, in one line that unfolds; its fold is kept under `base`.
    fn left_out(&self, ui: &mut Ui, base: Id);
}
