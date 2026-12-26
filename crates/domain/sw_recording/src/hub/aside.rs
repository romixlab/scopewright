//! A device that leaves the session while another part of the app talks to it alone, as while its firmware is written
//! (DEV-4): nothing opens it until that is over.

use super::{Bench, Reply, connect_found, port_error};
use crate::host::RecordHost;
use std::sync::Arc;
use sw_devices::{Found, HubPort};
use sw_devices_api::HubError;
use sw_session_api::ChangeKind;
use sw_session_host::lock::locked;
use wire_weaver::call::{CallError, Error};

/// Keeps the device of a key out of the session until it is dropped.
pub struct Aside<H: RecordHost> {
    process: Arc<H>,
    key: String,
}

impl<H: RecordHost> Aside<H> {
    /// Takes the device of `key` out of the session: its role stays and has no device.
    ///
    /// # Errors
    ///
    /// The port could not close it: something of this app may still talk to it.
    pub async fn take(process: &Arc<H>, port: &dyn HubPort, key: &str) -> Reply<Self> {
        locked(process.bench()).aside.insert(key.to_owned());
        let aside = Self { process: process.clone(), key: key.to_owned() };
        close(&**process, port, key).await?;
        Ok(aside)
    }

    /// Gives the device back to the session, which connects it under its role.
    ///
    /// # Errors
    ///
    /// The device did not open: it may still start. It is no longer kept out.
    pub async fn give_back(self, port: &dyn HubPort) -> Reply<()> {
        let (process, key) = (self.process.clone(), self.key.clone());
        drop(self);
        connect_found(&process, port, &key).await
    }
}

impl<H: RecordHost> Drop for Aside<H> {
    fn drop(&mut self) {
        locked(self.process.bench()).aside.remove(&self.key);
    }
}

impl<H: RecordHost> core::fmt::Debug for Aside<H> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Aside").field("key", &self.key).finish_non_exhaustive()
    }
}

/// Refuses to open the device of `key` while an [Aside] keeps it out.
pub(super) fn check<H: RecordHost>(process: &H, key: &str) -> Reply<()> {
    if locked(process.bench()).aside.contains(key) {
        return Err(Error::unavailable("its firmware is being written: it comes back by itself").into());
    }
    Ok(())
}

/// Takes the device of `key` off its role's slot and closes it.
pub(super) async fn close<H: RecordHost>(process: &H, port: &dyn HubPort, key: &str) -> Reply<()> {
    if process.devices().close(key) {
        process.note(ChangeKind::Devices);
    }
    port.close(key).await.map_err(port_error)
}

/// The device bound to `role` as it was last found, also one that is gone or not connected.
pub fn bound<H: RecordHost>(process: &H, role: &str) -> Option<Found> {
    let bench: &Bench = &locked(process.bench());
    let key = &bench.roles.device(role).ok()?.key;
    bench.found.iter().find(|found| &found.key == key).cloned()
}

/// Whether a device that did not open for `error` cannot open later either: its firmware speaks another version.
pub fn is_final(error: &CallError<HubError>) -> bool {
    matches!(error, CallError::Api(HubError::Mismatch { .. }))
}
