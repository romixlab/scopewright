//! What is selected in the project, for the joints of a robot: a click on a part selects the lanes that move its joint, and a click
//! on such a lane, here or in another window, selects the joint.
//!
//! The selection is the one of the project's shared view. So the timeline, the inspector, an agent and a second robot see the same.

use crate::rows::Row;
use egui::Context;
use sw_api::Caller;
use sw_api::sw_session_api::ChangeKind;
use sw_api::sw_view_api::View as _;
use sw_api_types::{SelectionOwned, SessionId, TRACKS_SHOWN_MAX, TimeRange, TrackId, TrackRef, ViewStateOwned};
use sw_panels::{Api, Changes, Failed, Started, notice};
use ve_basics::calls::Feed;
use ve_basics::calls::im_promise::Spec;
use ww_api::prelude::MaxLen;
use ww_si::Millis;

/// How long after a failed read of the shared view it is read again.
const RETRY: Millis<u32> = Millis::new(1_000);
/// Most changes of the selection on their way at once.
const PICKS_MAX: usize = 4;
/// How long after a click on a lane an emptied selection is taken for the timeline's own answer to that click, in seconds of the
/// window's time.
const CLEARED_WITHIN: f64 = 1.0;

/// The project's selection as a robot shows and changes it.
pub(crate) struct Picking {
    api: Api,
    project: SessionId,
    feed: Feed<ViewStateOwned, Failed, Changes>,
    view: Option<ViewStateOwned>,
    asked: Started<()>,
    /// The tracks of the lane clicked last, and when: the timeline lets go of what it had selected at that click too, and which of
    /// the two comes first is open.
    clicked: Option<(Vec<TrackRef>, f64)>,
}

impl Picking {
    pub(crate) fn new(api: Api, project: SessionId) -> Self {
        Self {
            feed: sw_panels::following(api.clone(), |kind| *kind == ChangeKind::View),
            api,
            project,
            view: None,
            asked: Started::with_max(PICKS_MAX),
            clicked: None,
        }
    }

    /// Takes what is selected now, and a click on a lane of `rows`; why the selection does not read.
    pub(crate) fn follow(&mut self, ctx: &Context, project: SessionId, rows: &[Row]) -> Option<String> {
        if self.project != project {
            *self = Self::new(self.api.clone(), project);
        }
        for failed in self.asked.poll().into_iter().filter_map(Result::err) {
            notice::raise(ctx, "The joint was not selected", failed.to_string());
        }
        let api = &self.api;
        let read = self.feed.poll(ctx, || sw_panels::run(api, Spec::read("poses.selection"), view));
        if let Some(view) = read.into_iter().filter_map(Result::ok).last() {
            self.view = Some(view);
            self.select_again(ctx);
        }
        let is_own = |track: TrackId| rows.iter().any(|row| row.has_lane(track));
        if let Some(track) = sw_timeline_ui::clicked_lane(ctx, project, is_own) {
            let row = rows.iter().find(|row| row.has_lane(track));
            let own = row.and_then(|row| row.lanes.iter().find(|lane| lane.track == track)).copied();
            let tracks: Vec<TrackRef> = own.into_iter().collect();
            self.clicked = Some((tracks.clone(), ctx.input(|input| input.time)));
            self.select(ctx, tracks);
        }
        let why = sw_panels::failed_read(&mut self.feed, ctx, RETRY)?;
        Some(format!("The selection does not read: {why}"))
    }

    /// Selects the lane clicked last again, where the timeline's own answer to the click came after this one and emptied it.
    fn select_again(&mut self, ctx: &Context) {
        let is_empty = self.view.as_ref().is_some_and(|view| {
            let selection = &view.selection;
            selection.items.is_empty() && selection.tracks.is_empty() && selection.range.is_none()
        });
        let now = ctx.input(|input| input.time);
        if is_empty && let Some((tracks, _)) = self.clicked.take_if(|(_, at)| now - *at <= CLEARED_WITHIN) {
            self.select(ctx, tracks);
        }
    }

    /// Whether the joint of `row` is selected: one of its lanes, or an item on one.
    pub(crate) fn has(&self, row: &Row) -> bool {
        let Some(view) = &self.view else { return false };
        let items = view.selection.items.iter().map(|item| item.track);
        view.selection.tracks.iter().map(|track| track.track).chain(items).any(|track| row.has_lane(track))
    }

    /// The rows of `rows` whose joints are selected.
    pub(crate) fn of(&self, rows: &[Row]) -> Vec<usize> {
        let selected = rows.iter().enumerate().filter(|(_, row)| self.has(row));
        selected.map(|(nth, _)| nth).collect()
    }

    /// Selects the lanes that move the joint of `row`, whose part was clicked, and brings the first in sight; the marked range
    /// stays. A click on the joint that is selected lets go of it.
    pub(crate) fn pick(&mut self, ctx: &Context, row: &Row) {
        if row.lanes.is_empty() {
            let why = format!("No lane moves {}: bind it to a track in the list of the joints.", row.name);
            notice::raise(ctx, "Nothing to select", why);
            return;
        }
        self.clicked = None;
        if self.has(row) {
            self.select(ctx, Vec::new());
            return;
        }
        self.select(ctx, row.lanes.clone());
        if let Some(first) = row.lanes.first() {
            sw_timeline_ui::bring_lane(ctx, self.project, *first);
        }
    }

    /// Selects `tracks` alone, the marked range kept.
    fn select(&mut self, ctx: &Context, mut tracks: Vec<TrackRef>) {
        tracks.truncate(TRACKS_SHOWN_MAX);
        let range = self.range();
        let call = move |caller: Caller| async move {
            let tracks = MaxLen::new(tracks).map_err(|why| Failed::new(why.to_string()))?;
            let selection = SelectionOwned { items: MaxLen::default(), range, tracks };
            caller.view().select(&caller.cx(), selection).await.map_err(Failed::from)
        };
        if let Err(full) = self.asked.start(|| sw_panels::spawn(&self.api, "poses.select", call)) {
            notice::raise(ctx, "The joint was not selected", full.to_string());
        }
    }

    /// Where a search looks, and that in words: the marked range, else what the timeline shows, else all of the project.
    pub(crate) fn searched(&self) -> (Option<TimeRange>, &'static str) {
        if let Some(range) = self.range() {
            return (Some(range), "the marked range");
        }
        let shown = self
            .view
            .as_ref()
            .map(|view| view.visible.range)
            .filter(|range| range.start.raw() < range.end.raw());
        (
            shown,
            if shown.is_some() {
                "what the timeline shows"
            } else {
                "the whole project"
            },
        )
    }

    /// The range that is marked.
    fn range(&self) -> Option<TimeRange> {
        self.view.as_ref()?.selection.range
    }
}

/// The project's shared view.
async fn view(api: Caller) -> Result<ViewStateOwned, Failed> {
    Ok(api.view().get(&api.cx()).await?)
}
