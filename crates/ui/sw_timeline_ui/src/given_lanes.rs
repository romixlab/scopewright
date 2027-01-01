//! Lanes that another view gives the timelines (FILE-36): a view offers one while it is open, and every timeline of its project
//! shows it, in whichever window.

use eventfull_timeline::lane_view::LaneView;
use eventfull_timeline::widget::Timeline;
use std::sync::{Arc, Weak};
use sw_across::Across;
use sw_api_types::SessionId;

/// Most lanes given at once, of all projects.
const GIVEN_MAX: usize = 32;

/// Makes the lane for one timeline.
type Makes = Box<dyn Fn() -> Box<dyn LaneView> + Send + Sync>;

/// A lane for the timelines of a project. They show it as long as whoever gave it holds it.
pub struct GivenLane {
    project: SessionId,
    /// The id that a layout keeps the lane under.
    id: String,
    makes: Makes,
}

impl core::fmt::Debug for GivenLane {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("GivenLane")
            .field("project", &self.project)
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

/// The lanes given.
#[derive(Default)]
struct Given(Vec<Weak<GivenLane>>);

/// Gives the timelines of `project` the lane that `makes` makes for each of them, under the `id` that their layouts keep it by.
/// `None` where `GIVEN_MAX` lanes are given already.
#[must_use = "the lane goes when it is dropped"]
pub fn give_lane(
    ctx: &egui::Context,
    (project, id): (SessionId, String),
    makes: impl Fn() -> Box<dyn LaneView> + Send + Sync + 'static,
) -> Option<Arc<GivenLane>> {
    Across::of(ctx).change(|Given(all)| {
        all.retain(|lane| lane.strong_count() > 0);
        if all.len() >= GIVEN_MAX {
            return None;
        }
        let lane = Arc::new(GivenLane { project, id, makes: Box::new(makes) });
        all.push(Arc::downgrade(&lane));
        Some(lane)
    })
}

/// The given lanes that one timeline has, and their ids.
#[derive(Default)]
pub(crate) struct GivenLanes(Vec<Weak<GivenLane>>, Vec<String>);

impl GivenLanes {
    /// Has `timeline`, of `project`, show the lanes given now and no other.
    pub(crate) fn follow(&mut self, ctx: &egui::Context, project: SessionId, timeline: &mut Timeline) {
        let is_of = |lane: &Weak<GivenLane>| lane.upgrade().is_some_and(|lane| lane.project == project);
        let now: Vec<Weak<GivenLane>> = Across::of(ctx).show(ctx, |Given(all)| all.iter().filter(|lane| is_of(lane)).cloned().collect());
        let is_same = |one: &Weak<GivenLane>, other: &Weak<GivenLane>| Weak::ptr_eq(one, other);
        if now.len() == self.0.len() && now.iter().zip(&self.0).all(|(now, had)| is_same(now, had)) {
            return;
        }
        for gone in core::mem::take(&mut self.1) {
            timeline.set_view(&gone, None);
        }
        for lane in now.iter().filter_map(Weak::upgrade) {
            timeline.set_view(&lane.id, Some((lane.makes)()));
            self.1.push(lane.id.clone());
        }
        self.0 = now;
    }
}
