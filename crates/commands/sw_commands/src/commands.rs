//! The handle on the process that implements the command API, and the model of that API.

use crate::process::Process;
use std::sync::{Arc, OnceLock};
use ww_self::ApiBundleOwned;

/// The implementation of the command API: the actors, the devices mounted under their roles, the sessions.
#[derive(Clone)]
pub struct Commands {
    pub(crate) process: Arc<Process>,
    /// The connection this handle calls on and shows the session of: the main window's, else a window's
    /// ([Commands::on]).
    pub(crate) caller: sw_actors::Connection,
    /// The project its reads take, for a handle of one ([Self::of_project]); else the one its window shows.
    pub(crate) project: Option<sw_actors::ProjectKey>,
}

/// The model of `ScopewrightApi`, decoded once: the gate reads app commands' arguments with it, a face its schema.
pub fn api() -> Arc<ApiBundleOwned> {
    static API: OnceLock<Arc<ApiBundleOwned>> = OnceLock::new();
    API.get_or_init(|| {
        let mut bundle =
            <ApiBundleOwned as ww_api::prelude::DeserializeShrinkWrapOwned>::from_ww_bytes_owned(&sw_api::SCOPEWRIGHT_API_BUNDLE)
                .expect("the bundle built into sw_api decodes");
        ww_self::generics::prepare(&mut bundle).expect("the generics of sw_api's own bundle instantiate");
        Arc::new(bundle)
    })
    .clone()
}
