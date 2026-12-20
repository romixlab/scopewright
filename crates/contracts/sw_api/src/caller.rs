//! [Caller]: the command API as one caller reaches it, with the connection its calls come on.

use crate::ScopewrightDyn;
use std::ops::Deref;
use std::sync::Arc;
use wire_weaver::{CallContext, ConnectionId};

/// The command API as one caller reaches it: the root, and the context every call of this caller carries, with the
/// connection it comes on.
///
/// In the app each window is a caller of its own, so its panels act on the session its connection is bound to. A
/// transport stamps the connection of a remote caller; a caller in the process names it here.
#[derive(Clone)]
pub struct Caller {
    root: Arc<dyn ScopewrightDyn>,
    cx: CallContext,
}

impl Caller {
    /// `root` called on `connection`.
    pub fn new(root: Arc<dyn ScopewrightDyn>, connection: ConnectionId) -> Self {
        let mut cx = CallContext::local();
        cx.connection = connection;
        Self { root, cx }
    }

    /// `root` called with `cx`: what a promise client's `run` hands its calls.
    pub fn in_context(root: Arc<dyn ScopewrightDyn>, cx: CallContext) -> Self {
        Self { root, cx }
    }

    /// `root` called on [ConnectionId::LOCAL], the process's own connection.
    pub fn local(root: Arc<dyn ScopewrightDyn>) -> Self {
        Self::new(root, ConnectionId::LOCAL)
    }

    /// The context of a call of this caller: at first a call in the process, on its connection.
    pub fn cx(&self) -> CallContext {
        self.cx
    }

    /// The connection this caller's calls come on.
    pub fn connection(&self) -> ConnectionId {
        self.cx.connection
    }

    /// This caller's calls as promises run on `runtime`, for a panel (PLAT-53).
    pub fn promises(&self, runtime: wire_weaver::promise::im_promise::Runtime) -> crate::ScopewrightPromises {
        crate::ScopewrightPromises::new(self.root.clone(), runtime, self.cx())
    }
}

impl Deref for Caller {
    type Target = dyn ScopewrightDyn;

    fn deref(&self) -> &Self::Target {
        &*self.root
    }
}

impl core::fmt::Debug for Caller {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Caller").field("connection", &self.cx.connection.0).finish_non_exhaustive()
    }
}
