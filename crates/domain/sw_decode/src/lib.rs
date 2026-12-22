//! The decoder host: the registry of decoders, attaching one to tracks, running it in the app, in a worker process
//! or on another machine.
//!
//! The app links the decoder crates and submits each as a [Linked]; [decoders] lists them, [decoder] finds one by its
//! id.

use sw_decode_api::DecoderKind;

/// A decoder the app links, submitted with `inventory::submit!`.
pub struct Linked(pub &'static DecoderKind);

inventory::collect!(Linked);

/// The decoders the app links, in the order of their ids.
pub fn decoders() -> Vec<&'static DecoderKind> {
    let mut all: Vec<_> = inventory::iter::<Linked>.into_iter().map(|linked| linked.0).collect();
    all.sort_by_key(|kind| kind.about.id);
    all
}

/// The decoder `id`; `None` when the app links none of that id.
pub fn decoder(id: &str) -> Option<&'static DecoderKind> {
    inventory::iter::<Linked>.into_iter().map(|linked| linked.0).find(|kind| kind.about.id == id)
}

// The edges of the crate map; each `as _` goes once code names the crate.
use sw_capture as _;
use sw_describe as _;
use sw_items as _;
use sw_link as _;
