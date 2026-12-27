//! The `ticks` of a [FakePortwright](crate::FakePortwright): a stream that ends after a few items, each time it is opened.

use crate::{TICKS, held, hold};
use futures_lite::stream;
use std::sync::Mutex;
use wire_weaver::call::{Error, ItemStream, item_stream};
use ww_si::Count;
use ww_si::units::Item;

/// The stream that counts to [TICKS] and ends.
#[derive(Debug, Default)]
pub struct FakeTicks {
    opens: Mutex<Count<Item, u64>>,
    is_refused: Mutex<bool>,
}

impl FakeTicks {
    /// How often it was opened, the refused times not counted.
    pub fn opens(&self) -> Count<Item, u64> {
        held(&self.opens)
    }

    /// Refuses every open from now on.
    pub fn refuse(&self) {
        hold(&self.is_refused, true);
    }

    pub(crate) fn open(&self) -> Result<ItemStream<u32>, Error> {
        if held(&self.is_refused) {
            return Err(Error::unavailable("the fake counts no more"));
        }
        let opens = self.opens().saturating_add(Count::new(1));
        hold(&self.opens, opens);
        Ok(item_stream(stream::iter((1..=TICKS).map(Ok))))
    }
}
