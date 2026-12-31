//! The lanes of a project's active timeline, for a list of its tracks beside it (TL-382): their order and groups, which of
//! them show, the lane under the pointer here or there, and the lane a row of the list asks for.
//!
//! The timeline tells its lanes only while a list asks for them, so a closed list costs nothing.

use eventfull_timeline::widget::Timeline;
use eventfull_view::lanes::{Entry, Lanes};
use std::collections::HashSet;
use std::sync::Arc;
use sw_across::{Across, time};
use sw_api_types::{RunId, SessionId, TrackId, TrackRef};
use sw_capture::eventfull_store::LaneTrack;
use ve_theme::Tokens;

/// Most projects whose lanes are kept; the one asked for first goes first.
const PROJECTS_MAX: usize = 32;
/// How long the lanes are told after a list last asked, in seconds of [time].
const ASKED_FOR: f64 = 2.0;
/// What stands between a group and the one inside it.
const INSIDE: &str = " › ";
/// The group of the lanes a person hid.
const HIDDEN: &str = "Hidden on the timeline";

/// A lane of the timeline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListedLane {
    /// The track that holds what it draws.
    pub track: TrackId,
    /// The run it shows alone; `None` for one of all runs.
    pub run: Option<RunId>,
    /// The groups around it, the outer first: `pw0 › plug`. Empty outside of all.
    pub group: Arc<str>,
    /// Whether the timeline lists it: neither hidden nor in a fold. It may be scrolled out of sight.
    pub is_shown: bool,
}

/// What the timeline of one project told, and when a list last asked.
struct Told {
    project: SessionId,
    asked: f64,
    lanes: Option<Arc<[ListedLane]>>,
}

/// The lanes of each project a list asked for.
#[derive(Default)]
struct Lists(Vec<Told>);

/// The lanes of `project`, pinned ones first, as its active timeline lists them; `None` before it told them. The same list
/// again while nothing changed.
pub fn lanes_of(ctx: &egui::Context, project: SessionId) -> Option<Arc<[ListedLane]>> {
    let now = time(ctx);
    Across::of(ctx).show(ctx, |Lists(lists): &mut Lists| {
        if let Some(told) = lists.iter_mut().find(|told| told.project == project) {
            told.asked = now;
            return told.lanes.clone();
        }
        if lists.len() >= PROJECTS_MAX {
            lists.remove(0);
        }
        lists.push(Told { project, asked: now, lanes: None });
        ctx.request_repaint();
        None
    })
}

/// Tells the lanes of `timeline`, the active one of `project`, where a list asks for them.
fn tell(ctx: &egui::Context, project: SessionId, timeline: &Timeline) {
    let (across, now) = (Across::of(ctx), time(ctx));
    let is_asked = |told: &&mut Told| told.project == project && now - told.asked <= ASKED_FOR;
    let before = across.with(|Lists(lists): &mut Lists| lists.iter_mut().find(is_asked).map(|told| told.lanes.clone()));
    let Some(before) = before else { return };
    let lanes = listed(timeline.lanes(), |lane| timeline.tracks().track_of(lane));
    if before.is_some_and(|before| *before == *lanes) {
        return;
    }
    // the windows that show the list draw it again
    across.change(|Lists(lists): &mut Lists| {
        if let Some(told) = lists.iter_mut().find(|told| told.project == project) {
            told.lanes = Some(lanes.into());
        }
    });
}

/// The lanes gathered so far.
#[derive(Default)]
struct Walk {
    lanes: Vec<ListedLane>,
    seen: HashSet<(TrackId, Option<RunId>)>,
}

impl Walk {
    /// Adds `lane`, whose track is `of`, once; one of a project kept apart is no track of this one.
    fn add(&mut self, (lane, of): (LaneTrack, LaneTrack), group: &Arc<str>, is_shown: bool) {
        if lane.project.is_some() {
            return;
        }
        if self.seen.insert((of.track, lane.run)) {
            self.lanes.push(ListedLane {
                track: of.track,
                run: lane.run,
                group: Arc::clone(group),
                is_shown,
            });
        } else if is_shown && let Some(known) = self.lanes.iter_mut().find(|known| (known.track, known.run) == (of.track, lane.run)) {
            known.is_shown = true;
        }
    }
}

/// `lanes` in their order, the hidden ones last; `of` tells the track a graph of an item's number belongs to.
fn listed(lanes: &Lanes, of: impl Fn(LaneTrack) -> LaneTrack) -> Vec<ListedLane> {
    let mut walk = Walk::default();
    let pinned = lanes.groups.iter().map(|group| &group.pinned);
    for entries in pinned.chain(lanes.groups.iter().map(|group| &group.entries)) {
        // the groups around the entry, each with its depth
        let mut around: Vec<(u8, &str)> = Vec::new();
        for entry in entries {
            match entry {
                Entry::Group { label, depth, collapsed, members, .. } => {
                    around.retain(|(outer, _)| outer < depth);
                    around.push((*depth, label));
                    if *collapsed {
                        let group = path(&around);
                        members.iter().for_each(|lane| walk.add((*lane, of(*lane)), &group, false));
                    }
                }
                Entry::Track { track, depth, fold, over, .. } => {
                    around.retain(|(outer, _)| outer < depth);
                    let group = path(&around);
                    walk.add((*track, of(*track)), &group, true);
                    over.iter().map(|layer| layer.lane()).for_each(|lane| walk.add((lane, of(lane)), &group, true));
                    let folded = fold.iter().flat_map(|fold| &fold.hidden);
                    folded.for_each(|lane| walk.add((*lane, of(*lane)), &group, false));
                }
                Entry::View { .. } => {}
            }
        }
    }
    let hidden = Arc::from(HIDDEN);
    lanes.hidden.iter().for_each(|lane| walk.add((*lane, of(*lane)), &hidden, false));
    walk.lanes
}

fn path(around: &[(u8, &str)]) -> Arc<str> {
    around.iter().map(|(_, label)| *label).collect::<Vec<_>>().join(INSIDE).into()
}

/// Where a lane is under the pointer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum On {
    /// In the timeline.
    Lanes,
    /// In a list of the tracks.
    List,
}

/// The lane under the pointer, of which project, and where.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Pointed(Option<(SessionId, TrackId, On)>);

/// Says that the pointer `on` one side is over `track`, or over none: only the side that said one takes it back.
fn point(ctx: &egui::Context, on: On, at: Option<(SessionId, TrackId)>) {
    let across = Across::of(ctx);
    match at {
        Some((project, track)) => across.give(Pointed(Some((project, track, on)))),
        None if across.with(|held: &mut Pointed| held.0.is_some_and(|(.., by)| by == on)) => across.give(Pointed(None)),
        None => {}
    }
}

/// The lane of `project` pointed at on the other side than `on`.
fn pointed(ctx: &egui::Context, on: On, project: SessionId) -> Option<TrackId> {
    let held = Across::of(ctx).show(ctx, |held: &mut Pointed| *held);
    held.0.filter(|(of, _, by)| *of == project && *by != on).map(|(_, track, _)| track)
}

/// Outlines the lanes of `track` of `project` in its timelines, the row of a list under the pointer; `None` once none is.
fn point_at_lane(ctx: &egui::Context, project: SessionId, track: Option<TrackId>) {
    point(ctx, On::List, track.map(|track| (project, track)));
}

/// What one list of tracks points at. A list that points at nothing leaves alone what a list beside it points at.
#[derive(Debug, Default)]
pub struct LanePointer {
    has_pointed: bool,
}

impl LanePointer {
    /// Says each frame that the pointer is over the row of `track` of `project`, or over none.
    pub fn point(&mut self, ctx: &egui::Context, project: SessionId, track: Option<TrackId>) {
        if core::mem::replace(&mut self.has_pointed, track.is_some()) || track.is_some() {
            point_at_lane(ctx, project, track);
        }
    }
}

/// The track of `project` whose lane is under the pointer.
pub fn pointed_lane(ctx: &egui::Context, project: SessionId) -> Option<TrackId> {
    pointed(ctx, On::List, project)
}

/// A track whose lane a list asks for.
struct Wanted(TrackRef);

/// Has the active timeline of `project` bring the lane of `track` in sight: out of its fold, shown again when hidden, and
/// scrolled to.
pub fn bring_lane(ctx: &egui::Context, project: SessionId, track: TrackRef) {
    Across::of(ctx).hand(project, Wanted(track));
}

/// The track [bring_lane] asked the timeline of `project` for, once.
pub(crate) fn wanted(ctx: &egui::Context, project: SessionId) -> Option<TrackRef> {
    let of = |asked: SessionId| asked == project;
    Across::of(ctx).take(ctx, of).map(|Wanted(track)| track)
}

/// Tells the lanes of `timeline`, just drawn in `ui` for `project`, where it is the project's active one, and links the lane
/// under the pointer with the lists.
pub(crate) fn frame(ui: &egui::Ui, project: SessionId, (timeline, leads): (&Timeline, bool)) {
    if !leads {
        return;
    }
    tell(ui.ctx(), project, timeline);
    let lit = pointed(ui.ctx(), On::Lanes, project);
    let pointer = ui.ctx().pointer_hover_pos().filter(|_| ui.ui_contains_pointer());
    if lit.is_none() && pointer.is_none() {
        return point(ui.ctx(), On::Lanes, None);
    }
    let mut under = None;
    let groups = timeline.lanes().groups.iter();
    for entry in groups.flat_map(|group| group.pinned.iter().chain(&group.entries)) {
        let Entry::Track { track: lane, .. } = entry else { continue };
        if lane.project.is_some() {
            continue;
        }
        let track = timeline.tracks().track_of(*lane).track;
        for rect in [timeline.head_rect(*lane), timeline.lane_rect(*lane)].into_iter().flatten() {
            if pointer.is_some_and(|at| rect.contains(at)) {
                under = Some((project, track));
            }
            if lit == Some(track) {
                outline(ui, rect);
            }
        }
    }
    point(ui.ctx(), On::Lanes, under);
}

/// Draws an outline inside `rect`, a part of a lane whose row is under the pointer.
fn outline(ui: &egui::Ui, rect: egui::Rect) {
    let tokens = Tokens::of_ui(ui);
    let stroke = egui::Stroke::new(tokens.stroke.medium, tokens.colors.accent);
    let painter = ui.painter().with_clip_rect(ui.clip_rect());
    painter.rect_stroke(rect, tokens.radius.s, stroke, egui::StrokeKind::Inside);
}

#[cfg(test)]
mod tests {
    use super::*;
    use eventfull_view::GroupKeyOwned;
    use eventfull_view::lanes::{Fold, LaneGroup};
    use sw_api_types::ProjectId;
    use sw_capture::ClockKey;

    fn lane(track: u64) -> LaneTrack {
        LaneTrack { track: TrackId(track), project: None, run: None }
    }

    fn drawn(track: u64, depth: u8, hidden: Vec<LaneTrack>) -> Entry {
        let fold = (!hidden.is_empty()).then_some(Fold { collapsed: true, hidden });
        Entry::Track {
            track: lane(track),
            depth,
            across_px: None,
            under: None,
            fold,
            over: Vec::new(),
        }
    }

    fn group(label: &str, depth: u8, members: Vec<LaneTrack>) -> Entry {
        Entry::Group {
            key: GroupKeyOwned::Under { track: TrackId(99) },
            label: label.to_owned(),
            depth,
            collapsed: !members.is_empty(),
            members,
        }
    }

    #[test]
    fn lanes_are_told_in_order_with_the_groups_around_them() {
        let entries = vec![
            group("pw0", 0, Vec::new()),
            drawn(2, 1, vec![lane(3)]),
            group("plug", 1, Vec::new()),
            drawn(4, 2, Vec::new()),
            group("uart", 1, vec![lane(5)]),
            drawn(6, 0, Vec::new()),
        ];
        let main = LaneGroup {
            clock: ClockKey(0),
            main: true,
            pinned: vec![drawn(1, 0, Vec::new())],
            entries,
        };
        let lanes = Lanes {
            groups: vec![main],
            hidden: vec![lane(7), LaneTrack { project: Some(ProjectId([1; 16])), ..lane(8) }],
            ..Lanes::default()
        };
        let told = listed(&lanes, |lane| lane);
        let told: Vec<_> = told.iter().map(|lane| (lane.track.0, &*lane.group, lane.is_shown)).collect();
        let expected = [
            (1, "", true),
            (2, "pw0", true),
            (3, "pw0", false),
            (4, "pw0 › plug", true),
            (5, "pw0 › uart", false),
            (6, "", true),
            (7, HIDDEN, false),
        ];
        assert_eq!(told, expected);
    }

    #[test]
    fn a_list_that_points_at_nothing_leaves_the_lane_of_another() {
        let (ctx, project) = (egui::Context::default(), SessionId(1));
        let held = || Across::of(&ctx).with(|held: &mut Pointed| held.0.map(|(_, track, _)| track));
        let (mut one, mut other) = (LanePointer::default(), LanePointer::default());
        one.point(&ctx, project, Some(TrackId(4)));
        other.point(&ctx, project, None);
        assert_eq!(held(), Some(TrackId(4)));
        one.point(&ctx, project, None);
        assert_eq!(held(), None, "the list that pointed takes it back");
    }
}
