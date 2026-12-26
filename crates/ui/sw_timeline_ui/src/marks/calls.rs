//! What the person does with a marker (TL-377), as commands of the session: the panel calls them as the person at the
//! window, so an agent over MCP can do the same.

use std::future::Future;
use sw_api::Caller;
use sw_api::sw_api_types::{EntryRef, MarkerKind, TargetOwned};
use sw_api::sw_session_api::{COMMENT_MAX, ENTRIES_MAX};
use sw_api::sw_view_api::MARKER_NAME_MAX;
use sw_panels::Failed;
use ww_api::prelude::MaxLen;

const _: () = assert!(MARKER_NAME_MAX <= COMMENT_MAX, "a rename takes every name a marker may have");

/// A change of a marker.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Call {
    /// `view.mark`: a new one.
    Put {
        target: TargetOwned,
        name: MaxLen<String, MARKER_NAME_MAX>,
        kind: MarkerKind,
    },
    /// `session.threads.edit_items` of its name.
    Rename {
        marker: EntryRef,
        name: MaxLen<String, MARKER_NAME_MAX>,
    },
    /// `session.threads.set_marker_kind`.
    Kind { marker: EntryRef, kind: MarkerKind },
    /// `session.threads.delete_items` of it.
    Remove(EntryRef),
}

/// Calls `call` on `api` as the person at the window.
pub(super) fn send(api: Caller, call: Call) -> impl Future<Output = Result<(), Failed>> + Send + 'static {
    async move {
        let cx = api.cx();
        let session = api.session();
        match call {
            Call::Put { target, name, kind } => api.view().mark(&cx, target, name, kind).await.map(drop).map_err(Failed::from),
            Call::Rename { marker, name } => {
                let name = MaxLen::new(name.into_inner()).expect("a comment holds more than a marker's name");
                session.threads().edit_items(&cx, one(marker), name).await.map_err(Failed::from)
            }
            Call::Kind { marker, kind } => session.threads().set_marker_kind(&cx, marker, kind).await.map_err(Failed::from),
            Call::Remove(marker) => session.threads().delete_items(&cx, one(marker)).await.map_err(Failed::from),
        }
    }
}

/// `marker` alone, as a command takes several.
fn one(marker: EntryRef) -> MaxLen<Vec<EntryRef>, ENTRIES_MAX> {
    MaxLen::new(vec![marker]).expect("one marker")
}
