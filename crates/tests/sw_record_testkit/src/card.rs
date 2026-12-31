//! The sound card's own API: the format it records at, its levels without a recording, its last take.

use crate::bench::{Bench, SOUND};
use eventfull_audio_in::{Container, Format, LiveOwned, Period, TakeOwned};
use futures_lite::StreamExt as _;
use futures_lite::future::block_on;
use sw_audio_in::Act;
use sw_tree::Path;
use sw_tree::device::{self, Reached, Target};
use wire_weaver::by_path::{PathAnswer, PathOp};
use wire_weaver::call::ItemStream;
use wire_weaver::derive_shrink_wrap;
use ww_api::prelude::{DeserializeShrinkWrapOwned as _, SerializeShrinkWrapOwned as _};

/// Two channels at 48 kHz, 24 bits in 32: what the Record panel chooses for a new card (REC-14).
pub const AT_48K: Format = Format::int(48_000, 2, Container::bounded(32), 24).with_mask(0x3);

/// The blocks of half a second: a take that runs tells its length once as it starts, then each time it grew by these.
pub const TAKE_TOLD_BLOCKS: u64 = 50;

/// The arguments of the card's `listen`.
#[derive_shrink_wrap(owned)]
struct ListenArgs {
    format: Format,
    period: Period,
    take_over: bool,
}

/// The card's levels while it is listened to. Dropping it stops listening.
pub struct Listener {
    items: ItemStream<Vec<u8>>,
}

impl Listener {
    /// The next reading with levels: one comes for each window of 20 ms, which two blocks of [Bench::release] fill. The
    /// stream opens with a reading that has none yet.
    ///
    /// # Panics
    ///
    /// When the stream ended.
    pub fn next(&mut self) -> LiveOwned {
        loop {
            let item = block_on(self.items.next()).expect("the card is listened to").expect("a reading");
            let live = LiveOwned::from_ww_bytes_owned(&item).expect("decodes");
            if live.levels.is_some() {
                return live;
            }
        }
    }
}

impl Bench {
    /// Sets the format the card records at.
    ///
    /// # Panics
    ///
    /// When the card refuses it.
    pub fn set_card_format(&self, format: Format) {
        let act = sw_audio_in::act::act(self.api.clone(), SOUND.to_owned(), Act::Format(Some(format)));
        block_on(act).expect("the card takes the format");
    }

    /// Listens to the card at `format` without recording it, through the gate.
    ///
    /// # Panics
    ///
    /// When the card refuses, such as while another program uses it.
    pub fn listen(&self, format: Format) -> Listener {
        let reached = block_on(device::reach(self.api.clone(), SOUND.to_owned())).expect("the card is reached");
        let Reached::Up { model: Some(card), .. } = reached else {
            unreachable!("the bench connected the card")
        };
        let path = Path::parse("listen", &card.model).expect("the card listens").wire();
        let args = ListenArgs { format, period: Period::Default, take_over: false };
        let open = PathOp::Open(args.to_ww_bytes_owned().expect("encodes"));
        let answer = block_on(device::request(self.api.clone(), Target::new(SOUND, &card), path, open)).expect("listens");
        let PathAnswer::Stream { items, .. } = answer else {
            unreachable!("`listen` answers an open with a stream")
        };
        Listener { items }
    }

    /// The card's take that runs, or its last one; `None` before the first. Its length while it runs is the last told:
    /// a multiple of [TAKE_TOLD_BLOCKS].
    ///
    /// # Panics
    ///
    /// When the card cannot be read.
    pub fn take(&self) -> Option<TakeOwned> {
        let read = sw_audio_in::read::readings(self.api.clone(), SOUND.to_owned());
        block_on(read).expect("the card reads").expect("the card is connected").take
    }
}
