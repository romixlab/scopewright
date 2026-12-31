//! What the area needs of the app that serves it.

use crate::Desk;
use crate::filled::Filled;
#[cfg(not(target_arch = "wasm32"))]
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use sw_actors::{Connection, DataRules};
use sw_api_types::{ActViewOwned, ActorId, TrackRef};
use sw_calls::Leaves;
use sw_data::files::Moving;
#[cfg(not(target_arch = "wasm32"))]
use sw_data::outside::Copies;
use sw_data_jobs::JobSession;
use sw_describe::Describers;
use sw_entries::Entries;
use sw_export_programs::ExportModules;
use sw_imports::FoundFile;
use sw_modules::InUse;
#[cfg(not(target_arch = "wasm32"))]
use sw_paths::Folders;
use sw_scripts::{ScriptHost, ScriptedSession};
use sw_session::Tapes;
#[cfg(not(target_arch = "wasm32"))]
use sw_session_api::SessionError;
use sw_session_api::{ChangeKind, OpenedFile};
use sw_session_host::{Clock, ProjectSettings};
use wire_weaver::CallContext;
#[cfg(not(target_arch = "wasm32"))]
use wire_weaver::call::CallError;
use wire_weaver::call::Error;
use ww_self::ApiBundleOwned;
use ww_si::Bytes;

/// A session whose project keeps data.
pub trait DataSession: ScriptedSession + JobSession {
    /// Its clock.
    fn clock(&self) -> &Arc<dyn Clock>;

    /// How the items of each type the app knows are told as text.
    fn describers(&self) -> &Arc<Describers>;

    /// The tables that callers fill in its project.
    fn filled(&self) -> &Filled;

    /// What is known of the entries of its project.
    fn entries(&self) -> &Entries;

    /// The files put into its project and read from it, part by part.
    fn moving(&self) -> &Moving;

    /// The copies of its project's files that other programs read.
    #[cfg(not(target_arch = "wasm32"))]
    fn outside(&self) -> &Copies;

    /// The bytes free on the disk it writes to, asked anew, for which this waits; `None` where it writes to none that says so.
    fn free(&self) -> Option<Bytes<u64>>;

    /// Runs `change` on the tapes, and notes what it changed of them.
    fn change_tapes<T>(&self, change: impl FnOnce(&mut Tapes) -> T) -> T;

    /// The name its project keeps of `actor`, one that may have left.
    fn kept_name(&self, actor: ActorId) -> String;

    /// Writes `act` on the Who track.
    fn record_act(&self, act: ActViewOwned);

    /// Notes that `what` changed, for the callers that follow the session's changes.
    fn tell(&self, what: ChangeKind) {
        ScriptedSession::note(self, what);
    }
}

/// What the area needs of the app that serves it.
///
/// The gate of the app decided on a call before it comes here. What it left for the command to look at again is in
/// [Self::leaves].
pub trait DataHost: ScriptHost<Session: DataSession> {
    /// What the area keeps for the process.
    fn desk(&self) -> &Desk<Self::Session>;

    /// What the gate left for the calls it let through.
    fn leaves(&self) -> Leaves<'_>;

    /// Before which acts on data an agent asks.
    fn data_rules(&self) -> &Mutex<DataRules>;

    /// Refuses a table of the items of `track` of `session` for the caller of `cx`, where it is a camera whose frames the caller
    /// may not see (CAM-3).
    ///
    /// # Errors
    ///
    /// When it is.
    fn let_read(&self, cx: &CallContext, session: &Self::Session, track: TrackRef) -> Result<(), Error>;

    /// The app's settings, with a project's on top in its own session.
    fn settings(&self) -> &Arc<Mutex<ProjectSettings>>;

    /// The modules that write files, and those of steps and readers.
    fn export_modules(&self) -> &Arc<ExportModules>;

    /// The version of the app that a table made from a track names.
    fn app_version(&self) -> String;

    /// The app's folders; `None` for sessions in memory.
    #[cfg(not(target_arch = "wasm32"))]
    fn folders(&self) -> Option<Folders>;

    /// What the device connected under `role` tells of its API; `None` where none is, or it tells nothing.
    fn device_api(&self, role: &str) -> Option<Arc<ApiBundleOwned>>;

    /// Notes that `what` changed, in every session.
    fn tell_all(&self, what: ChangeKind);

    /// Takes `sound`, a sound, a capture of packets or a CAN log, into `session` for `actor`, as an open of the file does.
    ///
    /// # Errors
    ///
    /// Why it does not open, in words.
    fn take_sound(&self, session: &Arc<Self::Session>, actor: ActorId, sound: FoundFile) -> Result<OpenedFile, String>;

    /// The file `path` that the caller of `cx` names to import, as its reach allows a read.
    ///
    /// # Errors
    ///
    /// When the caller may not read it, or nothing lies there.
    #[cfg(not(target_arch = "wasm32"))]
    fn file_to_import(&self, cx: &CallContext, path: &str) -> Result<PathBuf, CallError<SessionError>>;

    /// The file `path` that the call at `command` of the caller of `cx` means, for an agent on another PC, whose person is
    /// asked about it as the call runs; `None` for any other caller.
    #[cfg(not(target_arch = "wasm32"))]
    fn meant_from_afar(&self, cx: &CallContext, call: (&str, &str)) -> Option<PathBuf>;

    /// The modules of steps and readers in use now: the app's own, then the programs the person allowed.
    fn modules_in_use(&self) -> InUse {
        self.export_modules().programs().in_use()
    }

    /// Whether `connection` is one of the person's.
    fn is_person(&self, connection: Connection) -> bool {
        sw_calls::is_person(self.actors(), connection)
    }
}
