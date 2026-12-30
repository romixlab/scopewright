//! `layouts.tiles`: where the tiles of the app's windows are, and to arrange them (PLAT-9, AI-28).
//!
//! Each window tells its tiles as they change ([tell]), and the app sets a desk, a project's page, as
//! it is ordered to ([sw_tiling::Tiler]). What an arrangement does, whom it takes a tile from and what undoes it is decided by
//! [sw_tiling]; here are the calls and what the person approved.

mod level;

pub use level::TilesLevel;
pub(crate) use sw_tiling::{CLOSING, OPENING};

use crate::{LayoutHost, LayoutSession as _, tour};
use sw_api_types::Authority;
use sw_calls::{BindingKey, Leave};
use sw_recording::RecordedSession as _;
use sw_session_host::calls::connection;
use sw_session_host::lock::locked;
use sw_tiling::{Teller, TilesTold, Told, Who};
use wire_weaver::CallContext;
use wire_weaver::authorize::Access;
use wire_weaver::call::Error;

/// The caller of `cx`.
pub(crate) fn who<H: LayoutHost>(process: &H, cx: &CallContext) -> Result<Who, Error> {
    let me = process.actors().me(connection(cx)).map_err(|error| Error::denied(error.to_string()))?;
    Ok(Who {
        viewer: process.viewer(cx)?,
        actor: me.id,
        session: process.session_of(cx)?.id(),
    })
}

/// The tiles of `process`, for a call that waits for a change of them.
pub(crate) fn told<H: LayoutHost>(process: &H) -> Told<'_> {
    Told { tiling: process.tiling(), clock: &**process.clock() }
}

/// Notes the tiles of the window `teller`, and the person's hand on them.
pub fn tell<H: LayoutHost>(process: &H, teller: Teller, told: Option<TilesTold>) {
    let now = process.clock().now();
    let by_hand = locked(process.tiling()).tell(teller, told, now);
    for session in by_hand {
        tour::hand_on(process, session);
    }
}

/// Whether the call at `path` with the argument bytes `args` asks the person whatever the policy allows
/// ([sw_tiling::asks]); one of a caller nobody knows does. A script that play started never asks to close a tile: the
/// close is refused as it runs, for want of an approval.
pub fn asks<H: LayoutHost>(process: &H, cx: &CallContext, call: (&str, &[u8])) -> bool {
    let Ok(who) = who(process, cx) else { return true };
    if call.0 == CLOSING && process.session_of(cx).is_ok_and(|session| session.view().is_led(who.actor)) {
        return false;
    }
    sw_tiling::asks(&locked(process.tiling()), &who, call)
}

/// Whether a person approved this very call at `path`, one that [is_checked], for the project its caller is on.
pub(crate) fn approved<H: LayoutHost>(process: &H, cx: &CallContext, path: &str) -> bool {
    let leave = process.leaves().take(&BindingKey::of(cx, Access::Call, path), None, &[]);
    match leave {
        Leave::Given(binding) | Leave::Other(binding) => {
            matches!(binding.via, Authority::Approval(_)) && process.session_of(cx).is_ok_and(|session| !binding.left(session.key()))
        }
        Leave::Unasked => false,
    }
}
