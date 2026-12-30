//! `session.project.rename` (PLAT-8): an untitled project takes the name, as every project in a browser does; a saved
//! one is renamed on disk.
//!
//! A saved project is saved under the new name in its folder, where the session goes on, then its old project file
//! and its folder of files are removed. Nothing of the old one goes before the new one is whole.

use crate::process::Process;
#[cfg(not(target_arch = "wasm32"))]
use crate::project::{self, EXTENSION};
use crate::state::Session;
#[cfg(not(target_arch = "wasm32"))]
use crate::working::Fixed;
use std::sync::Arc;
#[cfg(not(target_arch = "wasm32"))]
use sw_capture::project_file;
use sw_session_api::{SESSION_NAME_MAX, SessionError};
use sw_session_host::calls::{invalid, wrong_state};
use sw_session_host::lock::locked;
use wire_weaver::CallContext;
use wire_weaver::call::CallError;
#[cfg(not(target_arch = "wasm32"))]
use wire_weaver::call::Error;
use ww_api::prelude::MaxLen;

type Reply<T> = Result<T, CallError<SessionError>>;

/// Names the project of the caller's session `name`: see the module.
pub(crate) async fn rename(process: &Arc<Process>, cx: &CallContext, name: &str) -> Reply<()> {
    let name = checked(name)?;
    let of = process.fixed(cx)?;
    let session = &of.1;
    refuse_unnameable(session)?;
    #[cfg(not(target_arch = "wasm32"))]
    let saved = locked(&session.project).as_ref().and_then(|project| project.saved().cloned());
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(saved) = saved {
        return on_disk((process, &of), cx, (&name, &saved)).await;
    }
    session.rename_to(MaxLen::new(name).expect("checked to fit"));
    Ok(())
}

/// Gives the project file `saved` of `session` the name `name`, in its folder.
#[cfg(not(target_arch = "wasm32"))]
async fn on_disk((process, of): (&Arc<Process>, &Fixed), cx: &CallContext, (name, saved): (&str, &project::Saved)) -> Reply<()> {
    let session = &of.1;
    let old = saved.file().to_path_buf();
    let new = old.with_file_name(format!("{name}.{EXTENSION}"));
    if new == old {
        return Ok(());
    }
    if !project_file::is_free(&new).map_err(|e| project::io("read", &e))? {
        return Err(CallError::Api(SessionError::Exists));
    }
    if process
        .sessions()
        .iter()
        .any(|other| other.id != session.id && other.info().path.is_some_and(|path| path.0.as_str() == saved.path.as_str()))
    {
        return Err(wrong_state("another session has this project open: close it first"));
    }
    let text = new.to_str().ok_or_else(|| Error::internal("the new path is not text"))?;
    let layout = sw_layout_commands::layouts::project_layout(&**process, session.id).await;
    crate::saving::save(of, cx, (Some(text), layout)).await?;
    project::discard(&old);
    Ok(())
}

/// Refuses a comparison and a project another process writes, neither named by the person, and one a page writes to a
/// file, whose name the page cannot change.
fn refuse_unnameable(session: &Session) -> Reply<()> {
    if session.compares() {
        return Err(wrong_state("a comparison is named for the projects it compares"));
    }
    if session.read_only() {
        return Err(wrong_state("a project another process writes is read-only: it cannot be renamed"));
    }
    if locked(&session.page_file).is_some() {
        return Err(wrong_state("a page cannot rename the project's file: use Save as"));
    }
    Ok(())
}

/// `name` without its ends' spaces, or an invalid argument when it cannot name a project file.
fn checked(name: &str) -> Reply<String> {
    let name = name.trim();
    if name.is_empty() {
        return Err(invalid(0, "a project's name is not empty"));
    }
    if name.starts_with('.') || name.chars().any(|c| c.is_control() || matches!(c, '/' | '\\' | ':')) {
        return Err(invalid(0, "a project's name has no path separator and does not start with a dot"));
    }
    if name.len() > SESSION_NAME_MAX {
        return Err(invalid(0, "a project's name is too long"));
    }
    Ok(name.to_owned())
}
