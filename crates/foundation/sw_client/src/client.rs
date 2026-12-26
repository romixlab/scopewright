//! [Client]: the command API of a running app over the connection of [connect](crate::connect).

use crate::Window;
use core::ops::Deref;
use std::sync::Arc;
use sw_api::{Caller, ScopewrightDyn};
use wire_weaver_client::{ClientConfig, Commander, ConnectionState, Error, WwClient};

/// The command API of a running app, as the app's own panels call it: a call is `app.session().info(&app.cx())`.
///
/// Once the window closes, every call and stream ends with an error of the kind `Unavailable`, and [Self::disconnected] returns.
/// It does not connect again by itself: [connect](crate::connect) does, maybe to another window.
///
/// A stream on this connection pauses while a call of it waits for the person: a program that follows a track and also changes
/// things opens a second connection. A stream opened twice on one connection goes to the later opening, and the earlier one ends: ask for
/// several tracks in one `live`, or connect twice.
#[derive(Clone)]
pub struct Client {
    caller: Caller,
    cmd: Commander,
    window: Window,
    app_version: Arc<str>,
}

impl Client {
    pub(crate) fn new(wire: Wire, window: Window, app_version: &str) -> Self {
        let cmd = wire.cmd.clone();
        let root: Arc<dyn ScopewrightDyn> = Arc::new(wire);
        Self {
            caller: Caller::local(root),
            cmd,
            window,
            app_version: app_version.into(),
        }
    }

    /// The command API with the context of its calls, as the panels of the app hold it.
    pub fn caller(&self) -> &Caller {
        &self.caller
    }

    /// The window at the other end.
    pub fn window(&self) -> Window {
        self.window
    }

    /// The version of the app.
    pub fn app_version(&self) -> &str {
        &self.app_version
    }

    /// Whether the window still answers.
    pub fn is_connected(&self) -> bool {
        self.cmd.connection_state().is_some_and(|state| !is_over(&state.borrow()))
    }

    /// Returns once the connection is over: the window closed, the app ended this program's tile, or [Self::close] was called.
    pub async fn disconnected(&self) {
        let Some(mut state) = self.cmd.connection_state() else { return };
        // An error means that nobody tells of the connection any more: it is over too.
        let _over = state.wait_for(is_over).await;
    }

    /// Closes the connection; the actor leaves the app, and what it asked the person is withdrawn. Dropping every clone does the same.
    ///
    /// # Errors
    ///
    /// When it was over already.
    pub async fn close(self) -> Result<(), Error> {
        self.cmd.disconnect().asynch().await
    }
}

/// Whether a connection in `state` stays without a window: it does not try again.
fn is_over(state: &ConnectionState) -> bool {
    matches!(state, ConnectionState::Disconnected)
}

impl Deref for Client {
    type Target = Caller;

    fn deref(&self) -> &Caller {
        &self.caller
    }
}

impl core::fmt::Debug for Client {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Client")
            .field("window", &self.window)
            .field("app_version", &self.app_version)
            .finish_non_exhaustive()
    }
}

/// The generated client: `sw_api::Scopewright` over a connection.
pub(crate) struct Wire {
    pub(crate) cmd: Commander,
}

impl WwClient for Wire {
    fn default_config() -> ClientConfig {
        ClientConfig::default()
    }

    fn try_from_cmd(cmd: Commander) -> Result<Self, Error> {
        Ok(Self { cmd })
    }
}

mod api_client {
    // the generated code names it; so its use is seen
    use ww_keyed as _;

    wire_weaver::ww_codegen!(
        sw_api :: ScopewrightApi for super::Wire,
        client = "std_client",
        impl_local_trait = "sw_api::Scopewright",
    );
}
