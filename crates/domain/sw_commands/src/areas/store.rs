//! The areas kept (PLAT-79): each with its picture, who holds it and the agents that got it.
//!
//! What takes an area holds it ([AreaHold]): the selection, a comment being written, a report. An agent's link holds it
//! too. The last hold gone, the area is forgotten.

use crate::links::Spot;
use crate::pictures::Viewer;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use sw_agent::TileId;
use sw_api_types::{AreaId, AreaOwned, SessionId, cut_list, cut_text};
use sw_areas_api::{AREAS_MAX, AreaInfoOwned};
use sw_picture_api::PictureOwned;
use sw_session_host::lock::locked;
use sw_view_api::LinkId;

/// Most bytes the pictures of the kept areas have together: past it the oldest that agents alone hold go first.
pub const AREA_BYTES_MAX: usize = 32 * 1024 * 1024;

/// The pictures of an area, all of one frame.
#[derive(Debug, Clone, PartialEq)]
pub struct AreaPictures {
    /// As the person saw it, passwords blank: for an agent the person gives it to, and for a comment.
    pub shown: Arc<PictureOwned>,
    /// For a bug report; `None` where the app made none.
    pub for_report: Option<Arc<ReportPngs>>,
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
        Self { shown, for_report: None }
    }
}

impl AreaPictures {
    /// How many bytes they have together.
    fn bytes(&self) -> usize {
        let for_report = self.for_report.as_ref().map_or(0, |pngs| {
            let all = [&pngs.recorded, &pngs.neither, &pngs.terminals, &pngs.both];
            all.iter().map(|png| png.len()).sum()
        });
        self.shown.png.len() + for_report
    }
}

/// An area as it was when the person drew it.
#[derive(Debug, Clone, PartialEq)]
pub struct AreaKept {
    /// What it is and what lay under it.
    pub area: AreaOwned,
    /// Its picture.
    pub picture: Arc<PictureOwned>,
    /// Its pictures for a bug report. No command answers with them.
    pub for_report: Option<Arc<ReportPngs>>,
}

/// An agent that got an area.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Given {
    tile: TileId,
    link: LinkId,
}

/// An area with those that hold it.
struct Held {
    kept: Arc<AreaKept>,
    /// How large its pictures are.
    // spirit-level: allow(exact-units-plain-number) a length of slices, compared with one
    bytes: usize,
    given: Vec<Given>,
    /// The [AreaHold]s on it.
    // spirit-level: allow(exact-units-plain-number) a count of holds, as a reference count has it
    holds: usize,
}

impl Held {
    fn id(&self) -> AreaId {
        self.kept.area.id
    }

    /// Whether `viewer` may see it.
    fn is_open_to(&self, viewer: &Viewer) -> bool {
        match viewer {
            Viewer::Allowed => true,
            Viewer::Agent { session, own } => {
                self.kept.area.project == Some(*session) && self.given.iter().any(|given| Some(given.tile) == *own)
            }
        }
    }
}

/// What a viewer gets of an area.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Seen {
    /// It is there and the viewer may see it.
    Open(Arc<AreaKept>),
    /// It is not the viewer's.
    Refused,
    /// No area kept has the number.
    Gone,
}

/// The areas kept, the oldest first.
#[derive(Default)]
pub(crate) struct Areas {
    kept: VecDeque<Held>,
    /// The number given last.
    drawn: u32,
}

impl Areas {
    /// Keeps `area` with its `pictures` under a number of its own, held once.
    fn keep(&mut self, mut area: AreaOwned, pictures: AreaPictures) -> AreaId {
        self.drawn = self.drawn.checked_add(1).expect("no person draws four billion areas");
        area.id = AreaId(self.drawn);
        let id = area.id;
        let bytes = pictures.bytes();
        let AreaPictures { shown, for_report } = pictures;
        self.kept.push_back(Held {
            kept: Arc::new(AreaKept { area, picture: shown, for_report }),
            bytes,
            given: Vec::new(),
            holds: 1,
        });
        while self.kept.len() > AREAS_MAX || self.bytes() > AREA_BYTES_MAX {
            let oldest = self.kept.iter().position(|held| held.holds == 0).unwrap_or(0);
            self.kept.remove(oldest);
        }
        id
    }

    /// How many bytes the pictures have together.
    fn bytes(&self) -> usize {
        self.kept.iter().map(|held| held.bytes).sum()
    }

    fn get(&self, id: AreaId) -> Option<&Held> {
        self.kept.iter().find(|held| held.id() == id)
    }

    fn get_mut(&mut self, id: AreaId) -> Option<&mut Held> {
        self.kept.iter_mut().find(|held| held.id() == id)
    }

    /// Forgets the areas nothing holds.
    fn sweep(&mut self) {
        self.kept.retain(|held| held.holds > 0 || !held.given.is_empty());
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
    pub(crate) fn kept(&self, id: AreaId) -> Option<Arc<AreaKept>> {
        self.get(id).map(|held| Arc::clone(&held.kept))
    }

    /// Whether area `id` of the project of `session` is kept.
    pub(crate) fn has(&self, session: SessionId, id: AreaId) -> bool {
        self.get(id).is_some_and(|held| held.kept.area.project == Some(session))
    }

    /// Area `id` for `viewer`.
    pub(crate) fn seen(&self, id: AreaId, viewer: &Viewer) -> Seen {
        match self.get(id) {
            None => Seen::Gone,
            Some(held) if held.is_open_to(viewer) => Seen::Open(Arc::clone(&held.kept)),
            Some(_) => Seen::Refused,
        }
    }

    /// The areas `viewer` may see, the newest first.
    pub(crate) fn list(&self, viewer: &Viewer) -> Vec<AreaInfoOwned> {
        let open = self.kept.iter().rev().filter(|held| held.is_open_to(viewer));
        open.map(|held| {
            let area = &held.kept.area;
            let is_shown = |given: &&Given| match viewer {
                Viewer::Allowed => true,
                Viewer::Agent { own, .. } => Some(given.tile) == *own,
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

    /// Notes that the agent in `tile` got area `id` as `link`, which holds it from now on.
    pub(crate) fn given(&mut self, id: AreaId, (tile, link): (TileId, LinkId)) {
        if let Some(held) = self.get_mut(id) {
            held.given.retain(|given| given.tile != tile);
            held.given.push(Given { tile, link });
        }
    }

    /// Takes area `id` back from the agent in `from`, or from every agent.
    pub(crate) fn take_back(&mut self, id: AreaId, from: Option<TileId>) {
        if let Some(held) = self.get_mut(id) {
            held.given.retain(|given| from.is_some_and(|from| given.tile != from));
        }
        self.sweep();
    }

    /// Where area `id` was in the time of its project; `None` for one over no timeline.
    pub(crate) fn spot(&self, id: AreaId) -> Option<Spot> {
        let area = &self.get(id)?.kept.area;
        let mut timelines = area.about.timelines.iter().filter(|timeline| Some(timeline.project) == area.project);
        let (timeline, range) = timelines.find_map(|timeline| Some((timeline, timeline.range?)))?;
        let tracks = timeline.tracks.iter().flat_map(|seen| seen.track.iter().copied()).collect();
        Some(Spot::on(range, tracks))
    }

    /// Forgets the areas of `session`, which closed.
    pub(crate) fn forget(&mut self, session: SessionId) {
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
    pub(super) fn new(areas: &Arc<Mutex<Areas>>, area: AreaOwned, pictures: AreaPictures) -> Self {
        let mut all = locked(areas);
        let id = all.keep(area, pictures);
        let kept = all.kept(id).expect("the newest is never the one that goes");
        drop(all);
        Self { areas: Arc::clone(areas), kept }
    }

    /// Holds area `id`; `None` when it is not kept.
    pub(crate) fn on(areas: &Arc<Mutex<Areas>>, id: AreaId) -> Option<Self> {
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
