//! The side of the process: a module of readers, called as the app asks (DATA-15).

use super::message::{AnswerOwned, ReaderCallOwned, ReaderSaidOwned, RequestOwned, VERSION};
use eventfull_reader_api::{ReaderModuleDyn, WantedOwned};
use eventfull_table_api::JobErrorOwned;
use futures_lite::future::block_on;
use std::io::{BufWriter, Read, Write};
use sw_link::{ServeError, frame, reason};
use wire_weaver::CallContext;
use wire_weaver::call::CallError;
use ww_api::prelude::*;

/// A module of readers and the id it is asked by.
pub(crate) struct Readers<'a> {
    pub(crate) id: &'a str,
    pub(crate) module: &'a dyn ReaderModuleDyn,
}

impl Readers<'_> {
    /// Makes one call. The answer that ends the connection is [AnswerOwned::Refused].
    pub(crate) fn answer(&self, request: RequestOwned) -> AnswerOwned {
        let RequestOwned::Reader { contract, module, call } = request else {
            return refused("it reads a file, and the app asks for something else");
        };
        if contract != VERSION {
            return refused(&format!("it is of version {VERSION}, and the app of version {contract}"));
        }
        if module.as_str() != self.id {
            return refused("it does not have these readers");
        }
        AnswerOwned::Reader { said: self.call(call) }
    }

    fn call(&self, call: ReaderCallOwned) -> ReaderSaidOwned {
        let (module, cx) = (self.module, CallContext::local());
        let stepped = |step| ReaderSaidOwned::Stepped { step };
        let answered = match call {
            ReaderCallOwned::Recognise { head } => {
                block_on(module.recognise(&cx, head)).map(|guesses| ReaderSaidOwned::Recognised { guesses })
            }
            ReaderCallOwned::Begin { request } => block_on(module.begin(&cx, request)).map(|job| ReaderSaidOwned::Begun { job }),
            ReaderCallOwned::Take { job } => block_on(module.take(&cx, job)).map(stepped),
            ReaderCallOwned::Give { job, bytes } => block_on(module.give(&cx, job, bytes.into_inner())).map(stepped),
            ReaderCallOwned::Read { job, parts } => {
                let wanted = WantedOwned { parts: parts.into_inner(), recordings: Vec::new() };
                block_on(module.read(&cx, job, wanted)).map(stepped)
            }
            ReaderCallOwned::Cancel { job } => match block_on(module.cancel(&cx, job)) {
                Ok(()) => Ok(ReaderSaidOwned::Cancelled),
                Err(error) => Err(CallError::from(error)),
            },
            ReaderCallOwned::Unknown(_) => {
                return ReaderSaidOwned::Broken { reason: reason("the app asks what this version does not know") };
            }
        };
        answered.unwrap_or_else(failed)
    }
}

fn failed(error: CallError<JobErrorOwned>) -> ReaderSaidOwned {
    match error.into_api() {
        Ok(error) => ReaderSaidOwned::Refused { error },
        Err(error) => ReaderSaidOwned::Broken { reason: reason(&error.to_string()) },
    }
}

fn refused(why: &str) -> AnswerOwned {
    AnswerOwned::Refused { reason: reason(why) }
}

/// Serves `module`, asked by `id`, to the app at the other end of `input` and `output`, until the app is gone. `first` is
/// a request read before.
///
/// # Errors
///
/// [ServeError] when the connection fails or a message of the app does not read.
pub(crate) fn serve_calls(
    readers: &Readers<'_>,
    first: Option<RequestOwned>,
    input: &mut impl Read,
    output: &mut impl Write,
) -> Result<(), ServeError> {
    let mut output = BufWriter::new(output);
    let mut next = first;
    loop {
        let request = match next.take() {
            Some(request) => request,
            None => match frame::read(input)? {
                Some(message) => RequestOwned::from_ww_bytes_owned(&message).map_err(ServeError::Message)?,
                None => return Ok(()),
            },
        };
        let answer = readers.answer(request);
        let is_last = matches!(answer, AnswerOwned::Refused { .. });
        let bytes = answer.to_ww_bytes_owned().map_err(ServeError::Message)?;
        frame::write(&mut output, &bytes)?;
        if is_last {
            return Ok(());
        }
    }
}

/// Serves the readers of `module` as [serve](super::serve) serves those of the app, for tests of modules that misbehave.
///
/// # Errors
///
/// [ServeError] when the connection fails or a message of the app does not read.
#[cfg(feature = "test-support")]
pub fn serve_module(id: &str, module: &dyn ReaderModuleDyn, input: &mut impl Read, output: &mut impl Write) -> Result<(), ServeError> {
    serve_calls(&Readers { id, module }, None, input, output)
}
