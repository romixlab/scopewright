//! `layouts.tiles`: where the tiles of the app's windows are, and to arrange them (PLAT-9, AI-28).
//!
//! Each window tells its tiles as they change ([Commands::tell_tiles]), and the app sets a desk, a project's page, as
//! it is ordered to ([Tiler]). What an arrangement does, whom it takes a tile from and what undoes it is decided by
//! [sw_tiling]; here are the calls and what the person approved.

mod level;

pub(crate) use level::TilesLevel;
pub(crate) use sw_tiling::{CLOSING, OPENING, is_checked};

use crate::Commands;
use crate::gate::{BindingKey, Leave};
use crate::pictures;
use crate::process::Process;
use crate::tour;
use std::sync::Arc;
use sw_api_types::{Authority, WidgetRefOwned};
use sw_session_host::calls::connection;
use sw_session_host::lock::locked;
use sw_tiling::{Teller, Tiler, TilesTold, Told, Who};
use wire_weaver::CallContext;
use wire_weaver::authorize::Access;
use wire_weaver::call::Error;

/// The caller of `cx`.
pub(crate) fn who(process: &Process, cx: &CallContext) -> Result<Who, Error> {
    let me = process.actors.me(connection(cx)).map_err(|error| Error::denied(error.to_string()))?;
    Ok(Who {
        viewer: pictures::viewer(process, cx)?,
        actor: me.id,
        session: process.session(cx)?.id,
    })
}

impl Process {
    /// The tiles, for a call that waits for a change of them.
    pub(crate) fn told(&self) -> Told<'_> {
        Told { tiling: &self.tiling, clock: &*self.clock }
    }

    /// Notes the tiles of the window `teller`, and the person's hand on them.
    pub(crate) fn tell_tiles(&self, teller: Teller, told: Option<TilesTold>) {
        let now = self.clock.now();
        let by_hand = locked(&self.tiling).tell(teller, told, now);
        for session in by_hand {
            tour::hand_on(self, session);
        }
    }
}

/// Whether the call at `path` with the argument bytes `args` asks the person whatever the policy allows
/// ([sw_tiling::asks]); one of a caller nobody knows does. A script that play started never asks to close a tile: the
/// close is refused as it runs, for want of an approval.
pub(crate) fn asks(process: &Process, cx: &CallContext, call: (&str, &[u8])) -> bool {
    let Ok(who) = who(process, cx) else { return true };
    if call.0 == CLOSING && process.session(cx).is_ok_and(|session| session.view().is_led(who.actor)) {
        return false;
    }
    sw_tiling::asks(&locked(&process.tiling), &who, call)
}

/// Whether a person approved this very call at `path`, one that [is_checked], for the project its caller is on.
pub(crate) fn approved(process: &Process, cx: &CallContext, path: &str) -> bool {
    let leave = locked(&process.bindings).take(&BindingKey::of(cx, Access::Call, path), None, &[]);
    match leave {
        Leave::Given(binding) | Leave::Other(binding) => {
            matches!(binding.via, Authority::Approval(_)) && process.session(cx).is_ok_and(|session| !binding.left(session.key()))
        }
        Leave::Unasked => false,
    }
}

impl Commands {
    /// Lets the `layouts.tiles` commands arrange the app's tiles through `tiler`.
    pub fn use_tiler(&self, tiler: Arc<dyn Tiler>) {
        locked(&self.process.tiling).tiler = Some(tiler);
    }

    /// Notes the tiles of the window `teller` as they are now; `None` once it closed.
    pub fn tell_tiles(&self, teller: Teller, told: Option<TilesTold>) {
        self.process.tell_tiles(teller, told);
    }

    /// Takes the widgets a command closed, whose tiles are to close.
    pub fn take_closed(&self) -> Vec<WidgetRefOwned> {
        locked(&self.process.tiling).take_closed()
    }
}
