//! What the timeline panel's last frame drew: where its lanes, heads and marks are on screen, and what the view shows.

use crate::TimelinePanel;
use eventfull_timeline::surface::Body;
use eventfull_view::Window;
use eventfull_view::absence::Absence;
use eventfull_view::comments::CommentView;
use eventfull_view::status::LaneState;
use sw_api_types::TrackId;
#[cfg(not(target_arch = "wasm32"))]
use sw_api_types::ww_si::{Count, units::Item};
use sw_capture::{Tick, TickSpan};

impl TimelinePanel {
    /// Where `track`'s lane is on screen, when the last frame drew it.
    pub fn lane_rect(&self, track: TrackId) -> Option<egui::Rect> {
        let timeline = &self.drawn.as_ref()?.timeline;
        timeline.lane_rect(track).or_else(|| timeline.view_lane_rect(&crate::logic_rows::view_id(track)))
    }

    /// The state the light of `track`'s lane showed in the last frame; none for a lane without a light, or off screen.
    pub fn lane_state(&self, track: TrackId) -> Option<&LaneState> {
        let (_, status) = self.drawn.as_ref()?.timeline.lane_light(track)?;
        status.top()
    }

    /// Where the light of `track`'s lane is on screen, when the last frame drew one.
    pub fn lane_light_rect(&self, track: TrackId) -> Option<egui::Rect> {
        self.drawn.as_ref()?.timeline.lane_light(track).map(|(rect, _)| rect)
    }

    /// The stretches of `track`'s lane the last frame marked not recording, in ticks of the session's clock (TL-276).
    pub fn not_recording(&self, track: TrackId) -> Vec<TickSpan> {
        self.absent(track, Absence::NotRecording)
    }

    /// The stretches of `track`'s lane the last frame marked not computed, outside the span the lane covers (TL-361).
    pub fn not_computed(&self, track: TrackId) -> Vec<TickSpan> {
        self.absent(track, Absence::NotComputed)
    }

    /// The stretches of `track`'s lane the last frame marked with `absence`.
    fn absent(&self, track: TrackId, absence: Absence) -> Vec<TickSpan> {
        let Some(drawn) = &self.drawn else { return Vec::new() };
        let marks = drawn.timeline.unrecorded(track).into_iter();
        marks.filter(|mark| mark.absence == absence).map(|mark| mark.span).collect()
    }

    /// The commentary lane's threads, focus and draft, once the panel draws a track.
    pub fn comments(&self) -> Option<&CommentView> {
        self.drawn.as_ref()?.timeline.comments()
    }

    /// Where the commentary lane is on screen, when the last frame drew it.
    pub fn comment_lane_rect(&self) -> Option<egui::Rect> {
        self.drawn.as_ref()?.timeline.comment_lane_rect()
    }

    /// Where the mark of the thread of `root` is on the commentary lane, when the last frame drew it.
    pub fn comment_mark_rect(&self, root: sw_api_types::EntryRef) -> Option<egui::Rect> {
        self.drawn.as_ref()?.timeline.comment_mark_rect(root)
    }

    /// What the last change of the commentary lane that failed came to, until the next one goes through.
    pub fn comment_failed(&self) -> Option<&str> {
        self.sending.failed()
    }

    /// Where the head of `track`'s lane, with its name, was on screen in the last frame; a right-click there opens
    /// its menu.
    pub fn head_rect(&self, track: TrackId) -> Option<egui::Rect> {
        let timeline = &self.drawn.as_ref()?.timeline;
        timeline.head_rect(track).or_else(|| timeline.view_head_rect(&crate::logic_rows::view_id(track)))
    }

    /// The names of the rows of `track`'s lane in the last frame, from the top; none for a lane that is not digital.
    pub fn row_names(&self, track: TrackId) -> Vec<String> {
        if let Some(names) = self.drawn.as_ref().and_then(|drawn| drawn.rows.bank_names(track)) {
            return names.to_vec();
        }
        match self.drawn.as_ref().and_then(|drawn| drawn.timeline.body(track)) {
            Some(Body::Series(lane)) if lane.digital => lane.lanes.iter().filter_map(|row| lane.name(row)).map(str::to_owned).collect(),
            _ => Vec::new(),
        }
    }

    /// Where the i button on `track`'s lane name was in the last frame; hovering it shows the lane's relations.
    pub fn info_button(&self, track: TrackId) -> Option<egui::Rect> {
        self.drawn.as_ref()?.timeline.info_button(track)
    }

    /// The lines a hovered head drew in the last frame to the lanes it derives from and those derived from it.
    pub fn lineage_links(&self) -> &[eventfull_timeline::widget::LinkDrawn] {
        self.drawn.as_ref().map_or(&[], |drawn| drawn.timeline.lineage_links())
    }

    /// How many times a lane's menu listed the other tracks a lane is drawn against or computed with, since the panel was
    /// made: each such list looks at every series of the project.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn partners_listed(&self) -> Count<Item, u64> {
        self.analyses.as_ref().map_or(Count::new(0), |analyses| analyses.open_menu.listed())
    }

    /// Whether the last frame drew what the store holds, its reads done.
    pub fn settled(&self) -> bool {
        if let Some(settled) = self.start.settled() {
            return settled;
        }
        self.drawn.as_ref().map_or(self.empty, |d| d.timeline.settled())
    }

    /// The session time the view shows, once the panel draws.
    pub fn window(&self) -> Option<Window> {
        Some(self.drawn.as_ref()?.view.window())
    }

    /// How the view shows gaps where no track has data, and the shortest it folds, once the panel draws (TL-50).
    pub fn idle(&self) -> Option<(eventfull_view::IdleMode, eventfull_time::FloatSecs)> {
        let view = &self.drawn.as_ref()?.view;
        Some((view.idle(), view.settings().idle_min()))
    }

    /// The UTC of session time 0 the ruler reads dates from, once the panel draws: none in an undated session (FILE-13).
    pub fn wall_zero(&self) -> Option<eventfull_time::Tick> {
        self.drawn.as_ref()?.view.wall_zero()
    }

    /// Whether the view follows the session's time: it does while the session records.
    pub fn follows(&self) -> bool {
        self.drawn.as_ref().is_some_and(|d| d.view.transport().holds())
    }

    /// Where the cursor stood at the last frame, once the panel draws and the cursor is set.
    pub fn cursor(&self) -> Option<Tick> {
        self.drawn.as_ref()?.view.cursor()
    }

    /// Where the lanes were on screen in the last frame, once the panel draws.
    pub fn lanes_rect(&self) -> Option<egui::Rect> {
        Some(self.drawn.as_ref()?.lanes_area)
    }
}
