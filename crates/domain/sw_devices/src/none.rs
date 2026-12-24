//! A port that finds no device: what a session reaches where no hub and no direct source does, as in a web browser.
//! A [crate::SoundPort] over it still lists the sound cards, or says why it lists none.

use crate::port::{Follower, HubPort, Listing, PortError};
use std::sync::Arc;
use wire_weaver::call::BoxFuture;
use wire_weaver::slot::MountBackend;

/// The port of a session that searches for no device: its listing is empty, every source off.
#[derive(Debug, Default)]
pub struct NoDevices;

impl HubPort for NoDevices {
    fn devices(&self) -> BoxFuture<'_, Result<Listing, PortError>> {
        Box::pin(async { Ok(Listing::default()) })
    }

    fn follow(&self, follower: Follower) {
        follower(Some(&Listing::default()));
    }

    fn open<'a>(&'a self, _key: &'a str) -> BoxFuture<'a, Result<Arc<dyn MountBackend>, PortError>> {
        Box::pin(async { Err(PortError::UnknownDevice) })
    }

    fn close<'a>(&'a self, _key: &'a str) -> BoxFuture<'a, Result<(), PortError>> {
        Box::pin(async { Ok(()) })
    }

    fn identify<'a>(&'a self, _key: &'a str) -> BoxFuture<'a, Result<(), PortError>> {
        Box::pin(async { Err(PortError::UnknownDevice) })
    }

    fn move_to<'a>(&'a self, _key: &'a str, _to: crate::port::Route) -> BoxFuture<'a, Result<(), PortError>> {
        Box::pin(async { Err(PortError::NotOpen) })
    }

    fn discover(&self) -> BoxFuture<'_, Result<(), PortError>> {
        Box::pin(async { Err(PortError::NoLan) })
    }
}
