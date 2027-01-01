//! The second robot beside the measured one (FILE-35): what the person compares it with, its pose at the playhead, and how it is
//! drawn. The legend is in [crate::legend].
//!
//! The reads run as those of the [Model]: off the window's thread, one of a kind at a time.

use crate::model::{Model, answer, moves};
use crate::scene::{Built, drawn_at, placed};
use crate::worst::Worst;
use egui::{Color32, Context};
use std::sync::Arc;
use sw_api::Caller;
use sw_api::sw_poses_api::Poses as _;
use sw_api_types::{RunId, SessionId, SessionTime};
use sw_commands::{Commands, Posed};
use sw_panels::{Api, Changes, Failed};
use sw_poses::ghost::Ghost;
use sw_poses::moment::Moment;
use sw_poses_api::{BaseAt, GhostOf, PoseRunOwned, PoseRunsOwned};
use sw_robot::{Place, Position, Turn};
use ve_basics::calls::Trigger as _;
use ve_basics::calls::im_promise::{Promise, Spec};
use ve_view3d::glam::{Quat, Vec3};
use ve_view3d::{Mark, Part};
use ww_api::prelude::MaxLen;

/// How much of a part of the second robot is seen, from 0 to 1.
const OPACITY: f32 = 0.35;
/// How much of its colour is the one of the legend, from 0 to 1.
const TINT: f32 = 0.8;
/// How far a part stands from the measured one to be drawn, in metres; nearer the two would flicker through each other.
const APART: f32 = 1e-4;
/// How far it is turned from it, as the length of the vector of its quaternion.
const TURNED: f32 = 1e-4;

/// What a pose is read of.
#[derive(Clone)]
struct Wanted {
    of: GhostOf,
    at: SessionTime,
    posed: Arc<Posed>,
}

impl PartialEq for Wanted {
    fn eq(&self, other: &Self) -> bool {
        self.of == other.of && self.at == other.at && Arc::ptr_eq(&self.posed, &other.posed)
    }
}

/// The second robot of a view.
pub(crate) struct Ghosts {
    pub(crate) api: Api,
    commands: Commands,
    project: SessionId,
    /// What tells that the tracks changed.
    tracks: Changes,
    /// The recording it is compared with; else its setpoints where `is_setpoint` says so.
    pub(crate) run: Option<RunId>,
    pub(crate) is_setpoint: bool,
    pub(crate) runs: Option<PoseRunsOwned>,
    listing: Option<Promise<PoseRunsOwned, Failed>>,
    /// The pose set whose recordings are listed or on their way.
    listed_of: Option<Arc<Posed>>,
    are_runs_stale: bool,
    pub(crate) is_menu_open: bool,
    unlisted: Option<String>,
    read: Option<(Wanted, Ghost)>,
    reading: Option<(Wanted, Promise<Ghost, Failed>)>,
    is_stale: bool,
    unread: Option<(Wanted, String)>,
    pub(crate) worst: Worst,
}

/// Where each part of `moment` is, in the order of the robot; `None` for one whose place nobody knows.
fn places(moment: &Moment) -> Vec<Option<(Vec3, Quat)>> {
    let is_based = !matches!(moment.told().base, Some(BaseAt::NoValue { .. }));
    let base = Place {
        at: Position::default(),
        turn: moment.turn().unwrap_or(Turn::NONE),
    };
    let place = |place| {
        let (place, is_known) = drawn_at(place);
        (is_known && is_based).then(|| placed(base.then(place)))
    };
    moment.pose().parts().iter().copied().map(place).collect()
}

/// Whether the two are far enough apart to be told from each other.
fn is_apart((at, turn): (Vec3, Quat), (there, other): (Vec3, Quat)) -> bool {
    (at - there).length() > APART || (turn.conjugate() * other).xyz().length() > TURNED
}

impl Ghosts {
    pub(crate) fn new((api, commands): (Api, Commands)) -> Self {
        Self {
            tracks: sw_panels::change_feed(api.clone(), moves),
            project: commands.focused(),
            api,
            commands,
            run: None,
            is_setpoint: false,
            runs: None,
            listing: None,
            listed_of: None,
            are_runs_stale: true,
            is_menu_open: false,
            unlisted: None,
            read: None,
            reading: None,
            is_stale: false,
            unread: None,
            worst: Worst::default(),
        }
    }

    /// Takes what came since the last frame, and reads what is due for the robot of `model` at the playhead `head`. It is compared
    /// with its setpoints where `is_setpoint` says so and no other recording is chosen.
    pub(crate) fn follow(&mut self, ctx: &Context, (model, head): (&Model, Option<SessionTime>), is_setpoint: bool) {
        if model.project() != self.project {
            *self = Self::new((self.api.clone(), self.commands.clone()));
        }
        self.is_setpoint = is_setpoint;
        if self.tracks.start(ctx) {
            // the reads below are no part of the feed: a change that came meanwhile makes the next one due
            self.tracks.done(ctx);
            (self.is_stale, self.are_runs_stale) = (true, true);
        }
        self.worst.follow();
        let Some(posed) = model.posed() else {
            self.read = None;
            return;
        };
        self.list(posed, model.name());
        self.compare(posed, head);
    }

    /// Lists the recordings of the set: at first, for another one, and after the tracks changed where somebody looks at them.
    fn list(&mut self, posed: &Arc<Posed>, name: &str) {
        match answer(&mut self.listing) {
            Some(Ok(runs)) => (self.runs, self.unlisted) = (Some(runs), None),
            Some(Err(why)) => self.unlisted = Some(why),
            None => {}
        }
        let is_other = self.listed_of.as_ref().is_none_or(|of| !Arc::ptr_eq(of, posed));
        // with fewer than two the menu does not open, so only a new list turns it on
        let is_seen = self.is_menu_open || self.run.is_some() || self.runs.as_ref().is_none_or(|runs| runs.runs.len() < 2);
        if self.listing.is_some() || !(is_other || (self.are_runs_stale && is_seen)) {
            return;
        }
        self.are_runs_stale = false;
        self.listed_of = Some(Arc::clone(posed));
        let name = name.to_owned();
        let call = move |caller: Caller| {
            let name = name.clone();
            async move {
                let name = MaxLen::new(name).map_err(|why| Failed::new(why.to_string()))?;
                caller.poses().runs(&caller.cx(), name).await.map_err(Failed::from)
            }
        };
        self.listing = Some(sw_panels::run(&self.api, Spec::read("poses.runs"), call));
    }

    /// The recording the playhead `head` is in: the one that started last before it.
    pub(crate) fn shown(&self, head: Option<SessionTime>) -> Option<&PoseRunOwned> {
        let head = head?;
        self.runs.as_ref()?.runs.iter().rev().find(|run| run.start.raw() <= head.raw())
    }

    /// The other recording that is chosen.
    pub(crate) fn other(&self) -> Option<&PoseRunOwned> {
        let other = self.run?;
        self.runs.as_ref()?.runs.iter().find(|run| run.run == other)
    }

    /// What the robot is compared with.
    ///
    /// # Errors
    ///
    /// Why it is compared with nothing.
    pub(crate) fn against(&self, posed: &Posed, head: Option<SessionTime>) -> Result<GhostOf, &'static str> {
        let Some(other) = self.run else {
            return match (self.is_setpoint, posed.set.setpoints.is_empty()) {
                (true, false) => Ok(GhostOf::Setpoint),
                (true, true) => Err("No joint has a setpoint: open a joint in the list and choose one."),
                (false, _) => Err("Choose first what the robot is compared with."),
            };
        };
        if self.runs.is_some() && self.other().is_none() {
            return Err("The project does not have this recording any more: choose another one.");
        }
        if head.is_none() {
            return Err("The playhead is nowhere: put it into the recording to compare.");
        }
        let shown = self.shown(head).ok_or("The playhead is before the first recording of this robot.")?;
        if shown.run == other {
            return Err("The playhead is in this recording itself: put it into another one.");
        }
        Ok(GhostOf::Run { shown: shown.run, other })
    }

    /// Takes the pose that was read, and reads the one at `head` where another one shows.
    fn compare(&mut self, posed: &Arc<Posed>, head: Option<SessionTime>) {
        if let Some((wanted, mut call)) = self.reading.take() {
            if call.is_waiting() {
                self.reading = Some((wanted, call));
            } else {
                match call.take() {
                    Some(Ok(ghost)) => (self.read, self.unread) = (Some((wanted, ghost)), None),
                    Some(Err(why)) => (self.read, self.unread) = (None, Some((wanted, why.to_string()))),
                    None => {}
                }
            }
        }
        let Some((at, of)) = head.zip(self.against(posed, head).ok()) else {
            (self.read, self.unread) = (None, None);
            return;
        };
        // another ghost does not stand in for this one, an earlier moment of it does until the next answer
        self.read.take_if(|(read, _)| read.of != of || read.posed.reading.robot != posed.reading.robot);
        let wanted = Wanted { of, at, posed: Arc::clone(posed) };
        let is_read = self.read.as_ref().is_some_and(|(read, _)| *read == wanted);
        let is_failed = self.unread.as_ref().is_some_and(|(failed, _)| *failed == wanted);
        if self.reading.is_some() || ((is_read || is_failed) && !self.is_stale) {
            return;
        }
        self.is_stale = false;
        let (commands, of) = (self.commands.clone(), wanted.clone());
        let call = move |_: Caller| {
            let (commands, wanted) = (commands.clone(), of.clone());
            async move { commands.ghosted(wanted.posed, wanted.of, wanted.at).await.map_err(Failed::from) }
        };
        let call = sw_panels::run(&self.api, Spec::read("poses.ghost"), call);
        self.reading = Some((wanted, call));
    }

    /// The second pose that was read last.
    pub(crate) fn ghost(&self) -> Option<&Ghost> {
        self.read.as_ref().map(|(_, ghost)| ghost)
    }

    /// What did not read.
    pub(crate) fn failures(&self) -> impl Iterator<Item = String> {
        let unread = self.unread.as_ref().map(|(_, why)| format!("There is nothing to compare with: {why}"));
        let unlisted = self.unlisted.as_ref().map(|why| format!("The recordings do not read: {why}"));
        [unread, unlisted].into_iter().flatten()
    }

    /// The parts of the second robot that stand elsewhere than the measured ones, see-through in `colour` and not picked, and a word
    /// at the joints furthest off.
    pub(crate) fn drawn(&self, built: &Built, model: &Model, colour: Color32) -> (Vec<Part>, Vec<Mark>) {
        let Some((ghost, measured)) = self.ghost().zip(model.moment()) else {
            return (Vec::new(), Vec::new());
        };
        let own = places(measured).into_iter().chain(core::iter::repeat(None));
        let apart: Vec<_> = places(&ghost.moment)
            .into_iter()
            .zip(own)
            .map(|(place, own)| place.filter(|place| own.is_none_or(|own| is_apart(*place, own))))
            .collect();
        let part = |(mesh, place): (&Option<usize>, &Option<(Vec3, Quat)>)| {
            let ((at, turn), mesh) = (*place).zip(*mesh)?;
            let part = Part { mesh: Some(mesh), ..Part::default() }.at(at).turned(turn);
            Some(part.tinted(colour, TINT).see_through(OPACITY).as_guide())
        };
        let parts = built.meshes.iter().zip(&apart).filter_map(part).collect();
        let worst = ghost.worst();
        let named = [worst.turning, worst.sliding].into_iter().flatten().filter_map(|error| {
            let row = model.rows().iter().find(|row| row.name == error.joint.as_str())?;
            let (at, _) = (*apart.get(row.part?)?)?;
            Some(Mark::point(at, format!("{} of {}", self.word(), row.name)).color(colour))
        });
        (parts, named.collect())
    }
}
