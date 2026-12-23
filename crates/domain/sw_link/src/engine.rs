//! One decoder at work: it takes batches and gives what the decoder wrote, within the limits of a message.

use crate::message::{BATCH_MAX, ITEM_MAX, PUTS_MAX, PutOwned, StepOwned, WorkOwned};
use core::fmt;
use std::sync::Arc;
use sw_decode_api::{BadParams, Decoder, DecoderKind, Input, Output, Port, Span};
use ww_api::prelude::MaxLen;
use ww_si::Count;
use ww_si::units::Item;

/// Most bytes of the items a decoder may write for one batch.
const PUT_BYTES_MAX: usize = 8 * 1_024 * 1_024;

/// Why a decoder cannot go on.
#[derive(Debug, Clone, PartialEq)]
pub enum EngineError {
    /// It does not take its parameters.
    Params(BadParams),
    /// The host named an input it does not have.
    UnknownInput,
    /// It wrote on an output it does not list.
    UnknownOutput(String),
    /// It wrote more for one batch than a message holds.
    TooMuch,
    /// It stopped by itself: a script that failed or used up its limits.
    Stopped {
        /// Why, as it says.
        why: String,
        /// What it wrote and could not read before it stopped.
        step: Box<StepOwned>,
    },
}

impl fmt::Display for EngineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Params(error) => write!(f, "{error}"),
            Self::UnknownInput => f.write_str("the decoder has no such input"),
            Self::UnknownOutput(port) => write!(f, "the decoder wrote on {port}, which it does not list"),
            Self::TooMuch => write!(f, "the decoder wrote too much for {BATCH_MAX} items of input"),
            Self::Stopped { why, .. } => f.write_str(why),
        }
    }
}

impl core::error::Error for EngineError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Params(error) => Some(error),
            Self::UnknownInput | Self::UnknownOutput(_) | Self::TooMuch | Self::Stopped { .. } => None,
        }
    }
}

/// A decoder made from its parameters.
pub struct Engine {
    kind: Arc<DecoderKind>,
    decoder: Box<dyn Decoder>,
}

impl fmt::Debug for Engine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Engine").field("kind", &self.kind).finish_non_exhaustive()
    }
}

impl Engine {
    /// The decoder `kind` with `params`.
    ///
    /// # Errors
    ///
    /// [EngineError::Params] when it does not take them.
    pub fn new(kind: Arc<DecoderKind>, params: &[u8]) -> Result<Self, EngineError> {
        let decoder = kind.make(params).map_err(EngineError::Params)?;
        Ok(Self { kind, decoder })
    }

    /// Feeds it `batch`.
    ///
    /// # Errors
    ///
    /// [EngineError] when the batch or what the decoder wrote does not fit its ports or a message.
    pub fn feed(&mut self, batch: &[WorkOwned]) -> Result<StepOwned, EngineError> {
        let mut written = Written::of(&self.kind);
        let mut refused: Count<Item, u64> = Count::new(0);
        for work in batch {
            match work {
                WorkOwned::Item { port, start, end, item } => {
                    let port = input(&self.kind, *port)?;
                    let span = Span { start: *start, end: *end };
                    if self.decoder.feed(Input { port, span, item }, &mut written).is_err() {
                        refused = refused.saturating_add(Count::new(1));
                    }
                }
                WorkOwned::Gap { port, lost } => self.decoder.gap(input(&self.kind, *port)?, *lost, &mut written),
                // Work of a newer app: not taken, and counted
                WorkOwned::Unknown(_) => refused = refused.saturating_add(Count::new(1)),
            }
            if let Some(why) = self.decoder.stopped() {
                return Err(stopped(why, written, refused));
            }
        }
        Ok(StepOwned { puts: written.end()?, refused })
    }

    /// Tells it that nothing more comes.
    ///
    /// # Errors
    ///
    /// As [Self::feed].
    pub fn finish(mut self) -> Result<StepOwned, EngineError> {
        let mut written = Written::of(&self.kind);
        self.decoder.finish(&mut written);
        if let Some(why) = self.decoder.stopped() {
            return Err(stopped(why, written, Count::new(0)));
        }
        Ok(StepOwned { puts: written.end()?, refused: Count::new(0) })
    }
}

/// The decoder stopped by itself, with what it `written` before; or what it wrote does not fit.
fn stopped(why: String, written: Written<'_>, refused: Count<Item, u64>) -> EngineError {
    match written.end() {
        Ok(puts) => EngineError::Stopped { why, step: Box::new(StepOwned { puts, refused }) },
        Err(error) => error,
    }
}

/// The name of input `port` of `kind`.
fn input(kind: &DecoderKind, port: u8) -> Result<&str, EngineError> {
    kind.about
        .inputs
        .get(usize::from(port))
        .map(|port| port.name.as_ref())
        .ok_or(EngineError::UnknownInput)
}

/// What a decoder writes in one step.
struct Written<'k> {
    outputs: &'k [Port],
    puts: Vec<PutOwned>,
    /// Bytes of the items in `puts`.
    bytes: usize,
    /// The first thing that did not fit; what follows is dropped.
    failed: Option<EngineError>,
}

impl<'k> Written<'k> {
    fn of(kind: &'k DecoderKind) -> Self {
        Self {
            outputs: &kind.about.outputs,
            puts: Vec::new(),
            bytes: 0,
            failed: None,
        }
    }

    fn take(&mut self, port: &str, span: Span, item: &[u8]) -> Result<(), EngineError> {
        let place = self.outputs.iter().position(|output| output.name == port);
        let port = place
            .and_then(|place| u8::try_from(place).ok())
            .ok_or_else(|| EngineError::UnknownOutput(port.to_owned()))?;
        self.bytes = self.bytes.saturating_add(item.len());
        if self.puts.len() >= PUTS_MAX || self.bytes > PUT_BYTES_MAX || item.len() > ITEM_MAX {
            return Err(EngineError::TooMuch);
        }
        let item = MaxLen::new(item.to_vec()).or(Err(EngineError::TooMuch))?;
        self.puts.push(PutOwned { port, start: span.start, end: span.end, item });
        Ok(())
    }

    fn end(self) -> Result<MaxLen<Vec<PutOwned>, PUTS_MAX>, EngineError> {
        if let Some(failed) = self.failed {
            return Err(failed);
        }
        MaxLen::new(self.puts).or(Err(EngineError::TooMuch))
    }
}

impl Output for Written<'_> {
    fn put(&mut self, port: &str, span: Span, item: &[u8]) {
        if self.failed.is_none() {
            self.failed = self.take(port, span, item).err();
        }
    }
}
