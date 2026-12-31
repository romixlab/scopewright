//! A request refused since the device has another API than the one shown: the view reads the API anew, and never sends
//! that request again by itself (DEV-5).

use super::TreePanel;
use crate::request::Refusal;
use egui::Context;
use std::time::Duration;
use wire_weaver::ww_api::mount::ApiTag;

/// What the view says of it, until the person asks for something again.
const CHANGED: &str = "The device or its firmware changed since this was read, so the last request was not done. It is read anew.";

/// Where the view stands with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Renewal {
    /// Nothing says that the device has another API.
    None,
    /// A request found another API: it is to be read.
    Due,
    /// It is read, or being read, and the person did not ask for something since.
    Told,
}

impl Renewal {
    pub(super) fn is_due(self) -> bool {
        self == Self::Due
    }

    /// The API is being read anew.
    pub(super) fn reads(&mut self) {
        *self = Self::Told;
    }

    /// The person asks for something of the API shown now.
    pub(super) fn goes_on(&mut self) {
        if *self == Self::Told {
            *self = Self::None;
        }
    }

    /// What the view says.
    pub(super) fn told(self) -> Option<&'static str> {
        (self != Self::None).then_some(CHANGED)
    }
}

/// Whether the API `now` is another one than the one `served` before: by its name, or by its tag where both have one.
pub(super) fn is_other(served: &(String, Option<ApiTag>), now: &(String, Option<ApiTag>)) -> bool {
    served.0 != now.0 || served.1.zip(now.1).is_some_and(|(served, now)| served != now)
}

impl TreePanel {
    /// The words of `refusal`; one that says the device changed has its API read anew.
    pub(super) fn why(&mut self, refusal: Refusal) -> String {
        if refusal.is_changed {
            self.renewal = Renewal::Due;
        }
        refusal.why
    }

    /// Reads the device's API anew when a request found another one: until it came nothing is shown, so nothing can be
    /// asked of the old one. The part of a slot is read by the slot, which follows what is loaded.
    pub(super) fn renew(&mut self, ctx: &Context) {
        if self.lives.take_changed() {
            self.renewal = Renewal::Due;
        }
        if !self.renewal.is_due() || self.in_slot.is_some() {
            return;
        }
        self.renewal.reads();
        self.cancel_asked(None);
        self.lives.clear(&mut self.places);
        self.walking = false;
        self.reached = None;
        self.feed.read_within(ctx, Duration::ZERO);
    }
}
