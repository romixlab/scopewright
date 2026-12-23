//! The stream of levels of the inputs the panel shows.

use egui::Context;
use std::collections::BTreeSet;
use sw_api::sw_session_api::SourceReadingOwned;
use sw_panels::Api;

use crate::model::Key;

/// What the panel follows now.
#[derive(Debug, Default)]
pub(crate) struct Follow {
    /// The inputs of the stream that runs.
    inputs: BTreeSet<Key>,
}

impl Follow {
    /// Follows `inputs`, taking those of `take_over` from the program that uses them, and gives the readings that came
    /// since the last call. The stream is opened again when either set changes and closed when `inputs` is empty; a
    /// panel that is not drawn follows nothing.
    // TODO(REC-13): open `session.inputs.readings`; nothing is heard yet
    pub(crate) fn poll(
        &mut self,
        _ctx: &Context,
        _api: &Api,
        inputs: BTreeSet<Key>,
        _take_over: &BTreeSet<Key>,
    ) -> Vec<SourceReadingOwned> {
        self.inputs = inputs;
        Vec::new()
    }
}
