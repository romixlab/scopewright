//! CAN signals decoded from frames with a DBC file (CAN-6).
//!
//! [DBC] makes a decoder from a file of the project. Every frame that a message of the file describes becomes one item
//! with all its signals on the output `messages`. Each signal chosen as a lane has an output of its own, `Engine.Speed`,
//! whose value holds until it changes. It is unknown until the next one when frames were lost, when a float is no number,
//! and from three cycles after the last frame of a message whose cycle the file tells. A message without a cycle holds
//! its values.
//!
//! A decoder has no clock, so the end of a wait is found at the next frame of any identifier, or at the end of the
//! input. The item that says so carries the time the wait ran out, which then lies in the past.

#![no_std]

extern crate alloc;

mod lane;
mod messages;

use crate::lane::Lane;
use crate::messages::Messages;
use alloc::borrow::{Cow, ToOwned as _};
use alloc::boxed::Box;
use alloc::format;
use alloc::string::String;
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;
use sw_can_items::CAN_MESSAGE_PATH;
use sw_dbc::Database;
use sw_decode_api::{
    About, BadFile, BadParams, DecodeFile, Decoder, DecoderKind, FileDecoder, ItemType, MakeDecoder, Params, Port, no_params,
};
use ww_si::Count;
use ww_si::units::Item;

/// The input: the frames a bus received.
pub const FRAMES: Port = Port::linked("frames", ItemType::linked("ww_can_bus", "RxFrame"));
/// The output with one item per frame the file describes.
pub const MESSAGES: Port = Port::linked("messages", ItemType::of(&sw_can_items::ITEMS, CAN_MESSAGE_PATH));

/// Most signals shown as lanes of their own.
pub const LANES_MAX: Count<Item, u16> = Count::new(64);

/// Decoders from DBC files, as the app links them.
pub static DBC: FileDecoder = FileDecoder { extension: "dbc", make: kind };

/// The kind that decodes with `file`.
fn kind(file: &DecodeFile<'_>) -> Result<DecoderKind, BadFile> {
    let database = sw_dbc::parse(file.bytes);
    if database.messages.is_empty() {
        return Err(BadFile::Nothing);
    }
    if file.lanes.len() > usize::from(LANES_MAX.get()) {
        return Err(BadFile::TooManyLanes(LANES_MAX));
    }
    let mut lanes: Vec<Lane> = Vec::new();
    for name in file.lanes {
        // asked for twice, it is one lane
        if !lanes.iter().any(|lane| lane.name() == *name) {
            lanes.push(Lane::of(&database, name).ok_or_else(|| BadFile::NoLane((*name).to_owned()))?);
        }
    }
    let mut outputs = vec![MESSAGES];
    outputs.extend(lanes.iter().map(Lane::port));
    let about = About {
        id: Cow::Owned(format!("dbc:{}", file.name)),
        name: Cow::Owned(file.name.to_owned()),
        description: Cow::Borrowed("Signals of a CAN bus, by a DBC file."),
        inputs: Cow::Owned(vec![FRAMES]),
        outputs: Cow::Owned(outputs),
        lines: &[],
    };
    let database = Arc::new(database);
    Ok(DecoderKind::made(about, Arc::new(Maker { database, lanes })))
}

/// Makes the decoders of one file.
struct Maker {
    database: Arc<Database>,
    lanes: Vec<Lane>,
}

impl MakeDecoder for Maker {
    fn params(&self) -> Params {
        no_params()
    }

    fn make(&self, params: &[u8]) -> Result<Box<dyn Decoder>, BadParams> {
        if params.is_empty() {
            Ok(Box::new(Messages::new(Arc::clone(&self.database), self.lanes.clone())))
        } else {
            Err(BadParams(String::from("it takes none")))
        }
    }
}
