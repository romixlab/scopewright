//! [Caller]: the command API as one caller reaches it, with the connection its calls come on.

use crate::ScopewrightDyn;
use std::ops::Deref;
use std::sync::Arc;
use wire_weaver::{CallContext, ConnectionId};

/// The command API as one caller reaches it: the root, and the connection every call of this caller comes on.
///
/// In the app each window is a caller of its own, so its panels act on the session its connection is bound to. A
/// transport stamps the connection of a remote caller; a caller in the process names it here.
#[derive(Clone)]
pub struct Caller {
    root: Arc<dyn ScopewrightDyn + Send + Sync>,
    connection: ConnectionId,
}

impl Caller {
    /// `root` called on `connection`.
    pub fn new(root: Arc<dyn ScopewrightDyn + Send + Sync>, connection: ConnectionId) -> Self {
        Self { root, connection }
    }

    /// `root` called on [ConnectionId::LOCAL], the process's own connection.
    pub fn local(root: Arc<dyn ScopewrightDyn + Send + Sync>) -> Self {
        Self::new(root, ConnectionId::LOCAL)
    }

    /// The context of a call of this caller: a call in the process, on its connection.
    pub fn cx(&self) -> CallContext {
        let mut cx = CallContext::local();
        cx.connection = self.connection;
        cx
    }

    /// The connection this caller's calls come on.
    pub fn connection(&self) -> ConnectionId {
        self.connection
    }
}

impl Deref for Caller {
    type Target = dyn ScopewrightDyn + Send + Sync;

    fn deref(&self) -> &Self::Target {
        &*self.root
    }
}

impl core::fmt::Debug for Caller {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Caller").field("connection", &self.connection.0).finish_non_exhaustive()
    }
}
