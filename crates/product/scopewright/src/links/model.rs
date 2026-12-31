//! What a link has the window's caller do: look for its project, open it, and look for its layout.

use std::path::Path;
use sw_address::Place;
use sw_api::Caller;
use sw_api::sw_api_types::{ProjectId, SessionId};
use sw_api::sw_layouts_api::Layouts as _;
use sw_api::sw_session_api::Session as _;
use sw_commands::Commands;
use sw_panels::Failed;
use ww_api::prelude::MaxLen;

/// What became of a link's project.
pub(super) enum Found {
    /// It is open and in front.
    Open(SessionId),
    /// It was not opened here before, or why that is not known.
    Nowhere(Option<String>),
    /// It was found and not opened, for this reason.
    Refused(String),
    /// It is open, and did not come to the front.
    Stuck(String),
}

/// What there is to say of a link's layout.
pub(super) enum LayoutSays {
    /// It is the one loaded.
    Loaded,
    /// It can be loaded.
    Offered(String),
    /// There is none of this name.
    Gone(String),
}

/// Opens `project` when it was opened here before.
#[cfg(not(target_arch = "wasm32"))]
pub(super) async fn find(commands: &Commands, caller: &Caller, project: ProjectId) -> Found {
    let known = match caller.session().recent(&caller.cx()).await {
        Ok(known) => known.into_inner(),
        Err(why) => return Found::Nowhere(Some(format!("the recent projects could not be read: {why}"))),
    };
    let files: Vec<_> = known.into_iter().map(|recent| std::path::PathBuf::from(recent.path.0.into_inner())).collect();
    let look = move || Commands::project_file(&files, project).map(Path::to_path_buf);
    match commands.blocking(sw_commands::PROJECT_LOOK_TASK, look).await {
        Ok(Some(file)) => open(caller, &file).await,
        Ok(None) => Found::Nowhere(None),
        Err(why) => Found::Nowhere(Some(format!("the recent projects could not be read: {why}"))),
    }
}

/// A page knows no project from before.
#[cfg(target_arch = "wasm32")]
pub(super) async fn find(_commands: &Commands, _caller: &Caller, _project: ProjectId) -> Found {
    Found::Nowhere(None)
}

/// The file that `place` names, or why it may never be opened; `None` when it names none.
pub(super) fn file_named(place: &Place) -> Option<Result<String, String>> {
    let path = place.path.clone()?;
    if cfg!(target_arch = "wasm32") {
        return Some(Err("The link names a file, but a page opens no file by itself".to_owned()));
    }
    let checked = sw_address::check_path(&path, sw_address::System::HERE);
    Some(checked.map(|()| path).map_err(|why| format!("The file that the link names is never opened: {why}")))
}

/// Opens the file the person agreed to, when it lies on this PC and holds the link's project.
#[cfg(not(target_arch = "wasm32"))]
pub(super) async fn open_agreed(commands: &Commands, caller: &Caller, (path, project): (String, ProjectId)) -> Found {
    let file = std::path::PathBuf::from(path);
    let looked = file.clone();
    let checked = commands
        .blocking(sw_commands::PROJECT_LOOK_TASK, move || super::local::check(&looked, project))
        .await;
    match checked.map_err(|why| why.to_string()).and_then(|checked| checked) {
        Ok(()) => open(caller, &file).await,
        Err(why) => Found::Refused(why),
    }
}

/// A page is never asked about a file of a link: [file_named].
#[cfg(target_arch = "wasm32")]
pub(super) async fn open_agreed(_commands: &Commands, _caller: &Caller, _file: (String, ProjectId)) -> Found {
    Found::Refused("a page opens no file by itself".to_owned())
}

/// Opens the project `file` in front.
#[cfg_attr(target_arch = "wasm32", expect(dead_code, reason = "a page opens no file by itself"))]
async fn open(caller: &Caller, file: &Path) -> Found {
    let Some(text) = file.to_str() else {
        return Found::Refused("its path is not text".to_owned());
    };
    let path = match MaxLen::new(text.to_owned()) {
        Ok(path) => sw_api::sw_session_api::ProjectPathOwned(path),
        Err(why) => return Found::Refused(format!("its path is too long: {why}")),
    };
    match caller.session().open(&caller.cx(), path).await {
        Ok(session) => Found::Open(session),
        Err(why) => Found::Refused(format!("{} was not opened: {why}", sw_panels::shown(text))),
    }
}

/// Brings the open `session` to the front.
pub(super) async fn attach(caller: &Caller, session: SessionId) -> Found {
    match caller.session().attach(&caller.cx(), session).await {
        Ok(()) => Found::Open(session),
        Err(why) => Found::Stuck(format!("its project is open, but did not come to the front: {why}")),
    }
}

/// Looks for the layout called `name`.
pub(super) async fn layout(caller: &Caller, name: String) -> Result<LayoutSays, Failed> {
    let known = caller.layouts().list(&caller.cx()).await?.into_inner();
    Ok(match known.into_iter().find(|layout| layout.name.as_str() == name) {
        Some(layout) if layout.current => LayoutSays::Loaded,
        Some(_) => LayoutSays::Offered(name),
        None => LayoutSays::Gone(name),
    })
}

/// Loads the layout called `name`.
pub(super) async fn load(caller: &Caller, name: String) -> Result<LayoutSays, Failed> {
    let name = MaxLen::new(name).map_err(|why| Failed::new(why.to_string()))?;
    caller.layouts().load(&caller.cx(), name).await?;
    Ok(LayoutSays::Loaded)
}
