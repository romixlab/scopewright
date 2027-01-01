//! How the command API starts: over which actors, clock and stores, with which devices and which hub.

use crate::commands::Commands;
use crate::limits::Limits;
use crate::process::Process;
use crate::project::ProjectError;
#[cfg(not(target_arch = "wasm32"))]
use crate::recovery;
use crate::state::UNTITLED;
use crate::state::{Common, Session};
use crate::{acting, limits, marks, memory, project};
use std::sync::Arc;
use sw_actors::Actors;
use sw_api_types::SessionId;
use sw_capture::Captures;
use sw_devices::HubPort;
use sw_session::Tapes;
use sw_session_api::ChangeKind;
use sw_session_clock::SessionClock;
use sw_session_host::lock::locked;
use sw_session_host::mounts::MountError;
use sw_session_host::{Clock, Tasks};
use wire_weaver::slot::MountBackend;

/// The id of the process's first session, which it starts with.
pub const SESSION: SessionId = SessionId(1);

impl Commands {
    /// The command API over `actors`, on `clock`, its background work run by `tasks`, its sessions' tapes in stores in
    /// memory, numbered from `record`, within the default [Limits].
    pub fn new(actors: Arc<Actors>, clock: Arc<dyn Clock>, tasks: Arc<dyn Tasks>, record: [u8; 16]) -> Self {
        Self::within(actors, clock, tasks, record, Limits::default()).expect("the default limits make a store")
    }

    /// [Self::new] within `limits`: without a disk, each session holds at most `limits.memory_max` in RAM.
    ///
    /// # Errors
    ///
    /// [ProjectError] when the first session's store cannot be made, such as for a `memory_max` below eventfull's
    /// least.
    pub fn within(
        actors: Arc<Actors>,
        clock: Arc<dyn Clock>,
        tasks: Arc<dyn Tasks>,
        record: [u8; 16],
        limits: Limits,
    ) -> Result<Self, ProjectError> {
        let captures = limits::store(&limits, record, SessionClock::new(record, clock.wall_zero())).map_err(ProjectError::Store)?;
        let common = Common::new(actors, clock, tasks, limits);
        Ok(Self::starting(&common, Tapes::new(captures, record), record, None))
    }

    /// [Self::new] with the first session's tapes in `captures`, which count the time of the session of `record` on
    /// `clock` ([SessionClock]).
    pub fn with_captures(actors: Arc<Actors>, clock: Arc<dyn Clock>, tasks: Arc<dyn Tasks>, captures: Captures, record: [u8; 16]) -> Self {
        let common = Common::new(actors, clock, tasks, Limits::default());
        Self::starting(&common, Tapes::new(captures, record), record, None)
    }

    /// The command API whose first session has `tapes` and `project`.
    fn starting(common: &Common, tapes: Tapes, record: [u8; 16], project: Option<project::Project>) -> Self {
        let name = ww_api::prelude::MaxLen::new(UNTITLED.to_owned()).expect("the name is short");
        let first = Session::new(common.clone(), (SESSION, name), tapes, record, project);
        first.ensure_colour(&[]);
        let process = Process::new(common, record, first);
        memory::keep(&process.focused());
        Self { process, caller: sw_actors::Connection::LOCAL, project: None }
    }

    /// [Self::within] on files: each session's untitled project in RAM until it spills to a scratch folder of its own
    /// under `folders`' untitled folder, opened and saved as project files, with the saved layouts in `folders` as
    /// [Self::use_folders] keeps them.
    ///
    /// # Errors
    ///
    /// [ProjectError] when the first session's store cannot be made.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn on_files(
        actors: Arc<Actors>,
        clock: Arc<dyn Clock>,
        tasks: Arc<dyn Tasks>,
        folders: sw_paths::Folders,
        record: [u8; 16],
        limits: Limits,
    ) -> Result<Self, ProjectError> {
        let (tapes, project) = project::untitled(&folders, (record, clock.wall_zero()), &limits)?;
        let common = Common::new(actors, clock, tasks, limits);
        let commands = Self::starting(&common, tapes, record, Some(project));
        *locked(&commands.process.folders) = Some(folders.clone());
        *locked(&commands.process.recoverable) = recovery::scan(&folders, limits.untitled_keep);
        commands.use_folders(folders);
        Ok(commands)
    }

    /// Takes new `limits` from the settings: the spill thresholds at once, the RAM limit for the stores made from now
    /// on.
    pub fn set_limits(&self, limits: Limits) {
        *locked(&self.process.limits) = limits;
        for session in self.process.sessions() {
            sw_jobs::bound_unsaved(session.tapes().captures(), limits.memory_max);
            session.nudge.nudge();
        }
    }

    /// Mounts `backend` under `role`, in place of what was there: `devices.<role>` reaches it. A role keeps its
    /// index for the life of the process.
    ///
    /// # Errors
    ///
    /// [MountError] for a role that isn't one, and past [DEVICES_MAX](crate::DEVICES_MAX) roles.
    pub fn mount(&self, role: &str, backend: Arc<dyn MountBackend>) -> Result<u32, MountError> {
        let backend = acting::device(backend, &self.process, role, None);
        let mounted = self.process.devices.mount(role, backend);
        sw_recording::sources::follow(&self.process);
        self.process.note(ChangeKind::Devices);
        mounted
    }

    /// Reaches the WireWeaver hub through `port`: `hub` commands list its devices and connect them under roles. Each
    /// device gets its role as it arrives.
    pub fn use_hub(&self, port: Arc<dyn HubPort>) {
        let process = Arc::downgrade(&self.process);
        port.follow(Arc::new(move |found| {
            let Some(process) = process.upgrade() else { return };
            let Some(found) = found else {
                return sw_recording::hub::lost(&*process);
            };
            if let Err(error) = sw_recording::hub::arrange(&process, found) {
                marks::not_mounted(&error);
            }
        }));
        *locked(&self.process.hub) = Some(port);
    }

    /// Takes the device under `role` out; its index stays the role's.
    pub fn unmount(&self, role: &str) {
        if self.process.devices.unmount(role) {
            self.process.note(ChangeKind::Devices);
        }
    }
}
