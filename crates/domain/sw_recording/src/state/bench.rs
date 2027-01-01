//! The roles of the session, the devices last found, and the devices that the recordings keep (REC-19).

use core::pin::Pin;
use core::task::{Context, Poll};
use futures_channel::mpsc;
use futures_lite::Stream as _;
use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::sync::Mutex;
use sw_actors::Bound;
use sw_devices::Found;
use sw_devices::{Binding, FirmwareMismatch, Presence, Roles, Sources};
use sw_session_host::lock::locked;

/// The devices of the recordings that run or wait, each until its [Hold] is dropped: at most
/// [RECORD_SOURCES_MAX](sw_capture_api::RECORD_SOURCES_MAX) of each session.
#[derive(Default)]
pub(crate) struct Holds {
    next: u64,
    pub(crate) held: Vec<Held>,
}

/// The device a recording keeps.
pub(crate) struct Held {
    pub(crate) id: u64,
    pub(crate) role: String,
    pub(crate) device: Kept,
    /// Tells that the person bound the role again; closed once the recording ended.
    moved: mpsc::Sender<()>,
}

/// Which device a recording goes on with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Kept {
    /// The hub's key of it.
    pub(crate) key: String,
    /// Where it was plugged in as the recording began, or as the person bound the role since.
    pub(crate) location: Option<String>,
}

impl Kept {
    fn of(device: &Found) -> Self {
        Self { key: device.key.clone(), location: device.location.clone() }
    }
}

/// Keeps the device of a recording for its role until it is dropped.
pub(crate) struct Hold {
    pub(crate) id: u64,
    moved: Mutex<mpsc::Receiver<()>>,
}

impl Hold {
    /// Ready each time the person bound the role to a device since the last time.
    pub(crate) fn poll_moved(&self, cx: &mut Context<'_>) -> Poll<()> {
        match Pin::new(&mut *locked(&self.moved)).poll_next(cx) {
            Poll::Ready(Some(())) => Poll::Ready(()),
            // the other end goes with the app
            Poll::Ready(None) | Poll::Pending => Poll::Pending,
        }
    }
}

impl Holds {
    pub(crate) fn keep(&mut self, role: &str, device: &Found) -> Hold {
        self.held.retain(|held| !held.moved.is_closed());
        let id = self.next;
        self.next += 1;
        // one word is enough: the reader looks up which device it is
        let (moved, told) = mpsc::channel(0);
        let (role, device) = (role.to_owned(), Kept::of(device));
        self.held.push(Held { id, role, device, moved });
        Hold { id, moved: Mutex::new(told) }
    }

    pub(crate) fn live(&self) -> impl Iterator<Item = &Held> {
        self.held.iter().filter(|held| !held.moved.is_closed())
    }

    /// The key of the device each role keeps.
    pub(crate) fn kept(&self) -> BTreeMap<String, String> {
        self.live().map(|held| (held.role.clone(), held.device.key.clone())).collect()
    }

    /// The role that keeps the device of `key`.
    pub(crate) fn role_of(&self, key: &str) -> Option<&str> {
        self.live().find(|held| held.device.key == key).map(|held| held.role.as_str())
    }

    /// The person bound `role` to `device`: its recordings keep that one from now on.
    pub(crate) fn moved(&mut self, role: &str, device: &Found) {
        for held in self.held.iter_mut().filter(|held| held.role == role) {
            held.device = Kept::of(device);
            // a full channel holds a word not read yet, a closed one a recording that ended
            held.moved.try_send(()).ok();
        }
    }
}

/// The session's roles, and the devices last found.
#[derive(Default)]
pub struct Bench {
    pub(crate) roles: Roles,
    pub(crate) found: Vec<Found>,
    /// Where the devices were looked for last.
    pub(crate) sources: Sources,
    /// The devices were read last; false before they were and while they cannot be.
    pub(crate) reached: bool,
    /// The devices the recordings keep.
    pub(crate) holds: Holds,
    /// Why this app cannot talk to a device, by its key, as found when it was last connected; kept until it is opened
    /// or unplugged (DEV-36).
    pub(crate) mismatched: BTreeMap<String, FirmwareMismatch>,
    /// The keys of the devices that are kept out of the session ([Aside](crate::hub::Aside)).
    pub(crate) aside: BTreeSet<String>,
}

impl Bench {
    /// The first role of the bench, as `hub.roles` lists them.
    pub fn first_role(&self) -> Option<&str> {
        self.roles.bindings().first().map(|binding| binding.role.as_str())
    }

    /// What `hub.roles` shows of each role: its name, product, device and whether it is pinned.
    pub(crate) fn bindings(&self) -> Vec<(String, String, Option<String>, bool)> {
        let shown = |binding: &Binding| {
            let device = binding.device.as_ref().map(|bound| bound.key.clone());
            (binding.role.clone(), binding.product.clone(), device, binding.pin.is_some())
        };
        self.roles.bindings().iter().map(shown).collect()
    }

    /// Each role with the key of its device.
    pub(crate) fn bound(&self) -> Vec<Bound> {
        let bindings = self.roles.bindings().iter();
        bindings
            .map(|binding| (binding.role.clone(), binding.device.as_ref().map(|device| device.key.clone())))
            .collect()
    }

    /// The role of the device of `key`: the one bound to it, or the one a recording keeps for it while it is away.
    pub(crate) fn role_of(&self, key: &str) -> Option<&str> {
        let kept = || self.holds.role_of(key).filter(|role| self.roles.device(role).is_err());
        self.roles.role_of(key).or_else(kept)
    }

    /// Whether `key` is a device plugged in.
    pub(crate) fn is_present(&self, key: &str) -> bool {
        self.found.iter().any(|found| found.key == key && found.presence != Presence::Gone)
    }

    /// What `hub.devices` shows of each device: the hub's findings, its label, its role and why this app cannot talk
    /// to it.
    pub(crate) fn devices(&self) -> Vec<Listed> {
        let shown = |found: &Found| {
            let label = self.roles.label(&found.key).map(str::to_owned);
            let role = self.role_of(&found.key).map(str::to_owned);
            (found.clone(), label, role, self.mismatched.get(&found.key).copied())
        };
        self.found.iter().map(shown).collect()
    }
}

/// A device the hub found, its label, its role and why this app cannot talk to it.
pub type Listed = (Found, Option<String>, Option<String>, Option<FirmwareMismatch>);

impl Bench {
    /// Gives the device of `to` the person's name of the one of `from`.
    pub(crate) fn take_label(&mut self, from: &str, to: &str) {
        if let Some(label) = self.roles.label(from).map(str::to_owned) {
            // past the most labels it goes by its product: the recording goes on all the same
            self.roles.set_label(to, Some(label)).ok();
        }
    }
}
