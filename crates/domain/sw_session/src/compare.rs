//! A comparison (PLAT-32): a project of no runs of its own that attaches the projects it compares, lines them up and
//! keeps the layout of its view.
//!
//! The layout is eventfull's own `Layout` (crate `eventfull_view`), a user item of the project that the app puts:
//! it marks the project as a comparison. Each line-up is a map segment per clock of a project that moves
//! ([sw_capture::compare::Member]), an entry of the person that `undo` takes back.

use crate::item::{item_of, put_payload};
use crate::items::{Editor, ItemError};
use crate::stored;
use crate::tape_error::TapeError;
use crate::tapes::Tapes;
use eventfull_view::LayoutOwned;
use eventfull_view::numbers::LaneNumbers;
use std::path::Path;
use sw_api_types::eventfull_core::{self, CallOwned, EntryRef, FullVersion, ProjectId, ProjectState, TypeRefOwned, TypedItemOwned};
use sw_api_types::{RunId, TrackRef};
use sw_capture::compare::Member;
use sw_capture::{CaptureError, Captures, Tick, Ticks};
use sw_items::ITEMS_CRATE;
use sw_items::timeline::{TIMELINE_LAYOUT_MAX, TIMELINE_LAYOUT_PATH, TimelineLayoutOwned};
use sw_session_api::{AlignmentOwned, CompareError, LAYOUT_BYTES_MAX};
use ww_api::prelude::MaxLen;
use ww_api::shrink_wrap::{DeserializeShrinkWrapOwned, SerializeShrinkWrapOwned};

const _: () = assert!(
    sw_session_api::FIT_PAIRS_MAX as u64 == sw_capture::compare::FIT_PAIRS_MAX,
    "a fit takes the pairs the contract says"
);

const _: () = assert!(TIMELINE_LAYOUT_MAX == LAYOUT_BYTES_MAX, "the project's item holds any layout the command takes");

/// The crate of the layout's type.
const LAYOUT_CRATE: &str = "eventfull_view";
/// The layout's type in its crate.
const LAYOUT_PATH: &str = "Layout";
/// The name of the comparison's view in its layout.
const VIEW: &str = "compare";

/// Why a comparison could not be made, read or lined up.
#[derive(Debug)]
pub enum CompareFault {
    /// What the comparison refuses.
    Refused(CompareError),
    /// The store refused.
    Capture(CaptureError),
    /// The project refused an entry.
    Item(ItemError),
    /// The layout could not be kept.
    Layout(TapeError),
}

impl core::fmt::Display for CompareFault {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Refused(why) => write!(f, "{why}"),
            Self::Capture(_) => f.write_str("the comparison's store refused"),
            Self::Item(_) => f.write_str("the comparison's project refused an entry"),
            Self::Layout(_) => f.write_str("the comparison's layout could not be kept"),
        }
    }
}

impl core::error::Error for CompareFault {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Refused(_) => None,
            Self::Capture(e) => Some(e),
            Self::Item(e) => Some(e),
            Self::Layout(e) => Some(e),
        }
    }
}

impl From<CaptureError> for CompareFault {
    fn from(error: CaptureError) -> Self {
        Self::Capture(error)
    }
}

impl From<ItemError> for CompareFault {
    fn from(error: ItemError) -> Self {
        Self::Item(error)
    }
}

/// Attaches the project files `files` to `captures`, in order, refusing a comparison among them or two that count one
/// clock.
fn attach_all(captures: &Captures, files: &[&Path]) -> Result<Vec<Member>, CompareFault> {
    let mut members: Vec<Member> = Vec::new();
    for file in files {
        let member = sw_capture::compare::attach(captures, file)?;
        let attached = sw_capture::compare::attached(captures, member.project);
        if attached.is_some_and(|store| layout_of(&store.project().state()).is_some()) {
            return Err(CompareFault::Refused(CompareError::Nested));
        }
        let shared = members.iter().flat_map(|m| &m.clocks).any(|c| member.clocks.iter().any(|d| d.clock == c.clock));
        if shared {
            return Err(CompareFault::Refused(CompareError::SharedClock));
        }
        members.push(member);
    }
    Ok(members)
}

impl Tapes {
    /// Makes this project, which holds no runs, a comparison of the project files `files`, each project's lanes kept
    /// apart, lined up by `alignment` as the app's own entries. Returns the projects attached, in order.
    ///
    /// # Errors
    ///
    /// [CompareFault::Refused] for a comparison among them, two that count one clock, or an alignment that cannot
    /// be made; [CompareFault::Capture] when a file cannot be attached.
    pub fn compare(&mut self, files: &[&Path], alignment: &AlignmentOwned) -> Result<Vec<ProjectId>, CompareFault> {
        let captures = self.captures().clone();
        let members = attach_all(&captures, files)?;
        let mut layout = LayoutOwned::new(VIEW);
        layout.numbers = LaneNumbers::Graphs;
        for member in &members {
            layout.set_apart(member.project, true);
        }
        let bytes = layout.to_ww_bytes_owned().map_err(|e| CompareFault::Layout(TapeError::Encode(e)))?;
        self.put_layout(&bytes)?;
        for call in calls(&captures, &members, alignment)? {
            captures.store().call(call).map_err(|e| CompareFault::Capture(e.into()))?;
        }
        Ok(members.iter().map(|member| member.project).collect())
    }

    /// Whether this project is a comparison.
    pub fn compares(&self) -> bool {
        layout_of(&self.captures().store().project().state()).is_some()
    }

    /// The projects this comparison attaches, in the order they were compared: their lanes' order.
    ///
    /// # Errors
    ///
    /// [CaptureError] when the store cannot be read.
    pub fn compared(&self) -> Result<Vec<ProjectId>, CaptureError> {
        Ok(self.members()?.into_iter().map(|member| member.project).collect())
    }

    /// The attached projects in the order they were compared: the first is the one the others line up on.
    fn members(&self) -> Result<Vec<Member>, CaptureError> {
        let order = self.view_layout().map(|bytes| apart(&bytes)).unwrap_or_default();
        let mut members = sw_capture::compare::members(self.captures())?;
        members.sort_by_key(|member| order.iter().position(|apart| *apart == member.project).unwrap_or(order.len()));
        Ok(members)
    }

    /// Run `run` of a compared project from its start to its end in session time: as its tracks' items reach, or as
    /// its project's tapes list it when they hold none. `None` for a run of no compared project, or one not placed.
    ///
    /// # Errors
    ///
    /// [CaptureError::Store] when the project or the graph cannot be read.
    pub fn attached_run(&self, run: RunId) -> Result<Option<(Tick, Tick)>, CaptureError> {
        let captures = self.captures();
        if let Some(span) = sw_capture::compare::attached_span(captures, run)? {
            return Ok(Some(span));
        }
        let Some(attached) = sw_capture::compare::attached_store(captures, run)? else {
            return Ok(None);
        };
        let state = attached.project().state();
        let listed = stored::tape_items(&state)
            .iter()
            .flat_map(|(_, tape)| stored::runs_of(tape))
            .find(|at| at.run == run);
        let Some(listed) = listed else {
            return Ok(None);
        };
        let start = listed.start.get();
        let end = listed.end.map_or(start, |end| end.get().max(start));
        sw_capture::compare::attached_on_session(captures, run, (Tick(start), Tick(end)))
    }

    /// Where the first run of compared project `project` starts in session time, lined up; `None` while it has no
    /// run placed.
    ///
    /// # Errors
    ///
    /// [CaptureError::Store] when a project or the graph cannot be read.
    pub fn member_start(&self, project: ProjectId) -> Result<Option<Tick>, CaptureError> {
        let members = sw_capture::compare::members(self.captures())?;
        let Some(member) = members.iter().find(|member| member.project == project) else {
            return Ok(None);
        };
        let mut start: Option<Tick> = None;
        for run in &member.runs {
            if let Some((at, _)) = self.attached_run(*run)? {
                start = Some(start.map_or(at, |before| before.min(at)));
            }
        }
        Ok(start)
    }

    /// Where the runs of every compared project start and end together, in session time; `None` without one placed, as
    /// for no comparison.
    ///
    /// # Errors
    ///
    /// [CaptureError::Store] when a project or the graph cannot be read.
    pub fn attached_span(&self) -> Result<Option<(Tick, Tick)>, CaptureError> {
        let mut span: Option<(Tick, Tick)> = None;
        for run in sw_capture::compare::members(self.captures())?.iter().flat_map(|member| &member.runs) {
            if let Some((start, end)) = self.attached_run(*run)? {
                span = Some(span.map_or((start, end), |(s, e)| (s.min(start), e.max(end))));
            }
        }
        Ok(span)
    }

    /// The layout of this project's timeline, the bytes of an eventfull `Layout`; `None` for a project that keeps
    /// none yet. A comparison always has one.
    pub fn view_layout(&self) -> Option<Vec<u8>> {
        let state = self.captures().store().project().state();
        layout_of(&state).or_else(|| timeline_of(&state)).map(|(_, bytes)| bytes)
    }

    /// Keeps `bytes`, an eventfull `Layout`, as the layout of this project's timeline: an entry of the app's, as a
    /// tape's item is, so that `undo` takes back the person's edits alone.
    ///
    /// # Errors
    ///
    /// [CompareFault::Refused] for bytes that are no layout; [CompareFault::Layout] when the project refuses.
    pub fn set_layout(&mut self, bytes: &[u8]) -> Result<(), CompareFault> {
        if bytes.len() > LAYOUT_BYTES_MAX || LayoutOwned::from_ww_bytes_owned(bytes).is_err() {
            return Err(CompareFault::Refused(CompareError::NotLayout));
        }
        if self.compares() {
            return self.put_layout(bytes);
        }
        let layout = MaxLen::new(bytes.to_vec()).map_err(|_too_long| CompareFault::Refused(CompareError::NotLayout))?;
        let value = TimelineLayoutOwned { layout }
            .to_ww_bytes_owned()
            .map_err(|e| CompareFault::Layout(TapeError::Encode(e)))?;
        let ty = sw_items::type_ref_owned(TIMELINE_LAYOUT_PATH);
        let had = timeline_of(&self.captures().store().project().state()).map(|(id, _)| id);
        put_payload(self.captures(), had, TypedItemOwned { ty, value }).map_err(CompareFault::Layout)?;
        Ok(())
    }

    /// Puts `bytes` as the layout item, its own when there is one.
    fn put_layout(&mut self, bytes: &[u8]) -> Result<(), CompareFault> {
        let payload = TypedItemOwned { ty: layout_type(), value: bytes.to_vec() };
        let had = layout_of(&self.captures().store().project().state()).map(|(id, _)| id);
        put_payload(self.captures(), had, payload).map_err(CompareFault::Layout)?;
        Ok(())
    }

    /// Lines up the projects of this comparison anew by `alignment`: the person's entries, one per segment, each taken
    /// back by `undo`. Returns the last entry; `None` when nothing moved.
    ///
    /// # Errors
    ///
    /// [CompareFault::Refused] for no comparison or an alignment that cannot be made, [CompareFault::Item] when the
    /// project refuses an entry.
    pub fn align(&mut self, by: Editor<'_>, alignment: &AlignmentOwned) -> Result<Option<EntryRef>, CompareFault> {
        if !self.compares() {
            return Err(CompareFault::Refused(CompareError::NotComparison));
        }
        let captures = self.captures().clone();
        let members = self.members()?;
        let mut last = None;
        for call in calls(&captures, &members, alignment)? {
            last = Some(self.edit(by, |_, _| Ok(call))?);
        }
        Ok(last)
    }
}

/// The calls that line up `members` by `alignment`, the first where its own project places it.
fn calls(captures: &Captures, members: &[Member], alignment: &AlignmentOwned) -> Result<Vec<CallOwned>, CompareFault> {
    if members.len() < 2 {
        return Err(CompareFault::Refused(CompareError::TooFew));
    }
    let shifts: Vec<Ticks> = match alignment {
        AlignmentOwned::Wall | AlignmentOwned::Unknown(_) => vec![Ticks(0); members.len()],
        AlignmentOwned::Start => {
            let starts = members.iter().map(|m| sw_capture::compare::start_of(captures, m)).collect::<Result<Vec<_>, _>>()?;
            let to = starts.first().copied().flatten();
            starts
                .iter()
                .map(|start| Ticks(to.zip(*start).map_or(0, |(to, at)| to.0.saturating_sub(at.0))))
                .collect()
        }
        AlignmentOwned::Markers { markers } => marker_shifts(captures, members, markers)?,
        AlignmentOwned::Fit { reference, other } => return fit_calls(captures, members, (*reference, *other)),
    };
    Ok(members
        .iter()
        .zip(shifts)
        .flat_map(|(member, shift)| sw_capture::compare::shifted(captures, member, shift))
        .collect())
}

/// How far each of `members` moves for its marker of `markers` to sit where the first's does.
fn marker_shifts(captures: &Captures, members: &[Member], markers: &[EntryRef]) -> Result<Vec<Ticks>, CompareFault> {
    let mut walls = vec![None; members.len()];
    for marker in markers {
        let Some((project, wall)) = sw_capture::compare::entry_wall(captures, *marker)? else {
            return Err(CompareFault::Refused(CompareError::NoMarker));
        };
        let index = members.iter().position(|member| member.project == project);
        let slot = index.and_then(|index| walls.get_mut(index)).ok_or(CompareFault::Refused(CompareError::NoMarker))?;
        if slot.replace(wall).is_some() {
            return Err(CompareFault::Refused(CompareError::NoMarker));
        }
    }
    let walls: Vec<_> = walls.into_iter().collect::<Option<_>>().ok_or(CompareFault::Refused(CompareError::NoMarker))?;
    let to = walls.first().copied().ok_or(CompareFault::Refused(CompareError::TooFew))?;
    Ok(walls.iter().map(|wall| Ticks(to.0.saturating_sub(wall.0))).collect())
}

/// The calls that move the project of `other` onto that of `reference` by a fit of their events, the others where
/// their own projects place them.
fn fit_calls(captures: &Captures, members: &[Member], (reference, other): (TrackRef, TrackRef)) -> Result<Vec<CallOwned>, CompareFault> {
    let no_fit = CompareFault::Refused(CompareError::NoFit);
    let holder = |track: TrackRef| members.iter().find(|member| member.runs.contains(&track.run));
    let (Some(to), Some(moved)) = (holder(reference), holder(other)) else {
        return Err(no_fit);
    };
    if to.project == moved.project {
        return Err(no_fit);
    }
    let fitted = sw_capture::compare::fit(captures, (to, reference.run, reference.track), (moved, other.run, other.track))?;
    let fitted = fitted.ok_or(no_fit)?;
    let mut calls = Vec::new();
    for member in members {
        if member.project == moved.project {
            calls.extend(sw_capture::compare::fitted(captures, member, &fitted));
        } else {
            calls.extend(sw_capture::compare::shifted(captures, member, Ticks(0)));
        }
    }
    Ok(calls)
}

/// The projects the comparison layout `bytes` keeps apart, each with lanes of its own, in the order they were
/// compared; none for bytes that are no layout.
pub fn apart(bytes: &[u8]) -> Vec<ProjectId> {
    // The field keeps the order; `Layout::apart` gives a set ordered by id.
    LayoutOwned::from_ww_bytes_owned(bytes).map(|layout| layout.apart).unwrap_or_default()
}

/// The layout item of the project of `state` and its bytes; `None` for no comparison.
fn layout_of(state: &ProjectState) -> Option<(EntryRef, Vec<u8>)> {
    item_of(state, LAYOUT_CRATE, LAYOUT_PATH)
}

/// The timeline's layout item of the project of `state`, no comparison, and the layout's bytes; `None` for a project
/// that keeps none, or one this version cannot read.
fn timeline_of(state: &ProjectState) -> Option<(EntryRef, Vec<u8>)> {
    let (id, value) = item_of(state, ITEMS_CRATE, TIMELINE_LAYOUT_PATH)?;
    let item = TimelineLayoutOwned::from_ww_bytes_owned(&value).ok()?;
    Some((id, item.layout.to_vec()))
}

/// The type of the layout item: eventfull's `Layout` at the wire version the app reads.
fn layout_type() -> TypeRefOwned {
    let version = eventfull_core::crate_version().version;
    TypeRefOwned {
        bundle: Vec::new(),
        krate: FullVersion::new(LAYOUT_CRATE, version).make_owned(),
        path: LAYOUT_PATH.into(),
        wire: Some(eventfull_view::VERSION),
    }
}
