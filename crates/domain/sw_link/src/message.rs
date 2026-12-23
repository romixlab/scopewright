//! What a decoder's host and its worker say to each other.

use ww_api::prelude::*;
use ww_si::units::Item;
use ww_si::{Count, Nanos};

/// Longest id of a decoder, in bytes.
pub const DECODER_MAX: usize = 64;
/// Longest serialized parameters of a decoder.
pub const PARAMS_MAX: usize = 4_096;
/// Longest item, in bytes.
pub const ITEM_MAX: usize = 65_536;
/// Most work of one request.
pub const BATCH_MAX: usize = 256;
/// Most items a decoder may write for one request.
pub const PUTS_MAX: usize = 4_096;
/// Longest reason of a refusal, in bytes.
pub const REASON_MAX: usize = 256;

/// One thing a decoder is told, in the order of the starts.
#[derive_shrink_wrap(owned, derive(Debug, Clone, PartialEq), ww_repr = u4)]
pub enum Work<'i> {
    /// An item of an input.
    Item {
        /// The input, by its place in the decoder's list.
        port: u8,
        /// When it starts, in session time.
        start: Nanos<i64>,
        /// When it ends: the start, for an instant.
        end: Nanos<i64>,
        /// Its bytes.
        item: MaxLen<RefVec<'i, u8>, ITEM_MAX>,
    },
    /// Items of an input are missing here.
    Gap {
        /// The input, by its place in the decoder's list.
        port: u8,
        /// How many; `None` when nobody knows.
        lost: Option<Count<Item, u64>>,
    },
}

/// An item a decoder wrote.
#[derive_shrink_wrap(owned, derive(Debug, Clone, PartialEq))]
pub struct Put<'i> {
    /// The output, by its place in the decoder's list.
    pub port: u8,
    /// When it starts, in session time.
    pub start: Nanos<i64>,
    /// When it ends: the start, for an instant.
    pub end: Nanos<i64>,
    /// Its bytes.
    pub item: MaxLen<RefVec<'i, u8>, ITEM_MAX>,
}

/// What a decoder made of one batch.
#[derive_shrink_wrap(owned, derive(Debug, Clone, PartialEq))]
pub struct Step<'i> {
    /// What it wrote, in its order.
    pub puts: MaxLen<RefVec<'i, Put<'i>>, PUTS_MAX>,
    /// Items of the batch it could not read: they are no items of the input's type.
    pub refused: Count<Item, u64>,
}

/// What a host asks of a worker.
#[derive_shrink_wrap(owned, derive(Debug, Clone, PartialEq), ww_repr = u4)]
pub enum Request<'i> {
    /// Makes a decoder; the first request, answered with [Answer::Ready] or [Answer::Refused].
    Open {
        /// The version of the decoder contract the host speaks.
        contract: u32,
        /// The decoder's id.
        decoder: MaxLen<&'i str, DECODER_MAX>,
        /// Its serialized parameters.
        params: MaxLen<RefVec<'i, u8>, PARAMS_MAX>,
    },
    /// Feeds it, answered with [Answer::Stepped].
    Feed {
        /// What it is told.
        batch: MaxLen<RefVec<'i, Work<'i>>, BATCH_MAX>,
    },
    /// Nothing more comes, answered with [Answer::Stepped]; the worker ends then.
    Finish,
}

/// What a worker answers.
#[derive_shrink_wrap(owned, derive(Debug, Clone, PartialEq), ww_repr = u4)]
pub enum Answer<'i> {
    /// The decoder is made.
    Ready,
    /// The request cannot be done; the worker ends then.
    Refused {
        /// Why.
        reason: MaxLen<&'i str, REASON_MAX>,
    },
    /// What the decoder made of the request.
    Stepped {
        /// What it wrote and could not read.
        step: Step<'i>,
    },
}

/// `text` as the reason of a refusal, cut to [REASON_MAX] bytes.
pub fn reason(text: &str) -> MaxLen<String, REASON_MAX> {
    let mut end = text.len().min(REASON_MAX);
    while !text.is_char_boundary(end) {
        end = end.saturating_sub(1);
    }
    MaxLen::new(text.get(..end).unwrap_or_default().to_owned()).unwrap_or_default()
}
