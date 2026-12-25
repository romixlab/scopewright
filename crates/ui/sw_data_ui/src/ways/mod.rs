//! The ways into a project's data: files dropped on the page (DATA-1).

use std::path::{Path, PathBuf};
use sw_api::Caller;
use sw_api::sw_api_types::DataPathOwned;
use sw_api::sw_data_api::{Data as _, ImportAsOwned, ImportFromOwned, NewImportOwned};
use sw_api::sw_session_api::FilePathOwned;
use sw_data::names;
use sw_panels::{Api, Failed, Started};
use ww_api::prelude::MaxLen;

/// Most files taken in at once; more in one drop are refused, each by name.
pub const DROPS_MAX: usize = 64;

/// Files on their way into the project of the window's connection.
pub struct Ways {
    api: Api,
    calls: Started<()>,
    refused: Vec<String>,
}

/// The import of the file at `path` as it is, under `files/` by its own name.
fn as_file(path: &Path) -> Result<NewImportOwned, String> {
    let name = path.file_name().ok_or("it has no name")?;
    let name = name.to_str().ok_or("its name is no UTF-8")?;
    let name = names::check(name).map_err(|error| error.to_string())?;
    let from = path.to_str().ok_or("its folder's name is no UTF-8")?;
    let from = MaxLen::new(from.to_owned()).map_err(|error| error.to_string())?;
    let to = MaxLen::new(format!("files/{name}")).map_err(|error| error.to_string())?;
    Ok(NewImportOwned {
        from: ImportFromOwned::Disk(FilePathOwned(from)),
        becomes: ImportAsOwned::File,
        path: DataPathOwned(to),
        conditions: MaxLen::default(),
        note: MaxLen::default(),
        replace: false,
    })
}

/// Sends `new`; `file` names it when that fails.
async fn import(api: Caller, new: NewImportOwned, file: String) -> Result<(), Failed> {
    let sent = api.data().import(&api.cx(), new).await;
    sent.map(drop).map_err(|error| Failed::new(format!("{file} was not taken in: {error}")))
}

impl Ways {
    /// The ways into the project of `api`'s connection.
    pub fn new(api: Api) -> Self {
        Self { api, calls: Started::with_max(DROPS_MAX), refused: Vec::new() }
    }

    /// Takes the files at `paths` in, each as it is.
    pub fn take(&mut self, paths: impl IntoIterator<Item = PathBuf>) {
        for path in paths {
            let file = sw_panels::shown(&path.file_name().unwrap_or(path.as_os_str()).to_string_lossy());
            let api = &self.api;
            let started = as_file(&path).and_then(|new| {
                let named = file.clone();
                let make = || sw_panels::spawn(api, "data.import", |api| import(api, new, named));
                self.calls.start(make).map_err(|full| full.to_string())
            });
            if let Err(why) = started {
                self.refused.push(format!("{file} was not taken in: {why}"));
            }
        }
    }

    /// Why files were not taken in since the last call, a sentence each. Never waits; call it once per frame.
    pub fn poll(&mut self) -> Vec<String> {
        let failed = self.calls.poll().into_iter().filter_map(Result::err).map(|failure| failure.to_string());
        self.refused.extend(failed);
        std::mem::take(&mut self.refused)
    }
}
