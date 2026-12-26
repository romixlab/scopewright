//! The devices the recordings keep (REC-19): while one is away its role takes no other by itself, so the same card on
//! another port arrives as a new input. `hub.bind` of the role to it is the person's word that it is the missing one:
//! the recording that waits goes on with it, under the same role and onto the same tracks.

use super::Bench;
use crate::record_needs::RecordHost;
use crate::sources::samples;
use core::pin::Pin;
use core::task::{Context, Poll};
use futures_channel::mpsc;
use futures_lite::Stream;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use sw_devices::{Found, HubPort, ReadingsError, SOUND_KEY_PREFIX, SessionNow};
use sw_session_api::{InputMode, WhenBack};
use sw_session_host::lock::locked;
use sw_session_host::recorders::source_ref;

/// Longest reason in a mark, in bytes: it shares a mark's 128 bytes of arguments with the role.
const WHY_HEAD_MAX: usize = 80;

/// The devices of the recordings that run or wait, each until its [Hold] is dropped: at most
/// [RECORD_SOURCES_MAX](sw_capture_api::RECORD_SOURCES_MAX) of each session.
#[derive(Default)]
pub(super) struct Holds {
    next: u64,
    held: Vec<Held>,
}

/// The device a recording keeps.
struct Held {
    id: u64,
    role: String,
    device: Kept,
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
    id: u64,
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
    fn keep(&mut self, role: &str, device: &Found) -> Hold {
        self.held.retain(|held| !held.moved.is_closed());
        let id = self.next;
        self.next += 1;
        // one word is enough: the reader looks up which device it is
        let (moved, told) = mpsc::channel(0);
        let (role, device) = (role.to_owned(), Kept::of(device));
        self.held.push(Held { id, role, device, moved });
        Hold { id, moved: Mutex::new(told) }
    }

    fn live(&self) -> impl Iterator<Item = &Held> {
        self.held.iter().filter(|held| !held.moved.is_closed())
    }

    /// The key of the device each role keeps.
    pub(super) fn kept(&self) -> BTreeMap<String, String> {
        self.live().map(|held| (held.role.clone(), held.device.key.clone())).collect()
    }

    /// The role that keeps the device of `key`.
    pub(super) fn role_of(&self, key: &str) -> Option<&str> {
        self.live().find(|held| held.device.key == key).map(|held| held.role.as_str())
    }

    /// The person bound `role` to `device`: its recordings keep that one from now on.
    pub(super) fn moved(&mut self, role: &str, device: &Found) {
        for held in self.held.iter_mut().filter(|held| held.role == role) {
            held.device = Kept::of(device);
            // a full channel holds a word not read yet, a closed one a recording that ended
            held.moved.try_send(()).ok();
        }
    }
}

impl Bench {
    /// Gives the device of `to` the person's name of the one of `from`.
    pub(super) fn take_label(&mut self, from: &str, to: &str) {
        if let Some(label) = self.roles.label(from).map(str::to_owned) {
            // past the most labels it goes by its product: the recording goes on all the same
            self.roles.set_label(to, Some(label)).ok();
        }
    }
}

/// Keeps the device bound to `role` for a recording of it; `None` for a role without a device of the hub.
pub(crate) fn hold<H: RecordHost>(process: &H, role: &str) -> Option<Hold> {
    let mut bench = locked(process.bench());
    let key = bench.roles.device(role).ok()?.key.clone();
    let device = bench.found.iter().find(|found| found.key == key).cloned()?;
    Some(bench.holds.keep(role, &device))
}

/// The device `hold` keeps now.
pub(crate) fn kept<H: RecordHost>(process: &H, hold: &Hold) -> Option<Kept> {
    let bench = locked(process.bench());
    bench.holds.held.iter().find(|held| held.id == hold.id).map(|held| held.device.clone())
}

/// The key of the device a recording under `role` waits for, where `device` may be it on another port. A sound card's
/// key is of its port, so any card of the product may be; another device keeps its key wherever it is plugged in.
pub(super) fn missing<H: RecordHost>(process: &H, role: &str, device: &Found) -> Option<String> {
    if !process.inputs().waiting().iter().any(|source| source.role.0.as_str() == role) {
        return None;
    }
    let bench = locked(process.bench());
    let binding = bench.roles.bindings().iter().find(|binding| binding.role == role)?;
    if binding.product != device.product {
        return None;
    }
    let key = &bench.holds.live().find(|held| held.role == role)?.device.key;
    let is_card = |key: &str| key.starts_with(SOUND_KEY_PREFIX);
    let may_be = *key == device.key || (is_card(key) && is_card(&device.key));
    may_be.then(|| key.clone())
}

/// Sets the device of `to` as the one of `from` was, whose recording under `role` it goes on with: its name and
/// layout on tracks, its rate and bits, and that it goes on by itself. What does not take is logged, the recording goes on.
pub(super) async fn set_alike<H: RecordHost>(process: &Arc<H>, port: &dyn HubPort, role: &str, (from, to): (&str, &str)) {
    if process.inputs().when_back(to) != WhenBack::Resume && !process.inputs().set_when_back(to, WhenBack::Resume) {
        not_alike(role, "no room for what happens when it is back");
    }
    let (before, now) = (process.keeper().of(from), process.keeper().of(to));
    let name = before.name.or_else(|| now.name.clone());
    if (&before.layout, &name) != (&now.layout, &now.name) {
        process.keeper().change(to, move |kept| {
            kept.layout.clone_from(&before.layout);
            kept.name.clone_from(&name);
        });
    }
    if let Err(error) = same_format(process, port, role, (from, to)).await {
        not_alike(role, &error.to_string());
    }
}

/// Sets how the sound card `from` is recorded, alone at its rate and bits or shared, on `to`; does nothing for another
/// device.
async fn same_format<H: RecordHost>(
    process: &Arc<H>,
    port: &dyn HubPort,
    role: &str,
    (from, to): (&str, &str),
) -> Result<(), ReadingsError> {
    let (Some(before), Some(after)) = (port.sound(from), port.sound(to)) else {
        return Ok(());
    };
    let clock = Arc::clone(process.clock());
    let now: SessionNow = Arc::new(move || clock.now());
    let source = source_ref(role, &samples());
    let before = before.readings(source.clone(), Arc::clone(&now)).info().await?;
    let after = after.readings(source, now);
    after.set_mode(before.mode).await?;
    match before.format {
        // a shared recording is made at the system's
        Some(format) if before.mode == InputMode::Exclusive => after.set_format(format).await,
        _ => Ok(()),
    }
}

/// The device that takes the place of a missing one under `role` is not set as that was, because of `why`.
fn not_alike(role: &str, why: &str) {
    logweaver_marks::warn!(
        name: "record.not_alike",
        "the device now used as {role} is not set as the one before: {why}",
        role: str = role,
        why: str = sw_actors::head(why, WHY_HEAD_MAX)
    );
}
