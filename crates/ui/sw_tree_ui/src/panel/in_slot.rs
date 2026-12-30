//! The part of the view on one slot of the device (DEV-40): which API is loaded in it, and what ends as that goes.

use super::TreePanel;
use crate::due::Due;
use crate::question::Guard;
use sw_panels::Api;
use sw_tree::Reached;
use sw_tree::device::TaggedApi;
use sw_tree::slots::Loaded;

/// Why a control of a module that left its slot does nothing.
const GONE: &str = "The module it belongs to is no longer in its slot of the device.";

/// What the panel of a slot of a device knows of it (DEV-40).
pub(super) struct InSlot {
    /// The slot's name below the device: "hub", "ext.cast".
    pub(super) name: String,
    /// The API loaded in it now or last: what the places belong to.
    pub(super) loaded: Option<Loaded>,
    /// Why what was under way with the last API ended, until the person asks for something again.
    pub(super) ended: Option<String>,
}

impl TreePanel {
    /// The part of the view on the slot `name` of the device, whose entry of the session's devices is `entry`; it asks as
    /// `guard`, the device's, says.
    pub(crate) fn of_slot(api: Api, (entry, name): (String, String), guard: &Guard) -> Self {
        let mut panel = Self::with(api, entry, Due::Never);
        panel.in_slot = Some(InSlot { name, loaded: None, ended: None });
        panel.guard.cannot_ask = guard.cannot_ask.clone();
        panel
    }

    /// The API its places belong to, in a slot: the one loaded now or last.
    pub(crate) fn loaded(&self) -> Option<&Loaded> {
        self.in_slot.as_ref()?.loaded.as_ref()
    }

    /// Why what was under way in the slot ended, until the person asks for something again; else what failed last.
    pub(crate) fn ended(&self) -> Option<&str> {
        self.in_slot.as_ref()?.ended.as_deref().or(self.renewal.told()).or(self.failed.as_deref())
    }

    /// The slot holds `loaded` with `model` now. The one it held before, back again, has its places as they were; for
    /// another one the view forgets them, so nothing of the old one is ever sent to it.
    pub(crate) fn load(&mut self, loaded: Loaded, model: Option<TaggedApi>) {
        let before = self.loaded().cloned();
        if let Some(before) = before.filter(|before| *before != loaded) {
            if !self.places.is_gone() {
                self.end(&format!("{before} was replaced by {loaded} in its slot"));
            }
            self.forget();
        }
        self.places.come_back();
        self.reached = Some(Ok(Reached::Up { api: loaded.to_string(), model }));
        if let Some(slot) = &mut self.in_slot {
            slot.loaded = Some(loaded);
        }
    }

    /// The slot holds nothing now, or cannot be followed: what is under way ends, and the tree stays with its controls off.
    pub(crate) fn unload(&mut self) {
        let Some(loaded) = self.loaded().filter(|_| !self.places.is_gone()) else {
            return;
        };
        let why = format!("{loaded} is no longer in its slot of the device");
        self.end(&why);
        self.places.leave(GONE);
    }

    /// Whether its slot is to be asked anew what is loaded, told once: a request found another API there.
    pub(crate) fn takes_renewal(&mut self) -> bool {
        let is_due = self.renewal.is_due();
        if is_due {
            self.reached = None;
            self.renewal.reads();
        }
        is_due
    }

    /// Ends what is under way in the slot for `why`: the streams, the open questions, and what waits. A call on its way
    /// still tells by itself how it ended, while its place is there.
    fn end(&mut self, why: &str) {
        let is_under_way = self.lives.len() > 0 || self.places.is_waiting();
        self.cancel_asked(Some(why));
        self.lives.fail(&mut self.places, why);
        if let Some(slot) = self.in_slot.as_mut().filter(|_| is_under_way) {
            slot.ended = Some(format!("What was under way here ended: {why}"));
        }
    }
}
