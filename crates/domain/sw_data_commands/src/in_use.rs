//! The settings of a project in use as the project has them now (DATA-11).

use crate::host::{DataHost, DataSession};
use std::sync::Arc;
use sw_data::settings;
use sw_session_api::ChangeKind;
use sw_session_host::lock::locked;
use sw_settings::project_keys::ProjectValue;

/// Reads the settings of the project of `session` again. Where they are new they are in use from now on, and who follows the
/// session is told.
pub fn follow(process: &impl DataHost, session: &impl DataSession) {
    let store = Arc::clone(session.tapes().captures().store());
    let value = |stored: settings::Stored| ProjectValue { key: stored.key, value: stored.value.unwrap_or_default() };
    let values = settings::values(&store).into_iter().map(value).collect();
    if locked(process.settings()).use_project(session.id(), values) {
        // the analyses a lane offers and the format of an export are made of them
        session.tell(ChangeKind::Data);
        session.tell(ChangeKind::Jobs);
    }
}
