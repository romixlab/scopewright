//! What the panel files of a project need of the app (DEV-41).

use crate::commands::Commands;
use std::sync::Arc;
use sw_api::ScopewrightDyn;
use sw_capture::eventfull_store::Store;
use sw_panel_commands::PanelHost;
use sw_scripts::ScriptsArea;
use sw_session_host::host::Tasks;
use sw_session_host::lock::locked;
use sw_settings::Settings;
use wire_weaver::CallContext;
use wire_weaver::call::Error;

impl PanelHost for Commands {
    fn files(&self, cx: &CallContext) -> Result<(Arc<Store>, Arc<dyn Tasks>), Error> {
        let session = self.process.session(cx)?;
        let store = Arc::clone(session.tapes().captures().store());
        Ok((store, Arc::clone(&session.tasks)))
    }

    fn settings(&self, cx: &CallContext) -> Result<Arc<Settings>, Error> {
        let session = self.process.session(cx)?;
        Ok(locked(&self.process.settings).settings_of(session.id))
    }

    fn has_allowed(&self, cx: &CallContext, part: &str) -> Result<bool, Error> {
        let session = self.process.session(cx)?;
        Ok(ScriptsArea::new(&self.process).has_agreed(&session, part))
    }

    fn served(&self) -> Arc<dyn ScopewrightDyn> {
        Arc::new(self.clone().served())
    }
}
