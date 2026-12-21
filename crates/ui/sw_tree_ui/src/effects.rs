//! An item's effects as badges (wire_weaver API-58): what a call, a property write or a sink's item does, each with
//! its meaning on hover; an item that declares none says so.

use egui::Ui;
use ve_theme::{Tone, UiExt as _};
use ww_self::{ApiItemKindOwned, ApiItemOwned, PropertyAccess};

/// What `name`, an effect as `#[effect(..)]` writes it, does, and the tone of its badge.
pub(crate) fn meaning(name: &str) -> (&'static str, Tone) {
    match name {
        "read" => ("read: changes nothing", Tone::Neutral),
        "edit" => ("edit: changes state that can be undone or overwritten: a setpoint, a mode, a buffer", Tone::Accent),
        "persist" => ("persist: writes non-volatile storage; wears flash and survives a reboot", Tone::Warn),
        "destructive" => ("destructive: loses data: an erase, a factory reset, a cleared log", Tone::Crit),
        "permanent" => ("permanent: an irreversible hardware change: OTP, fuses, readout protection", Tone::Crit),
        "outbound" => ("outbound: reaches outside the system: sends a frame on a bus, publishes", Tone::Warn),
        "actuate" => ("actuate: switches power or outputs, moves things: a rail, a relay, a motor", Tone::Warn),
        "reset" => ("reset: reboots the device or drops the link", Tone::Warn),
        "job" => ("job: starts work that outlives the call", Tone::Accent),
        _ => (
            "an effect this build does not know, added to WireWeaver later; it counts as destructive",
            Tone::Crit,
        ),
    }
}

/// Whether `item` does something a person may want to know of before using it: everything but a trait, the keys
/// of an array and a mount.
fn has_effects(item: &ApiItemOwned) -> bool {
    !matches!(
        item.kind,
        ApiItemKindOwned::Trait { .. } | ApiItemKindOwned::Keys { .. } | ApiItemKindOwned::Mount { .. }
    )
}

/// The badges of `item`'s effects; one saying none is declared for an item without.
pub(crate) fn badges(ui: &mut Ui, item: &ApiItemOwned) {
    if !has_effects(item) {
        return;
    }
    let effects = item.effects();
    if effects.is_empty() {
        ui.badge(
            "undeclared",
            Tone::Neutral,
            "The API declares no effect for this item: it may do anything. A person's call runs; an agent's counts \
             as destructive.",
        );
        return;
    }
    // A writable property's effects are those of a write; its read changes nothing.
    let of = match item.kind {
        ApiItemKindOwned::Property {
            access: PropertyAccess::ReadWrite { .. } | PropertyAccess::WriteOnly,
            ..
        } => "Writing it: ",
        _ => "",
    };
    for name in effects.names() {
        let (about, tone) = meaning(name);
        ui.badge(name, tone, format!("{of}{about}"));
    }
    let unknown = effects.unknown();
    for bit in (0..u32::BITS).filter(|bit| unknown.bits() & (1 << bit) != 0) {
        ui.badge(format!("bit{bit}"), Tone::Crit, meaning("").0);
    }
}
