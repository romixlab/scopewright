//! When the view of an API reads what it shows anew: a device's as the session's devices and roles change, a slot's
//! never, since the slot itself tells what it holds.

use egui::Context;
use std::time::Duration;
use sw_api::sw_session_api::ChangeKind;
use sw_panels::{Api, Changes};
use ve_basics::calls::Trigger;

/// The trigger of a panel's reads.
pub(crate) enum Due {
    /// A change of the session's devices or roles.
    Changed(Box<Changes>),
    /// Nothing: the slot is followed. It opens no change feed, of which a session has few.
    Never,
}

impl Due {
    /// As the devices or roles of the session of `api` change.
    pub(crate) fn changed(api: Api) -> Self {
        let shows = |kind: &ChangeKind| matches!(kind, ChangeKind::Devices | ChangeKind::Roles);
        Self::Changed(Box::new(sw_panels::change_feed(api, shows)))
    }
}

impl Trigger for Due {
    fn start(&mut self, ctx: &Context) -> bool {
        match self {
            Self::Changed(changes) => changes.start(ctx),
            Self::Never => false,
        }
    }

    fn done(&mut self, ctx: &Context) {
        if let Self::Changed(changes) = self {
            changes.done(ctx);
        }
    }

    fn answered(&mut self, ctx: &Context) {
        if let Self::Changed(changes) = self {
            changes.answered(ctx);
        }
    }

    fn read_within(&mut self, ctx: &Context, after: Duration) {
        if let Self::Changed(changes) = self {
            changes.read_within(ctx, after);
        }
    }
}
