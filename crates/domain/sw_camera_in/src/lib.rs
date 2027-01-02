//! The cameras of this PC as inputs of a recording (CAM-4).
//!
//! A camera sees people. So the crate opens one only for who has a [Leave], and `sw_commands` makes those in one place: for a
//! person, whose click it is, and for an agent or a script once a person said yes to that very call. [Cameras::inputs] opens
//! none.
//!
//! An open camera has one stream and one thread, which its preview and its recording share. It closes as soon as neither wants
//! it. No answer carries a picture: the newest frame of a preview is for the person's window alone ([Cameras::picture]).

mod choose;
#[cfg(feature = "test-support")]
mod fake;
mod pc;
mod place;
#[cfg(not(target_arch = "wasm32"))]
mod record;
mod run;
mod seats;
mod words;

pub use eventfull_camera_in::ring::RING_MAX as WAITING_MAX;
pub use eventfull_camera_in::{FRAME_MAX, SIDE_MAX};
#[cfg(feature = "test-support")]
pub use fake::Counted;
pub use pc::{Backend, Pc, Without};
pub use place::Place;
#[cfg(not(target_arch = "wasm32"))]
pub use record::{NotRecorded, Of};
pub use run::Room;
pub use seats::CameraPicture;
pub use words::NO_ROOM;

use crate::run::{Opened, Recording, Runner};
use crate::seats::{Seat, Seats, Wants};
use eventfull_camera_in::{Access, ListedOwned};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use sw_api_types::{RoleOwned, SourceRefOwned};
use sw_camera_api::{
    CAMERA_PATH, CAMERA_ROLE, CAMERAS_MAX, CameraErrorOwned, CameraInputOwned, CameraInputsOwned, CameraSetUp, CameraState,
};
use sw_session_api::{InputInfoOwned, InputMode, InputScaleOwned, InputState, WhenBack};
use sw_take::TakeStop;
use words::cut;
use ww_api::prelude::MaxLen;

/// How long a stop waits for the last frames. A recording that takes longer comes onto its tape by itself.
#[cfg_attr(target_arch = "wasm32", expect(dead_code, reason = "the web records no camera"))]
const STOP_WITHIN_MAX: Duration = Duration::from_secs(1);

/// An answer about a camera.
pub type Answer<T> = Result<T, CameraErrorOwned>;

/// The leave to open a camera once: for a preview, for its sizes, or for one recording, which may open the camera again after an
/// unplug.
///
/// Whoever makes one says that a person wants the camera open. It cannot be copied and is not kept.
pub struct Leave(());

impl Leave {
    /// The leave of a person who clicked, or who said yes to this one call of somebody else.
    ///
    /// `sw_commands` calls this in one place, its `camera_leave`: a call that did not ask gets none.
    pub fn of_a_person() -> Self {
        Self(())
    }
}

/// The cameras of this PC.
pub struct Cameras {
    pc: Mutex<Arc<dyn Pc>>,
    seats: Arc<Seats>,
    /// The names of the cameras listed last, by their role.
    names: Mutex<BTreeMap<String, String>>,
}

/// Why a program that did not say [Cameras::use_this_pc] has none.
const NOT_USED: &str = "This program uses no cameras.";

impl Default for Cameras {
    /// No camera, until [Self::use_this_pc]: a test that says nothing never sees a real one.
    fn default() -> Self {
        Self {
            pc: Mutex::new(Arc::new(Without(NOT_USED))),
            seats: Arc::default(),
            names: Mutex::default(),
        }
    }
}

impl Drop for Cameras {
    fn drop(&mut self) {
        // the threads close their cameras; a recording ends with its session
        self.seats
            .held()
            .values_mut()
            .filter_map(|seat| seat.wants.as_mut())
            .for_each(|wants| wants.previews = false);
    }
}

/// The source of the camera whose id is `id`. The id itself stays here: it may hold a serial number.
fn source(id: &str) -> SourceRefOwned {
    // FNV-1a: the same camera has the same source each time
    let mark = id.bytes().fold(0x811c_9dc5_u32, |mark, byte| (mark ^ u32::from(byte)).wrapping_mul(0x0100_0193));
    SourceRefOwned {
        role: RoleOwned(cut(&format!("{CAMERA_ROLE}{mark:08x}"))),
        path: cut(CAMERA_PATH),
    }
}

fn refused(why: &str) -> CameraErrorOwned {
    CameraErrorOwned::Refused { why: cut(why) }
}

impl Cameras {
    /// The PC whose cameras these are.
    fn pc(&self) -> Arc<dyn Pc> {
        Arc::clone(&self.pc.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// Has the cameras of this PC from now on. It opens none.
    pub fn use_this_pc(&self) {
        *self.pc.lock().unwrap_or_else(PoisonError::into_inner) = Arc::new(pc::this_pc());
    }

    /// The name of the camera under `role`, once it was listed. It asks nobody.
    pub fn name_of(&self, role: &str) -> Option<String> {
        let names = self.names.lock().unwrap_or_else(PoisonError::into_inner);
        names.get(role).cloned()
    }

    /// Has the cameras of `pc` in the place of this PC's, for a test.
    #[cfg(feature = "test-support")]
    pub fn use_instead(&self, pc: Arc<dyn Pc>) {
        *self.pc.lock().unwrap_or_else(PoisonError::into_inner) = pc;
    }

    /// The cameras, each with what `set_up` keeps for its role. It opens none. It may wait for the system.
    pub fn inputs(&self, set_up: impl Fn(&str) -> CameraSetUp) -> CameraInputsOwned {
        let pc = self.pc();
        let mut off = pc.off().map(str::to_owned);
        let listed = pc.cameras().unwrap_or_else(|refusal| {
            off.get_or_insert(words::refused(&refusal));
            Vec::new()
        });
        let mut cameras: Vec<CameraInputOwned> = listed
            .iter()
            .map(|listed| {
                let source = source(&listed.camera.id);
                let set_up = set_up(source.role.0.as_str());
                self.told((source, set_up), Some(listed))
            })
            .collect();
        // one that is unplugged and awaited is listed all the same
        let away: Vec<String> = {
            let seats = self.seats.held();
            let is_listed = |role: &str| cameras.iter().any(|camera| camera.source.role.0.as_str() == role);
            let open = seats.iter().filter(|(role, seat)| seat.wants.is_some() && !is_listed(role));
            open.map(|(role, _)| role.clone()).collect()
        };
        for role in away {
            let set_up = set_up(&role);
            cameras.push(self.told((SourceRefOwned { role: RoleOwned(cut(&role)), path: cut(CAMERA_PATH) }, set_up), None));
        }
        cameras.truncate(CAMERAS_MAX);
        let named = cameras.iter().map(|camera| (camera.source.role.0.to_string(), camera.name.to_string()));
        *self.names.lock().unwrap_or_else(PoisonError::into_inner) = named.collect();
        CameraInputsOwned {
            off: off.as_deref().map(cut),
            cameras: MaxLen::new(cameras).expect("cut to CAMERAS_MAX"),
        }
    }

    /// The camera of `source` as the system lists it, plugged in or not.
    fn told(&self, (source, set_up): (SourceRefOwned, CameraSetUp), listed: Option<&ListedOwned>) -> CameraInputOwned {
        let seats = self.seats.held();
        let none = Seat::default();
        let seat = seats.get(source.role.0.as_str()).unwrap_or(&none);
        let hindered = listed.and_then(words::hindered);
        let state = match (seat.told.state, listed) {
            (Some(state), _) => state,
            (None, None) => CameraState::Absent,
            (None, Some(listed)) if listed.access == Access::Denied => CameraState::NoAccess,
            (None, Some(_)) if hindered.is_some() => CameraState::Busy,
            (None, Some(_)) => CameraState::Closed,
        };
        let is_open = seat.told.state.is_some();
        let why = hindered.filter(|_| !is_open).or_else(|| seat.told.why.clone());
        let asked = || {
            let ask = choose::ask(&seat.offers, &set_up).ok()?;
            Some(sw_camera_api::CameraFormat {
                width: ask.width.get(),
                height: ask.height.get(),
                codec: choose::codec(ask.pixels)?,
                rate: ask.interval.map_or(0, choose::rate),
            })
        };
        CameraInputOwned {
            name: cut(listed.map_or(seat.name.as_str(), |listed| listed.camera.name.as_str())),
            source,
            state,
            previews: seat.wants.as_ref().is_some_and(|wants| wants.previews),
            why: why.as_deref().map(cut),
            offers: choose::offers(&seat.offers),
            takes_exposure: seat.controls.as_deref().map(choose::takes_exposure),
            takes_rate_kept: seat.controls.as_deref().map(choose::takes_rate_kept),
            set_up,
            format: if is_open { seat.told.format } else { asked() },
            rate_now: seat.told.rate_now,
            is_dark: seat.told.is_dark,
            second: seat.told.second,
            frames: seat.told.tally.frames,
            lost: seat.told.tally.lost,
            is_loss_unknown: seat.told.tally.is_loss_unknown,
        }
    }

    /// The camera of `source` now, set up as `set_up`. It opens none.
    ///
    /// # Errors
    ///
    /// There is no such camera.
    pub fn input(&self, source: &SourceRefOwned, set_up: CameraSetUp) -> Answer<CameraInputOwned> {
        let cameras = self.inputs(|_| set_up).cameras.into_inner();
        cameras.into_iter().find(|camera| camera.source == *source).ok_or(CameraErrorOwned::NoSuchCamera)
    }

    /// The camera of `source` as the system lists it.
    fn listed(&self, source: &SourceRefOwned) -> Answer<ListedOwned> {
        let pc = self.pc();
        if let Some(why) = pc.off() {
            return Err(refused(why));
        }
        let listed = pc.cameras().map_err(|refusal| refused(&words::refused(&refusal)))?;
        let camera = listed.into_iter().find(|listed| crate::source(&listed.camera.id) == *source);
        camera.ok_or(CameraErrorOwned::NoSuchCamera)
    }

    /// Opens the camera of `source` for a moment and keeps what it offers. One that is open is not opened again.
    ///
    /// # Errors
    ///
    /// There is no such camera, or it does not open.
    pub fn ask_offers(&self, leave: &Leave, source: &SourceRefOwned) -> Answer<()> {
        let listed = self.listed(source)?;
        let role = source.role.0.as_str();
        if self.seats.joined(role, |_| {}).map_err(|why| refused(&why))? {
            return Ok(());
        }
        let probed = run::probed(&*self.pc(), leave, &listed.camera.id);
        let mut told = Ok(());
        self.seats.settled(role, |seat| match probed {
            Ok(probe) => {
                seat.name = probe.camera.name;
                seat.offers = probe.offers;
                seat.controls = Some(probe.controls);
                seat.told.why = None;
            }
            Err(why) => told = Err(refused(&why)),
        });
        told
    }

    /// Opens the camera of `source`, set up as `set_up`, and keeps its newest frame for [Self::picture] until
    /// [Self::end_preview].
    ///
    /// # Errors
    ///
    /// There is no such camera, or it does not open.
    pub fn preview(&self, leave: &Leave, source: &SourceRefOwned, set_up: CameraSetUp) -> Answer<()> {
        self.wanted((leave, source, set_up), Wants { previews: true, recording: None })
    }

    /// Ends the preview of the camera of `source`, and closes it unless it records.
    ///
    /// # Errors
    ///
    /// No camera was open there.
    pub fn end_preview(&self, source: &SourceRefOwned) -> Answer<()> {
        let ended = self.seats.with(source.role.0.as_str(), |seat| {
            seat.picture = None;
            if let Some(wants) = &mut seat.wants {
                wants.previews = false;
            }
        });
        match ended {
            Some(()) => Ok(()),
            None => self.listed(source).map(drop),
        }
    }

    /// Whether the camera of `source` is open or waits to be opened again.
    pub fn is_open(&self, source: &SourceRefOwned) -> bool {
        let is_open = self.seats.with(source.role.0.as_str(), |seat| seat.wants.is_some() || seat.is_moving);
        is_open.unwrap_or_default()
    }

    /// The names and sources of the cameras that are open now, for the bottom bar.
    pub fn open(&self) -> Vec<(SourceRefOwned, String, CameraState)> {
        let seats = self.seats.held();
        let open = seats.iter().filter_map(|(role, seat)| {
            let source = SourceRefOwned { role: RoleOwned(cut(role)), path: cut(CAMERA_PATH) };
            Some((source, seat.name.clone(), seat.told.state?))
        });
        open.collect()
    }

    /// Checks that a set-up of the camera of `source` may change: it is there and closed.
    ///
    /// # Errors
    ///
    /// Why not.
    pub fn may_set_up(&self, source: &SourceRefOwned) -> Answer<()> {
        if self.is_open(source) {
            return Err(refused(words::IS_OPEN));
        }
        self.listed(source).map(drop)
    }

    /// The newest frame of the camera of `source` while it is previewed.
    pub fn picture(&self, source: &SourceRefOwned) -> Option<CameraPicture> {
        self.seats.with(source.role.0.as_str(), |seat| seat.picture.clone()).flatten()
    }

    /// Records the camera of `source`, set up as `set_up`, into `place` until the answer is asked to stop. It opens the camera
    /// unless that is open.
    ///
    /// # Errors
    ///
    /// There is no such camera, it records already, the disk has no `room`, or it does not open.
    pub fn record(
        &self,
        (leave, source, set_up): (Leave, &SourceRefOwned, CameraSetUp),
        (place, room): (Box<dyn Place>, Room),
    ) -> Answer<TakeStop> {
        if !room() {
            return Err(refused(NO_ROOM));
        }
        let records = |seat: &mut Seat| matches!(seat.told.state, Some(CameraState::Recording | CameraState::Waiting));
        if self.seats.with(source.role.0.as_str(), records).unwrap_or_default() {
            return Err(refused(words::RECORDED));
        }
        let (stop, asked) = sw_take::tied();
        // the recording keeps its own leave: it may open the camera again after an unplug
        let opens = Leave(());
        let recording = Recording::new(place, asked, (room, leave));
        self.wanted((&opens, source, set_up), Wants { previews: false, recording: Some(recording) })?;
        Ok(stop)
    }

    /// Has the camera of `source` do what `wants` says: the thread that reads it, or a new one.
    fn wanted(&self, (leave, source, set_up): (&Leave, &SourceRefOwned, CameraSetUp), wants: Wants) -> Answer<()> {
        let role = source.role.0.as_str();
        let mut wants = Some(wants);
        let joins = |open: &mut Wants| {
            let Some(more) = wants.take() else { return };
            open.previews |= more.previews;
            open.recording = more.recording.or(open.recording.take());
        };
        if self.seats.joined(role, joins).map_err(|why| refused(&why))? {
            return Ok(());
        }
        let begun = self.begun((leave, source, set_up), wants.unwrap_or_default());
        self.seats.settled(role, |_| {});
        begun
    }

    /// Opens the camera of `source` and starts its thread for `wants`.
    fn begun(&self, (leave, source, set_up): (&Leave, &SourceRefOwned, CameraSetUp), wants: Wants) -> Answer<()> {
        let listed = self.listed(source)?;
        if let Some(why) = words::hindered(&listed) {
            return Err(refused(&why));
        }
        let (pc, id) = (self.pc(), listed.camera.id);
        let opened: Opened = run::opened(&*pc, leave, (&id, &set_up)).map_err(|why| refused(&why))?;
        let runner = Runner {
            pc,
            seats: Arc::clone(&self.seats),
            role: source.role.0.to_string(),
            id,
            set_up,
        };
        runner.begin(opened, wants).map_err(|why| refused(&why))
    }

    /// The cameras as inputs of a session, each with its name. It opens none.
    pub fn as_inputs(&self) -> Vec<(InputInfoOwned, String)> {
        let cameras = self.inputs(|_| CameraSetUp::default()).cameras.into_inner();
        cameras
            .into_iter()
            .map(|camera| (as_input(camera.source, camera.state), camera.name.into_inner()))
            .collect()
    }
}

/// The camera of `source` as an input of a session: it has no level, and it is opened when asked alone.
fn as_input(source: SourceRefOwned, state: CameraState) -> InputInfoOwned {
    InputInfoOwned {
        source,
        state: match state {
            CameraState::Open => InputState::Listening,
            CameraState::Recording => InputState::Recording,
            CameraState::Waiting => InputState::Waiting,
            CameraState::Busy => InputState::Held,
            CameraState::Absent => InputState::Absent,
            CameraState::Closed | CameraState::NoAccess | CameraState::Unknown(_) => InputState::Closed,
        },
        users: MaxLen::new(Vec::new()).expect("empty fits"),
        scale: InputScaleOwned::Open,
        format: None,
        choices: MaxLen::new(Vec::new()).expect("empty fits"),
        second: None,
        when_back: WhenBack::Resume,
        recording: None,
        listens_when_asked: true,
        mode: InputMode::Exclusive,
        sharing: None,
        asks_rates: false,
        missed: None,
        stuck: None,
    }
}
