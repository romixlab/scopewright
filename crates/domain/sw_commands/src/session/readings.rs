//! `session.inputs`: what each input is and the rate and bits it records at (REC-17), its level without a recording
//! (REC-16), and what happens when its device comes back (REC-19).

use super::Reply;
use crate::process::Process;
use std::sync::Arc;
use sw_api_types::SourceRefOwned;
use sw_session_api::{InputFormat, InputInfoOwned, READINGS_SOURCES_MAX, SOURCES_MAX, SessionError, SourceReadingOwned, WhenBack};
use wire_weaver::CallContext;
use wire_weaver::call::{Error, ItemStream};
use ww_api::prelude::MaxLen;
use ww_si::Millis;

/// Why no input is described.
const NO_INPUTS: &str = "this build does not describe its inputs: `session.sources.list` lists them by name";
/// Why no level is read.
const NO_READINGS: &str = "this build reads no input without recording it: record it to see its level";
/// Why no rate is set.
const NO_FORMATS: &str = "this build sets no rate here: a sound card takes it through its own property `format`";
/// Why nothing is set for a device that comes back.
const NO_WHEN_BACK: &str = "this build does not set what happens when an input comes back";

/// The `inputs` level of `session`, as [Commands](crate::Commands) serves it.
pub struct InputsLevel<'a> {
    /// The process whose devices are the inputs.
    _process: &'a Arc<Process>,
}

impl<'a> InputsLevel<'a> {
    pub(super) fn new(process: &'a Arc<Process>) -> Self {
        Self { _process: process }
    }
}

impl sw_session_api::inputs::Inputs for InputsLevel<'_> {
    // TODO(REC-17): what each device tells of its inputs
    async fn list(&self, _cx: &CallContext) -> Reply<MaxLen<Vec<InputInfoOwned>, SOURCES_MAX>> {
        Err(Error::unavailable(NO_INPUTS).into())
    }

    // TODO(REC-16): read them, a stream shared by its readers
    async fn readings(
        &self,
        _cx: &CallContext,
        _sources: MaxLen<Vec<SourceRefOwned>, READINGS_SOURCES_MAX>,
        _every: Millis<u32>,
        _take_over: bool,
    ) -> Result<Result<((), ItemStream<SourceReadingOwned>), SessionError>, Error> {
        Err(Error::unavailable(NO_READINGS))
    }

    // TODO(REC-16): read it once
    async fn reading(&self, _cx: &CallContext, _source: SourceRefOwned, _over: Millis<u32>) -> Reply<SourceReadingOwned> {
        Err(Error::unavailable(NO_READINGS).into())
    }

    // TODO(REC-17): set it and keep it with the device
    async fn set_format(&self, _cx: &CallContext, _source: SourceRefOwned, _format: InputFormat) -> Reply<()> {
        Err(Error::unavailable(NO_FORMATS).into())
    }

    // TODO(REC-19): keep it with the device, end a wait that runs
    async fn when_back(&self, _cx: &CallContext, _source: SourceRefOwned, _then: WhenBack) -> Reply<()> {
        Err(Error::unavailable(NO_WHEN_BACK).into())
    }
}
