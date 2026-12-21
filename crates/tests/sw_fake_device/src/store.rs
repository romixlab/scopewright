//! The fake's settings store: one item per effect of WireWeaver API-58 that no other part of the fake has, so the
//! generic view's badges and questions meet every kind. Each call is counted, so a test sees whether it ran. The
//! codegen refuses an item without an effect: a test makes one by clearing it in the model, as older firmware serves.

use crate::{held, hold};
use std::sync::Mutex;
use wire_weaver::CallContext;
use wire_weaver::call::Error;
use ww_api::prelude::*;

/// A settings store, each item with one effect.
#[ww_trait(local = "Store")]
pub trait StoreApi {
    /// Writes the settings to flash.
    #[effect(persist)]
    fn save();
    /// Erases the saved settings.
    #[effect(destructive)]
    fn erase();
    /// Locks the flash against reading out, for good.
    #[effect(permanent)]
    fn lock();
    /// Reboots the device.
    #[effect(reset)]
    fn reboot();
    /// Sends the settings to the bus.
    #[effect(outbound)]
    fn announce();
    /// Starts a calibration that runs on after the call.
    #[effect(job)]
    fn calibrate();
}

/// What was done to the store: how many times each item ran.
#[derive(Debug, Default)]
pub struct FakeStore {
    calls: Mutex<StoreCalls>,
}

/// How many times each item of [StoreApi] ran.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StoreCalls {
    /// `save`.
    pub save: u32,
    /// `erase`.
    pub erase: u32,
    /// `lock`.
    pub lock: u32,
    /// `reboot`.
    pub reboot: u32,
    /// `announce`.
    pub announce: u32,
    /// `calibrate`.
    pub calibrate: u32,
}

impl FakeStore {
    /// How many times each item ran.
    pub fn calls(&self) -> StoreCalls {
        held(&self.calls)
    }

    fn count(&self, which: fn(&mut StoreCalls) -> &mut u32) -> Result<(), Error> {
        let mut calls = self.calls();
        let at = which(&mut calls);
        *at = at.saturating_add(1);
        hold(&self.calls, calls);
        Ok(())
    }
}

impl crate::local::Store for &FakeStore {
    async fn save(&self, _cx: &CallContext) -> Result<(), Error> {
        self.count(|c| &mut c.save)
    }

    async fn erase(&self, _cx: &CallContext) -> Result<(), Error> {
        self.count(|c| &mut c.erase)
    }

    async fn lock(&self, _cx: &CallContext) -> Result<(), Error> {
        self.count(|c| &mut c.lock)
    }

    async fn reboot(&self, _cx: &CallContext) -> Result<(), Error> {
        self.count(|c| &mut c.reboot)
    }

    async fn announce(&self, _cx: &CallContext) -> Result<(), Error> {
        self.count(|c| &mut c.announce)
    }

    async fn calibrate(&self, _cx: &CallContext) -> Result<(), Error> {
        self.count(|c| &mut c.calibrate)
    }
}
