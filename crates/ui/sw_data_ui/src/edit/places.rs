//! What a person does with other places at the page: one attached or let go, and copies between them and the project (DATA-8).

use super::{Done, PlaceName, Sent};
use crate::finder::Place;
use egui::Ui;
use sw_api::Caller;
use sw_api::sw_api_types::{DATA_PLACE_NAME_MAX, DataPathOwned, DataPlaceOwned, DataRefOwned};
use sw_api::sw_data_api::{Data as _, DataError, DiskError, NewPlaceOwned, PathError, TakeOutOwned};
use sw_api::sw_session_api::{FilePathOwned, JobId, JobInfoOwned, JobStateOwned, Jobs as _, PROJECT_PATH_MAX, Session as _};
use sw_export_ui::SavePicker;
use sw_panels::{Api, Failed};
use ve_basics::calls::im_promise::{Promise, Spec};
use ve_theme::{ActionButton, UiExt as _};
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;
use ww_si::Millis;

/// Time between two looks at a copy that goes on.
const LOOK_EVERY: Millis<u64> = Millis::new(100);

/// A copy of one entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Copy {
    /// Of the project's entry at this path, to this PC.
    ToPc(DataPathOwned),
    /// Of this entry of another place, into the project.
    IntoProject(DataRefOwned),
    /// Of the project's file at `path`, to the file `to` of this PC, which the person said may be written over.
    ToFile { path: DataPathOwned, to: FilePathOwned },
}

impl Copy {
    /// The path of the entry, which is that of its copy too.
    pub(super) const fn path(&self) -> &DataPathOwned {
        match self {
            Self::ToPc(path) | Self::ToFile { path, .. } => path,
            Self::IntoProject(of) => &of.path,
        }
    }

    /// The title while an entry lies where the copy goes.
    pub(super) const fn is_there(&self) -> &'static str {
        match self {
            Self::ToPc(_) => "This PC has one of that name",
            Self::IntoProject(_) => "The project has one of that name",
            Self::ToFile { .. } => "A file of that name is there",
        }
    }

    /// What replacing that entry does.
    // spirit-level: allow(near-duplicate-fns) the tip of the button that replaces; `is_there` is the title over it
    pub(super) const fn replaces(&self) -> &'static str {
        match self {
            Self::ToPc(_) => "Puts the copy in the place of the one on this PC, for every project. Undo does not take that back",
            Self::IntoProject(_) => "Puts the copy in the place of the project's entry; undo brings that one back",
            Self::ToFile { .. } => "Writes over the file. Undo does not take that back",
        }
    }

    /// What it came to where its job is in `state`; `None` while that runs.
    fn ended(&self, state: JobStateOwned) -> Option<Ended> {
        Some(match state {
            JobStateOwned::Running => return None,
            JobStateOwned::Done => match self {
                Self::ToPc(_) => Ended::Made("This PC keeps it now, for every project"),
                Self::IntoProject(of) => Ended::Taken(of.path.clone()),
                Self::ToFile { .. } => Ended::Made("The file is written"),
            },
            JobStateOwned::Cancelled => Ended::Stopped,
            JobStateOwned::Failed { error } => Ended::Failed(error.to_string()),
            JobStateOwned::Unknown(_) => Ended::Failed("What the copy came to is not known to this version".to_owned()),
        })
    }

    const fn goes(&self) -> &'static str {
        match self {
            Self::ToPc(_) => "Copying to this PC",
            Self::IntoProject(_) => "Copying into the project",
            Self::ToFile { .. } => "Writing the file",
        }
    }

    /// Starts it; an entry in its place goes only with `replace`.
    pub(super) fn send(&self, api: &Api, replace: bool) -> Sent {
        let copy = self.clone();
        let command = match self {
            Self::ToPc(_) => "data.keep_on_pc",
            Self::IntoProject(_) => "data.take_from_pc",
            Self::ToFile { .. } => "data.take_out",
        };
        sw_panels::run(api, Spec::command(command), move |caller| copy.clone().start(caller, replace))
    }

    async fn start(self, caller: Caller, replace: bool) -> Result<Done, Failed> {
        let copy = self;
        let (data, cx) = (caller.data(), caller.cx());
        let started = match &copy {
            Self::ToPc(path) => data.keep_on_pc(&cx, MaxLen::new(vec![path.clone()]).expect("one path"), replace).await,
            Self::IntoProject(of) => data.take_from_pc(&cx, MaxLen::new(vec![of.clone()]).expect("one entry"), replace).await,
            Self::ToFile { path, to } => {
                let at = DataRefOwned { place: DataPlaceOwned::Project, path: path.clone() };
                let entries = MaxLen::new(vec![at]).expect("one entry");
                data.take_out(&cx, TakeOutOwned { entries, to: to.clone(), format: None, replace }).await
            }
        };
        match started {
            Ok(job) => Ok(Done::Goes(copy, job)),
            // a project says that a path is taken, a disk that a file is there
            Err(CallError::Api(DataError::Path { why: PathError::Taken } | DataError::Disk { why: DiskError::Exists })) if !replace => {
                Ok(Done::IsThere(copy))
            }
            Err(why) => Err(why.into()),
        }
    }
}

/// What a copy came to.
pub(super) enum Ended {
    /// It is made, and is this entry of the project.
    Taken(DataPathOwned),
    /// It is made, as this says.
    Made(&'static str),
    Stopped,
    Failed(String),
}

/// A copy that goes on, followed to its end.
pub(super) struct Copying {
    copy: Copy,
    job: JobId,
    look: Option<Promise<JobInfoOwned, Failed>>,
    /// When it is looked at next, on the window's clock.
    next: Millis<u64>,
    stopping: Option<Promise<(), Failed>>,
}

impl Copying {
    pub(super) fn new(copy: Copy, job: JobId) -> Self {
        Self { copy, job, look: None, next: Millis::new(0), stopping: None }
    }

    /// Looks at the job when that is due; what it came to, once it ended.
    pub(super) fn poll(&mut self, api: &Api, ctx: &egui::Context) -> Option<Ended> {
        ctx.request_repaint_after(core::time::Duration::from_millis(LOOK_EVERY.get()));
        let now = sw_panels::window_time(ctx);
        let Some(look) = &mut self.look else {
            if now >= self.next {
                let job = self.job;
                self.look = Some(sw_panels::run(api, Spec::read("session.jobs.one"), move |caller| async move {
                    Ok(caller.session().jobs().one(&caller.cx(), job).await?)
                }));
            }
            return None;
        };
        if look.is_waiting() {
            return None;
        }
        let answer = look.take();
        (self.look, self.next) = (None, now.saturating_add(LOOK_EVERY));
        match answer? {
            Ok(info) => self.copy.ended(info.state),
            // the copy may go on unseen, as when another project is in front now
            Err(why) => Some(Ended::Failed(format!("What the copy came to is not known: {why}"))),
        }
    }

    /// Draws what goes on, and the button that stops it.
    pub(super) fn ui(&mut self, api: &Api, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.muted_label(self.copy.goes());
            let off = self.stopping.is_some().then_some("It is being stopped");
            let stop = ActionButton::new("Stop", "Ends the copy; what was there before stays").disabled_because(off);
            if ui.add(stop).clicked() {
                let job = self.job;
                self.stopping = Some(sw_panels::run(api, Spec::command("session.jobs.cancel"), move |caller| async move {
                    Ok(caller.session().jobs().cancel(&caller.cx(), job).await?)
                }));
            }
        });
    }
}

/// Asks the person where the project's file at `path` goes, and writes it there. The dialog asks before it answers a file that
/// is there.
pub(super) fn take_out(api: &Api, picker: &dyn SavePicker, path: DataPathOwned) -> Sent {
    let name = path.0.rsplit('/').next().unwrap_or_default();
    // the name may come from a stranger's project
    let name = if sw_data::names::check(name).is_ok() { name } else { "file" };
    let asked = picker.save(name.into(), "All files".to_owned(), "*".to_owned());
    sw_panels::spawn(api, "data.take_out", move |caller| async move {
        let Some(to) = asked.await.map_err(Failed::new)? else {
            return Ok(Done::Changed);
        };
        let to = to
            .into_os_string()
            .into_string()
            .map_err(|_path| Failed::new("The path of that file is no text: pick another"))?;
        let to = MaxLen::new(to).map_err(|_long| Failed::new(format!("A path has at most {PROJECT_PATH_MAX} bytes")))?;
        Copy::ToFile { path, to: FilePathOwned(to) }.start(caller, true).await
    })
}

/// Opens a copy of the project's file at `path` in the program this PC has for it.
pub(super) fn open_outside(api: &Api, path: DataPathOwned) -> Sent {
    sw_panels::spawn(api, "data.open_outside", move |caller| async move {
        let at = DataRefOwned { place: DataPlaceOwned::Project, path };
        caller.data().open_outside(&caller.cx(), at).await?;
        Ok(Done::Changed)
    })
}

/// The place `name` at `path` as typed, or what is missing of it.
pub(super) fn named(name: &str, path: &str) -> Result<NewPlaceOwned, String> {
    let (name, path) = (name.trim(), path.trim());
    if name.is_empty() {
        return Err("Type a name for the place first".to_owned());
    }
    sw_data::names::check(name).map_err(|why| format!("The place can't have that name: {why}"))?;
    if path.is_empty() {
        return Err("Type the path of a folder or of a project file first".to_owned());
    }
    Ok(NewPlaceOwned {
        name: MaxLen::new(name.to_owned()).map_err(|_long| format!("The name of a place has at most {DATA_PLACE_NAME_MAX} bytes"))?,
        path: MaxLen::new(path.to_owned())
            .map(FilePathOwned)
            .map_err(|_long| format!("A path has at most {PROJECT_PATH_MAX} bytes"))?,
    })
}

pub(super) fn attach(api: &Api, place: NewPlaceOwned) -> Sent {
    sw_panels::run(api, Spec::command("data.attach"), move |caller| {
        let (place, shown) = (place.clone(), Place::Attached(place.name.clone()));
        async move {
            caller.data().attach(&caller.cx(), place).await?;
            Ok(Done::Shows(shown))
        }
    })
}

pub(super) fn detach(api: &Api, name: PlaceName) -> Sent {
    sw_panels::run(api, Spec::command("data.detach"), move |caller| {
        let name = name.clone();
        async move {
            caller.data().detach(&caller.cx(), name).await?;
            Ok(Done::Shows(Place::Project))
        }
    })
}

/// Gives the entry at `path` of this PC the path `to`.
pub(super) fn rename(api: &Api, path: DataPathOwned, to: DataPathOwned) -> Sent {
    sw_panels::run(api, Spec::command("data.rename_on_pc"), move |caller| {
        let (path, to) = (path.clone(), to.clone());
        async move {
            caller.data().rename_on_pc(&caller.cx(), path, to.clone()).await?;
            Ok(Done::OnPc(Some(to)))
        }
    })
}

/// Removes the entry at `path` of this PC, once the person said so.
pub(super) fn remove(api: &Api, path: DataPathOwned) -> Sent {
    sw_panels::run(api, Spec::command("data.remove_on_pc"), move |caller| {
        let paths = MaxLen::new(vec![path.clone()]).expect("one path is within PATHS_MAX");
        async move {
            caller.data().remove_on_pc(&caller.cx(), paths).await?;
            Ok(Done::OnPc(None))
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_needs_a_name_and_a_path() {
        assert!(named(" ", "/mnt/lab").is_err());
        assert!(named("lab", "  ").is_err());
        assert!(named("lab/one", "/mnt/lab").is_err(), "a name is no path");
        assert!(named(&"n".repeat(DATA_PLACE_NAME_MAX + 1), "/mnt/lab").is_err());
        let place = named(" lab drive ", " /mnt/lab ").expect("both are there");
        assert_eq!((place.name.as_str(), place.path.0.as_str()), ("lab drive", "/mnt/lab"));
    }
}
