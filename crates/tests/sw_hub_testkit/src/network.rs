//! The test hub's device on its own, over a real WebSocket, as a device on the network serves a browser page.

use crate::device::{self, Server};
use std::net::{Ipv4Addr, SocketAddr, TcpListener};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use sw_hub_testkit_api::{HUB_TEST_DEVICE_FULL_GID, HUB_TEST_DEVICE_WIRE_VERSION};
use tests_common::{TestDevice, TestProcessEventsAsync};
use wire_weaver::prelude::*;
use wire_weaver::{BlockingEventOut, CallContext, EventOut, SendError};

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
        Self::on(TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).expect("a free port"))
    }

    /// Starts the device on `listener`.
    pub(crate) fn on(listener: TcpListener) -> Self {
        let at = listener.local_addr().expect("a bound listener");
        let blinked = Arc::new(AtomicUsize::new(0));
        let device = tests_common::start_device_async_ws_tcp(
            listener,
            OverNetwork(Server { blinked: blinked.clone() }),
            HUB_TEST_DEVICE_FULL_GID,
            HUB_TEST_DEVICE_WIRE_VERSION,
            tests_common::api!(device::api_impl),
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

/// The blocking server where an async one is asked for: its events are kept, then sent.
struct OverNetwork(Server);

impl TestProcessEventsAsync for OverNetwork {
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
        let answer = self.0.process_request_from(origin, bytes, scratch, &mut kept, medium)?;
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
