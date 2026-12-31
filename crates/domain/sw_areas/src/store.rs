//! The areas kept (PLAT-79): each with its picture, who holds it and the agents that got it.
//!
//! What takes an area holds it ([AreaHold]): the selection, a comment being written, a report. An agent's link holds it
//! too, as long as that program runs. The last hold gone, the area is forgotten.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use sw_agent::{AgentRun, TileId};
use sw_api_types::{AreaId, AreaOwned, SessionId, TileNumber, TimeRange, TrackRef, cut_list, cut_text};
use sw_areas_api::{AREAS_MAX, AreaInfoOwned};
use sw_picture_api::PictureOwned;
use sw_session_host::lock::locked;
use sw_tiling::{CameraLeave, TileSeen, Viewer};
use sw_view_api::LinkId;

/// Most bytes the pictures of the kept areas have together: past it the oldest that agents alone hold go.
pub const AREA_BYTES_MAX: usize = 32 * 1024 * 1024;

/// There is no room for one more area: what the app itself holds takes it all, and none of that is dropped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AreaNoRoom;

impl core::fmt::Display for AreaNoRoom {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("the areas in use take all the room: finish the comment or the report on one, or stop one that waits for an agent")
    }
}

impl core::error::Error for AreaNoRoom {}

/// The pictures of an area, all of one frame.
#[derive(Debug, Clone, PartialEq)]
pub struct AreaPictures {
    /// As the person saw it, passwords blank: for a comment, and for an agent that sees every tile on it.
    pub shown: Arc<PictureOwned>,
    /// For any other agent; `None` when no tile on it is closed to one.
    pub for_agents: Option<ForAgents>,
    /// `shown` for an agent that may not see the cameras on it; `None` when none is.
    pub no_cameras: Option<NoCameras>,
    /// For a bug report; `None` where the app made none.
    pub for_report: Option<Arc<ReportPngs>>,
}

/// A picture with the frames of its cameras blank (CAM-3).
#[derive(Debug, Clone, PartialEq)]
pub struct NoCameras {
    /// The projects of the cameras on it; `None` for one of no project.
    pub of: Vec<Option<SessionId>>,
    /// The picture.
    pub picture: Arc<PictureOwned>,
}

/// What an agent gets of an area that shows a tile it does not see by itself: a terminal, or a tile of no project.
#[derive(Debug, Clone, PartialEq)]
pub struct ForAgents {
    /// The tiles closed to some agent.
    pub closed: Vec<TileSeen>,
    /// The picture with all of them blank and nothing of them in its texts.
    pub picture: Arc<PictureOwned>,
    /// The same for one that may not see the cameras on it either; `None` when none is.
    pub no_cameras: Option<NoCameras>,
}

/// The pictures a report of an area may show, as PNG files: one for each setting of its two switches (PLAT-80). A widget
/// that did not say what it holds counts as a terminal.
#[derive(Debug, Clone, PartialEq)]
pub struct ReportPngs {
    /// With recorded data, terminals blank.
    pub recorded: Vec<u8>,
    /// Recorded data and terminals blank.
    pub neither: Vec<u8>,
    /// With terminals, recorded data blank.
    pub terminals: Vec<u8>,
    /// With both.
    pub both: Vec<u8>,
}

impl From<Arc<PictureOwned>> for AreaPictures {
    fn from(shown: Arc<PictureOwned>) -> Self {
        Self { shown, for_agents: None, no_cameras: None, for_report: None }
    }
}

impl AreaPictures {
    /// How many bytes they have together.
    fn bytes(&self) -> usize {
        let for_report = self.for_report.as_ref().map_or(0, |pngs| {
            let all = [&pngs.recorded, &pngs.neither, &pngs.terminals, &pngs.both];
            all.iter().map(|png| png.len()).sum()
        });
        let blank = |some: &Option<NoCameras>| some.as_ref().map_or(0, |some| some.picture.png.len());
        let for_agents = self.for_agents.as_ref();
        let for_agents = for_agents.map_or(0, |some| some.picture.png.len() + blank(&some.no_cameras));
        self.shown.png.len() + blank(&self.no_cameras) + for_agents + for_report
    }
}

/// An area as it was when the person drew it.
#[derive(Debug, Clone, PartialEq)]
pub struct AreaKept {
    /// What it is and what lay under it.
    pub area: AreaOwned,
    /// Its picture.
    pub picture: Arc<PictureOwned>,
    /// Its picture with the cameras on it blank; `None` when none is.
    pub no_cameras: Option<NoCameras>,
    /// Its pictures for a bug report. No command answers with them.
    pub for_report: Option<Arc<ReportPngs>>,
}

impl AreaKept {
    /// Its picture for one who sees the cameras that `leave` says.
    pub fn picture_for(&self, leave: CameraLeave) -> &PictureOwned {
        self.blank_for(leave).unwrap_or(&self.picture)
    }

    /// It with what [Self::picture_for] shows told beside it.
    pub fn area_for(&self, leave: CameraLeave) -> AreaOwned {
        let mut area = self.area.clone();
        if let Some(blank) = self.blank_for(leave) {
            area.about = blank.about.clone();
        }
        area
    }

    /// The picture with its cameras blank, for one who does not see all of them.
    fn blank_for(&self, leave: CameraLeave) -> Option<&PictureOwned> {
        let blank = self.no_cameras.as_ref().filter(|blank| !blank.of.iter().all(|of| leave.sees(*of)))?;
        Some(&blank.picture)
    }
}

/// The part of an area an agent gets that does not see every tile on it.
struct Reduced {
    closed: Vec<TileSeen>,
    kept: Arc<AreaKept>,
}

impl Reduced {
    /// `whole` with nothing of the tiles closed to an agent. What is in no known tile stays out too.
    fn of(whole: &AreaKept, ForAgents { closed, picture, no_cameras }: ForAgents) -> Self {
        let is_open = |tile: &Option<TileNumber>| tile.is_some_and(|tile| closed.iter().all(|seen| seen.tile != tile));
        let widgets: Vec<_> = whole.area.widgets.iter().filter(|widget| is_open(&widget.tile)).cloned().collect();
        let area = AreaOwned {
            about: picture.about.clone(),
            widgets: cut_list(widgets),
            // a table of a closed tile may have told it
            time: None,
            ..whole.area.clone()
        };
        let kept = Arc::new(AreaKept { area, picture, no_cameras, for_report: None });
        Self { closed, kept }
    }
}

/// An agent that got an area.
#[derive(Debug, Clone)]
struct Given {
    tile: TileId,
    /// The program that got it. The next one in the same tile did not.
    run: AgentRun,
    link: LinkId,
}

/// An area with those that hold it.
struct Held {
    kept: Arc<AreaKept>,
    /// What an agent gets that does not see all of it; `None` when each agent does.
    reduced: Option<Reduced>,
    /// How large its pictures are.
    bytes: usize,
    given: Vec<Given>,
    /// The [AreaHold]s on it.
    holds: usize,
}

impl Held {
    fn id(&self) -> AreaId {
        self.kept.area.id
    }

    /// Whether something holds it: the app, or an agent that still runs.
    fn is_held(&self) -> bool {
        self.holds > 0 || self.given.iter().any(|given| given.run.is_running())
    }

    /// It as `viewer` sees it.
    fn for_viewer(&self, viewer: &Viewer) -> &Arc<AreaKept> {
        let reduced = self.reduced.as_ref().filter(|reduced| !reduced.closed.iter().all(|tile| viewer.sees(tile)));
        reduced.map_or(&self.kept, |reduced| &reduced.kept)
    }

    /// Whether `viewer` may see it.
    fn is_open_to(&self, viewer: &Viewer) -> bool {
        match viewer {
            Viewer::Allowed => true,
            Viewer::Agent { own } => self.given.iter().any(|given| Some(given.tile) == *own && given.run.is_running()),
        }
    }
}

/// What a viewer gets of an area.
#[derive(Debug, Clone, PartialEq)]
pub enum Seen {
    /// It is there and the viewer may see it.
    Open(Arc<AreaKept>),
    /// It is not the viewer's.
    Refused,
    /// No area kept has the number.
    Gone,
}

/// The areas kept, the oldest first.
#[derive(Default)]
pub struct Areas {
    kept: VecDeque<Held>,
    /// The number given last.
    drawn: u32,
}

impl Areas {
    /// Keeps `area` with its `pictures` under a number of its own, held once. The oldest that agents alone hold make room.
    fn keep(&mut self, mut area: AreaOwned, pictures: AreaPictures) -> Result<Arc<AreaKept>, AreaNoRoom> {
        let bytes = pictures.bytes();
        self.sweep();
        // looked at first: a refused area costs no agent its own
        let in_use = self.kept.iter().filter(|held| held.holds > 0);
        let (count, used) = in_use.fold((0_usize, 0_usize), |(count, used), held| (count + 1, used + held.bytes));
        if count >= AREAS_MAX || used.saturating_add(bytes) > AREA_BYTES_MAX {
            return Err(AreaNoRoom);
        }
        while self.kept.len() >= AREAS_MAX || self.bytes().saturating_add(bytes) > AREA_BYTES_MAX {
            let oldest = self.kept.iter().position(|held| held.holds == 0).ok_or(AreaNoRoom)?;
            self.kept.remove(oldest);
        }
        self.drawn = self.drawn.checked_add(1).expect("no person draws four billion areas");
        area.id = AreaId(self.drawn);
        let AreaPictures { shown, for_agents, no_cameras, for_report } = pictures;
        let kept = Arc::new(AreaKept { area, picture: shown, no_cameras, for_report });
        let reduced = for_agents.map(|for_agents| Reduced::of(&kept, for_agents));
        self.kept.push_back(Held {
            kept: Arc::clone(&kept),
            reduced,
            bytes,
            given: Vec::new(),
            holds: 1,
        });
        Ok(kept)
    }

    /// How many bytes the pictures have together.
    fn bytes(&self) -> usize {
        self.kept.iter().map(|held| held.bytes).sum()
    }

    fn get(&self, id: AreaId) -> Option<&Held> {
        self.kept.iter().find(|held| held.id() == id && held.is_held())
    }

    fn get_mut(&mut self, id: AreaId) -> Option<&mut Held> {
        self.kept.iter_mut().find(|held| held.id() == id && held.is_held())
    }

    /// Forgets the agents that ended, and the areas nothing holds.
    fn sweep(&mut self) {
        self.kept.retain_mut(|held| {
            held.given.retain(|given| given.run.is_running());
            held.is_held()
        });
    }

    /// One more hold on area `id`; whether it is kept.
    fn hold(&mut self, id: AreaId) -> bool {
        let held = self.get_mut(id);
        held.map(|held| held.holds = held.holds.saturating_add(1)).is_some()
    }

    /// One hold on area `id` less.
    fn let_go(&mut self, id: AreaId) {
        if let Some(held) = self.get_mut(id) {
            held.holds = held.holds.saturating_sub(1);
        }
        self.sweep();
    }

    /// Area `id`, whoever looks.
    pub fn kept(&self, id: AreaId) -> Option<Arc<AreaKept>> {
        self.get(id).map(|held| Arc::clone(&held.kept))
    }

    /// Area `id` as `viewer` would see it once it is given to them.
    pub fn as_given(&self, id: AreaId, viewer: &Viewer) -> Option<Arc<AreaKept>> {
        self.get(id).map(|held| Arc::clone(held.for_viewer(viewer)))
    }

    /// Whether area `id` of the project of `session` is kept.
    pub fn has(&self, session: SessionId, id: AreaId) -> bool {
        self.get(id).is_some_and(|held| held.kept.area.project == Some(session))
    }

    /// Area `id` for `viewer`.
    pub fn seen(&self, id: AreaId, viewer: &Viewer) -> Seen {
        match self.get(id) {
            None => Seen::Gone,
            Some(held) if held.is_open_to(viewer) => Seen::Open(Arc::clone(held.for_viewer(viewer))),
            Some(_) => Seen::Refused,
        }
    }

    /// The areas `viewer` may see, the newest first.
    pub fn list(&self, viewer: &Viewer) -> Vec<AreaInfoOwned> {
        let open = self.kept.iter().rev().filter(|held| held.is_held() && held.is_open_to(viewer));
        open.map(|held| {
            let area = &held.for_viewer(viewer).area;
            let is_shown = |given: &&Given| {
                let is_theirs = match viewer {
                    Viewer::Allowed => true,
                    Viewer::Agent { own, .. } => Some(given.tile) == *own,
                };
                is_theirs && given.run.is_running()
            };
            AreaInfoOwned {
                area: area.id,
                project: area.project,
                title: cut_text(area.about.title.as_str()),
                tool: area.tool,
                time: area.time,
                links: cut_list(held.given.iter().filter(is_shown).map(|given| given.link)),
            }
        })
        .collect()
    }

    /// Notes that the program `run` in `tile` got area `id` as `link`, which holds it as long as that program runs.
    pub fn given(&mut self, id: AreaId, (tile, run): (TileId, AgentRun), link: LinkId) {
        if let Some(held) = self.get_mut(id) {
            held.given.retain(|given| given.tile != tile);
            held.given.push(Given { tile, run, link });
        }
    }

    /// Takes area `id` back from the agent in `from`, or from every agent.
    pub fn take_back(&mut self, id: AreaId, from: Option<TileId>) {
        if let Some(held) = self.get_mut(id) {
            held.given.retain(|given| from.is_some_and(|from| given.tile != from));
        }
        self.sweep();
    }

    /// When area `id` was in the time of its project, and on which tracks; `None` for one over no timeline.
    pub fn spot(&self, id: AreaId) -> Option<(TimeRange, Vec<TrackRef>)> {
        let area = &self.get(id)?.kept.area;
        let mut timelines = area.about.timelines.iter().filter(|timeline| Some(timeline.project) == area.project);
        let (timeline, range) = timelines.find_map(|timeline| Some((timeline, timeline.range?)))?;
        let tracks = timeline.tracks.iter().flat_map(|seen| seen.track.iter().copied()).collect();
        Some((range, tracks))
    }

    /// Forgets the areas of `session`, which closed.
    pub fn forget(&mut self, session: SessionId) {
        self.kept.retain(|held| held.kept.area.project != Some(session));
    }
}

/// A hold on an area: it is kept at least as long as this lives, unless its project closes.
pub struct AreaHold {
    areas: Arc<Mutex<Areas>>,
    kept: Arc<AreaKept>,
}

impl AreaHold {
    /// Keeps `area` with its `pictures`: `area` gets a number of its own.
    pub fn new(areas: &Arc<Mutex<Areas>>, area: AreaOwned, pictures: AreaPictures) -> Result<Self, AreaNoRoom> {
        let kept = locked(areas).keep(area, pictures)?;
        Ok(Self { areas: Arc::clone(areas), kept })
    }

    /// Holds area `id`; `None` when it is not kept.
    pub fn on(areas: &Arc<Mutex<Areas>>, id: AreaId) -> Option<Self> {
        let mut all = locked(areas);
        let kept = all.kept(id).filter(|_| all.hold(id))?;
        drop(all);
        Some(Self { areas: Arc::clone(areas), kept })
    }

    /// Its number.
    pub fn id(&self) -> AreaId {
        self.kept.area.id
    }

    /// The area with its picture.
    pub fn kept(&self) -> &Arc<AreaKept> {
        &self.kept
    }
}

impl Clone for AreaHold {
    fn clone(&self) -> Self {
        locked(&self.areas).hold(self.id());
        Self { areas: Arc::clone(&self.areas), kept: Arc::clone(&self.kept) }
    }
}

impl core::fmt::Debug for AreaHold {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_tuple("AreaHold").field(&self.id()).finish()
    }
}

impl Drop for AreaHold {
    fn drop(&mut self) {
        locked(&self.areas).let_go(self.kept.area.id);
    }
}
