//! The command API as wire_weaver serves it to one program (SCR-3): the generated server forwards to the same gated commands the
//! panels call, and [Program] writes into every call who makes it.

use crate::api_devices::Requests;
use core::future::Future;
use std::sync::Arc;
use sw_api::{SCOPEWRIGHT_API_FULL_GID, SCOPEWRIGHT_API_WIRE_VERSION};
use sw_commands::{CallProject, Commands, Joined, Served};
use wire_weaver::shrink_wrap::Error as ShrinkWrapError;
use wire_weaver::ww_version::FullVersion;
use wire_weaver::{
    CallContext, CriticalSectionRawMutex, EventQueue, EventWriter, MessageSink, WireWeaverAsyncApiBackend, WireWeaverSharedApiBackend,
};
use wire_weaver_client::ww_client_server;
use wire_weaver_server::{Backend, Connection, Pumps, Serves};
use ww_device::{Instant, LinkConfig};

/// Bytes for one update of a device's presence.
const UPDATE_LEN_MAX: usize = 4096;

/// The program at the other end, as the app knows it.
pub(crate) struct Caller {
    commands: Commands,
    joined: Joined,
    /// The project it named as it connected; else each call goes to its actor's default.
    project: Option<CallProject>,
}

impl Caller {
    pub(crate) fn new(commands: Commands, joined: Joined, project: Option<CallProject>) -> Self {
        Self { commands, joined, project }
    }

    /// The context of its call that came as `from`: its actor's connection, a fresh trace, its project. Only the peer, which the
    /// system names, and the deadline are taken over, so nothing in a message says who calls or for which project.
    pub(crate) fn context(&self, from: &CallContext) -> CallContext {
        let mut cx = self.joined.context();
        cx.peer = from.peer;
        cx.deadline = from.deadline;
        let default = || self.commands.call_project(self.joined.connection_id(), None).ok().flatten();
        // Without any project the gate says so, with the open ones by name.
        self.project.clone().or_else(default).map_or(cx, |project| project.fixed(&cx))
    }

    /// Leaves the actors; what it asked the person is withdrawn.
    pub(crate) fn leave(&self) {
        self.joined.leave();
    }
}

/// The backend of one connection: [ApiServer] with [Caller] written into each request.
pub(crate) struct Program {
    server: ApiServer,
    caller: Arc<Caller>,
}

impl Program {
    pub(crate) fn new(served: Arc<Served>, caller: Arc<Caller>, connection: &Connection) -> Self {
        let server = ApiServer {
            requests: Requests::new(served.clone()),
            served,
            caller: caller.clone(),
            pumps: connection.pumps.clone(),
            observe: api_impl::ObserveState::new(ww_stream::observe::ObserveLimits::DEFAULT),
            update: vec![0; UPDATE_LEN_MAX],
        };
        Self { server, caller }
    }
}

impl WireWeaverAsyncApiBackend for Program {
    type Medium = ();
    type Lock = CriticalSectionRawMutex;

    async fn process_bytes<'a>(
        &mut self,
        origin: &CallContext,
        out: &mut EventQueue<'_, Self::Lock>,
        medium: (),
        data: &[u8],
        scratch: &'a mut [u8],
    ) -> Result<&'a [u8], ShrinkWrapError> {
        let origin = self.caller.context(origin);
        self.server.process_bytes(&origin, out, medium, data, scratch).await
    }

    fn version(&self) -> FullVersion<'_> {
        SCOPEWRIGHT_API_FULL_GID
    }
}

impl WireWeaverSharedApiBackend for Program {
    async fn process_exclusive_bytes<'a>(
        &mut self,
        origin: &CallContext,
        out: &mut EventWriter<'_, impl MessageSink>,
        medium: (),
        data: &[u8],
        scratch: &'a mut [u8],
    ) -> Result<&'a [u8], ShrinkWrapError> {
        let origin = self.caller.context(origin);
        self.server.process_exclusive_bytes(&origin, out, medium, data, scratch).await
    }

    fn is_shared(data: &[u8]) -> bool {
        <ApiServer as WireWeaverSharedApiBackend>::is_shared(data)
    }

    fn reply_room(data: &[u8], limit: usize) -> usize {
        <ApiServer as WireWeaverSharedApiBackend>::reply_room(data, limit)
    }

    async fn process_shared_bytes<'a>(
        &self,
        origin: &CallContext,
        out: &mut EventWriter<'_, impl MessageSink>,
        medium: (),
        data: &[u8],
        scratch: &'a mut [u8],
    ) -> Result<&'a [u8], ShrinkWrapError> {
        let origin = self.caller.context(origin);
        // the generated type has a method of this name of its own
        WireWeaverSharedApiBackend::process_shared_bytes(&self.server, &origin, out, medium, data, scratch).await
    }
}

impl Backend for Program {
    fn wait(&mut self) -> impl Future<Output = ()> {
        let pumps = self.server.pumps.changed();
        let requests = self.server.requests.wait();
        async move {
            tokio::select! {
                () = pumps => {}
                () = requests => {}
            }
        }
    }

    fn next_wake(&mut self, now: Instant) -> Option<Instant> {
        self.server.observe_next_wake(now.as_micros()).map(Instant::from_micros)
    }

    async fn poll(&mut self, out: &mut EventWriter<'_, impl MessageSink>, medium: (), now: Instant) {
        self.server.note_presence();
        let mut update = core::mem::take(&mut self.server.update);
        // A program that is gone takes no updates; its connection ends by itself.
        let _gone = self.server.poll_properties(out, medium, now.as_micros(), &mut update).await;
        self.server.update = update;
        self.server.requests.answer(out).await;
    }

    fn cancel(&mut self, seq: u32) {
        self.server.requests.cancel(seq);
    }
}

/// The generated server's state for one connection. Its handlers of the areas forward to `served`; those of the devices are in
/// [crate::api_devices].
pub(crate) struct ApiServer {
    pub(crate) served: Arc<Served>,
    pub(crate) caller: Arc<Caller>,
    pub(crate) pumps: Pumps,
    pub(crate) requests: Requests,
    observe: api_impl::ObserveState,
    update: Vec<u8>,
}

impl ApiServer {
    fn observe_state(&mut self) -> &mut api_impl::ObserveState {
        &mut self.observe
    }
}

impl Serves for ApiServer {
    type Service = Served;
    type Pumps = Pumps;

    fn service(&self) -> &Served {
        &self.served
    }

    fn pumps(&self) -> &Pumps {
        &self.pumps
    }
}

/// What a program checks as it connects.
pub(crate) fn link_config() -> LinkConfig<'static> {
    LinkConfig::new(
        SCOPEWRIGHT_API_FULL_GID,
        SCOPEWRIGHT_API_WIRE_VERSION,
        api_impl::api_hash(),
        api_impl::image_facts(),
        ww_client_server::COMPACT_VERSION,
    )
}

pub(crate) mod api_impl {
    // The generated code names this crate.
    use wire_weaver_client::ww_client_server;

    wire_weaver::ww_codegen!(
        sw_api :: ScopewrightApi for super::ApiServer,
        server = true,
        serve_trait = "sw_api::Scopewright",
        introspect = "no_docs",
        global_paths = "compact",
    );
}
