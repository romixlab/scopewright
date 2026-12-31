//! How the cameras stand that were opened since the app started: what the commands and the threads of the cameras share.

use crate::run::Recording;
use crate::words;
use eventfull_camera_in::{ControlOwned, OfferOwned};
use std::collections::BTreeMap;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use sw_camera_api::{CameraFormat, CameraState};
use sw_camera_take::Tally;
use ww_si::Bytes;
use ww_si::exact_units::Index;
use ww_si::units::Frame;

/// Longest wait for a camera that another call opens or closes.
const MOVES_WITHIN_MAX: Duration = Duration::from_secs(5);

/// The newest frame of a camera that is previewed, for the window of the person.
#[derive(Clone, Debug)]
pub struct CameraPicture {
    /// Its number since the camera opened: another one is another picture.
    pub number: Index<Frame, u64>,
    /// Its bytes, a JPEG picture.
    pub jpeg: Arc<[u8]>,
}

/// What is wanted of a camera that is open. Its thread looks here between two frames, and closes the camera once nothing is.
#[derive(Default)]
pub(crate) struct Wants {
    /// Its newest frames.
    pub(crate) previews: bool,
    /// A recording that its thread has not taken up yet.
    pub(crate) recording: Option<Recording>,
}

/// How a camera stands.
#[derive(Default)]
pub(crate) struct Seat {
    /// Its name, for one that is unplugged.
    pub(crate) name: String,
    /// What it offers and its controls, once it was opened.
    pub(crate) offers: Vec<OfferOwned>,
    pub(crate) controls: Option<Vec<ControlOwned>>,
    /// `None` while it is closed.
    pub(crate) wants: Option<Wants>,
    /// A call opens it, or its thread closes it.
    pub(crate) is_moving: bool,
    pub(crate) told: Told,
    pub(crate) picture: Option<CameraPicture>,
}

/// What its thread tells of a camera.
#[derive(Clone, Default)]
pub(crate) struct Told {
    /// Open, recording or waiting; `None` while it is closed.
    pub(crate) state: Option<CameraState>,
    /// Why it closed by itself.
    pub(crate) why: Option<String>,
    pub(crate) format: Option<CameraFormat>,
    /// In thousandths of a frame a second.
    // spirit-level: allow(exact-units-plain-number) as the contract's rate
    pub(crate) rate_now: Option<u32>,
    pub(crate) is_dark: bool,
    pub(crate) second: Option<Bytes<u64>>,
    pub(crate) tally: Tally,
}

/// The cameras by the role of their source.
#[derive(Default)]
pub(crate) struct Seats {
    seats: Mutex<BTreeMap<String, Seat>>,
    /// A camera opened or closed.
    moved: Condvar,
}

impl Seats {
    /// Nothing panics while it is held.
    pub(crate) fn held(&self) -> MutexGuard<'_, BTreeMap<String, Seat>> {
        self.seats.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Runs `change` on the camera under `role`, if one is known there.
    pub(crate) fn with<T>(&self, role: &str, change: impl FnOnce(&mut Seat) -> T) -> Option<T> {
        self.held().get_mut(role).map(change)
    }

    /// Gives `wants` to the camera under `role` if it is open; else it is the caller's to open, and stands still for every other
    /// caller until [Self::settled]. Whether it was open.
    ///
    /// # Errors
    ///
    /// Another call opens or closes it for too long.
    pub(crate) fn joined(&self, role: &str, wants: impl FnOnce(&mut Wants)) -> Result<bool, String> {
        let mut seats = self.held();
        seats.entry(role.to_owned()).or_default();
        let is_moving = |seats: &mut BTreeMap<String, Seat>| seats.get(role).is_some_and(|seat| seat.is_moving);
        let (mut seats, waited) = self
            .moved
            .wait_timeout_while(seats, MOVES_WITHIN_MAX, is_moving)
            .unwrap_or_else(PoisonError::into_inner);
        if waited.timed_out() {
            return Err(words::IS_MOVING.to_owned());
        }
        let seat = seats.entry(role.to_owned()).or_default();
        match &mut seat.wants {
            Some(open) => {
                wants(open);
                Ok(true)
            }
            None => {
                seat.is_moving = true;
                Ok(false)
            }
        }
    }

    /// The camera under `role` opened or closed as `change` tells: other callers go on.
    pub(crate) fn settled(&self, role: &str, change: impl FnOnce(&mut Seat)) {
        self.with(role, |seat| {
            change(seat);
            seat.is_moving = false;
        });
        self.moved.notify_all();
    }
}
