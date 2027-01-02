//! What the app asks of [Commands] past the command API: the parts it hands in, what the session shown holds, and what the
//! process does as a whole.

use crate::commands::Commands;
use crate::ports::page_files::PageFiles;
use crate::ports::updates::Updater;
use crate::process::Process;
use crate::quitting::{self, Unfinished};
use crate::session;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use sw_actors::Actors;
use sw_api_types::eventfull_core::AnchorOwned;
use sw_api_types::{ActorId, DataRefOwned, RunId, SessionId, SessionTime, TargetOwned, TimeRange, TrackId, TrackRef};
use sw_capture::{Captures, Tick};
use sw_data::files::Elsewhere;
use sw_data_api::DataError;
use sw_describe::Describers;
use sw_jobs::bursts::PresetLeftOut;
use sw_layout_commands::layouts::Arranger;
use sw_session::Asked;
use sw_session::{Led, PlayheadPut, SoundsChosen};
use sw_session_api::{ChangeKind, SessionError};
use sw_session_host::lock::locked;
use sw_session_host::{Clock, Tasks, host};
use sw_view_api::{ActivityOwned, Following, ViewError};
use wire_weaver::call::CallError;
use ww_si::Nanos;

/// Why no filter track is made of events without a number.
const NO_RANGE: &str = "no field of these events reads as a number, and a filter track keeps the events whose number is in a range";

impl Commands {
    /// Whether [Self::finish] may have something to write: a project on disk has a keep rule, or a recording that ended waits.
    pub fn holds_in_ram(&self) -> bool {
        self.process.sessions().iter().any(|session| crate::finishing::is_needed(&session.tapes()))
    }

    /// Ends the recordings under a keep rule and writes what they hold in RAM only, before [Self::quit] (REC-27). The open
    /// sessions tell how far it is ([Self::unfinished], `session.project.storage`).
    ///
    /// # Errors
    ///
    /// The session whose data the disk refused, and why: it stays open and loses nothing.
    pub async fn finish(&self) -> Result<(), (SessionId, CallError<SessionError>)> {
        quitting::finish(&self.process).await
    }

    /// The actors the gate asks.
    pub fn actors(&self) -> &Arc<Actors> {
        &self.process.actors
    }

    /// The clock the sessions run on.
    pub fn clock(&self) -> &Arc<dyn Clock> {
        &self.process.clock
    }

    /// Runs `work`, called `name`, on the session's pool for work that blocks, never on a thread that serves calls nor
    /// the UI's: a look at the disk or into the store. Ready with its answer.
    ///
    /// # Errors
    ///
    /// When the work cannot be started, or ends without an answer because it panicked.
    pub async fn blocking<T: Send + 'static>(
        &self,
        name: &str,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> Result<T, wire_weaver::call::Error> {
        host::blocking(&*self.process.tasks, name, work).await
    }

    /// Runs `work`, called `name`, on the compute pool, in turns with the analyses (PLAT-88): a view's computation over a track,
    /// such as a chart or a span's spectrum (TL-291). Ready with its answer.
    ///
    /// # Errors
    ///
    /// When the work cannot be started, or ends without an answer because it panicked.
    // spirit-level: allow(near-duplicate-fns) one call into the host each, on a pool of its own
    pub async fn computing<T: Send + 'static>(
        &self,
        name: &str,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> Result<T, wire_weaver::call::Error> {
        host::computing(&*self.process.tasks, name, work).await
    }

    /// Where work that blocks runs, for a widget that reads the shown project's store itself.
    pub fn tasks(&self) -> Arc<dyn Tasks> {
        Arc::clone(&self.process.tasks)
    }

    /// Finds an entry of this PC or of a place attached, for a widget that shows it (DATA-8). The call waits for the disk: it is
    /// made on [Self::tasks].
    pub fn elsewhere(&self) -> Arc<dyn Fn(&DataRefOwned) -> Result<Elsewhere, DataError> + Send + Sync> {
        let process = Arc::clone(&self.process);
        Arc::new(move |at: &DataRefOwned| sw_data_commands::places::elsewhere(&*process, at))
    }

    /// The sessions' time now, on their clock.
    pub fn now(&self) -> SessionTime {
        self.process.clock.now()
    }

    /// What a play, a jump, a pause or a glide of `view` just asked of the shown session's timeline, once: the timeline
    /// that leads takes it each frame.
    pub fn take_play(&self) -> Option<Asked> {
        self.shown().view().take_play(self.now())
    }

    /// Notes that a timeline goes where the view of the shown session is moved, until the answer is dropped: `view.show` and
    /// `view.glide` say so.
    pub fn lead_view(&self) -> Led {
        self.shown().view().lead_timeline()
    }

    /// The playhead of the shown session, as its timeline last left it or a command set it; `None` while it is nowhere.
    pub fn playhead(&self) -> Option<SessionTime> {
        self.shown().view().get().cursors.playhead
    }

    /// The time range marked in the shown session, as its timeline or a command set it; `None` while none is.
    pub fn marked(&self) -> Option<TimeRange> {
        self.shown().view().get().selection.range
    }

    /// Where the agent or program that the person follows put the playhead of the shown session, once: the timeline that leads
    /// takes it each frame.
    pub fn take_playhead(&self) -> Option<PlayheadPut> {
        self.shown().view().take_playhead()
    }

    /// Whom the view of the shown session follows, with their name; `None` for nobody.
    pub fn following(&self) -> Option<(Following, String)> {
        let now = self.shown().view().following()?;
        let name = self.process.actors.get(now.actor)?.name.as_str().to_owned();
        Some((now, name))
    }

    /// The tracks of the shown session that are muted and soloed as the timeline plays (`view.silence`, `view.solo`).
    pub fn sounds_chosen(&self) -> SoundsChosen {
        self.shown().view().sounds().clone()
    }

    /// The session this handle's caller is bound to: the one the person last attached to, made or opened in its window.
    pub fn focused(&self) -> SessionId {
        self.shown().id
    }

    /// The track of `actor`'s lane on the Who track of the newest run it acted on, in the session shown.
    pub fn who_lane(&self, actor: ActorId) -> Option<TrackId> {
        let session = self.shown();
        let tapes = session.tapes();
        let runs = tapes.list().iter().flat_map(sw_session::Tape::runs);
        let lanes = runs.filter_map(|run| Some((run.start(), run.who()?.lane(actor)?)));
        lanes.max_by_key(|(start, _)| *start).map(|(_, lane)| lane)
    }

    /// The targets of the command API that the shown project's `anchors` are, in order; `None` for one it has none
    /// for. The timeline's commentary lane names what it comments on so.
    pub fn targets_of(&self, anchors: &[AnchorOwned]) -> Vec<Option<TargetOwned>> {
        self.shown().tapes().targets_of(anchors)
    }

    /// The name of the file run `run` of the shown session read; `None` for a run no file made (FILE-4). The
    /// timeline names a lane's runs so when files share its track.
    pub fn file_of(&self, run: RunId) -> Option<String> {
        let session = self.shown();
        let tapes = session.tapes();
        Some(tapes.run(run)?.1.file()?.to_owned())
    }

    /// Where run `run` of the shown session starts, one still written too; `None` for a run it does not list.
    pub fn run_start(&self, run: RunId) -> Option<SessionTime> {
        Some(self.shown().tapes().run(run)?.1.start())
    }

    /// What dates run `run` of the shown session: where it stands is when it happened; `None` for an undated run, or
    /// one it does not list (FILE-13). A lane's info window says so.
    pub fn run_date(&self, run: RunId) -> Option<sw_session_api::RunDate> {
        let session = self.shown();
        let tapes = session.tapes();
        session::run_date(tapes.run(run)?.1, tapes.captures().session().wall_zero())
    }

    /// When the file of run `run` of the shown session says it was made, after the Unix epoch in UTC, and what of it says so,
    /// wherever the run stands now; `None` for a file without a date and a run of no file (FILE-13).
    pub fn run_own_date(&self, run: RunId) -> Option<(Nanos<i64>, sw_session_api::FileTimeSource)> {
        let session = self.shown();
        let tapes = session.tapes();
        let (_, run) = tapes.run(run)?;
        Some((run.own_date()?.at, session::own_date(run, tapes.captures().session().wall_zero())?.source))
    }

    /// Why `track` of the shown session does not record at `at`, as a sentence; `None` while it records and where the
    /// session does not know.
    pub fn why_stopped(&self, track: TrackRef, at: SessionTime) -> Option<&'static str> {
        self.shown().tapes().why_stopped(track, at).map(sw_session::Stopped::text)
    }

    /// The source `track` of the shown session waits for while it records, such as `pw0 · uart[0].received`.
    pub fn waits_for(&self, track: TrackRef) -> Option<String> {
        self.shown().tapes().waits_for(track)
    }

    /// Where run `run` of the shown session starts and ends; `None` for a run it does not list, or one still written.
    /// The timeline glides to an imported file's run so (FILE-5).
    pub fn run_span(&self, run: RunId) -> Option<(SessionTime, SessionTime)> {
        let session = self.shown();
        let tapes = session.tapes();
        let (_, run) = tapes.run(run)?;
        Some((run.start(), run.end()?))
    }

    /// Whether the shown session holds a dated run, by its file or its device (FILE-13): its timeline folds long gaps.
    pub fn dated(&self) -> bool {
        let session = self.shown();
        let tapes = session.tapes();
        let wall_zero = tapes.captures().session().wall_zero();
        tapes
            .list()
            .iter()
            .flat_map(sw_session::Tape::runs)
            .any(|run| session::run_date(run, wall_zero).is_some())
    }

    /// Seconds of a gap without data from which the timeline of a dated session folds it: `session.fold_from`.
    pub fn fold_from(&self) -> ww_si::Secs<u32> {
        locked(&self.process.tape_settings).fold_from
    }

    /// The shown session's name: its project's, or the name it was made with, such as `untitled`.
    pub fn session_name(&self) -> String {
        self.shown().info().name.into_inner()
    }

    /// Whether a capture of any open session records, such as for the app to ask before a restart (PLAT-48).
    pub fn any_records(&self) -> bool {
        self.process.records()
    }

    /// The open sessions a quit asks about first, as they have unsaved changes, or waits for, as a save of them runs
    /// (PLAT-8); oldest first.
    pub fn unfinished(&self) -> Vec<Unfinished> {
        quitting::unfinished(&self.process)
    }

    /// Ends every open session as the process quits, once (PLAT-8): its recording and runs end, the jobs that write to
    /// its store are asked to stop, and its file closes with its final index, each run on its tape. An untitled project
    /// with something in it spills to the untitled folder first. Waits for a save or a spill that runs, and for another
    /// quit. What is remembered of the devices and not in its file yet is written too. What fails is logged.
    pub fn quit(&self) {
        quitting::quit(&self.process);
        self.process.keeper.write_rest();
    }

    /// The files on disk of the open projects, the oldest session first: of an untitled one the file in the untitled folder,
    /// once it has one. After [Self::quit] these are the ones the next start can open again (PLAT-85).
    pub fn project_files(&self) -> Vec<PathBuf> {
        project_files(&self.process)
    }

    /// Whether a layout set as text can be undone, and the layout as it came can show again (PLAT-9).
    pub fn layout_text_ways(&self) -> sw_layout_commands::text::TextWays {
        locked(&self.process.layout_texts).ways()
    }

    /// Whether the shown session records: the timeline follows its time while it does. Takes no lock of the session.
    pub fn records(&self) -> bool {
        self.shown().recording().load(Ordering::Acquire)
    }

    /// The store the shown session's tapes are written to, for the timeline to read.
    pub fn captures(&self) -> Captures {
        self.shown().tapes().captures().clone()
    }

    /// The open chart tiles, which commands open and set (TL-375).
    pub fn chart_board(&self) -> &sw_chart_board::Board {
        &self.process.chart_board
    }

    /// What the Packets panels that are about to open show, left by `net.open` (NET-7).
    pub fn packet_panels(&self) -> &sw_net::Panels {
        &self.process.packet_panels
    }

    /// Where the Camera view takes the pictures of frames from (CAM-2): none until something that decodes is set there.
    pub fn camera_pictures(&self) -> &sw_camera::PictureSource {
        &self.process.camera_pictures
    }

    /// The open charts of tables, which commands open and set (DATA-21); a clone is the same board.
    pub fn table_board(&self) -> Arc<sw_chart_board::Board<sw_chart_board::TableSpec>> {
        Arc::clone(&self.process.table_board)
    }

    /// How the items of each type the app knows are told as text: by the timeline as by `capture.items` (AI-20).
    pub fn describers(&self) -> &Arc<Describers> {
        &self.process.describers
    }

    /// The layout of the timeline the window shows, the bytes of an eventfull `Layout`; `None` for a project that keeps
    /// none yet. A comparison (PLAT-32) always has one.
    pub fn view_layout(&self) -> Option<Vec<u8>> {
        self.shown().tapes().view_layout()
    }

    /// How many times the tapes a window shows moved: to another store, as a project opened, was saved under a new
    /// name or closed, or to another session as the focus or a window's connection moved. A reader of
    /// [Self::captures] reads it again when this moves. Takes no lock.
    pub fn stores(&self) -> u64 {
        self.process.counts.shown.load(Ordering::Acquire)
    }

    /// Keeps the saved layouts, the saved I2C lists, what is remembered of each device and serial port, how each agent's
    /// tile was started and what the person always allows agents in `folders`, and confines an agent's layout files to its layouts folder.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn use_folders(&self, folders: sw_paths::Folders) {
        self.remember_in(folders.sources());
        self.process.agents.keep_in(folders.agents());
        *locked(&self.process.terminals) = Some(folders.terminals());
        let wall_zero = sw_api_types::WallTime::new(ww_si::Nanos::new(self.process.clock.wall_zero().0));
        self.process.actors.keep_in(&folders.allowed_agents(), wall_zero);
        self.process.agents.keep_projects_in(folders.projects());
        *locked(&self.process.files) = Some(Arc::new(sw_layout_commands::layouts::Files::new(folders)));
    }

    /// The file that keeps the settings of each serial port a terminal opened (UART-6); `None` for a session in memory.
    pub fn terminals_file(&self) -> Option<std::path::PathBuf> {
        #[cfg(not(target_arch = "wasm32"))]
        return locked(&self.process.terminals).clone();
        #[cfg(target_arch = "wasm32")]
        None
    }

    /// The folders the films of the person and those of agents are written to (PLAT-82); `None` for a session in memory.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn video_folders(&self) -> Option<[std::path::PathBuf; 2]> {
        let folders = locked(&self.process.folders).clone()?;
        Some([folders.videos(), folders.agent_videos()])
    }

    /// Opens and saves projects through `files`, the page the process runs in, where it has no folders (PLAT-6).
    pub fn use_page_files(&self, files: Arc<dyn PageFiles>) {
        *locked(&self.process.page_files) = Some(files);
    }

    /// Lets a layout arrange the app shell through `arranger`: a save asks it for the arrangement, a load hands the
    /// layout's to it.
    pub fn use_arranger(&self, arranger: Arc<dyn Arranger>) {
        *locked(&self.process.arranger) = Some(arranger);
    }

    /// Lets the `scripts` commands check and run texts in `language`, for a person as `settings` say (SCR-1).
    pub fn use_scripts(&self, language: Arc<dyn sw_script::Language>, settings: sw_settings::ScriptsSettings) {
        self.process.scripts.use_language(language, settings);
        self.process.looks.moved();
        self.process.lane_filters.moved();
    }

    /// What this system does not close to a script, shown where one is started; `None` when there is nothing to say.
    #[must_use]
    pub fn scripts_stay_open(&self) -> Option<String> {
        self.process.scripts.language().and_then(|language| language.stays_open())
    }

    /// Why this app writes, checks and runs no script; `None` when it does.
    #[must_use]
    pub fn no_scripts(&self) -> Option<&'static str> {
        self.process.scripts.language().is_none().then_some(sw_scripts::NO_LANGUAGE)
    }

    /// Lets the `updates` commands act on the app's releases through `updater` (PLAT-48).
    pub fn use_updater(&self, updater: Arc<dyn Updater>) {
        *locked(&self.process.updater) = Some(updater);
    }

    /// Lets the `share` commands share projects by link through `sharer` (SHR-1).
    pub fn use_sharer(&self, sharer: Arc<dyn crate::ports::share::Sharer>) {
        *locked(&self.process.sharer) = Some(sharer);
    }

    /// Lets the `firmware` commands update devices through `updater` (DEV-4).
    pub fn use_firmware_updater(&self, updater: Arc<dyn sw_dfu::FirmwareUpdater>) {
        self.process.firmware.use_updater(updater);
    }

    /// Sets the kinds of widget the app has, which `layouts.open_widget` opens.
    pub fn set_widget_kinds(&self, kinds: impl IntoIterator<Item = String>) {
        locked(&self.process.layout).set_kinds(kinds);
    }

    /// Sets what `actor` does in the session shown, as a face sees it from the actor's calls, and tells the callers
    /// that follow the presence there.
    ///
    /// # Errors
    ///
    /// [ViewError::Limit] when as many other actors are present as the view holds.
    pub fn set_activity(&self, actor: sw_api_types::ActorId, activity: ActivityOwned) -> Result<(), ViewError> {
        let session = self.shown();
        session.view().set_activity(actor, activity)?;
        session.publish_presence();
        Ok(())
    }

    /// Takes the presets of the bursts lanes from the app's `settings`: what `session.analyses.presets` lists, at most
    /// [sw_analyses_api::PRESETS_MAX]. Those it leaves out are named with why.
    pub fn use_bursts_presets(&self, settings: &sw_settings::BurstsSettings) -> Vec<PresetLeftOut> {
        let (taken, left_out) = sw_jobs::bursts::presets(settings);
        *locked(&self.process.analysis_presets) = taken;
        self.process.note(ChangeKind::Jobs);
        left_out
    }

    /// Finds the API snapshots that the bundle of a track's items leaves out with `resolver`: a rate's filter on a
    /// field of a quantity type needs them (TL-17). Without one, such a filter is refused.
    pub fn set_snapshots(&self, resolver: &'static ww_snapshots::Resolver) {
        *locked(&self.process.snapshots) = Some(resolver);
    }

    /// What finds the API snapshots that the bundle of a track's items leaves out: the one [Self::set_snapshots] gave,
    /// if any. The start page's demo reads its CAN frames' fields with it (PLAT-61).
    pub fn snapshots(&self) -> Option<&'static ww_snapshots::Resolver> {
        *locked(&self.process.snapshots)
    }

    /// Has exported files name `version` of the app as their writer, not the one built. A test that shows a file or its size
    /// gives a fixed one, so a release changes nothing in it.
    pub fn set_app_version(&self, version: &str) {
        version.clone_into(&mut locked(&self.process.app_version));
    }

    /// Takes the definitions of the types the app knows by itself (PLAT-77): the timeline shows a type by them where
    /// the project's file has only its name.
    pub fn set_known_types(&self, known: &'static ww_snapshots::Set) {
        *locked(&self.process.known_types) = Some(known);
    }

    /// The decoders of the items of every type the app knows, for a lane and for a question over the project.
    pub fn item_decoders(&self) -> sw_reader::Decoders {
        self.process.item_decoders()
    }

    /// [Self::item_decoders] for the lanes of the session shown: a track with a look is shown by it (SCR-12). To be asked
    /// again at another [Self::looks_revision].
    pub fn lane_decoders(&self) -> sw_reader::Decoders {
        crate::session::lane_decoders(&self.process, &self.shown())
    }

    /// Another number after each choice of the lanes of a split track, in any session (TL-381).
    pub fn splits_made(&self) -> u64 {
        self.process.lanes.splits.revision()
    }

    /// The lanes chosen for split tracks of the session shown after `seen`, an earlier [Self::splits_made], for a timeline to
    /// take into its layout, and that number now.
    pub fn splits_since(&self, seen: u64) -> (u64, Vec<(TrackId, sw_lane_split::Choice)>) {
        self.process.lanes.splits.since(self.focused(), seen)
    }

    /// The fields put into lanes and on axes in the project shown (TL-383).
    pub fn fields_shown(&self) -> sw_session::FieldsShown {
        sw_session::fields_shown(self.shown().tapes().captures())
    }

    /// Another number once a track may be shown by another look than [Self::lane_decoders] gave.
    pub fn looks_revision(&self) -> u64 {
        self.process.looks.revision()
    }

    /// Runs `wake` after each answer of a look and each new [Self::looks_revision], until what it returns is dropped.
    pub fn on_looks(&self, wake: sw_looks::Wake) -> sw_looks::Listening {
        self.process.looks.listen(wake)
    }

    /// The filters of the lanes of the session shown, each with what was judged so far (TL-380). It reads no store and waits for
    /// no judging, so a window asks it with every frame.
    pub fn lane_filters(&self) -> Vec<(TrackId, sw_lane_filter::LaneState)> {
        let session = self.shown();
        crate::session::lane_filters_of(&self.process, &session).states(session.id)
    }

    /// Has the lane of `track` of the session shown filtered by `text` until what this returns is dropped, as while a person types
    /// it. The project keeps nothing of it: `session.lane_filters.set` does that once the text is whole.
    pub fn try_filter(&self, track: TrackId, text: String) -> sw_lane_filter::TriedFilter {
        self.process.lane_filters.try_text(self.shown().id, track, text)
    }

    /// Whether the project shown keeps a filter of the lane of `track`; one only tried is not kept.
    pub fn keeps_filter(&self, track: TrackId) -> bool {
        self.shown().tapes().lane_filters().contains_key(&track)
    }

    /// The keep rules of the session shown, each with what the track holds (REC-27). It reads the store's counts, so a window asks it
    /// some times a second, not with every frame.
    pub fn keep_rules(&self) -> Vec<sw_session_api::KeepRuleInfoOwned> {
        crate::session::keep_rules_of(&self.shown())
    }

    /// Why `track` of the session shown takes no keep rule, in words; `None` when it takes one.
    pub fn no_keep_rule(&self, track: TrackId) -> Option<&'static str> {
        let captures = self.shown().tapes().captures().clone();
        crate::session::lacks_keep_rule(&captures, track).unwrap_or(Some("the lane has no recording yet"))
    }

    /// The decoders attached that read `track` of the session shown, by name: a keep rule holds its data around their errors.
    pub fn keep_readers(&self, track: TrackId) -> Vec<String> {
        crate::session::keep_readers_of(self.shown().tapes().captures(), track)
    }

    /// What `track` of the session shown is called; `None` for one it does not have.
    pub fn track_label(&self, track: TrackId) -> Option<String> {
        let store = Arc::clone(self.shown().tapes().captures().store());
        let lane = sw_chart_tracks::lane_of(&store, track)?;
        store.described(lane.run).ok()?.track_by_id(track).map(|def| def.label.clone())
    }

    /// The tracks that decoders made in the session shown, each with its decoder and name.
    pub fn decoded_tracks(&self) -> Vec<(TrackId, String)> {
        crate::session::decoded_tracks(self.shown().tapes().captures())
    }

    /// The recorded tracks of the session shown, each with its name: a script can wait for an item of one (SCR-15). It reads
    /// what every run holds, so a window asks it once, not with every frame.
    pub fn recorded_tracks(&self) -> Vec<(TrackId, String)> {
        crate::session::recorded_tracks(&self.shown().tapes())
    }

    /// Has the filters of the session shown judge what lies in `range` first: the window shows it.
    pub fn filters_look_first(&self, range: &Range<Tick>) {
        self.process.lane_filters.look_first(self.shown().id, range);
    }

    /// Has the filter of the lane of `track` judge the items `again` of `run` again.
    pub fn filter_again(&self, (track, run): (TrackId, RunId), again: sw_lane_filter::Again) {
        self.process.lane_filters.judge_again(self.shown().id, (track, run), again);
    }

    /// What a filter of the lane of `track` may name, in the session shown. It reads the first items of the track, so a
    /// window asks it off its drawing thread.
    ///
    /// # Errors
    ///
    /// Why the lane takes no filter, in words.
    pub fn filter_fields(&self, track: TrackId) -> Result<sw_lane_filter::Fields, String> {
        crate::session::filter_fields_of(&self.process, &self.shown(), track).map_err(|error| error.to_string())
    }

    /// What a filter track of the events of `track` may be made by, in the session shown: their fields that read as numbers, as
    /// `capture.fields` lists them. It may read the first items of the track, so a window asks it off its drawing thread.
    ///
    /// # Errors
    ///
    /// Why no filter track is made of them, in words.
    pub fn range_fields(&self, track: TrackId) -> Result<sw_lane_filter::Fields, String> {
        let session = self.shown();
        let store = Arc::clone(session.tapes().captures().store());
        let events = sw_jobs::rate::events_of(&store, track).ok_or("the lane holds no events")?;
        let fields = sw_jobs::fields::of(&*session, events).map_err(|error| error.to_string())?;
        if fields.is_empty() {
            return Err(NO_RANGE.to_owned());
        }
        let offered = fields.iter().map(|field| {
            if field.is_flag {
                sw_lane_filter::Offered::flag(&field.name)
            } else {
                sw_lane_filter::Offered::number(&field.name, &field.unit)
            }
        });
        Ok(sw_lane_filter::Fields::numbers(offered.collect()))
    }

    /// Reads `text` as the filter of a new track of what it matches, by the `fields` of the events.
    ///
    /// # Errors
    ///
    /// Where it is wrong and why, also for a filter that no analysis takes.
    pub fn check_filter_track(&self, fields: &sw_lane_filter::Fields, text: &str) -> Result<(), sw_filter::FilterError> {
        fields.check_track(text, self.process.scripts.language().as_deref())
    }

    /// Reads `text` as a filter over `fields`, as `session.lane_filters.set` would.
    ///
    /// # Errors
    ///
    /// Where it is wrong and why.
    pub fn check_filter(&self, fields: &sw_lane_filter::Fields, text: &str) -> Result<(), sw_filter::FilterError> {
        fields.check(text, self.process.scripts.language().as_deref())
    }

    /// The analysis that makes a track of the items that `text` matches, by the `fields` of their track.
    ///
    /// # Errors
    ///
    /// Why none does, for a person.
    pub fn filter_as_track(&self, fields: &sw_lane_filter::Fields, text: &str) -> Result<sw_lane_filter::Keep, &'static str> {
        fields.as_track(text, self.process.scripts.language().as_deref())
    }

    /// Runs `wake` after each new result of a filter, until what it returns is dropped.
    pub fn on_filters(&self, wake: sw_looks::Wake) -> sw_looks::Listening {
        self.process.lane_filters.listen(wake)
    }

    /// The looks of the project shown by name, each with whether it waits for a first Run, and which one `track` has.
    pub fn looks_for(&self, track: TrackId) -> (Vec<sw_script_api::ScriptInfoOwned>, Option<sw_script_api::ScriptId>) {
        let session = self.shown();
        let scripts = self.process.scripts.of_use(session.id, sw_script_api::ScriptUse::Look);
        let chosen = session.tapes().looks().get(&track).copied();
        (scripts, chosen.map(sw_script_api::ScriptId))
    }

    /// The definitions [Self::set_known_types] gave, if any.
    pub fn known_types(&self) -> Option<&'static ww_snapshots::Set> {
        *locked(&self.process.known_types)
    }

    /// Acts that could not be written because the tapes were full, in every session.
    pub fn unrecorded(&self) -> u64 {
        self.process.counts.unrecorded.load(Ordering::Relaxed)
    }
}

/// The files on disk of the projects open in `process`, the oldest session first.
pub(crate) fn project_files(process: &Process) -> Vec<PathBuf> {
    let file = |session: Arc<crate::state::Session>| {
        let open = locked(&session.project);
        let project = open.as_ref()?;
        project.saved_file().or(project.scratch()).map(Path::to_path_buf)
    };
    process.sessions().into_iter().filter_map(file).filter(|file| file.exists()).collect()
}
