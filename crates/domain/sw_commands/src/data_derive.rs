//! `data.derive`: a table made from a span of a track of the caller's project (DATA-7).
//!
//! What it makes is [sw_derived]'s. Here is who calls, on which project, and what is replaced.

use crate::Commands;
use crate::data_shown::{self, DERIVING};
use crate::process::Process;
use std::sync::Arc;
use sw_api_types::DataPathOwned;
use sw_data_api::{DataError, NewDerivedOwned};
use sw_derived::{Asked, Refusal};
use sw_export::Origin;
use sw_imports::ImportHost;
use sw_session_api::JobId;
use sw_session_host::calls::invalid;
use sw_session_host::lock::locked;
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};

/// What a command on data answers.
type Reply<T> = Result<T, CallError<DataError>>;

pub(crate) async fn derive(process: &Arc<Process>, cx: &CallContext, new: NewDerivedOwned) -> Reply<JobId> {
    let (host, me) = crate::data_import::host(process, cx)?;
    let session = host.session();
    let captures = session.tapes().captures().clone();
    let checked = sw_derived::check(&captures, &session.describers, &new).map_err(refused)?;
    let seen = if new.replace {
        data_shown::held(process, cx, session, (DERIVING, new.path.0.as_str())).await?
    } else {
        None
    };
    let project = session.info().name.to_string();
    let app = locked(&process.app_version).clone();
    let origin = Origin::of(checked.rows(), &session.tapes(), (project, app)).map_err(|error| Error::internal(error.to_string()))?;
    let asked = Asked {
        captures,
        describers: Arc::clone(&session.describers),
        origin,
        new,
        seen,
    };
    let host: Arc<dyn ImportHost> = host;
    sw_derived::derive(&host, me, asked, checked).map_err(|error| crate::data_import::not_begun(&error).into())
}

/// The answer to a table that is not made.
fn refused(refusal: Refusal) -> CallError<DataError> {
    match refusal {
        Refusal::Data(error) => CallError::Api(error),
        Refusal::Argument(why) => invalid(0, &why),
        Refusal::Unread(error) => Error::internal(error.to_string()).into(),
    }
}

impl Commands {
    /// What `data.derive` takes to make the table at `path` of the session shown once more, from what its track holds now;
    /// `None` for one that was not made from a track. It has no note.
    pub fn derived_again(&self, path: &DataPathOwned) -> Option<NewDerivedOwned> {
        let session = self.shown();
        let store = Arc::clone(session.tapes().captures().store());
        let run = sw_data::tables::run_at(&store, path.0.as_str())?;
        sw_derived::again(&sw_data::derive::made_from(&store, run)?, path.clone())
    }
}
