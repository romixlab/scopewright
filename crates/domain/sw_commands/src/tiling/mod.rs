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
use crate::reaching;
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
        session: process.session(cx).id,
        only: reaching::only(process, cx),
    })
}

impl Process {
    /// The tiles, for a call that waits for a change of them.
    pub(crate) fn told(&self) -> Told<'_> {
        Told { tiling: &self.tiling, clock: &*self.clock }
    }
}

/// Whether the call at `path` with the argument bytes `args` asks the person whatever the policy allows
/// ([sw_tiling::asks]); one of a caller nobody knows does.
pub(crate) fn asks(process: &Process, cx: &CallContext, call: (&str, &[u8])) -> bool {
    who(process, cx).map_or(true, |who| sw_tiling::asks(&locked(&process.tiling), &who, call))
}

/// Whether a person approved this very call at `path`, one that [is_checked], for the project its caller is on.
pub(crate) fn approved(process: &Process, cx: &CallContext, path: &str) -> bool {
    let leave = locked(&process.bindings).take(&BindingKey::of(cx, Access::Call, path), None, &[]);
    match leave {
        Leave::Given(binding) | Leave::Other(binding) => {
            matches!(binding.via, Authority::Approval(_)) && !binding.left(process.session(cx).id)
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
        locked(&self.process.tiling).tell(teller, told);
    }

    /// Takes the widgets a command closed, whose tiles are to close.
    pub fn take_closed(&self) -> Vec<WidgetRefOwned> {
        locked(&self.process.tiling).take_closed()
    }
}
