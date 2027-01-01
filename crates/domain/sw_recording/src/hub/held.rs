//! The devices the recordings keep (REC-19): while one is away its role takes no other by itself, so the same card on
//! another port arrives as a new input. `hub.bind` of the role to it is the person's word that it is the missing one:
//! the recording that waits goes on with it, under the same role and onto the same tracks.

use crate::host::RecordHost;
use crate::state::bench::Hold;
use crate::state::bench::Kept;
use crate::streaming::samples;
use std::sync::Arc;
use sw_devices::{Found, HubPort, ReadingsError, SOUND_KEY_PREFIX, SessionNow};
use sw_session_api::{InputMode, WhenBack};
use sw_session_host::lock::locked;
use sw_session_host::recorders::source_ref;

/// Longest reason in a mark, in bytes: it shares a mark's 128 bytes of arguments with the role.
const WHY_HEAD_MAX: usize = 80;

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
