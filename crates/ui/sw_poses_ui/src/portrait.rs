//! The Robot view drawn for a picture alone, on no screen (FILE-36): the robot in its pose at a time, and below it a lane with
//! its playhead at that very time. `picture.take`, the export window and a film draw it; no view of the person moves.
//!
//! Nothing old is drawn: a pass is ready once the meshes are there and the pose is that of the time asked.

use crate::rows::{self, Row};
use crate::scene::{self, Built, Colours, Tints, colours_of, marks, tints_of};
use crate::shown::arrows::{Inks, drawn as drawn_arrows, missing};
use crate::shown::{heat, path};
use egui::{Rect, TextStyle, Ui, UiBuilder, pos2, vec2};
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll, Waker};
use sw_across::Across;
use sw_api::sw_picture_api::LanePicture;
use sw_api::sw_picture_api::video::SceneOwned;
use sw_api_types::{SessionId, SessionTime, TimeRange, TrackId};
use sw_commands::{Commands, Posed};
use sw_export_ui::{DrawsPicture, PictureOf, Readiness, RenderState};
use sw_panels::Failed;
use sw_poses::moment::Moment;
use sw_poses_api::{PoseMomentOwned, TraceAtOwned};
use sw_timeline_ui::{Looked, Portrait};
use ve_theme::Tokens;
use ve_view3d::glam::Vec3;
use ve_view3d::{Camera, Mark, Part, View3d, ViewPreset};

/// The part of the height that a lane below the robot takes.
const LANE_PART: f32 = 0.35;
/// The least height of that lane, in points, where the robot keeps as much.
const LANE_LEAST: f32 = 110.0;
/// How much farther than the robot reaches the picture shows.
const MARGIN: f32 = 1.05;
/// Between the edge of the picture and what is said on it, in points.
const INSET: f32 = 6.0;

/// Most pose sets whose camera is remembered; the oldest goes.
const CAMERAS_MAX: usize = 64;

/// A read on its way.
type Call<T> = Pin<Box<dyn Future<Output = Result<T, String>> + Send>>;

/// The answer of `call` once it is there; the call is gone then. It never waits, and nothing is woken: look again later.
fn polled<T>(call: &mut Option<Call<T>>) -> Option<Result<T, String>> {
    let mut cx = Context::from_waker(Waker::noop());
    match call.as_mut()?.as_mut().poll(&mut cx) {
        Poll::Ready(answer) => {
            *call = None;
            Some(answer)
        }
        Poll::Pending => None,
    }
}

/// A robot and its shapes, in the colours they were built with.
pub(crate) struct Ready {
    pub(crate) posed: Arc<Posed>,
    pub(crate) built: Built,
    colours: Colours,
}

/// The robot of a pose set and how it stands at one time, read for pictures alone: off the thread that draws.
pub(crate) struct Stand {
    commands: Commands,
    set: String,
    robot: Option<Arc<Ready>>,
    loading: Option<(Colours, Call<Ready>)>,
    /// The pose read last; its time is in it.
    pose: Option<Pose>,
    reading: Option<(SessionTime, Call<Stood>)>,
    /// The path of its traced point is read too.
    has_path: bool,
    /// Why it will not read.
    failed: Option<String>,
}

/// How the robot stands at a time.
pub(crate) struct Pose {
    pub(crate) moment: Moment,
    pub(crate) told: PoseMomentOwned,
    pub(crate) rows: Vec<Row>,
    /// The path of the traced point up to that time, or why it is not drawn.
    path: Option<Result<TraceAtOwned, String>>,
}

/// The pose at a time and the path up to it, as they are read.
type Stood = (Moment, Option<Result<TraceAtOwned, String>>);

/// What is drawn of a robot: its shapes, and its pose where a time was asked.
pub(crate) type Standing<'a> = (&'a Ready, Option<&'a Pose>);

impl Stand {
    /// The pose set `set` of the project of `commands`.
    pub(crate) fn new(commands: Commands, set: String) -> Self {
        Self {
            commands,
            set,
            robot: None,
            loading: None,
            pose: None,
            reading: None,
            has_path: true,
            failed: None,
        }
    }

    /// Why it will not read, in words.
    pub(crate) fn failed(&self) -> Option<&str> {
        self.failed.as_deref()
    }

    /// The robot in `colours` as it stands `at` a time, or as its file has it; `None` until all of that is read. Each call goes on
    /// with the reads.
    pub(crate) fn at(&mut self, at: Option<SessionTime>, colours: Colours) -> Option<Standing<'_>> {
        if self.failed.is_some() || !self.read_robot(colours) {
            return None;
        }
        let robot = self.robot.clone()?;
        if let Some(at) = at
            && !self.read_pose(&robot, at)
        {
            return None;
        }
        let pose = self.pose.as_ref().filter(|_| at.is_some());
        Some((self.robot.as_deref()?, pose))
    }

    /// Reads the robot in `colours`; whether it is there.
    fn read_robot(&mut self, colours: Colours) -> bool {
        if self.robot.as_ref().is_some_and(|robot| robot.colours == colours) {
            return true;
        }
        if self.loading.as_ref().is_none_or(|(with, _)| *with != colours) {
            self.loading = Some((colours, load(self.commands.clone(), self.set.clone(), colours)));
        }
        let mut call = self.loading.take().map(|(_, call)| call);
        match polled(&mut call) {
            Some(Ok(robot)) => self.robot = Some(Arc::new(robot)),
            Some(Err(why)) => self.failed = Some(why),
            None => self.loading = call.map(|call| (colours, call)),
        }
        self.failed.is_none() && self.loading.is_none()
    }

    /// Reads how `robot` stands `at` a time; whether that is there.
    fn read_pose(&mut self, robot: &Ready, at: SessionTime) -> bool {
        if self.pose.as_ref().is_some_and(|pose| pose.told.at == at) {
            return true;
        }
        // a read of another time is of no use any more
        self.reading.take_if(|(of, _)| *of != at);
        let mut call = match self.reading.take() {
            Some((_, call)) => Some(call),
            None => Some(stand(self.commands.clone(), Arc::clone(&robot.posed), (at, self.has_path))),
        };
        match polled(&mut call) {
            Some(Ok((moment, path))) => {
                let told = moment.told();
                let rows = rows::rows(&robot.posed, (&[], &[]), Some((&moment, &told)));
                self.pose = Some(Pose { moment, told, rows, path });
            }
            Some(Err(why)) => self.failed = Some(why),
            None => self.reading = call.map(|call| (at, call)),
        }
        self.failed.is_none() && self.reading.is_none()
    }
}

/// Reads the pose set `set`, its robot and its meshes, and builds the shapes in `colours`.
fn load(commands: Commands, set: String, colours: Colours) -> Call<Ready> {
    Box::pin(async move {
        let posed = commands.posed(set).await.map_err(|why| Failed::from(why).to_string())?;
        let posed = Arc::new(posed);
        let built = commands.with_robot_files(Arc::clone(&posed), move |robot, folder| scene::build(robot, folder, colours));
        let built = built.await.map_err(|why| Failed::from(why).to_string())?;
        Ok(Ready { posed, built, colours })
    })
}

/// Reads how the robot of `posed` stands `at` a time, and the path of its traced point where it `has_path`.
fn stand(commands: Commands, posed: Arc<Posed>, (at, has_path): (SessionTime, bool)) -> Call<Stood> {
    Box::pin(async move {
        let moment = commands.standing(Arc::clone(&posed), at).await.map_err(|why| Failed::from(why).to_string())?;
        if !has_path || posed.set.trace.is_none() {
            return Ok((moment, None));
        }
        // a robot without its path is still a picture, which says why
        let path = commands.traced(posed, at).await.map_err(|why| Failed::from(why).to_string());
        Ok((moment, Some(path)))
    })
}

/// A camera that looks at a robot that reaches `reach` from the corner above, in a picture of `aspect`. It depends on no pose, so
/// that the robot moves and not the camera.
pub(crate) fn camera_on(reach: f32, aspect: f32) -> Camera {
    let mut camera = Camera { rotation: ViewPreset::Iso.rotation(), ..Camera::default() };
    camera.fit_sphere(Vec3::ZERO, reach * MARGIN, aspect);
    camera
}

/// Where the views looked at each pose set of each project from last, the last drawn last.
#[derive(Default)]
struct Cameras(Vec<((SessionId, String), Camera)>);

/// The view of the pose set `of` looks at it through `camera`: a picture of the set is taken from there too.
pub(crate) fn tell_camera(ctx: &egui::Context, of: (SessionId, &str), camera: Camera) {
    let is_same = |known: &(SessionId, String)| (known.0, known.1.as_str()) == of;
    Across::of(ctx).with(|Cameras(all)| {
        if all.last().is_some_and(|(known, last)| is_same(known) && *last == camera) {
            return;
        }
        all.retain(|(known, _)| !is_same(known));
        if all.len() >= CAMERAS_MAX {
            all.remove(0);
        }
        all.push(((of.0, of.1.to_owned()), camera));
    });
}

/// Where the last view of the pose set `of` looked at it from; `None` where none did.
fn camera_of(ctx: &egui::Context, of: (SessionId, &str)) -> Option<Camera> {
    Across::of(ctx).with(|Cameras(all)| {
        let last = all.iter().rev().find(|(known, _)| (known.0, known.1.as_str()) == of);
        last.map(|(_, camera)| *camera)
    })
}

/// The robot drawn in one egui context.
struct InContext {
    ctx: egui::Context,
    view: View3d,
    /// The robot whose shapes are in the view.
    robot: Option<Arc<Ready>>,
}

/// The lane below the robot.
struct Beside {
    track: TrackId,
    lane: Portrait,
}

/// A robot that no window shows, drawn by the code that draws it in one.
pub struct RobotPortrait {
    /// A window of the app, whose settings and colours it takes.
    ctx: egui::Context,
    stand: Stand,
    /// Where the last view of the set looked at it from; `None` where none did: from the corner above.
    camera: Option<Camera>,
    /// The time of a picture that asks for none.
    stood: Option<SessionTime>,
    of: PictureOf,
    /// What the playhead of a film moves over.
    film: Option<TimeRange>,
    beside: Option<Beside>,
    /// Whoever gets it may not see the frames of cameras.
    hides_cameras: bool,
    /// It is one of a row of small pictures: all of the robot from the corner above, and nothing written on it.
    is_small: bool,
    shown: Option<InContext>,
    /// The pose the robot was drawn with last, and where on the picture.
    drawn: Option<(Option<PoseMomentOwned>, Vec<Row>, Rect)>,
}

impl RobotPortrait {
    /// The robot of the pose set `set` in the session of `commands`, as it stands `at` a time. `ctx` is a window of the app.
    pub fn new(ctx: &egui::Context, commands: &Commands, (set, at): (&str, Option<SessionTime>)) -> Self {
        Self {
            ctx: ctx.clone(),
            stand: Stand::new(commands.clone(), set.to_owned()),
            camera: camera_of(ctx, (commands.focused(), set)),
            stood: at,
            of: PictureOf { view: 0, span: None, at, beside: None },
            film: None,
            beside: None,
            hides_cameras: false,
            is_small: false,
            shown: None,
            drawn: None,
        }
    }

    /// The robot of the pose set `set` for a row of small pictures, which moves through time with [Self::go_to].
    pub(crate) fn small(ctx: &egui::Context, commands: &Commands, set: &str) -> Self {
        let mut small = Self::new(ctx, commands, (set, None));
        (small.camera, small.is_small) = (None, true);
        // a path is too thin to be seen in one, and each costs a long read
        small.stand.has_path = false;
        small
    }

    /// The pose read last.
    pub(crate) fn pose(&self) -> Option<&Pose> {
        self.stand.pose.as_ref()
    }

    /// Forgets the pose read last: a track changed.
    pub(crate) fn forget(&mut self) {
        self.stand.pose = None;
        self.stand.reading = None;
    }

    /// The scene of a film: its playhead stands at the start of the span. `None` for one that shows no robot.
    ///
    /// # Errors
    ///
    /// In words, when the lane beside it has nothing to draw.
    pub fn of_scene(ctx: &egui::Context, commands: &Commands, scene: &SceneOwned) -> Option<Result<Self, String>> {
        let SceneOwned::Robot { set, beside, span, follows, width, height } = scene else {
            return None;
        };
        let mut made = Self::new(ctx, commands, (set, Some(span.start)));
        made.film = Some(*span);
        if let Some(track) = *beside {
            let picture = LanePicture {
                track,
                span: Some(*span),
                width: *width,
                height: *height,
                theme: None,
            };
            let lane = match Portrait::of_scene(ctx, commands, &SceneOwned::Lane { picture, follows: *follows }) {
                Ok(lane) => lane,
                Err(why) => return Some(Err(why)),
            };
            made.of = PictureOf { beside: Some(track), ..lane.of() };
            made.beside = Some(Beside { track, lane });
        }
        Some(Ok(made))
    }

    /// The same, a lane of a camera beside it blank: whoever gets it may not see frames (CAM-3).
    ///
    /// # Errors
    ///
    /// In words, when the lane cannot be told apart.
    pub fn without_cameras(mut self) -> Result<Self, String> {
        self.hides_cameras = true;
        let blank = |Beside { track, lane }| Ok::<_, String>(Beside { track, lane: lane.without_cameras()? });
        self.beside = self.beside.map(blank).transpose()?;
        Ok(self)
    }

    /// Moves the playhead: the next pass that is ready has the pose and the lane at that time.
    ///
    /// # Errors
    ///
    /// In words, when the lane does not take it.
    pub fn go_to(&mut self, at: SessionTime) -> Result<(), String> {
        self.of.at = Some(at);
        if let Some(Beside { lane, .. }) = &mut self.beside {
            lane.go_to(at)?;
            self.of.span = lane.of().span;
        }
        Ok(())
    }

    /// What the playhead of a film moves over; `None` of a picture.
    pub fn film_span(&self) -> Option<TimeRange> {
        self.film
    }

    /// Goes on with the reads; whether the first frame can be drawn. It never waits for them.
    ///
    /// # Errors
    ///
    /// In words, when the robot or its pose cannot be read.
    pub fn read_on(&mut self) -> Result<bool, String> {
        let colours = colours_of(&Tokens::of(&self.ctx, self.ctx.theme()));
        let is_read = self.stand.at(self.of.at, colours).is_some();
        self.stand.failed().map_or(Ok(is_read), |why| Err(why.to_owned()))
    }

    /// The lane heard with it: `other`, or the one below it; `None` where that is no sound.
    pub fn sound(&self, other: Option<TrackId>) -> Option<TrackId> {
        let lane = other.or(self.beside.as_ref().map(|beside| beside.track))?;
        Portrait::heard(&self.stand.commands, lane)
    }

    /// What it is called: the name of its pose set.
    pub fn title(&self) -> &str {
        &self.stand.set
    }

    /// What to draw it as.
    pub fn of(&self) -> PictureOf {
        self.of
    }

    /// The pose the robot was drawn with last; `None` before it was, and of a robot as its file has it.
    pub fn drawn(&self) -> Option<&PoseMomentOwned> {
        self.drawn.as_ref()?.0.as_ref()
    }

    /// Where the playhead of the lane below stands; `None` without a lane.
    pub fn lane_at(&self) -> Option<SessionTime> {
        self.beside.as_ref()?.lane.of().at
    }

    /// The joints as they were drawn last, each with its value or why it has none, and where the robot is on the picture, in points.
    pub fn joints(&self) -> Option<(Vec<(String, String)>, Rect)> {
        let (_, rows, rect) = self.drawn.as_ref()?;
        Some((rows.iter().map(|row| (row.name.clone(), row.state.words())).collect(), *rect))
    }

    /// What the lane below shows, as text.
    pub fn looked(&self, ctx: &egui::Context) -> Option<Looked> {
        self.beside.as_ref()?.lane.looked(ctx)
    }

    /// Has the lane `of` names below the robot, if it names one.
    fn set_beside(&mut self, of: PictureOf) -> Result<(), String> {
        if self.beside.as_ref().map(|beside| beside.track) != of.beside {
            let made = of.beside.map(|track| {
                let lane = Portrait::of_lane(&self.ctx, &self.stand.commands, (track, of.span))?;
                let lane = if self.hides_cameras { lane.without_cameras()? } else { lane };
                Ok::<_, String>(Beside { track, lane })
            });
            self.beside = made.transpose()?;
        }
        let Some(Beside { lane, .. }) = &mut self.beside else {
            return Ok(());
        };
        lane.begin(PictureOf { view: 0, beside: None, ..of })
    }

    /// Draws the robot in `room`; whether it was all there.
    fn robot(&mut self, ui: &mut Ui, (room, state): (Rect, &RenderState)) -> bool {
        let tokens = Tokens::of_ui(ui);
        let Some((ready, pose)) = self.stand.at(self.of.at, colours_of(&tokens)) else {
            return false;
        };
        let tints = tints_of(&tokens);
        let rows = pose.map_or_else(|| rows::rows(&ready.posed, (&[], &[]), None), |pose| pose.rows.clone());
        let robot = &ready.posed.reading.robot;
        let mut parts = ready.built.parts(robot, pose.map(|pose| &pose.moment), (&rows, None), tints);
        let beside = pose.map(|pose| beside_robot(&mut parts, (ready, pose), (&tokens, tints)));
        let (more, values, said) = beside.unwrap_or_default();
        let told = pose.map(|pose| pose.told.clone());
        let shown = self.shown.take().filter(|shown| shown.ctx == *ui.ctx());
        let mut shown = shown.unwrap_or_else(|| InContext { ctx: ui.ctx().clone(), view: View3d::new(state), robot: None });
        let kept = self.stand.robot.as_ref();
        if let Some(kept) = kept
            && shown.robot.as_ref().is_none_or(|own| !Arc::ptr_eq(own, kept))
        {
            shown.view.set_model(&kept.built.model);
            shown.view.camera = self.camera.unwrap_or_else(|| camera_on(kept.built.reach, room.aspect_ratio()));
            shown.robot = Some(Arc::clone(kept));
        }
        shown.view.marks = marks(&parts, (&rows, None), &[], tints);
        if !self.is_small {
            shown.view.marks.extend(values);
        }
        parts.extend(more);
        shown.view.parts = Some(parts);
        ui.scope_builder(UiBuilder::new().max_rect(room), |ui| shown.view.show_sized(ui, room.size()));
        self.shown = Some(shown);
        if told.is_some() && !self.is_small {
            without_value(ui, room, (&rows, said));
        }
        self.drawn = Some((told, rows, room));
        true
    }
}

/// Colours the `parts` of the robot by their quantity. The arrows and the path beside them, the values at these, and what is
/// missing, a line each.
fn beside_robot(
    parts: &mut [Part],
    (ready, pose): (&Ready, &Pose),
    (tokens, tints): (&Tokens, Tints),
) -> (Vec<Part>, Vec<Mark>, Vec<String>) {
    let heats = heat::told((&ready.posed, &pose.moment), &ve_chart_ui::palette(tokens));
    heat::tint(parts, &heats, tints);
    // a picture has nothing to hover: each value stands at its part, and the scale in the corner
    let named = heats.iter().filter_map(|heat| {
        let part = parts.get(heat.part?).filter(|part| part.mesh.is_some())?;
        Some(Mark::point(part.position, heat.text.clone()).color(heat.colour?))
    });
    let mut values: Vec<Mark> = named.collect();
    let mut said: Vec<String> = ready.posed.set.colour.iter().map(heat::scale_text).collect();
    said.extend(
        heats
            .iter()
            .filter(|heat| heat.colour.is_none())
            .map(|heat| format!("{}: {}", heat.name, heat.text)),
    );
    let (mut more, arrows) = drawn_arrows(&ready.built, &pose.moment, Inks::of(tokens));
    values.extend(arrows);
    said.extend(missing(&pose.moment));
    match (&pose.path, &ready.posed.set.trace) {
        (Some(Ok(path)), Some(of)) => {
            let (pieces, name) = path::drawn((&ready.built, &pose.moment), (path, of), path::ink(tokens));
            more.extend(pieces);
            values.extend(name);
        }
        (Some(Err(why)), _) => said.push(format!("The path is not drawn: {why}")),
        _ => {}
    }
    (more, values, said)
}

/// Says in a corner of `room` which joints have no value, whose parts are drawn grey as nobody knows them to be there, and the
/// other lines `said`.
fn without_value(ui: &Ui, room: Rect, (rows, mut said): (&[Row], Vec<String>)) {
    let missing = rows::foot(rows, None).missing;
    if !missing.is_empty() {
        said.insert(0, format!("No value, drawn grey: {}", missing.join(", ")));
    }
    if said.is_empty() {
        return;
    }
    let ink = Tokens::of_ui(ui).colors.text_muted;
    let words = ui
        .painter()
        .layout(said.join("\n"), TextStyle::Small.resolve(ui.style()), ink, room.width() - 2.0 * INSET);
    ui.painter().galley(room.min + vec2(INSET, INSET), words, ink);
}

/// The room of the robot in `all`, and that of a lane below it.
fn rooms(all: Rect, has_lane: bool) -> (Rect, Option<Rect>) {
    if !has_lane {
        return (all, None);
    }
    let lane = (all.height() * LANE_PART).max(LANE_LEAST).min(all.height() * 0.5);
    // whole points: a lane on a part of a pixel is blurred
    let edge = (all.bottom() - lane).round();
    let (robot, lane) = (all.with_max_y(edge), Rect::from_min_max(pos2(all.left(), edge), all.max));
    (robot, Some(lane))
}

impl DrawsPicture for RobotPortrait {
    fn begin(&mut self, of: PictureOf) -> Result<(), String> {
        self.set_beside(of)?;
        self.of = PictureOf { at: of.at.or(self.stood), ..of };
        self.shown = None;
        self.drawn = None;
        Ok(())
    }

    fn draw(&mut self, ui: &mut Ui, state: &RenderState) -> Readiness {
        let (robot, lane) = rooms(ui.available_rect_before_wrap(), self.beside.is_some());
        let mut is_ready = self.robot(ui, (robot, state));
        if let Some((room, beside)) = lane.zip(self.beside.as_mut()) {
            let drawn = ui.scope_builder(UiBuilder::new().max_rect(room), |ui| beside.lane.draw(ui, state));
            is_ready &= drawn.inner == Readiness::Ready;
        }
        if is_ready { Readiness::Ready } else { Readiness::Waiting }
    }

    fn failed(&self) -> Option<String> {
        let lane = || self.beside.as_ref()?.lane.failed();
        self.stand.failed().map(str::to_owned).or_else(lane)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lane_takes_a_part_of_the_height_and_at_most_half() {
        let all = |height| Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, height));
        let heights = |height| {
            let (robot, lane) = rooms(all(height), true);
            (robot.height(), lane.map(|lane| lane.height()))
        };
        assert_eq!(heights(600.0), (390.0, Some(210.0)));
        assert_eq!(heights(240.0), (130.0, Some(110.0)), "the least a lane has room in");
        assert_eq!(heights(100.0), (50.0, Some(50.0)));
        assert_eq!(rooms(all(300.0), false), (all(300.0), None));
    }

    #[test]
    fn an_answer_is_given_once_and_a_call_without_one_stays() {
        let mut call: Option<Call<u8>> = Some(Box::pin(core::future::ready(Ok(3))));
        assert_eq!(polled(&mut call), Some(Ok(3)));
        assert!(call.is_none(), "it is gone");
        let mut call: Option<Call<u8>> = Some(Box::pin(core::future::pending()));
        assert_eq!(polled(&mut call), None);
        assert!(call.is_some(), "it is still on its way");
    }
}
