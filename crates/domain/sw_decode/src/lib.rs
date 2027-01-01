//! The decoder host: the registry of decoders, attaching one to tracks, running it in the app, in a worker process
//! or on another machine.
//!
//! The app links the decoder crates and submits each as a [Linked]; [decoders] lists them, [decoder] finds one by its
//! id. A [Pass] runs one over the tracks of a run, in the app or in a worker process ([Place]), and writes what it
//! makes as tracks of a run of its own.

#[cfg(not(target_arch = "wasm32"))]
mod apart;
mod banked;
mod in_turn;
mod inputs;
mod keeping;
mod late;
mod left;
mod levels;
mod lines;
mod outputs;
mod pass;
mod rate;
mod running;
mod saved;
mod scripted;
mod take;
mod tracks;

#[cfg(not(target_arch = "wasm32"))]
pub use apart::AppError;
pub use keeping::Keeper;
pub use left::{Left, left_of};
pub use levels::LevelsError;
pub use lines::{Wire, WireError, check_channels, check_wires, lines_behind, ports_for};
pub use pass::{DecodeError, Pass, Recipe, Stepped};
pub use rate::{Arrived, Counts, Rate, arrived};
pub use running::{Host, Place};
pub use saved::{recorded_as, saved_outputs};
pub use scripted::{Halt, Why, as_script, script_id, script_of};
pub use sw_decode_api::{
    About, BadFile, BadParams, DecodeFile, Decoder, DecoderKind, FileDecoder, ItemType, Line, MakeDecoder, Params, Port, Shape,
};
#[cfg(not(target_arch = "wasm32"))]
pub use sw_link::WORKER_FILE;
pub use sw_link::{ANSWER_MAX, EngineError};
pub use take::{BankTake, signal_over};
pub use tracks::{
    DECODER_DIMENSION, FILE_ROLE, OUTPUT_DIMENSION, Source, channels_of, decoded_by, file_source, find_inputs, is_source, items_held,
    source_of_track, sources_of,
};

use std::sync::Arc;

/// A decoder the app links, submitted with `inventory::submit!`.
pub struct Linked(pub &'static DecoderKind);

inventory::collect!(Linked);

/// The decoders the app links, in the order of their ids.
pub fn decoders() -> Vec<Arc<DecoderKind>> {
    let mut all: Vec<_> = inventory::iter::<Linked>.into_iter().map(|linked| Arc::new(linked.0.clone())).collect();
    all.sort_by(|one, other| one.about.id.cmp(&other.about.id));
    all
}

/// The decoder `id`; `None` when the app links none of that id.
pub fn decoder(id: &str) -> Option<Arc<DecoderKind>> {
    inventory::iter::<Linked>
        .into_iter()
        .map(|linked| linked.0)
        .find(|kind| kind.about.id == id)
        .map(|kind| Arc::new(kind.clone()))
}

/// A format of files decoders are made from, linked into the program: `inventory::submit!` it.
#[derive(Debug)]
pub struct LinkedFile(pub &'static FileDecoder);

inventory::collect!(LinkedFile);

/// What makes decoders from files with `extension`, in any case of letters; `None` when the app links none for them.
pub fn file_decoder(extension: &str) -> Option<&'static FileDecoder> {
    inventory::iter::<LinkedFile>
        .into_iter()
        .map(|linked| linked.0)
        .find(|decoder| decoder.extension.eq_ignore_ascii_case(extension))
}

// The edges of the crate map; each `as _` goes once code names the crate.
use sw_capture as _;
use sw_describe as _;
use sw_items as _;
use sw_link as _;
