//! The worker's side: one decoder served over a byte stream.

use crate::engine::{Engine, EngineError};
use crate::frame::{self, FrameError};
use crate::message::{AnswerOwned, RequestOwned, reason};
use core::fmt;
use std::io::{Read, Write};
use std::sync::Arc;
use sw_decode_api::DecoderKind;
use ww_api::prelude::*;

/// A worker's connection to its host failed.
#[derive(Debug)]
pub enum ServeError {
    /// The stream failed.
    Frame(FrameError),
    /// A message is none of this version, or an answer does not serialize.
    Message(ShrinkWrapError),
}

impl fmt::Display for ServeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Frame(error) => write!(f, "{error}"),
            Self::Message(error) => write!(f, "a message is garbled: {error}"),
        }
    }
}

impl core::error::Error for ServeError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Frame(error) => Some(error),
            Self::Message(error) => Some(error),
        }
    }
}

impl From<FrameError> for ServeError {
    fn from(error: FrameError) -> Self {
        Self::Frame(error)
    }
}

/// Serves one decoder of `kinds` to the host at the other end of `from` and `to`, until the host is done with it or
/// goes.
///
/// # Errors
///
/// [ServeError] when the connection fails or the host's messages do not read.
pub fn serve(kinds: &[&'static DecoderKind], from: &mut impl Read, to: &mut impl Write) -> Result<(), ServeError> {
    let mut engine = None;
    while let Some(message) = frame::read(from)? {
        let request = RequestOwned::from_ww_bytes_owned(&message).map_err(ServeError::Message)?;
        let answer = answer(kinds, &mut engine, request);
        let bytes = answer.to_ww_bytes_owned().map_err(ServeError::Message)?;
        frame::write(to, &bytes)?;
        if engine.is_none() {
            break;
        }
    }
    Ok(())
}

/// What `request` comes to; `engine` is empty after it once nothing more can be asked.
fn answer(kinds: &[&'static DecoderKind], engine: &mut Option<Engine>, request: RequestOwned) -> AnswerOwned {
    let stepped = match (request, engine.take()) {
        (RequestOwned::Open { contract, decoder, params }, None) => {
            return match open(kinds, contract, (&decoder, &params)) {
                Ok(opened) => {
                    *engine = Some(opened);
                    AnswerOwned::Ready
                }
                Err(why) => AnswerOwned::Refused { reason: reason(&why) },
            };
        }
        (RequestOwned::Feed { batch }, Some(mut running)) => {
            let stepped = running.feed(&batch);
            if stepped.is_ok() {
                *engine = Some(running);
            }
            stepped
        }
        (RequestOwned::Finish, Some(running)) => running.finish(),
        (RequestOwned::Open { .. }, Some(_)) => return AnswerOwned::Refused { reason: reason("a decoder is made already") },
        (RequestOwned::Feed { .. } | RequestOwned::Finish, None) => {
            return AnswerOwned::Refused { reason: reason("no decoder is made yet") };
        }
        (RequestOwned::Unknown(_), _) => return AnswerOwned::Refused { reason: reason("a request this decoder process does not know") },
    };
    match stepped {
        Ok(step) => AnswerOwned::Stepped { step },
        Err(error) => AnswerOwned::Refused { reason: reason(&error.to_string()) },
    }
}

/// The decoder a host opens, or why there is none.
fn open(kinds: &[&'static DecoderKind], contract: u32, (id, params): (&str, &[u8])) -> Result<Engine, String> {
    if contract != sw_decode_api::VERSION {
        let own = sw_decode_api::VERSION;
        return Err(format!("the worker speaks version {own} of the decoder contract, the app version {contract}"));
    }
    let kind = kinds
        .iter()
        .find(|kind| kind.about.id == id)
        .ok_or_else(|| format!("the worker has no decoder {id}"))?;
    Engine::new(Arc::new(DecoderKind::clone(kind)), params).map_err(|error: EngineError| error.to_string())
}
