//! The example data that a click on the Data page puts into the project (DATA-1).

use eframe::egui;
use sw_api::sw_api_types::SessionId;
use sw_commands::ExampleData;
use sw_panels::{Api, Started};
use ve_basics::calls::im_promise::Spec;

/// The scripts of the example data being started.
pub(crate) struct PutExampleData {
    api: Api,
    /// Each with the session it was asked for in.
    started: Started<(SessionId, ExampleData)>,
}

impl PutExampleData {
    /// Puts it into the project in front of `api`.
    pub(crate) fn new(api: Api) -> Self {
        // one at a time: a second click on the way is the same wish
        Self { api, started: Started::with_max(1) }
    }

    /// Puts it into `session`, the one in front; why not, when it cannot.
    pub(crate) fn put(&mut self, session: SessionId) -> Result<(), String> {
        let api = &self.api;
        let make = || {
            sw_panels::run(api, Spec::command("scripts.run"), move |caller| async move {
                Ok((session, sw_commands::put_example_data(&caller).await?))
            })
        };
        self.started.start(make).map_err(|full| format!("The example data is on its way already: {full}"))
    }

    /// Has the Data page of `ctx` pick the first table of what was started; why the rest was not.
    pub(crate) fn poll(&mut self, ctx: &egui::Context) -> Vec<String> {
        let mut failed = Vec::new();
        for done in self.started.poll() {
            match done {
                Ok((session, example)) => sw_data_ui::show_entry(ctx, session, example.first),
                Err(error) => failed.push(format!("The example data was not put in: {error}")),
            }
        }
        failed
    }
}
