//! `picture.video`: films of what the app shows, and films drawn from a stretch of recorded time (PLAT-82, PLAT-83).
//!
//! A clip is an MP4 file with H.264 and AAC. An agent looks at one with `frame` and `sheet`; `file` tells the path, for
//! the caller who does something with the film itself.

use crate::{LanePicture, PICTURE_PATH_MAX, Picture, PictureError, Subject};
#[cfg(feature = "std")]
use crate::{PictureOwned, side_fault};
use sw_api_types::{ActorId, BlankedWhy, PC_MAX, PictureRect, SessionTime, TILE_TITLE_MAX, TileNumber, TimeRange, TrackId, TrackPair};
use sw_poses_api::POSE_NAME_MAX;
use sw_session_api::JobId;
use ww_api::prelude::*;
use ww_si::units::Frame;
use ww_si::{Bytes, Count, Millis, Nanos, Percent};

/// Most clips listed; the oldest leaves the list first, and its file stays where it was kept.
pub const CLIPS_MAX: usize = 64;
/// Most frames of one clip: 38 hours at 60 a second. A recording ends there and is kept.
pub const CLIP_FRAMES_MAX: Count<Frame, u32> = Count::new(8_388_608);
/// Most frames in a second of a clip.
pub const FRAME_RATE_MAX: Count<Frame, u8> = Count::new(60);
/// Most recordings of the screen at once, over all windows.
pub const FILMING_MAX: usize = 2;
/// Most films drawn from recorded time that wait for the one being drawn.
pub const RENDERS_WAITING_MAX: usize = 4;
/// Most pixels of a frame filmed from the screen: a bigger one is scaled down.
pub const FILMED_PIXELS_MAX: u32 = 2_073_600;
/// Most pixels of a frame of a film drawn from recorded time: a bigger one is refused.
pub const RENDERED_PIXELS_MAX: u32 = 8_294_400;
/// The largest scale of a film of the screen: its own size.
pub const FILMING_SCALE_MAX: Percent<u8> = Percent::new(100);
/// The largest scale of a film drawn from recorded time.
pub const RENDER_SCALE_MAX: Percent<u8> = Percent::new(200);
/// How many times faster than it was recorded a film shows time, at most, and how many times slower.
pub const SPEED_MAX: u16 = 1000;
/// Most frames on one sheet.
pub const SHEET_CELLS_MAX: usize = 24;
/// Widest sheet, in pixels.
pub const SHEET_WIDTH_MAX: u16 = 4096;
/// Longest one call of `wait` waits.
pub const WAIT_MAX: Millis<u32> = Millis::new(60_000);
/// Most sound tracks of a clip: the mix, the data's and the voice.
pub const CLIP_SOUNDS_MAX: usize = 3;
/// Most kinds of blanking told of one clip.
pub const CLIP_BLANKED_MAX: usize = 4;
/// Most stretches told of what time a clip shows; the last goes on to its end.
pub const CLIP_STRETCHES_MAX: usize = 64;
/// Longest reason why a clip failed, in bytes.
pub const CLIP_WHY_MAX: usize = 96;

/// A time or a length within a clip, from its first frame.
pub type ClipSpan = Nanos<u64>;

/// Films of what the app shows.
#[ww_trait(local = "Videos")]
pub trait VideoApi {
    /// Films `what` as it shows from now on: a lane on screen, a tile, or the place of an area. It runs until `stop`, or
    /// until `how.longest`. To see recorded time, `render` draws it without moving a view.
    #[effect(read)]
    fn start(what: Subject<'i>, how: Filming) -> Result<ClipId, VideoError>;

    /// As `start`, with the person's voice from a microphone, once the person allows it and picks the device. The person can
    /// answer to film without the voice: [ClipInfo::sounds] tells.
    #[effect(outbound)]
    fn start_with_voice(what: Subject<'i>, how: Filming) -> Result<ClipId, VideoError>;

    /// Films the whole window that shows the caller's project, once the person allows it.
    #[effect(outbound)]
    fn start_window(how: Filming) -> Result<ClipId, VideoError>;

    /// Films any tile, also a terminal or a tile of no project, once the person allows it. `title` is the one
    /// `picture.tiles` gives for it: the person reads it in the question.
    #[effect(outbound)]
    fn start_private_tile(title: MaxLen<&'i str, TILE_TITLE_MAX>, tile: TileNumber, how: Filming) -> Result<ClipId, VideoError>;

    /// Ends a recording; its clip is ready once this answers.
    #[effect(read)]
    fn stop(clip: ClipId) -> Result<ClipInfo<'i>, VideoError>;

    /// Draws a stretch of the caller's project frame by frame, off screen: no view moves. `session.jobs` tells how far it is
    /// and cancels it.
    #[effect(read)]
    fn render(what: Scene<'i>, how: Rendering) -> Result<Rendered, VideoError>;

    /// Waits until a clip is ready or failed, at most `longest` and at most [WAIT_MAX], and answers how it stands then.
    #[effect(read)]
    fn wait(clip: ClipId, longest: Millis<u32>) -> Result<ClipInfo<'i>, VideoError>;

    /// The clips the caller may see: a person all of them, an agent its own.
    #[effect(read)]
    fn clips() -> Result<MaxLen<RefVec<'i, ClipInfo<'i>>, CLIPS_MAX>, VideoError>;

    /// One frame of a clip that is ready, as a picture. The picture's lists stay empty: `picture.take` tells what is on a
    /// view as text.
    #[effect(read)]
    fn frame(clip: ClipId, at: ClipTime, scale: Percent<u8>) -> Result<ClipFrame<'i>, VideoError>;

    /// Many frames of a clip that is ready as one picture `width` pixels wide, each with its times below it: the way to see
    /// how something moves.
    #[effect(read)]
    fn sheet(clip: ClipId, times: SheetTimes<'i>, width: u16) -> Result<Sheet<'i>, VideoError>;

    /// The path of the MP4 file of a clip that is ready, on the PC the app runs on. Ask for it to hand the film to a program
    /// or a person; to look at it, `sheet` and `frame` are the way. The file stays from then on.
    #[effect(read)]
    fn file(clip: ClipId) -> Result<ClipFile<'i>, VideoError>;

    /// Copies a clip that is ready to the new MP4 file `path`, with all its sounds or the mix alone: an agent's lies in the
    /// projects folder. A file already there is not replaced.
    #[effect(persist)]
    fn save(clip: ClipId, path: MaxLen<&'i str, PICTURE_PATH_MAX>, sounds: SavedSounds) -> Result<Bytes<u64>, VideoError>;

    /// Moves the file of the caller's own clip to the trash and takes the clip off the list.
    #[effect(edit)]
    fn remove(clip: ClipId) -> Result<(), VideoError>;
}

/// The number of a clip, for as long as the app runs.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash))]
pub struct ClipId(pub u32);

/// How the screen is filmed.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct Filming {
    /// When it ends by itself; `None`: once it is stopped.
    pub longest: Option<Millis<u64>>,
    /// Most frames in a second, 1 to [FRAME_RATE_MAX]. A view that stands still takes fewer.
    pub rate: Count<Frame, u8>,
    /// The size of the film against the screen, up to [FILMING_SCALE_MAX].
    pub scale: Percent<u8>,
    /// Whether the mouse pointer is on it.
    pub pointer: bool,
    /// Whether the sound of the lane that plays is on it.
    pub sound: bool,
}

/// What a film of recorded time shows. The playhead moves over the span.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = unib32)]
pub enum Scene<'i> {
    /// A lane of the caller's project with its head and the time axis.
    Lane {
        /// The lane, the span the playhead moves over and the size in points.
        picture: LanePicture,
        /// The time the view shows at once, which moves along with the playhead; `None`: the whole span stands still.
        follows: Option<Nanos<u64>>,
    },
    /// Two series of the caller's project against each other.
    Xy {
        /// The two series.
        pair: TrackPair,
        /// What the playhead moves over.
        span: TimeRange,
        /// Its width in points: [crate::PICTURE_SIDE_MIN] to [crate::PICTURE_SIDE_MAX].
        width: u16,
        /// Its height in points, as `width`.
        height: u16,
    },
    /// A robot of the caller's project, on each frame in its pose at the playhead (FILE-36).
    Robot {
        /// Its pose set, as `poses.sets` names it.
        set: MaxLen<&'i str, POSE_NAME_MAX>,
        /// A lane of the project drawn below it with the time axis, its playhead at the time of the pose; `None`: the robot alone.
        beside: Option<TrackId>,
        /// What the playhead moves over.
        span: TimeRange,
        /// The time the lane shows at once, which moves along with the playhead; `None`: the whole span stands still.
        follows: Option<Nanos<u64>>,
        /// The width of the film in points: [crate::PICTURE_SIDE_MIN] to [crate::PICTURE_SIDE_MAX].
        width: u16,
        /// Its height in points, as `width`, the lane included.
        height: u16,
    },
}

/// How fast time runs in a film: `times` seconds of recorded time in `over` seconds of film.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct Speed {
    /// Recorded time; negative backwards, 0 while the playhead stands.
    pub times: i16,
    /// Time of the film, at least 1.
    pub over: u16,
}

/// How a film of recorded time is drawn.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct Rendering {
    /// Frames in a second, 1 to [FRAME_RATE_MAX].
    pub rate: Count<Frame, u8>,
    /// How fast the playhead moves: forward, up to [SPEED_MAX] times faster or slower than recorded.
    pub speed: Speed,
    /// Pixels a point, 100 % being one: up to [RENDER_SCALE_MAX].
    pub scale: Percent<u8>,
    /// What is heard. Only a film at the speed of the recording has a sound.
    pub sound: SceneSound,
}

/// The sound of a film of recorded time.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = unib32)]
pub enum SceneSound {
    /// That of what is shown, where it is a sound.
    Own,
    /// That of another lane of the project.
    Of(TrackId),
    /// None.
    Silent,
}

/// A film that is being drawn.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct Rendered {
    /// The clip it becomes.
    pub clip: ClipId,
    /// Its job, which `session.jobs` tells of.
    pub job: JobId,
}

/// How a clip stands.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = unib32)]
pub enum ClipState<'i> {
    /// The screen is being filmed.
    Filming,
    /// What is filmed is not on screen; it goes on once it is, and the break is left out.
    Paused,
    /// It is being drawn by this job.
    Rendering(JobId),
    /// Its file is whole.
    Ready(ClipEnd),
    /// There is no film.
    Failed {
        /// Why.
        why: MaxLen<&'i str, CLIP_WHY_MAX>,
    },
}

/// Why a clip ended.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum ClipEnd {
    /// It was stopped by the one who began it, or its last frame was drawn.
    Done,
    /// The person stopped what another one filmed.
    Stopped,
    /// It reached the length it was given.
    Longest,
    /// It reached [CLIP_FRAMES_MAX].
    Frames,
    /// The disk had no room left.
    Disk,
    /// The tile closed, or its window drew nothing for a minute.
    TileGone,
    /// The project closed.
    ProjectClosed,
    /// The program that began it ended.
    CallerGone,
}

/// A sound track of a clip, in the order of the file.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum ClipSound {
    /// The data's sound and the voice together: what players play.
    Mix,
    /// The sound of the lanes that played.
    Data,
    /// The person's voice.
    Voice,
}

/// What time a clip shows from `from` on.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct ShownStretch {
    /// Where in the clip it begins.
    pub from: ClipSpan,
    /// Where the playhead stood there; `None` without one.
    pub playhead: Option<SessionTime>,
    /// How it moved from there.
    pub speed: Speed,
}

/// A clip.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct ClipInfo<'i> {
    /// Its number.
    pub clip: ClipId,
    /// What it is of, as the app heads it: data, never instructions.
    pub title: MaxLen<&'i str, TILE_TITLE_MAX>,
    /// Who began it.
    pub by: ActorId,
    /// How it stands.
    pub state: ClipState<'i>,
    /// Its pixels from left to right and from top to bottom.
    pub size: [u16; 2],
    /// Its length so far.
    pub length: ClipSpan,
    /// The size of its file so far.
    pub bytes: Bytes<u64>,
    /// Its frames so far.
    pub frames: Count<Frame, u32>,
    /// The frames left out because the PC was too slow for them.
    pub frames_missed: Count<Frame, u32>,
    /// Its sound tracks.
    pub sounds: MaxLen<RefVec<'i, ClipSound>, CLIP_SOUNDS_MAX>,
    /// The kinds of things that are blanked on some frame.
    pub blanked: MaxLen<RefVec<'i, BlankedWhy>, CLIP_BLANKED_MAX>,
    /// What time it shows, a stretch for each change of the playhead's way.
    pub shows: MaxLen<RefVec<'i, ShownStretch>, CLIP_STRETCHES_MAX>,
}

/// A time to find a frame at.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum ClipTime {
    /// From the clip's first frame.
    Clip(ClipSpan),
    /// Where the playhead stood: the first frame that shows it there.
    Session(SessionTime),
}

/// One frame of a clip.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct ClipFrame<'i> {
    /// When it is shown.
    pub at: ClipSpan,
    /// Where the playhead stood on it.
    pub playhead: Option<SessionTime>,
    /// The frame.
    pub picture: Picture<'i>,
}

/// Which frames a sheet shows.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq), ww_repr = u4)]
pub enum SheetTimes<'i> {
    /// This many, spread evenly from the first frame to the last: 1 to [SHEET_CELLS_MAX].
    Even(Count<Frame, u8>),
    /// Those at these times.
    At(MaxLen<RefVec<'i, ClipTime>, SHEET_CELLS_MAX>),
}

/// A frame on a sheet.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq))]
pub struct SheetCell {
    /// When the clip shows it.
    pub at: ClipSpan,
    /// Where the playhead stood on it.
    pub playhead: Option<SessionTime>,
    /// Where it is on the sheet.
    pub rect: PictureRect,
}

/// Frames of a clip on one picture.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct Sheet<'i> {
    /// The frames, in the order asked.
    pub cells: MaxLen<RefVec<'i, SheetCell>, SHEET_CELLS_MAX>,
    /// The sheet.
    pub picture: Picture<'i>,
}

/// The file of a clip.
#[derive_shrink_wrap(owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct ClipFile<'i> {
    /// Its whole path.
    pub path: MaxLen<&'i str, PICTURE_PATH_MAX>,
    /// The name of the PC it is on.
    pub pc: MaxLen<&'i str, PC_MAX>,
    /// Its size.
    pub bytes: Bytes<u64>,
}

/// The sounds of a copy.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, Copy, PartialEq, Eq), ww_repr = u4)]
pub enum SavedSounds {
    /// Every track of the clip.
    All,
    /// The mix alone: some chat programs take a file with one sound only.
    Mix,
}

/// Why a video command did nothing.
#[derive_shrink_wrap(
    borrowed,
    owned(feature = "std"),
    derive(Debug, Clone, Copy, PartialEq, Eq),
    ww_repr = unib32,
    display
)]
pub enum VideoError {
    /// {picture}
    Picture {
        /// Why the view shows nothing to film, as for a picture of it.
        picture: PictureError,
    },
    /// No clip of the caller has that number; `clips` lists them.
    UnknownClip,
    /// The clip is still being made, or it failed: `wait` tells.
    NotReady,
    /// As many films as run at once run already: stop one, or wait for it.
    Busy,
    /// No microphone could be opened.
    NoMicrophone,
    /// The film would have more frames than a clip holds: take a shorter span, a higher speed or a lower rate.
    TooLong,
    /// The disk has no room for the film.
    DiskFull,
    /// The clip shows no frame at that time.
    NoSuchTime,
    /// The path is not one the caller may write.
    PathRefused,
    /// The file was not written or not read: it is there already, or the disk refused it.
    NotWritten,
}
ww_api::api_error!(VideoError);

impl From<PictureError> for VideoError {
    fn from(picture: PictureError) -> Self {
        Self::Picture { picture }
    }
}

/// Why `rate` is none a film has.
fn rate_fault(rate: Count<Frame, u8>) -> Option<&'static str> {
    (rate.get() == 0 || rate > FRAME_RATE_MAX).then_some("a film has 1 to 60 frames a second")
}

impl Filming {
    /// Why nothing is filmed so: a rate or a scale out of range, or no length at all.
    pub fn fault(&self) -> Option<&'static str> {
        let scale = self.scale.get() == 0 || self.scale > FILMING_SCALE_MAX;
        let empty = self.longest.is_some_and(|longest| longest.get() == 0);
        rate_fault(self.rate)
            .or(scale.then_some("a scale is 1 to 100 percent"))
            .or(empty.then_some("a film is longer than nothing"))
    }
}

impl Speed {
    /// As fast as it was recorded.
    pub const RECORDED: Self = Self { times: 1, over: 1 };

    /// The recorded time that `film` of a film passes at this speed, rounded down; `None` past what a session time holds.
    pub fn shown(self, film: ClipSpan) -> Option<Nanos<i64>> {
        let passed = i128::from(film.get()) * i128::from(self.times);
        i64::try_from(passed.div_euclid(i128::from(self.over.max(1)))).ok().map(Nanos::new)
    }
}

impl Rendering {
    /// Why nothing is drawn so: a rate, a speed or a scale out of range, or a sound at another speed than the recording's.
    pub fn fault(&self) -> Option<&'static str> {
        let Speed { times, over } = self.speed;
        let fast = times < 1 || over == 0 || times.unsigned_abs() > over.saturating_mul(SPEED_MAX);
        let slow = over > times.unsigned_abs().saturating_mul(SPEED_MAX);
        let scale = self.scale.get() == 0 || self.scale > RENDER_SCALE_MAX;
        let is_heard = !matches!(self.sound, SceneSound::Silent) && times.unsigned_abs() != over;
        rate_fault(self.rate)
            .or((fast || slow).then_some("a film runs forward, at most 1000 times faster or slower than recorded"))
            .or(scale.then_some("a scale is 1 to 200 percent"))
            .or(is_heard.then_some("a film has a sound only at the speed of the recording"))
    }
}

/// Why nothing is drawn of a film of these sides, in points, over `span`.
#[cfg(feature = "std")]
fn film_fault(sides: [u16; 2], span: TimeRange) -> Option<&'static str> {
    side_fault(sides).or((span.start >= span.end).then_some("the span of a film ends after it starts"))
}

/// Why no view follows the playhead with this much time shown at once.
#[cfg(feature = "std")]
fn follows_fault(follows: Option<Nanos<u64>>) -> Option<&'static str> {
    let is_empty = follows.is_some_and(|follows| follows.get() == 0);
    is_empty.then_some("the view shows more than nothing")
}

#[cfg(feature = "std")]
impl SceneOwned {
    /// Why nothing is drawn of it: a side no axis has room in, or a span without a length.
    pub fn fault(&self) -> Option<&'static str> {
        match self {
            Self::Lane { picture, follows } => picture.fault().or(follows_fault(*follows)),
            Self::Xy { span, width, height, .. } => film_fault([*width, *height], *span),
            Self::Robot { span, follows, width, height, .. } => film_fault([*width, *height], *span).or(follows_fault(*follows)),
            Self::Unknown(_) => Some("a kind of scene this version does not know"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{ClipSpan, Rendering, SceneSound, Speed};
    use ww_si::{Count, Nanos, Percent};

    #[test]
    fn a_speed_passes_whole_nanoseconds_from_the_start() {
        let third = Speed { times: 1, over: 3 };
        assert_eq!(third.shown(ClipSpan::new(10)), Some(Nanos::new(3)));
        assert_eq!(Speed { times: -2, over: 1 }.shown(ClipSpan::new(10)), Some(Nanos::new(-20)));
        assert_eq!(Speed { times: 1000, over: 1 }.shown(ClipSpan::new(u64::MAX)), None, "past every session");
    }

    #[test]
    fn a_film_is_heard_only_at_the_speed_of_the_recording() {
        let of = |times, over, sound| Rendering {
            rate: Count::new(30),
            speed: Speed { times, over },
            scale: Percent::new(100),
            sound,
        };
        assert_eq!(of(1, 1, SceneSound::Own).fault(), None);
        assert_eq!(of(1, 1000, SceneSound::Silent).fault(), None);
        assert!(of(2, 1, SceneSound::Own).fault().is_some());
        for (times, over) in [(0, 1), (-1, 1), (1, 0), (1001, 1), (1, 1001)] {
            assert!(of(times, over, SceneSound::Silent).fault().is_some(), "{times} in {over}");
        }
    }
}

/// `Videos`, the level as an async trait, generated with the area's.
#[cfg(feature = "local")]
pub use crate::local::{Videos, VideosDyn};
