//! The robot as a row of small pictures (FILE-36): each is drawn at a moment of its own by a thread that no window waits for, and at
//! most [PICTURES_MAX] are kept.

mod lane;
mod shown;

use crate::portrait::RobotPortrait;
use egui::{ColorImage, Theme, vec2};
use eventfull_export_picture::{Offscreen, Painted, PictureSize, Readback};
use lane::RowLane;
pub(crate) use shown::{ShownRow, follow, why_not};
use std::collections::BTreeMap;
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread::{Builder, park_timeout};
use std::time::{Duration, Instant};
use sw_api_types::{SessionTime, TrackId};
use sw_commands::Commands;
use sw_export_ui::{DrawsPicture as _, RenderState};
use sw_poses_api::{BaseAt, JointStateAt, PoseMomentOwned};
use sw_session_host::lock::locked;
use sw_timeline_ui::GivenLane;
use ve_theme::Tokens;
use ww_si::Count;
use ww_si::units::Item;

/// Most small pictures kept of one robot; the one drawn longest ago that no lane shows goes first.
pub const PICTURES_MAX: Count<Item, u32> = Count::new(256);
/// The size of a small picture, in pixels.
const PICTURE: [u16; 2] = [160, 120];
/// How long the thread rests while a read or the GPU has no answer yet.
const REST: Duration = Duration::from_millis(1);
/// How long a picture may take before the row gives up.
const DRAWN_WITHIN: Duration = Duration::from_secs(30);

/// A moment of the row.
#[derive(Debug, Clone)]
pub struct Shot {
    /// The pose it is of, as `poses.pose` tells it.
    pub told: Arc<PoseMomentOwned>,
    /// The robot; `None` where a joint has no value: the lane says "no pose" there.
    pub picture: Option<Arc<ColorImage>>,
    /// Each joint with its value, or why it has none.
    pub joints: Arc<[(String, String)]>,
    /// The state of the tracks it was read in.
    of: u64,
    /// When it was drawn, among the others.
    nth: u64,
}

/// What the lanes and the thread share.
#[derive(Default)]
struct Shared {
    held: Mutex<Held>,
    /// Told when there may be something to draw, and when the thread ends.
    woken: Condvar,
}

#[derive(Default)]
struct Held {
    /// The moments that each lane shows, in the order they are drawn in. A lane has a number.
    wanted: BTreeMap<u64, Vec<SessionTime>>,
    /// The window of each lane, which draws again when a picture is there.
    windows: BTreeMap<u64, egui::Context>,
    lanes: u64,
    shots: BTreeMap<SessionTime, Shot>,
    drawn: u64,
    /// The colours of the window.
    theme: Option<Theme>,
    /// Counts the changes of the files of the robot, or of the colours, and those of the tracks.
    files: u64,
    tracks: u64,
    failed: Option<String>,
    is_over: bool,
}

/// What the thread draws next.
struct Next {
    at: SessionTime,
    files: u64,
    tracks: u64,
}

impl Held {
    fn is_wanted(&self, at: SessionTime) -> bool {
        self.wanted.values().any(|all| all.contains(&at))
    }

    /// Makes room for one more picture; whether there is.
    fn make_room(&mut self) -> bool {
        if self.shots.len() < PICTURES_MAX.get() as usize {
            return true;
        }
        let unseen = self.shots.iter().filter(|(at, _)| !self.is_wanted(**at));
        let oldest = unseen.min_by_key(|(_, shot)| shot.nth).map(|(at, _)| *at);
        oldest.is_some_and(|at| self.shots.remove(&at).is_some())
    }

    /// The next moment without a picture, else one whose picture was read before the tracks changed.
    fn next(&mut self) -> Option<Next> {
        if self.failed.is_some() {
            return None;
        }
        let wanted: Vec<SessionTime> = self.wanted.values().flatten().copied().collect();
        let missing = wanted.iter().find(|at| !self.shots.contains_key(at)).copied();
        let at = match missing {
            Some(at) if self.make_room() => at,
            _ => *wanted.iter().find(|at| self.shots.get(at).is_some_and(|shot| shot.of != self.tracks))?,
        };
        Some(Next { at, files: self.files, tracks: self.tracks })
    }

    /// Keeps `shot`, unless the files changed since it was begun.
    fn keep(&mut self, next: &Next, mut shot: Shot) {
        if next.files != self.files {
            return;
        }
        self.drawn += 1;
        (shot.of, shot.nth) = (next.tracks, self.drawn);
        self.shots.insert(next.at, shot);
    }

    /// Everything is drawn anew.
    fn start_over(&mut self) {
        self.files += 1;
        self.shots.clear();
        self.failed = None;
    }
}

/// The small pictures of one robot, for as many lanes as show it. Its thread ends with it.
pub struct RobotRow {
    shared: Arc<Shared>,
    name: String,
    /// The lane of a joint of the robot, which its row goes under.
    after: Option<TrackId>,
}

impl Drop for RobotRow {
    fn drop(&mut self) {
        locked(&self.shared.held).is_over = true;
        self.shared.woken.notify_all();
    }
}

impl RobotRow {
    /// The row of the pose set `set` of the project that `commands` show now. `state` is the GPU of the window of `ctx`. Its lane goes
    /// after that of `after`.
    ///
    /// # Errors
    ///
    /// The thread does not start.
    pub fn new(
        (ctx, state): (&egui::Context, RenderState),
        commands: &Commands,
        (set, after): (&str, Option<TrackId>),
    ) -> Result<Self, std::io::Error> {
        let shared = Arc::new(Shared::default());
        let artist = Artist {
            portrait: RobotPortrait::small(ctx, &commands.kept_to_project(), set),
            ctx: ctx.clone(),
            state,
            commands: commands.kept_to_project(),
            set: set.to_owned(),
            offscreen: None,
            read: (0, 0),
        };
        start(artist, Arc::clone(&shared))?;
        Ok(Self { shared, name: set.to_owned(), after })
    }

    /// The files of the robot may have changed: each picture is drawn anew.
    pub fn files_changed(&self) {
        locked(&self.shared.held).start_over();
        self.shared.woken.notify_all();
    }

    /// The tracks changed: each pose is read anew, and drawn where it is another. The pictures stay until then.
    pub fn tracks_changed(&self) {
        locked(&self.shared.held).tracks += 1;
        self.shared.woken.notify_all();
    }

    /// What a lane of a timeline draws of it; each timeline has a lane of its own.
    pub fn viewer(&self) -> RowViewer {
        let mut held = locked(&self.shared.held);
        held.lanes += 1;
        RowViewer { shared: Arc::clone(&self.shared), lane: held.lanes }
    }

    /// Gives the timelines of the project in front of `commands` a lane with it, in all windows, as long as the answer is held;
    /// `None` where there are too many such lanes.
    pub(crate) fn give(&self, ctx: &egui::Context, commands: &Commands) -> Option<Arc<GivenLane>> {
        let (shared, name, after) = (Arc::clone(&self.shared), self.name.clone(), self.after);
        let id = format!("scopewright.robot.{name}");
        sw_timeline_ui::give_lane(ctx, (commands.focused(), id), move || {
            let mut held = locked(&shared.held);
            held.lanes += 1;
            let viewer = RowViewer { shared: Arc::clone(&shared), lane: held.lanes };
            drop(held);
            Box::new(RowLane::new(viewer, &name, after))
        })
    }
}

/// One lane's hold of the pictures.
pub struct RowViewer {
    shared: Arc<Shared>,
    lane: u64,
}

impl Drop for RowViewer {
    fn drop(&mut self) {
        let mut held = locked(&self.shared.held);
        held.wanted.remove(&self.lane);
        held.windows.remove(&self.lane);
    }
}

impl RowViewer {
    /// The lane shows the moments `all` in the window of `ctx`: those without a picture are drawn, the first first, at most
    /// [PICTURES_MAX]. The window draws again when one is there.
    pub fn want(&self, mut all: Vec<SessionTime>, ctx: &egui::Context) {
        let theme = ctx.theme();
        all.truncate(PICTURES_MAX.get() as usize);
        let mut held = locked(&self.shared.held);
        let is_recoloured = held.theme.replace(theme).is_some_and(|had| had != theme);
        if is_recoloured {
            held.start_over();
        }
        if held.windows.get(&self.lane) != Some(ctx) {
            held.windows.insert(self.lane, ctx.clone());
        }
        if is_recoloured || held.wanted.get(&self.lane) != Some(&all) {
            held.wanted.insert(self.lane, all);
            self.shared.woken.notify_all();
        }
    }

    /// The picture `at` a moment, once it is drawn.
    pub fn shot(&self, at: SessionTime) -> Option<Shot> {
        locked(&self.shared.held).shots.get(&at).cloned()
    }

    /// Why nothing is drawn, in words.
    pub fn failed(&self) -> Option<String> {
        locked(&self.shared.held).failed.clone()
    }

    /// How many pictures are kept.
    pub fn kept(&self) -> Count<Item, u32> {
        Count::new(u32::try_from(locked(&self.shared.held).shots.len()).unwrap_or(u32::MAX))
    }
}

/// Whether `told` places every part that a track moves.
fn has_pose(told: &PoseMomentOwned) -> bool {
    let is_held = told.joints.iter().all(|joint| matches!(joint.state, JointStateAt::Held { .. }));
    is_held && !told.joints.is_empty() && !matches!(told.base, Some(BaseAt::NoValue { .. }))
}

/// Has `artist` draw what the lanes of `shared` want, on a thread of its own.
fn start(artist: Artist, shared: Arc<Shared>) -> Result<(), std::io::Error> {
    // it ends when the row is dropped; what fails is told in the lane
    Builder::new().name("robot-row".to_owned()).spawn(move || artist.draw_all(&shared)).map(drop)
}

/// What the thread draws with.
struct Artist {
    ctx: egui::Context,
    state: RenderState,
    commands: Commands,
    set: String,
    portrait: RobotPortrait,
    /// Where the pictures are laid out, and the colours of the window it was made in.
    offscreen: Option<Offscreen>,
    /// The state of the files and of the tracks that the portrait has read.
    read: (u64, u64),
}

impl Artist {
    /// Draws what the lanes of `shared` want until the row is gone. Their windows draw again for each picture.
    fn draw_all(mut self, shared: &Shared) {
        while let Some((next, had)) = Self::next(shared) {
            let drawn = self.draw(&next, had);
            let mut held = locked(&shared.held);
            match drawn {
                Ok(shot) => held.keep(&next, shot),
                Err(why) if next.files == held.files => held.failed = Some(why),
                // it was of files that are gone
                Err(_) => {}
            }
            let windows: Vec<egui::Context> = held.windows.values().cloned().collect();
            drop(held);
            windows.iter().for_each(egui::Context::request_repaint);
        }
    }

    /// Waits for something to draw, with the picture that is there of it; `None` once the row is gone.
    fn next(shared: &Shared) -> Option<(Next, Option<Shot>)> {
        let mut held = locked(&shared.held);
        loop {
            if held.is_over {
                return None;
            }
            if let Some(next) = held.next() {
                let had = held.shots.get(&next.at).cloned();
                return Some((next, had));
            }
            held = shared.woken.wait(held).unwrap_or_else(PoisonError::into_inner);
        }
    }

    /// The picture of `next`: `had` where its pose is still the same.
    fn draw(&mut self, next: &Next, had: Option<Shot>) -> Result<Shot, String> {
        self.follow(next);
        let since = Instant::now();
        self.read(next.at, since)?;
        let pose = self.portrait.pose().ok_or("The robot has no pose")?;
        if let Some(had) = had
            && *had.told == pose.told
        {
            return Ok(had);
        }
        let told = Arc::new(pose.told.clone());
        let joints = pose.rows.iter().map(|row| (row.name.clone(), row.state.words())).collect();
        let picture = has_pose(&told).then(|| self.picture(since)).transpose()?;
        Ok(Shot { told, picture: picture.map(Arc::new), joints, of: 0, nth: 0 })
    }

    /// Forgets what was read before the changes that `next` comes after.
    fn follow(&mut self, next: &Next) {
        if self.read.0 != next.files {
            self.portrait = RobotPortrait::small(&self.ctx, &self.commands, &self.set);
            self.offscreen = None;
        } else if self.read.1 != next.tracks {
            self.portrait.forget();
        }
        self.read = (next.files, next.tracks);
    }

    /// Waits for the robot, its meshes and its pose `at` a time, for a picture begun `since` then.
    fn read(&mut self, at: SessionTime, since: Instant) -> Result<(), String> {
        self.portrait.go_to(at)?;
        while !self.portrait.read_on()? {
            rest(since)?;
        }
        Ok(())
    }

    /// The robot in the pose just read, on the GPU and back.
    fn picture(&mut self, since: Instant) -> Result<ColorImage, String> {
        let offscreen = match &mut self.offscreen {
            Some(offscreen) => {
                offscreen.next_frame();
                offscreen
            }
            none => none.insert(offscreen(&self.ctx, &self.state)?),
        };
        let painted = laid_out(offscreen, &mut self.portrait, since)?;
        read_back(offscreen.render(painted.shapes, painted.ground), since)
    }
}

/// Lays `portrait` out on `offscreen`, over as many passes as it takes, for a picture begun `since` then.
fn laid_out(offscreen: &mut Offscreen, portrait: &mut RobotPortrait, since: Instant) -> Result<Painted, String> {
    loop {
        let painted = offscreen
            .layout(since.elapsed(), &mut |ui, state| portrait.draw(ui, state))
            .map_err(|why| why.to_string())?;
        if let Some(why) = portrait.failed() {
            return Err(why);
        }
        if let Some(painted) = painted {
            return Ok(painted);
        }
        rest(since)?;
    }
}

/// Waits for the picture that the GPU draws, begun `since` then.
fn read_back(mut readback: Readback, since: Instant) -> Result<ColorImage, String> {
    loop {
        if let Some(pixels) = readback.poll().map_err(|why| why.to_string())? {
            return Ok(pixels.image());
        }
        rest(since)?;
    }
}

/// Rests the thread for a moment.
///
/// # Errors
///
/// In words, when a picture begun `since` then takes too long.
fn rest(since: Instant) -> Result<(), String> {
    if since.elapsed() > DRAWN_WITHIN {
        return Err("A picture of the robot took too long to draw".to_owned());
    }
    park_timeout(REST);
    Ok(())
}

/// Where the small pictures are laid out, in the colours of the window of `ctx`.
fn offscreen(ctx: &egui::Context, state: &RenderState) -> Result<Offscreen, String> {
    let [width, height] = PICTURE;
    let size = PictureSize::new(vec2(width.into(), height.into()), 1.0).map_err(|why| why.to_string())?;
    let offscreen = Offscreen::new(ctx, state, size, None, String::new()).map_err(|why| why.to_string())?;
    for theme in [Theme::Dark, Theme::Light] {
        Tokens::of(ctx, theme).apply(offscreen.context(), theme);
    }
    Ok(offscreen)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ww_api::prelude::MaxLen;
    use ww_si::Nanos;

    fn at(second: i64) -> SessionTime {
        SessionTime::new(Nanos::new(second * 1_000_000_000))
    }

    fn shot(second: i64) -> Shot {
        let told = PoseMomentOwned {
            at: at(second),
            joints: MaxLen::default(),
            base: None,
            oldest: None,
            clock_error: None,
            unsure: Count::new(0),
            unbound: Count::new(0),
        };
        Shot {
            told: Arc::new(told),
            picture: None,
            joints: Arc::new([]),
            of: 0,
            nth: 0,
        }
    }

    /// Draws all that is wanted; the seconds that were drawn, in order.
    fn draw(held: &mut Held) -> Vec<i64> {
        let mut drawn = Vec::new();
        while let Some(next) = held.next() {
            let second = next.at.raw() / 1_000_000_000;
            held.keep(&next, shot(second));
            drawn.push(second);
        }
        drawn
    }

    #[test]
    fn a_change_of_the_tracks_reads_each_again_and_one_of_the_files_forgets_all() {
        let mut held = Held::default();
        held.wanted.insert(1, vec![at(2), at(1)]);
        assert_eq!(draw(&mut held), [2, 1], "in the order they are wanted");
        assert_eq!(draw(&mut held), [0_i64; 0], "each once");
        held.tracks += 1;
        assert_eq!(held.shots.len(), 2, "they stay until they are read again");
        assert_eq!(draw(&mut held), [2, 1]);

        let begun = Next { at: at(1), files: held.files, tracks: held.tracks };
        held.start_over();
        held.keep(&begun, shot(1));
        assert!(held.shots.is_empty(), "a picture of files that are gone is not kept");
    }

    #[test]
    fn no_more_are_kept_than_the_limit_and_none_that_shows_goes() {
        let mut held = Held::default();
        let most = i64::from(PICTURES_MAX.get());
        held.wanted.insert(1, (0..most).map(at).collect());
        assert_eq!(draw(&mut held).len(), PICTURES_MAX.get() as usize);
        held.wanted.insert(2, vec![at(most)]);
        assert_eq!(draw(&mut held), [0_i64; 0], "all of them show: there is no room for one more");
        held.wanted.insert(1, (10..most).map(at).collect());
        assert_eq!(draw(&mut held), [most]);
        assert_eq!(held.shots.len(), PICTURES_MAX.get() as usize);
        assert!(!held.shots.contains_key(&at(0)), "the one drawn first is gone");
        assert!(held.shots.contains_key(&at(1)));
    }
}
