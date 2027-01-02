//! What `session.data` needs of the process (DATA-1), and what the app's own windows ask about the project's data.

use crate::commands::Commands;
use crate::process::Process;
use crate::state::Session;
#[cfg(not(target_arch = "wasm32"))]
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use sw_actors::DataRules;
use sw_api_types::{ActViewOwned, ActorId, ActorKind, DataPathOwned, TrackRef};
use sw_calls::Leaves;
use sw_data::files::Moving;
#[cfg(not(target_arch = "wasm32"))]
use sw_data::outside::Copies;
use sw_data_api::NewDerivedOwned;
use sw_data_commands::import::InSession;
use sw_data_commands::{DataHost, DataSession, Desk, Filled};
use sw_describe::Describers;
use sw_entries::Entries;
use sw_export_programs::ExportModules;
use sw_imports::{FoundFile, Imports, SourceFile};
#[cfg(not(target_arch = "wasm32"))]
use sw_paths::Folders;
use sw_session::Tapes;
#[cfg(not(target_arch = "wasm32"))]
use sw_session_api::SessionError;
use sw_session_api::{ChangeKind, OpenedFile};
use sw_session_host::lock::locked;
use sw_session_host::{Clock, ProjectSettings};
use sw_sound_commands::sound;
use wire_weaver::CallContext;
use wire_weaver::by_path::ByPath as _;
#[cfg(not(target_arch = "wasm32"))]
use wire_weaver::call::CallError;
use wire_weaver::call::Error;
use ww_self::ApiBundleOwned;
use ww_si::Bytes;

impl DataSession for Session {
    fn clock(&self) -> &Arc<dyn Clock> {
        &self.clock
    }

    fn describers(&self) -> &Arc<Describers> {
        &self.describers
    }

    fn filled(&self) -> &Filled {
        &self.filled
    }

    fn entries(&self) -> &Entries {
        &self.entries
    }

    fn moving(&self) -> &Moving {
        &self.moving
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn outside(&self) -> &Copies {
        &self.outside
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn free(&self) -> Option<Bytes<u64>> {
        crate::disk_left::free(self)
    }

    /// A browser keeps everything in memory.
    #[cfg(target_arch = "wasm32")]
    fn free(&self) -> Option<Bytes<u64>> {
        None
    }

    fn change_tapes<T>(&self, change: impl FnOnce(&mut Tapes) -> T) -> T {
        Self::change_tapes(self, change)
    }

    fn kept_name(&self, actor: ActorId) -> String {
        Self::kept_name(self, actor)
    }

    fn record_act(&self, act: ActViewOwned) {
        self.record(act);
    }
}

impl DataHost for Process {
    fn desk(&self) -> &Desk<Session> {
        &self.desk
    }

    fn leaves(&self) -> Leaves<'_> {
        Leaves::of(&self.bindings)
    }

    fn data_rules(&self) -> &Mutex<DataRules> {
        &self.data_rules
    }

    fn let_read(&self, cx: &CallContext, session: &Session, track: TrackRef) -> Result<(), Error> {
        crate::camera::let_read(self, cx, (session, &[track]))
    }

    fn settings(&self) -> &Arc<Mutex<ProjectSettings>> {
        &self.settings
    }

    fn export_modules(&self) -> &Arc<ExportModules> {
        &self.export_modules
    }

    fn app_version(&self) -> String {
        locked(&self.app_version).clone()
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn folders(&self) -> Option<Folders> {
        locked(&self.folders).clone()
    }

    fn device_api(&self, role: &str) -> Option<Arc<ApiBundleOwned>> {
        let mounted = self.devices.mounted().into_iter().find(|(of, _)| of == role);
        mounted.and_then(|(_, cell)| cell.api())
    }

    fn tell_all(&self, what: ChangeKind) {
        self.note(what);
    }

    fn take_sound(&self, session: &Arc<Session>, actor: ActorId, sound: FoundFile) -> Result<OpenedFile, String> {
        let FoundFile { file, read_as, looked } = sound;
        let who = session.who_is(actor);
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(taken) = sw_sound_commands::take_items_in(self, (session, who.clone()), (file.clone(), read_as.clone(), looked.clone()))
        {
            return taken;
        }
        sound::take_in(self, (session, who), (file, read_as, looked))
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn file_to_import(&self, cx: &CallContext, path: &str) -> Result<PathBuf, CallError<SessionError>> {
        sound::named_file(self, cx, Folders::imports, path)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn meant_from_afar(&self, cx: &CallContext, call: (&str, &str)) -> Option<PathBuf> {
        crate::far_reads::meant(self, cx, call)
    }
}

impl Commands {
    /// The imports of the person at this handle's window, in the session it shows.
    ///
    /// Any reader they allowed may read a file there, also a program with the network: only for the app's own windows, never
    /// for a command, an agent or a script.
    ///
    /// # Errors
    ///
    /// This handle's caller is no person.
    pub fn imports(&self) -> Result<Imports, Error> {
        let me = self.process.actors.me(self.caller).map_err(|unknown| Error::denied(unknown.to_string()))?;
        if me.kind != ActorKind::Person {
            return Err(Error::denied("only the person imports a file in a window"));
        }
        let host = Arc::new(InSession::new(&self.process, self.shown()));
        let (process, importer) = (Arc::clone(&self.process), self.process.desk.importer());
        Ok(Imports::new(host, me.id, importer, move || process.modules_in_use().readers))
    }

    /// What to pick with [Self::imports] for `file`, which the person chose in a dialog: on a page the bytes it holds under
    /// that name, which it then lets go of. `None` where it holds none.
    pub fn picked_file(&self, file: std::path::PathBuf) -> Option<sw_imports::From> {
        if let Some(files) = crate::page_files::of(&self.process) {
            let name = file.to_string_lossy();
            return files.take(&name).map(|bytes| sw_imports::From::Held(SourceFile::held(&name, bytes)));
        }
        #[cfg(not(target_arch = "wasm32"))]
        return Some(sw_imports::From::Disk(file));
        #[cfg(target_arch = "wasm32")]
        None
    }

    /// Puts `importer` in the place of the program beside the app, for a test.
    #[cfg(feature = "test-support")]
    pub fn use_importer(&self, importer: sw_data::import::Importer) {
        self.process.desk.use_importer(importer);
    }

    /// Puts `opener` in the place of the system's programs for files, for a test.
    #[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
    pub fn use_opener(&self, opener: impl Fn(&std::path::Path) -> std::io::Result<()> + Send + Sync + 'static) {
        self.process.desk.use_opener(Arc::new(opener));
    }

    /// Has `free` tell the bytes free on the drive of a folder that data is taken out to, in the place of the system, for a test.
    #[cfg(all(feature = "test-support", not(target_arch = "wasm32")))]
    pub fn use_drives(&self, free: impl Fn(&std::path::Path) -> std::io::Result<u64> + Send + Sync + 'static) {
        self.process.desk.use_drives(Arc::new(free));
    }

    /// A path for a new table of the session shown, called about `name`; `None` where every numbered name is in use.
    pub fn free_table_path(&self, name: &str) -> Option<DataPathOwned> {
        sw_data::tables::free_path(self.shown().tapes().captures().store(), name)
    }

    /// What `data.derive` takes to make the table at `path` of the session shown once more, from what its track holds now;
    /// `None` for one that was not made from a track. It has no note.
    pub fn derived_again(&self, path: &DataPathOwned) -> Option<NewDerivedOwned> {
        let captures = self.shown().tapes().captures().clone();
        sw_data_commands::derive::again(&captures, path)
    }
}
