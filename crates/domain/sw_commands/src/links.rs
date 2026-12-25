//! The links of each session (AI-28): `sw:12` in an agent's answer leads to a target of the project.
//!
//! A link lives as long as its session is open: an agent that goes on in a later run makes new ones. Whether its target
//! is still there is looked up each time it is asked, so an undo brings a link back.
//!
//! The sessions number their links together, so a number leads into one project wherever an agent writes it, and never comes twice.
//!
//! A chip shows what was found last ([Commands::link_card]), as it is painted each frame.
//!
//! A link made in a comparison (PLAT-32) keeps its number there. Its target is looked up in the compared project that
//! holds it, and shown in the comparison's time.

mod card;
mod followed;
mod led;
mod text;

pub use card::LinkCard;
pub use followed::Followed;
pub(crate) use led::{Led, led};
pub(crate) use text::short;

use crate::Commands;
use crate::process::Process;
use crate::state::Session;
use std::collections::HashMap;
use std::sync::Arc;
use sw_api_types::{
    EntryRef, ItemRef, LimitError, LookupError, RoleOwned, RunId, SELECTION_MAX, SelectionOwned, SessionId, SessionTime, SourceRefOwned,
    TRACKS_SHOWN_MAX, TargetOwned, TimeRange, TrackRef, WidgetRefOwned, WidgetSourceOwned,
};
use sw_capture::eventfull_store::{ItemTimes, RunSnapshot};
use sw_capture::{Captures, Tick};
use sw_layouts::{LayoutsError, Source};
use sw_session::{Cursor, Mover, Tapes};
use sw_session_api::{ChangeKind, UserItemInfoOwned};
use sw_session_host::calls::{invalid, wrong_state};
use sw_session_host::lock::locked;
use sw_view_api::{LINK_TEXT_MAX, LINKS_MAX, LinkId, LinkInfoOwned, MARKER_NAME_MAX, ViewError};
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;
use ww_si::units::Item;
use ww_si::{Count, Nanos};

/// No link has the number.
pub(crate) const UNKNOWN: ViewError = ViewError::Lookup { lookup: LookupError::UnknownEntry };

/// The least the view shows around a point in time: 1 ms.
const POINT_SHOWN_MIN: i64 = 1_000_000;

/// One link.
struct Link {
    name: MaxLen<String, MARKER_NAME_MAX>,
    target: TargetOwned,
    /// What its chip shows.
    looked: card::Looked,
}

/// The links given out, by session, each with its number in rising order; at most [LINKS_MAX] a session.
#[derive(Default)]
pub(crate) struct Links {
    made: HashMap<SessionId, Vec<(LinkId, Link)>>,
    /// The number given out last, by any session.
    last: u32,
    /// How often one was followed to a selection and to a window the view held already, by session.
    again: HashMap<SessionId, (u64, u64)>,
    /// The one followed last to a place on the timeline, by session, until a timeline takes it.
    followed: HashMap<SessionId, Followed>,
}

impl Links {
    /// Forgets the links of `session`, which closed.
    pub(crate) fn forget(&mut self, session: SessionId) {
        self.made.remove(&session);
        self.again.remove(&session);
        self.followed.remove(&session);
    }

    /// The number of the link to `target`, made when there is none; `None` past [LINKS_MAX].
    fn number(&mut self, session: SessionId, link: Link) -> Option<LinkId> {
        let links = self.made.entry(session).or_default();
        if let Some((number, known)) = links.iter_mut().find(|(_, known)| known.target == link.target) {
            known.name = link.name;
            return Some(*number);
        }
        let has_room = u32::try_from(links.len()).is_ok_and(|len| len < LINKS_MAX);
        let number = LinkId(self.last.checked_add(1).filter(|_| has_room)?);
        self.last = number.0;
        links.push((number, link));
        Some(number)
    }

    /// The link of that number.
    fn get(&self, session: SessionId, link: LinkId) -> Option<&Link> {
        let links = self.made.get(&session)?;
        let at = links.binary_search_by_key(&link, |(number, _)| *number).ok()?;
        links.get(at).map(|(_, link)| link)
    }

    /// The session that gave out `link`.
    fn session_of(&self, link: LinkId) -> Option<SessionId> {
        self.made.keys().copied().find(|session| self.get(*session, link).is_some())
    }
}

/// Makes a link of the caller's session to `target`; its text with its name.
pub(crate) fn link(
    process: &Process,
    cx: &CallContext,
    target: TargetOwned,
    name: MaxLen<String, MARKER_NAME_MAX>,
) -> Result<MaxLen<String, LINK_TEXT_MAX>, CallError<ViewError>> {
    if let Some(why) = malformed(&target) {
        return Err(invalid(0, why));
    }
    if name.trim().is_empty() {
        return Err(invalid(1, "a link's name is not blank"));
    }
    let link = made(process, process.session(cx)?.id, (target, name.clone())).map_err(CallError::Api)?;
    Ok(text::long(link, name.as_str()))
}

/// Why `target` names nothing in any project; `None` for one that may.
fn malformed(target: &TargetOwned) -> Option<&'static str> {
    match target {
        TargetOwned::Range(range) | TargetOwned::Stretch { range, .. } if range.end < range.start => {
            Some("the range ends before it starts")
        }
        TargetOwned::Items { count, .. } if count.get() == 0 => Some("no item is named"),
        TargetOwned::Area { .. } => Some("the person draws an area, no caller makes one"),
        TargetOwned::Shape(_) => Some("a drawn shape is for a comment"),
        TargetOwned::Unknown(_) => Some("a kind of target this version does not know"),
        _ => None,
    }
}

/// Makes a link of `session` to the target with its name.
pub(crate) fn made(
    process: &Process,
    session: SessionId,
    (target, name): (TargetOwned, MaxLen<String, MARKER_NAME_MAX>),
) -> Result<LinkId, ViewError> {
    let look = Look::of(process, session).ok_or(ViewError::Lookup { lookup: LookupError::NoSession })?;
    look.find(&target).map_err(|lookup| ViewError::Lookup { lookup })?;
    let number = locked(&process.links).number(session, Link { name, target, looked: card::Looked::default() });
    number.ok_or(ViewError::Limit { limit: LimitError::TooMany { max: LINKS_MAX } })
}

/// What link `link` of `session` leads to; `None` for a number not given.
pub(crate) fn target_of(process: &Process, session: SessionId, link: LinkId) -> Option<TargetOwned> {
    locked(&process.links).get(session, link).map(|link| link.target.clone())
}

/// Where link `link` of `session` leads; `None` for a number not given.
pub(crate) fn linked(process: &Process, session: SessionId, link: LinkId) -> Option<LinkInfoOwned> {
    let (name, target) = {
        let links = locked(&process.links);
        let known = links.get(session, link)?;
        (known.name.clone(), known.target.clone())
    };
    let is_gone = Look::of(process, session).is_none_or(|look| look.find(&target).is_err());
    Some(LinkInfoOwned { name, target, is_gone, area: None })
}

/// Selects and shows, as `by`, the target of `link`; for a source, opens its device's view or brings the open one to the
/// front.
pub(crate) fn show(process: &Process, cx: &CallContext, by: Mover, link: LinkId) -> Result<(), CallError<ViewError>> {
    let session = process.session(cx)?;
    let target = linked(process, session.id, link).ok_or(CallError::Api(UNKNOWN))?.target;
    let look = Look::new(process, Arc::clone(&session));
    if let TargetOwned::Source(source) = target {
        look.source(&source).map_err(lookup)?;
        // Opening a view moves what the person sees: the same leave as a selection, which stays as it is.
        let may = |view: &mut sw_session::View| view.select(by, view.get().selection.clone());
        session.change_view(may).map_err(CallError::Api)?;
        return open_device(process, cx, source.role);
    }
    show_place(process, &session, by, (&look, &target))
}

/// The error of a target that is not found.
fn lookup(lookup: LookupError) -> CallError<ViewError> {
    CallError::Api(ViewError::Lookup { lookup })
}

/// Selects and shows, as `by`, the place of `target` on the timeline, puts the playhead at a moment, and asks the app to
/// bring the timeline to the front.
fn show_place(process: &Process, session: &Session, by: Mover, (look, target): (&Look, &TargetOwned)) -> Result<(), CallError<ViewError>> {
    look.find(target).map_err(lookup)?;
    if matches!(target, TargetOwned::Area { .. }) && look.spot(target).is_err() {
        // drawn over no timeline: there is no time to show
        return Ok(());
    }
    let spot = look.spot(target).map_err(lookup)?;
    let same = session.change_view(|view| -> Result<(bool, bool), ViewError> {
        let before = view.get().clone();
        let shown = &before.visible;
        view.select(by, spot.selection())?;
        view.show(by, around(spot.range, shown.range), with_shown(&spot.tracks, &shown.tracks))?;
        if let Some(at) = spot.moment() {
            view.set_cursor(by, Cursor::Playhead, Some(at))?;
        }
        let now = view.get();
        Ok((now.selection == before.selection, now.visible.range == shown.range))
    });
    asked_again(process, session, same.map_err(CallError::Api)?);
    let followed = Followed::new(target, &spot, session.clock.now());
    locked(&process.links).followed.insert(session.id, followed);
    crate::places::reveal_timeline(process, session.id);
    // after it is kept: the timeline that reads the view on this finds it
    session.note(ChangeKind::View);
    session.publish_presence();
    Ok(())
}

/// Counts what the view of `session` was asked for though it held the `same` selection or window already: the view does
/// not change, but a timeline that went elsewhere meanwhile, such as one that follows a recording, comes back.
pub(crate) fn asked_again(process: &Process, session: &Session, same: (bool, bool)) {
    if same == (false, false) {
        return;
    }
    {
        let mut links = locked(&process.links);
        let (selection, window) = links.again.entry(session.id).or_default();
        *selection += u64::from(same.0);
        *window += u64::from(same.1);
    }
    // after the count: who reads the view on this finds it
    session.note(ChangeKind::View);
}

/// Opens the view of the device connected as `role`, or asks the app to bring the open one to the front.
fn open_device(process: &Process, cx: &CallContext, role: RoleOwned) -> Result<(), CallError<ViewError>> {
    let of = Source::Device { role: role.0.as_str().to_owned(), path: String::new() };
    let named = |instance| WidgetRefOwned {
        kind: MaxLen::new(Commands::DEVICE_VIEW.to_owned()).expect("a short kind"),
        source: Some(WidgetSourceOwned::Device(SourceRefOwned {
            role: role.clone(),
            path: MaxLen::new(String::new()).expect("empty"),
        })),
        instance,
    };
    let open = {
        let mut current = locked(&process.layout);
        let widgets = &current.layout().widgets;
        let open = widgets
            .iter()
            .find(|widget| widget.kind == Commands::DEVICE_VIEW && widget.source.as_ref() == Some(&of));
        let open = open.map(|widget| named(widget.instance));
        if open.is_none() {
            let widget = current.open_widget(Commands::DEVICE_VIEW, Some(of)).map_err(not_opened)?;
            // While the layout is held: who reads the widget from it finds its place.
            crate::places::place(process, cx, &named(widget.instance), (None, None, None))?;
        }
        open
    };
    if let Some(open) = open {
        crate::places::reveal(process, cx, open)?;
    }
    process.note(ChangeKind::Layout);
    Ok(())
}

/// Why the view of a device did not open.
fn not_opened(error: LayoutsError) -> CallError<ViewError> {
    match error {
        LayoutsError::TooMany { max } => CallError::Api(ViewError::Limit {
            limit: LimitError::TooMany { max: u32::try_from(max).unwrap_or(u32::MAX) },
        }),
        LayoutsError::UnknownKind => Error::unavailable("this app has no view of a device").into(),
        other => wrong_state(&other.to_string()),
    }
}

/// What the view shows of `range` while it shows `shown`: all of it, and around a point as much as now.
fn around(range: TimeRange, shown: TimeRange) -> TimeRange {
    let (start, end) = (range.start.raw(), range.end.raw());
    if end > start {
        return range;
    }
    let width = shown.end.raw().saturating_sub(shown.start.raw()).max(POINT_SHOWN_MIN);
    let from = start.saturating_sub(width / 2);
    span(from, from.saturating_add(width))
}

/// The tracks the view shows so that `tracks` are among them, those of `shown` after them; `None` when they are already.
fn with_shown(tracks: &[TrackRef], shown: &[TrackRef]) -> Option<Vec<TrackRef>> {
    if tracks.iter().all(|track| shown.contains(track)) {
        return None;
    }
    let others = shown.iter().filter(|track| !tracks.contains(track));
    Some(tracks.iter().chain(others).copied().take(TRACKS_SHOWN_MAX).collect())
}

/// The ticks from `start` to `end` of session time, `end` never before `start`.
fn span(start: i64, end: i64) -> TimeRange {
    let at = |nanos| SessionTime::new(Nanos::new(nanos));
    TimeRange { start: at(start), end: at(end.max(start)) }
}

/// Where a target is.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Spot {
    /// When, in the time of the session that links to it.
    pub(crate) range: TimeRange,
    /// The tracks it is on, none for a time.
    pub(crate) tracks: Vec<TrackRef>,
    /// The items it is, at most [SELECTION_MAX]; none for one that is a stretch of time or whole tracks.
    items: Vec<ItemRef>,
    /// It is its tracks from start to end, no time of them.
    is_whole: bool,
}

impl Spot {
    pub(crate) fn at(range: TimeRange) -> Self {
        Self::on(range, Vec::new())
    }

    /// `range` on `tracks`.
    pub(crate) fn on(range: TimeRange, tracks: Vec<TrackRef>) -> Self {
        Self { range, tracks, items: Vec::new(), is_whole: false }
    }

    /// When it is, for one without a length.
    fn moment(&self) -> Option<SessionTime> {
        let is_moment = !self.is_whole && self.range.start == self.range.end;
        is_moment.then_some(self.range.start)
    }

    /// The selection that is the target: its items, else its time on its tracks.
    fn selection(&self) -> SelectionOwned {
        let items: Vec<_> = self.items.iter().copied().take(SELECTION_MAX).collect();
        let tracks: Vec<_> = self.tracks.iter().copied().take(TRACKS_SHOWN_MAX).collect();
        SelectionOwned {
            range: (items.is_empty() && !self.is_whole).then_some(self.range),
            items: MaxLen::new(items).expect("cut to SELECTION_MAX"),
            tracks: MaxLen::new(tracks).expect("cut to TRACKS_SHOWN_MAX"),
        }
    }
}

/// A session in which targets are looked up. A project that cannot be read holds none of them.
struct Look<'a> {
    process: &'a Process,
    session: Arc<Session>,
    captures: Captures,
}

impl<'a> Look<'a> {
    fn new(process: &'a Process, session: Arc<Session>) -> Self {
        let captures = session.tapes().captures().clone();
        Self { process, session, captures }
    }

    /// Of session `id`; `None` once it closed.
    fn of(process: &'a Process, id: SessionId) -> Option<Self> {
        let session = process.with_sessions(|sessions| sessions.get(id).cloned())?;
        Some(Self::new(process, session))
    }

    /// Whether the project, or one it compares, holds `target`, and what it lacks when not.
    fn find(&self, target: &TargetOwned) -> Result<(), LookupError> {
        match target {
            TargetOwned::Track(track) | TargetOwned::Stretch { track, .. } => self.track(*track),
            TargetOwned::Entry(entry) => self.entry(*entry).map(drop),
            TargetOwned::Source(source) => self.source(source),
            TargetOwned::Area { area, .. } => {
                let is_kept = locked(&self.process.areas).has(self.session.id, *area);
                is_kept.then_some(()).ok_or(LookupError::UnknownItem)
            }
            others => self.spot(others).map(drop),
        }
    }

    /// Where `target` is; a source is nowhere in time.
    fn spot(&self, target: &TargetOwned) -> Result<Spot, LookupError> {
        match target {
            TargetOwned::Time(at) => Ok(Spot::at(TimeRange { start: *at, end: *at })),
            TargetOwned::Range(range) => Ok(Spot::at(*range)),
            TargetOwned::Track(track) => self.whole(*track),
            TargetOwned::Stretch { track, range } => self.stretch(*track, *range),
            TargetOwned::Item(item) => self.items(*item, Count::new(1)),
            TargetOwned::Items { first, count } => self.items(*first, *count),
            TargetOwned::Entry(entry) => self.entry_spot(*entry),
            TargetOwned::Source(_) => Err(LookupError::UnknownSource),
            TargetOwned::Area { area, .. } => locked(&self.process.areas)
                .spot(*area)
                .map(|(range, tracks)| Spot::on(range, tracks))
                .ok_or(LookupError::UnknownItem),
            TargetOwned::Shape(_) | TargetOwned::Unknown(_) => Err(LookupError::UnknownItem),
        }
    }

    /// All of `track`.
    fn whole(&self, track: TrackRef) -> Result<Spot, LookupError> {
        self.track(track)?;
        let range = self.run(track.run)?;
        Ok(Spot { tracks: vec![track], is_whole: true, ..Spot::at(range) })
    }

    /// The time `range` of `track`.
    fn stretch(&self, track: TrackRef, range: TimeRange) -> Result<Spot, LookupError> {
        self.track(track)?;
        Ok(Spot { tracks: vec![track], ..Spot::at(range) })
    }

    /// Whether a device is or was connected as the role of `source`: one unplugged keeps its role and its view.
    fn source(&self, source: &SourceRefOwned) -> Result<(), LookupError> {
        let role = source.role.0.as_str();
        let is_mounted = self.process.devices.index_of(role).is_some();
        let is_known = is_mounted || crate::hub::named(self.process).iter().any(|named| named.role == role);
        is_known.then_some(()).ok_or(LookupError::UnknownSource)
    }

    /// Run `run` from its start to its end, or to now while it is written.
    fn run(&self, run: RunId) -> Result<TimeRange, LookupError> {
        let now = self.session.clock.now();
        let tapes = self.session.tapes();
        if let Some((_, own)) = tapes.run(run) {
            return Ok(span(own.start().raw(), own.end().unwrap_or(now).raw()));
        }
        let attached = tapes.attached_run(run).ok().flatten();
        attached.map(|(start, end)| span(start.0, end.0)).ok_or(LookupError::UnknownTape)
    }

    /// Whether the run of `track` has it.
    fn track(&self, track: TrackRef) -> Result<(), LookupError> {
        let is_own = self.session.tapes().run(track.run).is_some();
        if !is_own && !matches!(self.captures.attached_store(track.run), Ok(Some(_))) {
            return Err(LookupError::UnknownTape);
        }
        self.label(track).map(drop).ok_or(LookupError::UnknownTrack)
    }

    /// The name of `track` as its lane shows it.
    fn label(&self, track: TrackRef) -> Option<String> {
        let described = self.captures.store().described(track.run).ok()?;
        let label = described.track_by_id(track.track).map(|def| def.label.clone())?;
        Some(self.captures.lane_name(track.track).unwrap_or(label))
    }

    /// The `count` items from `first`, from the start of the first to the end of the last.
    fn items(&self, first: ItemRef, count: Count<Item, u32>) -> Result<Spot, LookupError> {
        let track = TrackRef { run: first.run, track: first.track };
        self.track(track)?;
        let count = u64::from(count.get());
        let last = count
            .checked_sub(1)
            .and_then(|more| first.ordinal.checked_add(more))
            .ok_or(LookupError::UnknownItem)?;
        let (start, end) = self.times(first).ok_or(LookupError::UnknownItem)?;
        let end = if last == first.ordinal {
            end
        } else {
            self.times(ItemRef { ordinal: last, ..first }).ok_or(LookupError::UnknownItem)?.1.max(end)
        };
        let is_listed = usize::try_from(count).is_ok_and(|count| count <= SELECTION_MAX);
        let items = if is_listed {
            (first.ordinal..=last).map(|ordinal| ItemRef { ordinal, ..first }).collect()
        } else {
            Vec::new()
        };
        Ok(Spot { tracks: vec![track], items, ..Spot::at(span(start, end)) })
    }

    /// When `item` starts and ends in session time; `None` for one its track does not hold.
    fn times(&self, item: ItemRef) -> Option<(i64, i64)> {
        let own = self.session.tapes().run(item.run).map(|(_, run)| (run.place().shift.0, run.snapshot()));
        let Some((shift, written)) = own else {
            return self.captures.attached_item(item).ok()?.map(|(start, end)| (start.0, end.0));
        };
        let times = match written {
            Some(run) => self.written(&run, item),
            None => self.kept(item),
        }?;
        Some((times.start.saturating_add(shift), times.end.saturating_add(shift)))
    }

    /// The times of `item` of `run`, which the session writes.
    fn written(&self, run: &RunSnapshot, item: ItemRef) -> Option<ItemTimes> {
        let cache = self.captures.store().cache().clone();
        run.tracks.get(&item.track)?.reads(cache).ok()?.times(item.ordinal).ok()?
    }

    /// The times of `item` of a finished run of the project.
    fn kept(&self, item: ItemRef) -> Option<ItemTimes> {
        let run = self.captures.store().read_run(item.run).ok()?;
        run.events.event_reads(item.track).ok()?.times(item.ordinal).ok()?
    }

    /// Comment or marker `entry`, as the open project that holds it lists it; `None` for one of a compared project whose
    /// session closed.
    fn entry(&self, entry: EntryRef) -> Result<Option<UserItemInfoOwned>, LookupError> {
        let own = note_of(&self.session.tapes(), entry);
        if own.is_some() {
            return Ok(own);
        }
        let EntryRef::Project(at) = entry else {
            return Err(LookupError::UnknownEntry);
        };
        let attached = self.captures.attached(at.project).ok_or(LookupError::UnknownEntry)?;
        if let Some(open) = crate::compare::holder(self.process, at.project) {
            let theirs = note_of(&open.tapes(), entry);
            return theirs.map(Some).ok_or(LookupError::UnknownEntry);
        }
        attached
            .project()
            .state()
            .items
            .contains_key(&entry)
            .then_some(None)
            .ok_or(LookupError::UnknownEntry)
    }

    /// Where comment or marker `entry` is: its time and what it is on.
    fn entry_spot(&self, entry: EntryRef) -> Result<Spot, LookupError> {
        let note = self.entry(entry)?;
        let theirs = note.as_ref().and_then(|note| note.range);
        // One of a compared project counts that project's time.
        let range = match self.attached_time(entry) {
            Some(start) => {
                let length = theirs.map_or(0, |range| range.end.raw().saturating_sub(range.start.raw()));
                span(start.0, start.0.saturating_add(length))
            }
            // A comment on the whole session is on no time of it.
            None => theirs.unwrap_or_else(|| span(0, self.session.clock.now().raw())),
        };
        let mut spot = Spot::at(range);
        for target in note.iter().flat_map(|note| note.targets.iter()).flatten() {
            let track = match target {
                TargetOwned::Track(track) | TargetOwned::Stretch { track, .. } => *track,
                TargetOwned::Item(item) => {
                    spot.items.push(*item);
                    TrackRef { run: item.run, track: item.track }
                }
                TargetOwned::Items { first, .. } => TrackRef { run: first.run, track: first.track },
                _ => continue,
            };
            if !spot.tracks.contains(&track) {
                spot.tracks.push(track);
            }
        }
        Ok(spot)
    }

    /// When comment or marker `entry` of a compared project starts in the comparison's time; `None` for another.
    fn attached_time(&self, entry: EntryRef) -> Option<Tick> {
        let (project, wall) = self.captures.entry_wall(entry).ok()??;
        let members = self.captures.members().ok()?;
        let clocks = &members.iter().find(|member| member.project == project)?.clocks;
        clocks.iter().find_map(|placed| {
            let on_clock = Tick(wall.0.saturating_sub(placed.wall_zero.0));
            self.captures.on_session((placed.clock, on_clock)).ok()?
        })
    }
}

/// Comment or marker `entry` of the project of `tapes`.
fn note_of(tapes: &Tapes, entry: EntryRef) -> Option<UserItemInfoOwned> {
    let EntryRef::Project(at) = entry else { return None };
    // The page after the id before it starts with the entry, when the project holds it.
    let before = at
        .ordinal
        .checked_sub(1)
        .map(|ordinal| EntryRef::Project(sw_api_types::eventfull_core::ProjectRef { ordinal, ..at }));
    let first = tapes.user_items(before, 1).items.into_inner().into_iter().next()?;
    (first.id == entry).then_some(first)
}

impl Commands {
    /// The kind of the widget a link to a source opens: the view of a device's whole API.
    pub const DEVICE_VIEW: &str = "device-api";

    /// Where link `link` of `session` leads, looked up now, which may read the project's files; `None` for a number not given.
    pub fn link_of(&self, session: SessionId, link: LinkId) -> Option<LinkInfoOwned> {
        linked(&self.process, session, link)
    }

    /// How often the view of `session` was asked for a selection, and for a window, that it held already. Either count
    /// moves before the change of the view is told.
    pub fn shown_again(&self, session: SessionId) -> (u64, u64) {
        locked(&self.process.links).again.get(&session).copied().unwrap_or_default()
    }

    /// When `target` is in the time of `session` and the lanes it is on, looked up now, which may read the project's
    /// files; `None` for one that is gone or, as a source, in no time.
    pub fn target_place(&self, session: SessionId, target: &TargetOwned) -> Option<(TimeRange, Vec<String>)> {
        let look = Look::of(&self.process, session)?;
        let spot = look.spot(target).ok()?;
        Some((spot.range, look.labels(&spot)))
    }
}

#[cfg(test)]
mod tests {
    use super::{POINT_SHOWN_MIN, Spot, around, span, with_shown};
    use sw_api_types::{ItemRef, RunId, TrackId, TrackRef};

    const RUN: RunId = RunId { record: [1; 16], nonce: 1 };

    fn track(id: u64) -> TrackRef {
        TrackRef { run: RUN, track: TrackId(id) }
    }

    #[test]
    fn a_point_is_shown_in_the_middle_of_as_much_time_as_before() {
        assert_eq!(around(span(5_000_000, 5_000_000), span(0, 4_000_000)), span(3_000_000, 7_000_000));
        let first = around(span(0, 0), span(0, 0));
        assert_eq!(first, span(-POINT_SHOWN_MIN / 2, POINT_SHOWN_MIN / 2), "the view showed nothing");
        assert_eq!(around(span(5, 9), span(0, 4_000_000)), span(5, 9), "a stretch is shown whole");
    }

    #[test]
    fn a_link_adds_its_track_to_those_shown() {
        assert_eq!(with_shown(&[track(1)], &[track(2), track(1)]), None, "shown already");
        assert_eq!(with_shown(&[track(1)], &[track(2)]), Some(vec![track(1), track(2)]));
        assert_eq!(with_shown(&[], &[track(2)]), None, "a time is on no track");
    }

    #[test]
    fn a_target_is_selected_as_its_items_else_as_its_time() {
        let item = ItemRef { run: RUN, track: TrackId(1), ordinal: 3 };
        let on_item = Spot {
            tracks: vec![track(1)],
            items: vec![item],
            ..Spot::at(span(2, 4))
        }
        .selection();
        assert_eq!((on_item.items.into_inner(), on_item.range), (vec![item], None));
        let stretch = Spot { tracks: vec![track(1)], ..Spot::at(span(2, 4)) }.selection();
        assert_eq!((stretch.range, stretch.tracks.into_inner()), (Some(span(2, 4)), vec![track(1)]));
        let whole = Spot { tracks: vec![track(1)], is_whole: true, ..Spot::at(span(2, 4)) }.selection();
        assert_eq!(whole.range, None, "the track, no time of it");
    }
}
