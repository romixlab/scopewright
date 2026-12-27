//! The test hub's device on its own, over a real WebSocket, as a device on the network serves a browser page.

use crate::device::{self, Server};
use std::net::{Ipv4Addr, SocketAddr, TcpListener};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock};
use sw_hub_testkit_api::{HUB_TEST_DEVICE_FULL_GID, HUB_TEST_DEVICE_WIRE_VERSION};
use tests_common::{DeviceApi, TestDevice, TestProcessEvents, TestProcessEventsAsync};
use wire_weaver::prelude::*;
use wire_weaver::ww_version::{ApiHash, ApiHashPair};
use wire_weaver::{BlockingEventOut, CallContext, EventOut, SendError};
use wire_weaver_client::ww_client_server::util::{ser_stream_data_bytes_event, ser_stream_sideband_event};
use wire_weaver_client::ww_client_server::{Request, RequestKind, StreamSideband};
use ww_self::ApiBundleOwned;

/// Bytes of the introspection sent in one event, as the generated server cuts it.
const PIECE: usize = 128;

/// The device's introspection with its drawer named but not defined, and the hash of it.
static WITH_A_HOLE: LazyLock<(Vec<u8>, [u8; ww_self::hash::SIGNATURE_LEN])> = LazyLock::new(|| {
    let mut model = ApiBundleOwned::from_ww_bytes_owned(&device::api_impl::WW_SELF_BYTES).expect("the device's own model reads");
    sw_fake_device::leave_out(&mut model, "drawer");
    let bytes = model.to_ww_bytes_owned().expect("the model writes");
    let hash = ww_self::hash::api_hash(&bytes);
    (bytes, hash)
});

/// A device on an address of this PC, with no hub before it.
pub struct NetworkDevice {
    at: SocketAddr,
    blinked: Arc<AtomicUsize>,
    /// Serves until dropped.
    _device: TestDevice,
}

impl NetworkDevice {
    /// Starts the device on a free port, in the running `LocalSet`.
    ///
    /// # Panics
    ///
    /// When no port could be had, or outside a `LocalSet`.
    #[must_use]
    pub fn start() -> Self {
        Self::on(free_port())
    }

    /// As [start](Self::start), but the device sends one part, its drawer, by the name alone: a trait of the crate
    /// [sw_fake_device::HOLE_CRATE], which no app has a definition of.
    ///
    /// # Panics
    ///
    /// When no port could be had, or outside a `LocalSet`.
    #[must_use]
    pub fn with_a_hole() -> Self {
        let (bytes, hash) = &*WITH_A_HOLE;
        let hash = ApiHashPair { no_docs: ApiHash::new(hash), with_docs: ApiHash::new(hash) };
        Self::serving(free_port(), Some(bytes), DeviceApi { hash, ww_self_bytes: bytes })
    }

    /// Starts the device on `listener`.
    pub(crate) fn on(listener: TcpListener) -> Self {
        Self::serving(listener, None, tests_common::api!(device::api_impl))
    }

    /// Starts the device on `listener`, telling `introspection` in place of its own where there is one.
    fn serving(listener: TcpListener, introspection: Option<&'static [u8]>, api: DeviceApi) -> Self {
        let at = listener.local_addr().expect("a bound listener");
        let blinked = Arc::new(AtomicUsize::new(0));
        let device = tests_common::start_device_async_ws_tcp(
            listener,
            OverNetwork::new(Server { blinked: blinked.clone() }, introspection),
            HUB_TEST_DEVICE_FULL_GID,
            HUB_TEST_DEVICE_WIRE_VERSION,
            api,
        );
        Self { at, blinked, _device: device }
    }

    /// Where it listens.
    #[must_use]
    pub fn address(&self) -> SocketAddr {
        self.at
    }

    /// The address a client connects to.
    #[must_use]
    pub fn url(&self) -> String {
        format!("ws://{}/ww", self.at)
    }

    /// How often it was asked to blink.
    #[must_use]
    pub fn blinked(&self) -> usize {
        self.blinked.load(Ordering::SeqCst)
    }
}

/// A free port of this PC.
pub(crate) fn free_port() -> TcpListener {
    TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("a free port")
}

/// The blocking server where an async one is asked for: its events are kept, then sent.
pub(crate) struct OverNetwork<S> {
    server: S,
    /// What it tells of its API in place of the server's own answer.
    introspection: Option<&'static [u8]>,
}

impl<S> OverNetwork<S> {
    pub(crate) fn new(server: S, introspection: Option<&'static [u8]>) -> Self {
        Self { server, introspection }
    }
}

impl<S: TestProcessEvents<Medium = ()>> TestProcessEventsAsync for OverNetwork<S> {
    type Medium = ();

    async fn process_request_from<'a>(
        &mut self,
        origin: &CallContext,
        bytes: &[u8],
        scratch: &'a mut [u8],
        out: &mut impl EventOut,
        medium: (),
    ) -> Result<&'a [u8], ShrinkWrapError> {
        let mut kept = Kept::default();
        let request = Request::from_ww_bytes(bytes)?;
        let answer = match self.introspection {
            Some(told) if matches!(request.kind, RequestKind::Introspect) => {
                kept.introspection(&request, told)?;
                &[]
            }
            _ => self.server.process_request_from(origin, bytes, scratch, &mut kept, medium)?,
        };
        for event in kept.0 {
            let sent = out.send_with(|buffer| {
                buffer
                    .get_mut(..event.len())
                    .ok_or(ShrinkWrapError::OutOfBoundsWriteRawSlice)?
                    .copy_from_slice(&event);
                Ok(event.len())
            });
            // A client that left takes no events.
            sent.await.ok();
        }
        Ok(answer)
    }
}

/// The events of one request, in order.
#[derive(Default)]
struct Kept(Vec<Vec<u8>>);

impl Kept {
    /// The answer to the introspection `request`: `told` in pieces, then the end.
    fn introspection(&mut self, request: &Request<'_>, told: &[u8]) -> Result<(), ShrinkWrapError> {
        let mut event = [0; crate::EVENT_MAX];
        for piece in told.chunks(PIECE) {
            self.0.push(ser_stream_data_bytes_event(&mut event, request.seq.0, &[], piece)?.to_vec());
        }
        self.0
            .push(ser_stream_sideband_event(&mut event, request.seq.0, &[], StreamSideband::Close)?.to_vec());
        Ok(())
    }
}

impl BlockingEventOut for Kept {
    fn send_with_blocking<F>(&mut self, mut ser: F) -> Result<(), SendError>
    where
        F: FnMut(&mut [u8]) -> Result<usize, ShrinkWrapError>,
    {
        let mut event = vec![0; crate::EVENT_MAX];
        let len = ser(&mut event).map_err(SendError::Serialize)?;
        event.truncate(len);
        self.0.push(event);
        Ok(())
    }
}
