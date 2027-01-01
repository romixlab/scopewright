//! The pointers and selections of others on the lanes: a thin line with the name, and an outline.

use crate::drawn::Drawn;
use core::time::Duration;
use egui::accesskit::{self, Role};
use egui::{Color32, Id, Painter, Pos2, Rect, Stroke, StrokeKind, Ui, Vec2};
use eventfull_timeline::widget::Timeline;
use eventfull_view::lanes::Entry;
use eventfull_view::{Orientation, Viewport};
use std::sync::Arc;
use sw_capture::{Tick, TrackId};
use sw_commands::{Onlooker, OnlookerId, Picked};
use ve_theme::Tokens;

/// How long a cursor shows in full after its owner last told where they look.
const SILENT_AFTER: Duration = Duration::from_secs(10);
/// How long it takes to fade from then on.
const FADES_FOR: Duration = Duration::from_secs(5);
/// Between two frames while one fades.
const FADE_FRAME: Duration = Duration::from_millis(100);
/// The most characters of a name on the lanes; the strip over them has all of it.
const NAME_CHARS_MAX: usize = 24;

/// The colour of `who`. Its name stands beside it wherever it shows.
pub(super) fn colour(tokens: &Tokens, who: OnlookerId) -> Color32 {
    let palette = &tokens.colors.cat;
    let turn = usize::try_from(who.person).unwrap_or(0) % palette.len();
    palette[turn]
}

/// How much of a cursor shows after its owner was `still` so long: 1 all of it, 0 nothing.
fn shows(still: Duration) -> f32 {
    let faded = still.saturating_sub(SILENT_AFTER).as_secs_f32() / FADES_FOR.as_secs_f32();
    (1.0 - faded).clamp(0.0, 1.0)
}

/// The tracks of `timeline` that are on screen, each with where its lane is.
pub(super) fn tracks(timeline: &Timeline) -> impl Iterator<Item = (TrackId, Rect)> {
    let groups = timeline.lanes().groups.iter();
    let entries = groups.flat_map(|group| group.pinned.iter().chain(&group.entries));
    entries.filter_map(move |entry| match entry {
        Entry::Track { track, .. } => Some((track.track, timeline.lane_rect(*track)?)),
        _ => None,
    })
}

/// The lanes as they are on screen.
struct Lanes<'a> {
    drawn: &'a Drawn,
    area: Rect,
    orientation: Orientation,
    painter: Painter,
    tokens: Arc<Tokens>,
}

impl Lanes<'_> {
    /// How long the lanes are along the time.
    fn len(&self) -> f32 {
        match self.orientation {
            Orientation::Horizontal => self.area.width(),
            Orientation::Vertical => self.area.height(),
        }
    }

    /// How far along the lanes `at` is, in points, held to one past their ends.
    fn along(&self, at: Tick) -> Option<f32> {
        let px = self.drawn.view.px_at_tick(at, Viewport::new(f64::from(self.len()))?).ok()?;
        Some((px as f32).clamp(-1.0, self.len() + 1.0))
    }

    /// What lies between `from` and `to` along the time on `lanes`.
    fn stretch(&self, lanes: Rect, (from, to): (f32, f32)) -> Rect {
        match self.orientation {
            Orientation::Horizontal => Rect::from_x_y_ranges(self.area.left() + from..=self.area.left() + to, lanes.y_range()),
            Orientation::Vertical => Rect::from_x_y_ranges(lanes.x_range(), self.area.top() + from..=self.area.top() + to),
        }
    }

    /// Writes `name` beside `at`, on a ground of its own so that it reads over any lane.
    fn tag(&self, at: Pos2, (name, colour): (&str, Color32), share: f32) {
        let fg = self.tokens.colors.text.gamma_multiply(share);
        let galley = self.painter.layout_no_wrap(name.to_owned(), self.tokens.type_scale.caption.font_id(), fg);
        let pad = Vec2::new(self.tokens.space.xs, 1.0);
        let size = galley.size() + pad * 2.0;
        // beside the line, and inside the lanes where it is at their end
        let to = (self.area.max - size).max(self.area.min);
        let place = Rect::from_min_size(at.clamp(self.area.min, to), size);
        self.painter.rect(
            place,
            2.0,
            self.tokens.colors.surface_raised.gamma_multiply(share),
            Stroke::new(self.tokens.stroke.thin, colour.gamma_multiply(share)),
            StrokeKind::Inside,
        );
        self.painter.galley(place.min + pad, galley, fg);
    }

    /// The line of `other`'s pointer, where it is in view.
    fn line(&self, other: &Onlooker, (name, colour): (&str, Color32)) -> Option<Rect> {
        let pointed = other.look.pointer?;
        let share = shows(other.still);
        let shown = self.drawn.view.visible().ok()?;
        // by the time, as a view that folds gaps puts what is out of view on its edge
        if share <= 0.0 || pointed.at < shown.start() || pointed.at > shown.end() {
            return None;
        }
        let at = self.along(pointed.at)?;
        let line = self.stretch(self.area, (at, at));
        let stroke = Stroke::new(self.tokens.stroke.thin, colour.gamma_multiply(share));
        self.painter.line_segment([line.min, line.max], stroke);
        // the name stands on the lane they point at
        let lane = pointed.lane.and_then(|lane| tracks(&self.drawn.timeline).find(|(track, _)| *track == lane));
        let over = lane.map_or(self.area, |(_, rect)| rect);
        self.tag(self.stretch(over, (at, at)).min, (name, colour), share);
        Some(line)
    }

    /// The outline of `picked` on each lane of it that is in view; where the first is.
    fn outline(&self, picked: &Picked, (name, colour): (&str, Color32)) -> Option<Rect> {
        let shown = self.drawn.view.visible().ok()?;
        if picked.span.end() < shown.start() || picked.span.start() > shown.end() {
            return None;
        }
        let (from, to) = (self.along(picked.span.start())?, self.along(picked.span.end())?);
        let lanes: Vec<Rect> = if picked.lanes.is_empty() {
            vec![self.area]
        } else {
            tracks(&self.drawn.timeline)
                .filter(|(track, _)| picked.lanes.contains(track))
                .map(|(_, rect)| rect)
                .collect()
        };
        let stroke = Stroke::new(self.tokens.stroke.thin, colour);
        let places = lanes.into_iter().map(|lane| self.stretch(lane, (from, to)));
        let places: Vec<Rect> = places.collect();
        for place in &places {
            self.painter.rect_stroke(*place, 0.0, stroke, StrokeKind::Inside);
        }
        let first = *places.first()?;
        self.tag(first.min, (name, colour), 1.0);
        Some(first)
    }
}

/// Draws where `others` point and what they selected over the lanes of `drawn`; how soon a line of them fades further.
pub(super) fn draw(ui: &Ui, drawn: &Drawn, others: &[Onlooker]) -> Option<Duration> {
    if others.is_empty() {
        return None;
    }
    let lanes = Lanes {
        drawn,
        area: drawn.lanes_area,
        orientation: drawn.layout.arrangement.orientation,
        painter: ui.painter().with_clip_rect(drawn.lanes_area.intersect(ui.clip_rect())),
        tokens: Tokens::of_ui(ui),
    };
    let mut next: Option<Duration> = None;
    for other in others {
        let name = short(&sw_panels::shown_name(&other.name));
        let named = (name.as_str(), colour(&lanes.tokens, other.id));
        if let Some(outline) = other.look.picked.as_ref().and_then(|picked| lanes.outline(picked, named)) {
            say(ui, (other.id, "Selection"), (&name, outline));
        }
        if let Some(line) = lanes.line(other, named) {
            say(ui, (other.id, "Cursor"), (&name, line));
            let wait = SILENT_AFTER.saturating_sub(other.still).max(FADE_FRAME);
            next = Some(next.map_or(wait, |next| next.min(wait)));
        }
    }
    next
}

/// `name` as it stands on the lanes.
fn short(name: &str) -> String {
    let mut short: String = name.chars().take(NAME_CHARS_MAX).collect();
    if short.len() < name.len() {
        short.push('…');
    }
    short
}

/// Tells a screen reader of `what` of the one called `name` at `place`. It is painted and no widget: a widget there would take
/// the pointer from the lanes.
fn say(ui: &Ui, (who, what): (OnlookerId, &str), (name, place): (&str, Rect)) {
    let id = Id::unique(("sw_timeline_ui::people", ui.scope_id(), who, what));
    ui.ctx().accesskit_node_builder(id, |node| {
        node.set_role(Role::Label);
        node.set_label(format!("{what} of {name}"));
        node.set_bounds(accesskit::Rect {
            x0: place.min.x.into(),
            y0: place.min.y.into(),
            x1: place.max.x.into(),
            y1: place.max.y.into(),
        });
    });
}

#[cfg(test)]
mod tests {
    use super::{NAME_CHARS_MAX, short, shows};
    use core::time::Duration;

    #[test]
    fn a_cursor_shows_in_full_then_fades_and_is_gone() {
        assert_eq!(shows(Duration::from_secs(10)), 1.0);
        let half = shows(Duration::from_millis(12_500));
        assert!((0.4..0.6).contains(&half), "{half}");
        assert_eq!(shows(Duration::from_secs(15)), 0.0);
        assert_eq!(shows(Duration::MAX), 0.0);
    }

    #[test]
    fn a_long_name_is_cut_on_the_lanes() {
        assert_eq!(short("Ada"), "Ada");
        assert_eq!(short(&"é".repeat(40)).chars().count(), NAME_CHARS_MAX + 1);
    }
}
