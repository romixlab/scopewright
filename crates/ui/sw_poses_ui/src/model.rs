//! What the view follows and asks for: the playhead, the pose set and its robot, the pose there, and the changes of bindings.
//!
//! Every read runs off the window's thread, one of a kind at a time. What was read last stays until the next answer.

use crate::offers::{self, Offers};
use crate::rows::{self, Foot, Row};
use crate::scene::{self, Built, Colours};
use egui::Context;
use std::sync::Arc;
use sw_api::Caller;
use sw_api::sw_poses_api::Poses as _;
use sw_api::sw_session_api::ChangeKind;
use sw_api_types::{SessionId, SessionTime, SourceRefOwned, TrackRef};
use sw_commands::{Commands, Posed};
use sw_panels::{Api, Changes, Failed, Started};
use sw_poses::moment::Moment;
use sw_poses_api::{
    ArrowBindingOwned, ArrowPlaceOwned, ArrowScale, ArrowShows, ColourBindingOwned, JointBindingOwned, POSE_NAME_MAX, PoseMomentOwned,
    SetpointOwned, TraceBindingOwned,
};
use ve_basics::calls::Trigger as _;
use ve_basics::calls::im_promise::{Promise, Spec};
use ww_api::prelude::MaxLen;
use ww_si::Millis;

/// How often the playhead is looked at while it moves in a window that draws nothing else.
const FRAME: Millis<u32> = Millis::new(16);
/// How long a read takes before the view says that it waits, in seconds of the window's time.
const SAID_AFTER: f64 = 0.1;
/// Most changes of bindings on their way at once.
const CHANGES_MAX: usize = 8;

/// The pose at a time, of a set as it was read then.
pub(crate) struct Read {
    pub(crate) moment: Moment,
    pub(crate) told: PoseMomentOwned,
    of: Arc<Posed>,
}

/// A read of a pose on its way.
struct Reading {
    at: SessionTime,
    of: Arc<Posed>,
    /// When it was asked for, in the window's time.
    since: f64,
    answer: Promise<Moment, Failed>,
}

/// A change of a binding that the person asked for.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Ask {
    Bind(JointBindingOwned),
    /// The joint of this name loses its track.
    Unbind(String),
    Setpoint(SetpointOwned),
    /// The joint of this name loses its setpoint.
    NoSetpoint(String),
    /// Something beside the pose.
    Beside(Beside),
}

/// A change of what is shown beside the pose.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Beside {
    Arrow(ArrowBindingOwned),
    /// The arrow at this place that shows this goes away.
    NoArrow(ArrowPlaceOwned, ArrowShows),
    ArrowScale(ArrowScale),
    /// What colours the parts; `None` for the colours of the robot file.
    Colour(Option<ColourBindingOwned>),
    /// The point whose path is drawn; `None` for no path.
    Trace(Option<TraceBindingOwned>),
}

/// Has the pose set `name` changed as `change` says.
async fn send(caller: Caller, name: String, change: Ask) -> Result<(), Failed> {
    let name = MaxLen::new(name).map_err(|why| Failed::new(why.to_string()))?;
    let joint = |joint: String| MaxLen::new(joint).map_err(|why| Failed::new(why.to_string()));
    let done = match change {
        Ask::Bind(binding) => caller.poses().bind(&caller.cx(), name, binding).await,
        Ask::Unbind(of) => caller.poses().unbind(&caller.cx(), name, joint(of)?).await,
        Ask::Setpoint(setpoint) => caller.poses().bind_setpoint(&caller.cx(), name, setpoint).await,
        Ask::NoSetpoint(of) => caller.poses().unbind_setpoint(&caller.cx(), name, joint(of)?).await,
        Ask::Beside(change) => return send_beside(caller, name, change).await,
    };
    done.map_err(Failed::from)
}

/// The same for what is shown beside the pose.
async fn send_beside(caller: Caller, name: MaxLen<String, POSE_NAME_MAX>, change: Beside) -> Result<(), Failed> {
    let done = match change {
        Beside::Arrow(arrow) => caller.poses().bind_arrow(&caller.cx(), name, arrow).await,
        Beside::NoArrow(place, shows) => caller.poses().unbind_arrow(&caller.cx(), name, place, shows).await,
        Beside::ArrowScale(scale) => caller.poses().scale_arrows(&caller.cx(), name, scale).await,
        Beside::Colour(colour) => caller.poses().bind_colour(&caller.cx(), name, colour).await,
        Beside::Trace(trace) => caller.poses().bind_trace(&caller.cx(), name, trace).await,
    };
    done.map_err(Failed::from)
}

/// One pose set as the view knows it.
pub(crate) struct Model {
    api: Api,
    commands: Commands,
    /// The name of the pose set.
    name: String,
    /// The project in front, which the reads and the calls go to.
    project: SessionId,
    /// What tells that files of the project changed, and what tells that its tracks did.
    files: Changes,
    tracks: Changes,
    posed: Option<Arc<Posed>>,
    posing: Option<Promise<Posed, Failed>>,
    /// The files changed since the last read of the set started.
    is_set_stale: bool,
    unposed: Option<String>,
    built: Option<Arc<Built>>,
    /// The robot that is built or is on its way, and with which colours.
    built_of: Option<(Arc<Posed>, Colours)>,
    building: Option<Promise<Built, Failed>>,
    unbuilt: Option<String>,
    read: Option<Read>,
    reading: Option<Reading>,
    /// The tracks changed since the last read of a pose started.
    is_pose_stale: bool,
    /// How often the files of the project and its tracks changed since the view opened.
    changes: (u64, u64),
    /// Why the last read of a pose failed, and the time it was of.
    unread: Option<(SessionTime, String)>,
    /// The tracks of the bindings of the set, then those of its setpoints, in their order, each with all its takes; `None` until
    /// they are looked up anew.
    bound: Option<(Vec<Vec<TrackRef>>, Vec<Vec<TrackRef>>)>,
    rows: Vec<Row>,
    foot: Foot,
    offers: Option<Offers>,
    offering: Option<Promise<Offers, Failed>>,
    are_offers_stale: bool,
    /// Why the tracks to bind to were not read.
    unoffered: Option<String>,
    asked: Started<()>,
    /// Why the last change was refused.
    refused: Option<String>,
}

/// Whether a change of `kind` can change what a track holds at a time.
pub(crate) const fn moves(kind: &ChangeKind) -> bool {
    matches!(kind, ChangeKind::Items { .. } | ChangeKind::Tapes | ChangeKind::Capture | ChangeKind::Gap)
}

/// Whether a change of `kind` can change a file of the project.
const fn writes(kind: &ChangeKind) -> bool {
    matches!(kind, ChangeKind::Data | ChangeKind::Sessions | ChangeKind::Gap)
}

/// The answer of `call` once it is there; the call is gone then.
pub(crate) fn answer<T>(call: &mut Option<Promise<T, Failed>>) -> Option<Result<T, String>> {
    if call.as_mut()?.is_waiting() {
        return None;
    }
    let mut call = call.take()?;
    Some(call.take()?.map_err(|why| why.to_string()))
}

impl Model {
    pub(crate) fn new((api, commands): (Api, Commands), name: String) -> Self {
        Self {
            files: sw_panels::change_feed(api.clone(), writes),
            tracks: sw_panels::change_feed(api.clone(), moves),
            project: commands.focused(),
            api,
            commands,
            name,
            posed: None,
            posing: None,
            is_set_stale: true,
            unposed: None,
            built: None,
            built_of: None,
            building: None,
            unbuilt: None,
            read: None,
            reading: None,
            is_pose_stale: true,
            changes: (0, 0),
            unread: None,
            bound: None,
            rows: Vec::new(),
            foot: Foot::default(),
            offers: None,
            offering: None,
            are_offers_stale: true,
            unoffered: None,
            asked: Started::with_max(CHANGES_MAX),
            refused: None,
        }
    }

    /// Takes what came since the last frame, and reads what is due; the playhead, `None` while it is nowhere.
    pub(crate) fn follow(&mut self, ctx: &Context, colours: Colours) -> Option<SessionTime> {
        if self.commands.focused() != self.project {
            *self = Self::new((self.api.clone(), self.commands.clone()), core::mem::take(&mut self.name));
        }
        if self.files.start(ctx) {
            // the read below is no part of the feed: a change that came meanwhile makes the next one due
            self.files.done(ctx);
            self.is_set_stale = true;
            self.changes.0 += 1;
        }
        if self.tracks.start(ctx) {
            self.tracks.done(ctx);
            (self.is_pose_stale, self.are_offers_stale) = (true, true);
            self.bound = None;
            self.changes.1 += 1;
        }
        for done in self.asked.poll() {
            self.refused = done.err().map(|why| why.to_string());
        }
        self.read_set();
        self.build(colours);
        let playing = sw_timeline_ui::playing_now(ctx, self.project).and_then(|playing| playing.at);
        if playing.is_some() {
            ctx.request_repaint_after(FRAME.into());
        }
        let head = playing.or_else(|| self.commands.playhead());
        self.read_pose(ctx, head);
        self.tell();
        head
    }

    /// Takes the pose set that was read, and reads it anew where the files changed.
    fn read_set(&mut self) {
        match answer(&mut self.posing) {
            Some(Ok(posed)) => {
                self.unposed = None;
                // the same set keeps its pose and its shapes
                if self.posed.as_deref() != Some(&posed) {
                    self.posed = Some(Arc::new(posed));
                    (self.bound, self.is_pose_stale) = (None, true);
                }
            }
            Some(Err(why)) => {
                (self.posed, self.read, self.unposed) = (None, None, Some(why));
                self.bound = None;
            }
            None => {}
        }
        if self.is_set_stale && self.posing.is_none() {
            self.is_set_stale = false;
            let (commands, name) = (self.commands.clone(), self.name.clone());
            let call = move |_: Caller| {
                let (commands, name) = (commands.clone(), name.clone());
                async move { commands.posed(name).await.map_err(Failed::from) }
            };
            self.posing = Some(sw_panels::run(&self.api, Spec::read("poses.view"), call));
        }
    }

    /// Takes the shapes that were built, and builds those of another robot or in other `colours`.
    fn build(&mut self, colours: Colours) {
        match answer(&mut self.building) {
            Some(Ok(built)) => (self.built, self.unbuilt) = (Some(Arc::new(built)), None),
            Some(Err(why)) => (self.built, self.unbuilt) = (None, Some(why)),
            None => {}
        }
        let Some(posed) = &self.posed else { return };
        let looks_same = |(of, with): &(Arc<Posed>, Colours)| {
            let is_same = of.set.robot == posed.set.robot && of.meshes == posed.meshes && of.reading.robot == posed.reading.robot;
            is_same && *with == colours
        };
        if self.building.is_some() || self.built_of.as_ref().is_some_and(looks_same) {
            return;
        }
        // the shapes of another robot do not stand in for it
        if self.built_of.as_ref().is_some_and(|(of, _)| of.reading.robot != posed.reading.robot) {
            self.built = None;
        }
        let (commands, posed) = (self.commands.clone(), Arc::clone(posed));
        self.built_of = Some((Arc::clone(&posed), colours));
        let call = move |_: Caller| {
            let (commands, posed) = (commands.clone(), Arc::clone(&posed));
            async move {
                let built = commands.with_robot_files(posed, move |robot, folder| scene::build(robot, folder, colours));
                built.await.map_err(Failed::from)
            }
        };
        self.building = Some(sw_panels::run(&self.api, Spec::read("poses.shapes"), call));
    }

    /// Takes the pose that was read.
    fn take_pose(&mut self) {
        let Some(Reading { at, of, since, mut answer }) = self.reading.take() else {
            return;
        };
        if answer.is_waiting() {
            self.reading = Some(Reading { at, of, since, answer });
            return;
        }
        match answer.take() {
            Some(Ok(moment)) => {
                let told = moment.told();
                (self.read, self.unread) = (Some(Read { moment, told, of }), None);
            }
            Some(Err(why)) => (self.read, self.unread) = (None, Some((at, why.to_string()))),
            None => {}
        }
        self.rows.clear();
    }

    /// Takes the pose that was read, and reads the one at `head` where another one shows.
    fn read_pose(&mut self, ctx: &Context, head: Option<SessionTime>) {
        self.take_pose();
        let Some((head, posed)) = head.zip(self.posed.as_ref()) else {
            if self.read.take().is_some() {
                self.rows.clear();
            }
            return;
        };
        let is_read = self.read.as_ref().is_some_and(|read| read.told.at == head && Arc::ptr_eq(&read.of, posed));
        let is_failed = self.unread.as_ref().is_some_and(|(at, _)| *at == head);
        if self.reading.is_some() || ((is_read || is_failed) && !self.is_pose_stale) {
            return;
        }
        self.is_pose_stale = false;
        let (commands, of) = (self.commands.clone(), Arc::clone(posed));
        let call = move |_: Caller| {
            let (commands, posed) = (commands.clone(), Arc::clone(&of));
            async move { commands.standing(posed, head).await.map_err(Failed::from) }
        };
        self.reading = Some(Reading {
            at: head,
            of: Arc::clone(posed),
            since: ctx.input(|input| input.time),
            answer: sw_panels::run(&self.api, Spec::read("poses.pose"), call),
        });
    }

    /// Works out what the list and the foot say, where something of it is new.
    fn tell(&mut self) {
        let Some(posed) = &self.posed else {
            self.rows.clear();
            self.foot = Foot::default();
            return;
        };
        if self.bound.is_none() {
            let tracks = |source: &SourceRefOwned| self.commands.recordings_of(source.role.0.as_str(), source.path.as_str());
            let measured = posed.set.joints.iter().map(|bound| tracks(&bound.source)).collect();
            let told = posed.set.setpoints.iter().map(|setpoint| tracks(&setpoint.source)).collect();
            self.bound = Some((measured, told));
            self.rows.clear();
        }
        if self.rows.is_empty() {
            let read = self.read.as_ref().filter(|read| read.of.reading.robot == posed.reading.robot);
            let (measured, told) = self
                .bound
                .as_ref()
                .map_or((&[][..], &[][..]), |(measured, told)| (measured.as_slice(), told.as_slice()));
            self.rows = rows::rows(posed, (measured, told), read.map(|read| (&read.moment, &read.told)));
            self.foot = rows::foot(&self.rows, read.map(|read| &read.told));
        }
    }

    /// Asks for `change`.
    pub(crate) fn ask(&mut self, change: Ask) {
        let (api, name) = (&self.api, self.name.clone());
        let started = self
            .asked
            .start(|| sw_panels::spawn(api, "poses.bind", move |caller| send(caller, name, change)));
        if let Err(why) = started {
            self.refused = Some(why.to_string());
        }
    }

    /// Reads the numbers a joint can be bound to, at first and after the tracks changed. Called while a form shows them.
    pub(crate) fn read_offers(&mut self) {
        if let Some(answer) = answer(&mut self.offering) {
            // the list before stays when the project does not read
            match answer {
                Ok(offers) => (self.offers, self.unoffered) = (Some(offers), None),
                Err(why) => self.unoffered = Some(why),
            }
        }
        if self.are_offers_stale && self.offering.is_none() {
            self.are_offers_stale = false;
            let commands = self.commands.clone();
            let call = move |_: Caller| {
                let commands = commands.clone();
                async move {
                    let own = commands.clone();
                    let read = commands.blocking("sw-robot-tracks", move || offers::read(&own)).await;
                    read.map_err(Failed::from)?.map_err(Failed::new)
                }
            };
            self.offering = Some(sw_panels::run(&self.api, Spec::read("poses.tracks"), call));
        }
    }

    /// The numbers a joint can be bound to; `None` before the first answer of [Self::read_offers].
    pub(crate) const fn offers(&self) -> Option<&Offers> {
        self.offers.as_ref()
    }

    /// Whether the pose shown is not that of `head` yet, and this lasts long enough to say so.
    pub(crate) fn is_loading(&self, ctx: &Context, head: Option<SessionTime>) -> bool {
        if head.is_none() || self.posed.is_none() {
            return self.posing.is_some() && self.posed.is_none();
        }
        let Some(reading) = &self.reading else { return false };
        let lasted = ctx.input(|input| input.time) - reading.since;
        if lasted < SAID_AFTER {
            ctx.request_repaint_after_secs((SAID_AFTER - lasted) as f32);
        }
        lasted >= SAID_AFTER
    }

    /// How often the files of the project changed, and its tracks.
    pub(crate) const fn changes(&self) -> (u64, u64) {
        self.changes
    }

    pub(crate) fn posed(&self) -> Option<&Arc<Posed>> {
        self.posed.as_ref()
    }

    pub(crate) fn built(&self) -> Option<&Arc<Built>> {
        self.built.as_ref()
    }

    /// The pose read last, of the robot that shows.
    pub(crate) fn moment(&self) -> Option<&Moment> {
        let posed = self.posed.as_ref()?;
        let read = self.read.as_ref().filter(|read| read.of.reading.robot == posed.reading.robot)?;
        Some(&read.moment)
    }

    /// The same with the pose set it was read of, which may be an earlier one than [Self::posed] for a moment.
    pub(crate) fn stood(&self) -> Option<(&Posed, &Moment)> {
        let moment = self.moment()?;
        Some((&*self.read.as_ref()?.of, moment))
    }

    pub(crate) fn rows(&self) -> &[Row] {
        &self.rows
    }

    pub(crate) fn foot(&self) -> &Foot {
        &self.foot
    }

    pub(crate) const fn api(&self) -> &Api {
        &self.api
    }

    pub(crate) const fn project(&self) -> SessionId {
        self.project
    }

    /// The name of the pose set.
    pub(crate) fn name(&self) -> &str {
        &self.name
    }

    /// What did not read, and why the last change was refused, a line each.
    pub(crate) fn failures(&self) -> impl Iterator<Item = String> {
        let refused = self.refused.as_ref().map(|why| format!("The binding stays as it was: {why}"));
        let unread = self.unread.as_ref().map(|(_, why)| why.clone());
        [self.unposed.clone(), self.unbuilt.clone(), unread, self.unoffered.clone(), refused]
            .into_iter()
            .flatten()
    }
}
