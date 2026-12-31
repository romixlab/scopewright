//! The lanes of a project's active timeline, for a list of its tracks beside it (TL-382): their order and groups, which of
//! them show, the lane under the pointer here or there, and the lane a row of the list asks for.
//!
//! The timeline tells its lanes only while a list asks for them, so a closed list costs nothing.

use eventfull_timeline::widget::Timeline;
use eventfull_view::lanes::{Entry, Lanes};
use std::cell::Cell;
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
/// How long a click on a lane waits for the view that shows its track, in seconds of [time].
const CLICK_HOLDS: f64 = 2.0;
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

/// The lanes under the pointer, of which project, and where: one, or all those of a part of a robot.
#[derive(Debug, Clone, Default, PartialEq)]
struct Pointed(Option<(SessionId, Arc<[TrackId]>, On)>);

/// Says that the pointer `on` one side is over `tracks`, or over none: only the side that said some takes them back.
fn point(ctx: &egui::Context, on: On, at: Option<(SessionId, &[TrackId])>) {
    let across = Across::of(ctx);
    match at {
        Some((project, tracks)) => across.give(Pointed(Some((project, tracks.into(), on)))),
        None if across.with(|held: &mut Pointed| held.0.as_ref().is_some_and(|(.., by)| *by == on)) => across.give(Pointed(None)),
        None => {}
    }
}

/// The lanes of `project` pointed at on the other side than `on`.
fn pointed(ctx: &egui::Context, on: On, project: SessionId) -> Option<Arc<[TrackId]>> {
    let held = Across::of(ctx).show(ctx, |held: &mut Pointed| held.clone());
    held.0.filter(|(of, _, by)| *of == project && *by != on).map(|(_, tracks, _)| tracks)
}

/// What one list of tracks points at. A list that points at nothing leaves alone what a list beside it points at.
#[derive(Debug, Default)]
pub struct LanePointer {
    has_pointed: bool,
}

impl LanePointer {
    /// Says each frame that the pointer is over the row of `track` of `project`, or over none.
    pub fn point(&mut self, ctx: &egui::Context, project: SessionId, track: Option<TrackId>) {
        self.point_all(ctx, project, track.as_slice());
    }

    /// As [Self::point], for what several `tracks` of `project` belong to: a part of a robot. Over none they are empty.
    pub fn point_all(&mut self, ctx: &egui::Context, project: SessionId, tracks: &[TrackId]) {
        let is_over = !tracks.is_empty();
        // its last word is that it points at none
        if core::mem::replace(&mut self.has_pointed, is_over) || is_over {
            point(ctx, On::List, is_over.then_some((project, tracks)));
        }
    }
}

/// The track of `project` whose lane is under the pointer.
pub fn pointed_lane(ctx: &egui::Context, project: SessionId) -> Option<TrackId> {
    pointed(ctx, On::List, project)?.first().copied()
}

/// The tracks of `project` whose lanes its timeline outlines: those of the row of a list, or of the part of a robot, that is under
/// the pointer.
pub fn lit_lanes(ctx: &egui::Context, project: SessionId) -> Option<Arc<[TrackId]>> {
    pointed(ctx, On::Lanes, project)
}

/// A click on a lane that selected nothing on the timeline, and when, in seconds of [time].
struct Clicked(f64);

/// The track of `project` whose lane the person just clicked, once, where `is_own` says that the caller shows it: its head, or
/// its data where the click hit no item. A click on an item selects the item in the shared view instead.
pub fn clicked_lane(ctx: &egui::Context, project: SessionId, is_own: impl Fn(TrackId) -> bool) -> Option<TrackId> {
    let own = Cell::new(None);
    let of = |(clicked, track): (SessionId, TrackId)| {
        let is_here = clicked == project && is_own(track);
        own.set(is_here.then_some(track));
        is_here
    };
    let Clicked(at) = Across::of(ctx).take(ctx, of)?;
    // one that nobody took, before the view of its track was open
    own.get().filter(|_| time(ctx) - at <= CLICK_HOLDS)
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
/// under the pointer with the lists. A click on a lane goes to them where nothing on the timeline is selected, `is_free`.
pub(crate) fn frame(ui: &egui::Ui, project: SessionId, (timeline, leads, is_free): (&Timeline, bool, bool)) {
    if !leads {
        return;
    }
    tell(ui.ctx(), project, timeline);
    let lit = lit_lanes(ui.ctx(), project);
    let pointer = ui.ctx().pointer_hover_pos().filter(|_| ui.ui_contains_pointer());
    if lit.is_none() && pointer.is_none() {
        return point(ui.ctx(), On::Lanes, None);
    }
    let mut under = None;
    for (track, rect, is_head) in rects(timeline) {
        if pointer.is_some_and(|at| rect.contains(at)) {
            under = Some(track);
            hand_click(ui, (project, track), is_head || is_free);
        }
        if lit.as_ref().is_some_and(|lit| lit.contains(&track)) {
            outline(ui, rect);
        }
    }
    point(ui.ctx(), On::Lanes, under.as_ref().map(|track| (project, core::slice::from_ref(track))));
}

/// Hands a click on `lane`, which is under the pointer, to the lists, where it `counts`.
fn hand_click(ui: &egui::Ui, lane: (SessionId, TrackId), counts: bool) {
    let is_clicked = ui.input(|input| input.pointer.primary_clicked() && input.modifiers.is_none());
    if is_clicked && counts {
        Across::of(ui.ctx()).hand(lane, Clicked(time(ui.ctx())));
    }
}

/// Where the lanes of the project's own tracks are on `timeline`: of each its head, told by `true`, and its data.
fn rects(timeline: &Timeline) -> impl Iterator<Item = (TrackId, egui::Rect, bool)> {
    let entries = timeline.lanes().groups.iter().flat_map(|group| group.pinned.iter().chain(&group.entries));
    let lanes = entries.filter_map(|entry| match entry {
        Entry::Track { track, .. } if track.project.is_none() => Some(*track),
        _ => None,
    });
    lanes.flat_map(move |lane| {
        let track = timeline.tracks().track_of(lane).track;
        let both = [(timeline.head_rect(lane), true), (timeline.lane_rect(lane), false)];
        both.into_iter().filter_map(move |(rect, is_head)| Some((track, rect?, is_head)))
    })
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
        let held = || Across::of(&ctx).with(|held: &mut Pointed| held.0.as_ref().map(|(_, tracks, _)| tracks.to_vec()));
        let (mut one, mut other) = (LanePointer::default(), LanePointer::default());
        one.point(&ctx, project, Some(TrackId(4)));
        other.point(&ctx, project, None);
        assert_eq!(held(), Some(vec![TrackId(4)]));
        one.point(&ctx, project, None);
        assert_eq!(held(), None, "the list that pointed takes it back");
    }

    #[test]
    fn a_part_of_a_robot_points_at_all_its_lanes() {
        let (ctx, project) = (egui::Context::default(), SessionId(1));
        let mut part = LanePointer::default();
        part.point_all(&ctx, project, &[TrackId(4), TrackId(7)]);
        let lit = pointed(&ctx, On::Lanes, project).expect("lanes to outline");
        assert_eq!(*lit, [TrackId(4), TrackId(7)]);
        assert_eq!(pointed_lane(&ctx, project), None, "the lists hear of the lanes alone");
        part.point_all(&ctx, project, &[]);
        assert_eq!(pointed(&ctx, On::Lanes, project), None);
    }

    #[test]
    fn a_click_on_a_lane_is_taken_once_by_the_one_that_shows_its_track() {
        let (ctx, project) = (egui::Context::default(), SessionId(1));
        Across::of(&ctx).hand((project, TrackId(4)), Clicked(time(&ctx)));
        assert_eq!(clicked_lane(&ctx, project, |track| track == TrackId(7)), None, "not its track");
        assert_eq!(clicked_lane(&ctx, SessionId(2), |_| true), None, "not its project");
        assert_eq!(clicked_lane(&ctx, project, |track| track == TrackId(4)), Some(TrackId(4)));
        assert_eq!(clicked_lane(&ctx, project, |_| true), None, "it was taken");
        Across::of(&ctx).hand((project, TrackId(4)), Clicked(time(&ctx) - 2.0 * CLICK_HOLDS));
        assert_eq!(clicked_lane(&ctx, project, |_| true), None, "a click of long ago selects nothing");
    }
}
