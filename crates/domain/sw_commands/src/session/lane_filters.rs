//! `session.lane_filters`: the filters of the lanes, which dim what does not match (TL-380).

use super::{Reply, edit_in};
use crate::decoders::{can_open, dbc};
use crate::edits::Args;
use crate::process::Process;
use crate::state::Session;
use std::sync::{Arc, Mutex, Weak};
use sw_api_types::eventfull_core::BlobRef;
use sw_api_types::{LimitError, LookupError, RunId, TrackId, TrackRef};
use sw_capture::eventfull_store::Store;
use sw_dbc::Database;
use sw_lane_filter::{Counts, Fields, LaneFilters, LaneState, Source};
use sw_script::Language;
use sw_session_api::{
    LANE_FILTER_EXAMPLES_MAX, LANE_FILTER_FIELDS_MAX, LANE_FILTER_MAX, LANE_FILTER_WHY_MAX, LANE_FILTERS_MAX, LaneFilterCount,
    LaneFilterFieldOwned, LaneFilterFieldsOwned, LaneFilterInfoOwned, SessionError,
};
use sw_session_host::calls::{cut, invalid};
use sw_session_host::host::blocking;
use sw_session_host::lock::locked;
use sw_track_reads::{Opened, Placed};
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;
use ww_si::Count;

/// The name of the work that reads what a track offers.
const TASK: &str = "sw-lane-filter";

const _: () = assert!(sw_filter::TEXT_MAX == LANE_FILTER_MAX, "a lane takes as long a filter as the language");
const _: () = assert!(sw_items::track_filter::TRACK_FILTER_MAX == LANE_FILTER_MAX, "a project keeps every filter");
const _: () = assert!(sw_lane_filter::LANES_MAX == LANE_FILTERS_MAX, "every filter of a project is at work");

/// The `lane_filters` level of `session`, as [Commands](crate::Commands) serves it.
pub struct LaneFiltersLevel<'a> {
    process: &'a Arc<Process>,
}

impl<'a> LaneFiltersLevel<'a> {
    pub(super) fn new(process: &'a Arc<Process>) -> Self {
        Self { process }
    }
}

/// Where the filters of a session read, which they do not hold open.
struct SessionSource {
    session: Weak<Session>,
    scripts: Arc<sw_scripts::Scripting>,
    /// The DBC files read, each with its path and what it was read from: a file is parsed once.
    files: Mutex<Vec<KnownFile>>,
}

/// A DBC file as it was read.
struct KnownFile {
    path: String,
    blob: BlobRef,
    database: Arc<Database>,
}

/// Most DBC files kept parsed.
const FILES_MAX: usize = 16;

impl Source for SessionSource {
    fn store(&self) -> Option<Arc<Store>> {
        let session = self.session.upgrade()?;
        let store = Arc::clone(session.tapes().captures().store());
        Some(store)
    }

    fn runs(&self, track: TrackId) -> Vec<RunId> {
        self.store().map_or_else(Vec::new, |store| sw_jobs::runs_over(&store, track))
    }

    fn open(&self, track: TrackRef) -> Result<Placed, String> {
        let session = self.session.upgrade().ok_or("the project closed")?;
        sw_track_reads::find(&*session, track).map_err(|error| error.to_string())
    }

    fn language(&self) -> Option<Arc<dyn Language>> {
        self.scripts.language()
    }

    fn database(&self, frames: TrackRef) -> Result<Option<Arc<Database>>, String> {
        let Some(session) = self.session.upgrade() else { return Ok(None) };
        let Some(path) = can_open::dbc_of(session.tapes().captures(), frames)? else {
            return Ok(None);
        };
        let store = Arc::clone(session.tapes().captures().store());
        drop(session);
        let blob = sw_data::files::find(&store, &path).map_err(|error| format!("{path}: {error}"))?;
        let mut files = locked(&self.files);
        if let Some(known) = files.iter().find(|known| known.path == path && known.blob == blob) {
            return Ok(Some(Arc::clone(&known.database)));
        }
        let bytes = dbc::bytes_of(&store, &path, dbc::DBC_MAX).map_err(|error| format!("{path}: {error}"))?;
        let database = Arc::new(sw_dbc::parse(&bytes));
        files.retain(|known| known.path != path);
        files.truncate(FILES_MAX - 1);
        files.push(KnownFile { path, blob, database: Arc::clone(&database) });
        Ok(Some(database))
    }
}

/// The filters at work, those of `session` as its project has them now.
pub(crate) fn followed<'p>(process: &'p Process, session: &Arc<Session>) -> &'p LaneFilters {
    let source = || source_of(process, session) as Arc<dyn Source>;
    let version = session.tapes().captures().store().project().version();
    process.lane_filters.follow((session.id, version), || session.tapes().lane_filters(), source);
    &process.lane_filters
}

/// Where the filters of `session` read.
pub(crate) fn source(process: &Process, session: &Arc<Session>) -> Arc<dyn Source> {
    source_of(process, session)
}

fn source_of(process: &Process, session: &Arc<Session>) -> Arc<SessionSource> {
    Arc::new(SessionSource {
        session: Arc::downgrade(session),
        scripts: Arc::clone(&process.scripts),
        files: Mutex::default(),
    })
}

/// What the items of the lane of `track` offer a filter. It reads the store: never on a thread that draws.
///
/// # Errors
///
/// A [LookupError] for a track `session` does not have; an invalid argument with the reason for one that takes no filter.
pub(crate) fn fields_of(process: &Process, session: &Arc<Session>, track: TrackId) -> Reply<Fields> {
    let store = Arc::clone(session.tapes().captures().store());
    let lookup = LookupError::UnknownTrack;
    let lane = sw_chart_tracks::lane_of(&store, track).ok_or(CallError::Api(SessionError::Lookup { lookup }))?;
    let source = source_of(process, session);
    let placed = source.open(lane).map_err(Error::internal)?;
    let opened = Opened::new(&placed).map_err(|error| Error::internal(error.to_string()))?;
    // without a file that reads, the frame's own fields are still there
    let database = Fields::has_database(&opened).then(|| source.database(lane).unwrap_or_default()).flatten();
    let fields = Fields::of(&opened, database).map_err(|error| Error::internal(error.to_string()))?;
    fields.map_err(|why| invalid(0, &why.to_string()))
}

/// The start of `text` that fits.
fn short<const MAX: usize>(text: &str) -> MaxLen<String, MAX> {
    MaxLen::new(cut(text, MAX).to_owned()).expect("cut to MAX")
}

/// The filter of `track` as the commands tell it.
fn info(track: TrackId, state: LaneState) -> LaneFilterInfoOwned {
    let count = state.result.map(|result| match result.counts {
        Counts::Items { matches, judged, unread, is_final } => LaneFilterCount::Items { matches, judged, unread, is_final },
        Counts::Stretches { matches, judged, is_final } => LaneFilterCount::Stretches { matches, judged, is_final },
    });
    LaneFilterInfoOwned {
        track,
        text: short(&state.text),
        count,
        is_slow: state.is_slow,
        fault: state.fault.map(|why| short::<LANE_FILTER_WHY_MAX>(&why)),
    }
}

impl sw_session_api::lane_filters::LaneFilters for LaneFiltersLevel<'_> {
    async fn list(&self, cx: &CallContext) -> Reply<MaxLen<Vec<LaneFilterInfoOwned>, LANE_FILTERS_MAX>> {
        let session = self.process.session(cx)?;
        let mut states = followed(self.process, &session).states(session.id);
        states.sort_by_key(|(track, _)| *track);
        let infos = states.into_iter().map(|(track, state)| info(track, state));
        Ok(MaxLen::new(infos.take(LANE_FILTERS_MAX).collect()).expect("at most LANE_FILTERS_MAX"))
    }

    async fn fields(&self, cx: &CallContext, track: TrackId) -> Reply<LaneFilterFieldsOwned> {
        let session = self.process.session(cx)?;
        let fields = self.read_fields(&session, track).await?;
        let total = Count::new(u32::try_from(fields.offered().len()).unwrap_or(u32::MAX));
        let told = fields
            .offered()
            .iter()
            .map(|field| LaneFilterFieldOwned { name: short(&field.name), about: short(&field.about) });
        let examples = fields.examples().iter().map(|text| short(text)).take(LANE_FILTER_EXAMPLES_MAX).collect();
        Ok(LaneFilterFieldsOwned {
            fields: MaxLen::new(told.take(LANE_FILTER_FIELDS_MAX).collect()).expect("at most LANE_FILTER_FIELDS_MAX"),
            total,
            examples: MaxLen::new(examples).expect("at most LANE_FILTER_EXAMPLES_MAX"),
        })
    }

    async fn set(&self, cx: &CallContext, track: TrackId, text: MaxLen<String, LANE_FILTER_MAX>) -> Reply<()> {
        let session = self.process.session(cx)?;
        if text.trim().is_empty() {
            return Err(invalid(1, "an empty text filters nothing: `session.lane_filters.clear` takes a filter off"));
        }
        let fields = self.read_fields(&session, track).await?;
        let language = self.process.scripts.language();
        fields.check(&text, language.as_deref()).map_err(|error| invalid(1, &error.to_string()))?;
        let had = session.tapes().lane_filters();
        // the same text again is no edit
        if had.get(&track).is_some_and(|had| *had == *text) {
            return Ok(());
        }
        if had.len() >= LANE_FILTERS_MAX && !had.contains_key(&track) {
            let max = u32::try_from(LANE_FILTERS_MAX).expect("the limit fits u32");
            return Err(CallError::Api(SessionError::Limit { limit: LimitError::TooMany { max } }));
        }
        edit_in(&session, cx, Args::FIRST, |tapes, by| tapes.set_lane_filter(by, track, text))?;
        self.process.lane_filters.moved();
        Ok(())
    }

    async fn clear(&self, cx: &CallContext, track: TrackId) -> Reply<()> {
        let session = self.process.session(cx)?;
        edit_in(&session, cx, Args::FIRST, |tapes, by| tapes.clear_lane_filter(by, track))?;
        self.process.lane_filters.moved();
        Ok(())
    }
}

impl LaneFiltersLevel<'_> {
    /// [fields_of], off the caller's thread.
    async fn read_fields(&self, session: &Arc<Session>, track: TrackId) -> Reply<Fields> {
        let (process, of) = (Arc::clone(self.process), Arc::clone(session));
        blocking(&*Arc::clone(&session.tasks), TASK, move || fields_of(&process, &of, track)).await?
    }
}
