//! The lassos the person drew (AI-34): the picture of each, what lay under it, and the agent it was given to.

use crate::Commands;
use crate::hand_over::{HandOver, HandOverError, names, span_text};
use crate::links::Spot;
use std::collections::VecDeque;
use std::sync::Arc;
use sw_agent::TileId;
use sw_api_types::{LassoId, PictureAboutOwned, SessionId, TargetOwned};
use sw_picture_api::PictureOwned;
use sw_session_host::lock::locked;
use sw_tiling::Viewer;
use sw_view_api::LinkId;

/// Most lassos kept in all projects together: the oldest go first.
pub const LASSOS_MAX: usize = 32;

/// Most bytes the pictures of the kept lassos have together: the oldest go first.
pub const LASSO_BYTES_MAX: usize = 32 * 1024 * 1024;

/// A lasso.
struct Lasso {
    id: LassoId,
    session: SessionId,
    /// The tile of the agent it was given to.
    given: TileId,
    picture: Arc<PictureOwned>,
}

/// The lassos kept, the oldest first.
#[derive(Default)]
pub(crate) struct Lassos {
    kept: VecDeque<Lasso>,
    /// How many were drawn since the start.
    drawn: u32,
}

impl Lassos {
    /// Keeps `picture` of a lasso drawn in `session`, for the agent in tile `given`.
    fn keep(&mut self, (session, given): (SessionId, TileId), picture: Arc<PictureOwned>) -> LassoId {
        self.drawn = self.drawn.checked_add(1).expect("no person draws four billion lassos");
        let id = LassoId(self.drawn);
        self.kept.push_back(Lasso { id, session, given, picture });
        while self.kept.len() > LASSOS_MAX || self.bytes() > LASSO_BYTES_MAX {
            self.kept.pop_front();
        }
        id
    }

    /// How many bytes the pictures have together.
    fn bytes(&self) -> usize {
        self.kept.iter().map(|lasso| lasso.picture.png.len()).sum()
    }

    fn get(&self, id: LassoId) -> Option<&Lasso> {
        self.kept.iter().find(|lasso| lasso.id == id)
    }

    /// Whether lasso `id` of `session` is kept.
    pub(crate) fn has(&self, session: SessionId, id: LassoId) -> bool {
        self.get(id).is_some_and(|lasso| lasso.session == session)
    }

    /// The picture of lasso `id`: `None` when it is no longer kept, `Some(None)` when it is not `viewer`'s.
    pub(super) fn seen(&self, id: LassoId, viewer: &Viewer) -> Option<Option<Arc<PictureOwned>>> {
        let lasso = self.get(id)?;
        let is_given = match viewer {
            Viewer::Allowed => true,
            Viewer::Agent { session, own } => *session == lasso.session && *own == Some(lasso.given),
        };
        Some(is_given.then(|| Arc::clone(&lasso.picture)))
    }

    /// What lay under lasso `id`, for `viewer`.
    pub(crate) fn about(&self, id: LassoId, viewer: &Viewer) -> Option<PictureAboutOwned> {
        self.seen(id, viewer)?.map(|picture| picture.about.clone())
    }

    /// Where lasso `id` was in the time of its project; `None` for one over no timeline.
    pub(crate) fn spot(&self, id: LassoId) -> Option<Spot> {
        let lasso = self.get(id)?;
        let mut timelines = lasso.picture.about.timelines.iter().filter(|timeline| timeline.project == lasso.session);
        let (timeline, range) = timelines.find_map(|timeline| Some((timeline, timeline.range?)))?;
        let tracks = timeline.tracks.iter().flat_map(|seen| seen.track.iter().copied()).collect();
        Some(Spot::on(range, tracks))
    }

    /// Forgets lasso `id`.
    fn drop_one(&mut self, id: LassoId) {
        self.kept.retain(|lasso| lasso.id != id);
    }

    /// Forgets the lassos of `session`, which closed.
    pub(crate) fn forget(&mut self, session: SessionId) {
        self.kept.retain(|lasso| lasso.session != session);
    }
}

/// The lasso called `name` in a few words: "lasso on Timeline: I2C1, VBUS, 12.4 to 13.1 ms". What stands on other
/// widgets is left to the link: it is data, and the line is the person's own.
fn words(name: &str, about: &PictureAboutOwned) -> String {
    let Some(timeline) = about.timelines.first() else {
        return name.to_owned();
    };
    let lanes: Vec<&str> = timeline.tracks.iter().map(|track| track.name.as_str()).collect();
    let more = usize::try_from(timeline.tracks_left_out.get()).unwrap_or(usize::MAX);
    let lanes = names(&lanes, lanes.len().saturating_add(more));
    let parts = [Some(lanes), timeline.range.map(span_text)];
    let parts = parts.into_iter().flatten().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(", ");
    if parts.is_empty() {
        name.to_owned()
    } else {
        format!("{name}: {parts}")
    }
}

impl Commands {
    /// Keeps `picture` of a lasso drawn in the project of `session`, gives it to the agent in `tile` and puts a line
    /// with its link on the agent's prompt: what it was drawn on, the lanes and the span under it. The person presses
    /// Enter.
    ///
    /// # Errors
    ///
    /// [HandOverError] as [Commands::hand_over]; the lasso is not kept then.
    pub fn give_lasso(&self, (session, tile): (SessionId, TileId), picture: Arc<PictureOwned>) -> Result<LinkId, HandOverError> {
        let name = format!("lasso on {}", picture.about.title.as_str());
        let what = words(&name, &picture.about);
        let id = locked(&self.process.lassos).keep((session, tile), picture);
        let given = self.hand_to(session, tile, HandOver { target: TargetOwned::Lasso(id), name, what });
        if given.is_err() {
            locked(&self.process.lassos).drop_one(id);
        }
        given
    }

    /// Forgets the lasso link `link` of `session` leads to, its picture and what lay under it: the link leads nowhere
    /// from then on.
    pub fn drop_lasso(&self, session: SessionId, link: LinkId) {
        if let Some(TargetOwned::Lasso(id)) = crate::links::target_of(&self.process, session, link) {
            locked(&self.process.lassos).drop_one(id);
        }
    }

    /// Whether the lasso link `link` of `session` leads to is still kept.
    pub fn keeps_lasso(&self, session: SessionId, link: LinkId) -> bool {
        let target = crate::links::target_of(&self.process, session, link);
        matches!(target, Some(TargetOwned::Lasso(id)) if locked(&self.process.lassos).has(session, id))
    }
}
