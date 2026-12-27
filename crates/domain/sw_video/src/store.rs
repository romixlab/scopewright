//! The clips: how each stands, where its file is, and who may see it.
//!
//! A person sees every clip, an agent its own. The app that makes a film tells of it through a [ClipTeller]; one that is
//! dropped before the end tells that the film failed. A film of the screen that
//! had no frame yet leaves the list instead.
//!
//! The file of a person's clip stays. That of an agent's stays once somebody asked for it, saved it or clicked it; the
//! others are named by [Clips::unwanted] as the app closes.

use crate::limits::UNWANTED_MAX;
use crate::read::ClipRead;
use futures_channel::oneshot;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use sw_api_types::{ActorId, BlankedWhy, cut_list, cut_text};
use sw_picture_api::video::{
    CLIPS_MAX, ClipEnd, ClipId, ClipInfoOwned, ClipSound, ClipSpan, ClipStateOwned, FILMING_MAX, RENDERS_WAITING_MAX, ShownStretch,
    VideoError,
};
use sw_session_api::JobId;
use ww_si::units::Frame;
use ww_si::{Bytes, Count};

/// Who asks for a clip.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Looks {
    /// A person: every clip.
    Person,
    /// An agent or a script: those it began.
    Own(ActorId),
}

/// A clip to begin.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NewClip {
    /// Who begins it.
    pub by: ActorId,
    /// The job that draws it; `None` for a film of the screen.
    pub job: Option<JobId>,
    /// Whether its file stays without anybody asking for it: a person's does.
    pub stays: bool,
}

/// What the person said to a film for which the disk runs short.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RoomSaid {
    /// Nothing yet, or nobody asked.
    Nothing,
    /// It may go on, down to [FREE_MIN](crate::FREE_MIN).
    GoOn,
    /// It ends.
    Stop,
}

/// What is known of a film with its first frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Began {
    /// What it is of, as the app heads it.
    pub title: String,
    /// Where its file is once it is whole ([free_name](crate::free_name)).
    pub file: PathBuf,
    /// Its pixels from left to right and from top to bottom.
    pub size: [u16; 2],
    /// Its sound tracks, in the order of the file.
    pub sounds: Vec<ClipSound>,
}

/// How far a film is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress {
    /// Its length.
    pub length: ClipSpan,
    /// The size of its file.
    pub bytes: Bytes<u64>,
    /// Its frames.
    pub frames: Count<Frame, u32>,
    /// The frames left out.
    pub missed: Count<Frame, u32>,
}

struct Clip {
    info: ClipInfoOwned,
    /// `None` before its first frame.
    file: Option<PathBuf>,
    /// Whether the file stays as the app closes.
    stays: bool,
    /// What the person said about the room on the disk; `None` while nobody asked.
    room: Option<RoomSaid>,
    /// Those told once it is ready or failed.
    waiting: Vec<oneshot::Sender<()>>,
}

impl Clip {
    fn is_made(&self) -> bool {
        !matches!(self.info.state, ClipStateOwned::Ready(_) | ClipStateOwned::Failed { .. })
    }

    fn is_drawn(&self) -> bool {
        matches!(self.info.state, ClipStateOwned::Rendering(_))
    }

    /// Its file, once it is whole.
    fn whole(&self) -> Option<&PathBuf> {
        self.file.as_ref().filter(|_| matches!(self.info.state, ClipStateOwned::Ready(_)))
    }

    /// Its file, when it is whole and nobody wants it.
    fn unwanted(&self) -> Option<&PathBuf> {
        self.whole().filter(|_| !self.stays)
    }

    fn is_seen(&self, looks: Looks) -> bool {
        match looks {
            Looks::Person => true,
            Looks::Own(actor) => self.info.by == actor,
        }
    }
}

#[derive(Default)]
struct Held {
    next: u32,
    clips: VecDeque<Clip>,
    /// The files nobody wanted of clips that left the list.
    unwanted: Vec<(ClipId, PathBuf)>,
}

impl Held {
    fn seen(&self, looks: Looks, clip: ClipId) -> Result<&Clip, VideoError> {
        let found = self.clips.iter().find(|held| held.info.clip == clip && held.is_seen(looks));
        found.ok_or(VideoError::UnknownClip)
    }

    /// Notes that somebody wants the file of `clip`, whether it is listed or not.
    fn keep(&mut self, clip: ClipId) {
        self.unwanted.retain(|(left, _)| *left != clip);
        if let Some(clip) = self.clips.iter_mut().find(|held| held.info.clip == clip) {
            clip.stays = true;
        }
    }

    /// Takes the clip at `index` off the list and remembers its file where nobody wanted it.
    // spirit-level: allow(exact-units-plain-number) a place in the list that `position` just gave
    fn drop_out(&mut self, index: usize) {
        let Some(clip) = self.clips.remove(index) else { return };
        if self.unwanted.len() < UNWANTED_MAX
            && let Some(file) = clip.unwanted()
        {
            self.unwanted.push((clip.info.clip, file.clone()));
        }
    }
}

/// The clips of the app, newest last.
#[derive(Clone, Default)]
pub struct Clips(Arc<Mutex<Held>>);

impl Clips {
    fn held(&self) -> MutexGuard<'_, Held> {
        // no change of a clip is left half done by a panic
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Begins the clip `new`, which the answer tells of.
    ///
    /// # Errors
    ///
    /// [VideoError::Busy] while as many films are made as may be at once.
    pub fn begin(&self, new: NewClip) -> Result<ClipTeller, VideoError> {
        let mut held = self.held();
        let is_drawn = new.job.is_some();
        let made = held.clips.iter().filter(|clip| clip.is_made() && clip.is_drawn() == is_drawn).count();
        if made >= if is_drawn { RENDERS_WAITING_MAX + 1 } else { FILMING_MAX } {
            return Err(VideoError::Busy);
        }
        while held.clips.len() >= CLIPS_MAX {
            let Some(oldest) = held.clips.iter().position(|clip| !clip.is_made()) else {
                return Err(VideoError::Busy);
            };
            held.drop_out(oldest);
        }
        held.next += 1;
        let clip = ClipId(held.next);
        let info = ClipInfoOwned {
            clip,
            title: cut_text(""),
            by: new.by,
            state: new.job.map_or(ClipStateOwned::Filming, ClipStateOwned::Rendering),
            size: [0, 0],
            length: ClipSpan::new(0),
            bytes: Bytes::new(0),
            frames: Count::new(0),
            frames_missed: Count::new(0),
            sounds: cut_list([]),
            blanked: cut_list([]),
            shows: cut_list([]),
        };
        held.clips.push_back(Clip {
            info,
            file: None,
            stays: new.stays,
            room: None,
            waiting: Vec::new(),
        });
        Ok(ClipTeller { clips: self.clone(), clip, is_done: false })
    }

    /// The clips of `looks`, oldest first.
    pub fn seen(&self, looks: Looks) -> Vec<ClipInfoOwned> {
        self.held().clips.iter().filter(|clip| clip.is_seen(looks)).map(|clip| clip.info.clone()).collect()
    }

    /// The clip `clip` of `looks`.
    ///
    /// # Errors
    ///
    /// [VideoError::UnknownClip] for one that is not there or not theirs.
    pub fn one(&self, looks: Looks, clip: ClipId) -> Result<ClipInfoOwned, VideoError> {
        self.held().seen(looks, clip).map(|clip| clip.info.clone())
    }

    /// What a frame of `clip` is read from.
    ///
    /// # Errors
    ///
    /// As [Clips::one], and [VideoError::NotReady] before its film is whole.
    pub fn readable(&self, looks: Looks, clip: ClipId) -> Result<ClipRead, VideoError> {
        let held = self.held();
        let clip = held.seen(looks, clip)?;
        let file = clip.whole().ok_or(VideoError::NotReady)?.clone();
        Ok(ClipRead { file, info: clip.info.clone() })
    }

    /// The file of `clip`, for the caller who does something with it; it is kept from then on.
    ///
    /// # Errors
    ///
    /// As [Clips::readable].
    pub fn file(&self, looks: Looks, clip: ClipId) -> Result<PathBuf, VideoError> {
        let mut held = self.held();
        let file = held.seen(looks, clip)?.whole().ok_or(VideoError::NotReady)?.clone();
        held.keep(clip);
        Ok(file)
    }

    /// Keeps the file of `clip`: somebody saved it or clicked it.
    pub fn keep(&self, clip: ClipId) {
        self.held().keep(clip);
    }

    /// The file of the clip `clip` that `by` began, for the trash.
    ///
    /// # Errors
    ///
    /// [VideoError::UnknownClip] for one that is not there or that somebody else began, [VideoError::NotReady] for one that
    /// has no whole file.
    pub fn own_file(&self, by: ActorId, clip: ClipId) -> Result<PathBuf, VideoError> {
        let held = self.held();
        Ok(held.seen(Looks::Own(by), clip)?.whole().ok_or(VideoError::NotReady)?.clone())
    }

    /// Takes the clip `clip` that `by` began off the list, once its file is in the trash.
    pub fn take_off(&self, by: ActorId, clip: ClipId) {
        self.held().clips.retain(|held| held.info.clip != clip || held.info.by != by);
    }

    /// The files of agents that nobody asked for, for the end of the app: they are removed. A film that is still being made
    /// is not among them.
    pub fn unwanted(&self) -> Vec<PathBuf> {
        let held = self.held();
        let left = held.unwanted.iter().map(|(_, file)| file);
        left.chain(held.clips.iter().filter_map(Clip::unwanted)).cloned().collect()
    }

    /// The clips that ask whether they may go on, as the disk runs short.
    pub fn asking(&self) -> Vec<ClipId> {
        let held = self.held();
        let asks = |clip: &&Clip| clip.is_made() && clip.room == Some(RoomSaid::Nothing);
        held.clips.iter().filter(asks).map(|clip| clip.info.clip).collect()
    }

    /// The person answers for `clip`. False ends a film of the screen and gives up a drawn one. The first answer holds; one
    /// to a clip that does not ask does nothing.
    pub fn answer_room(&self, clip: ClipId, goes_on: bool) {
        self.change(clip, |clip| {
            if clip.room == Some(RoomSaid::Nothing) {
                clip.room = Some(if goes_on { RoomSaid::GoOn } else { RoomSaid::Stop });
            }
        });
    }

    /// Ready once `clip` is ready or failed; at once when it is, or is not there.
    pub fn settled(&self, clip: ClipId) -> oneshot::Receiver<()> {
        let (told, tells) = oneshot::channel();
        let mut held = self.held();
        if let Some(clip) = held.clips.iter_mut().find(|held| held.info.clip == clip && held.is_made()) {
            clip.waiting.retain(|waits| !waits.is_canceled());
            clip.waiting.push(told);
        }
        // else `told` is dropped, which wakes the one who waits
        tells
    }

    /// Notes that `clip` failed. A film of the screen that never had a frame leaves the list: its command says why.
    fn fail(&self, clip: ClipId, why: &str) {
        let mut held = self.held();
        held.clips.retain(|held| held.info.clip != clip || held.is_drawn() || held.file.is_some());
        drop(held);
        self.change(clip, |clip| clip.info.state = ClipStateOwned::Failed { why: cut_text(why) });
    }

    fn change(&self, clip: ClipId, change: impl FnOnce(&mut Clip)) {
        let mut held = self.held();
        let Some(clip) = held.clips.iter_mut().find(|held| held.info.clip == clip && held.is_made()) else {
            return;
        };
        change(clip);
        if !clip.is_made() {
            for waits in clip.waiting.drain(..) {
                // one that stopped waiting is told nothing
                waits.send(()).ok();
            }
        }
    }
}

/// Tells how a clip stands, for the app that makes its film.
pub struct ClipTeller {
    clips: Clips,
    clip: ClipId,
    is_done: bool,
}

impl ClipTeller {
    /// The clip's number.
    pub fn clip(&self) -> ClipId {
        self.clip
    }

    /// Its first frame came.
    pub fn began(&self, began: Began) {
        self.clips.change(self.clip, |clip| {
            clip.info.title = cut_text(&began.title);
            clip.info.size = began.size;
            clip.info.sounds = cut_list(began.sounds);
            clip.file = Some(began.file);
        });
    }

    /// The film is this far.
    pub fn grew(&self, progress: Progress) {
        self.clips.change(self.clip, |clip| {
            clip.info.length = progress.length;
            clip.info.bytes = progress.bytes;
            clip.info.frames = progress.frames;
            clip.info.frames_missed = progress.missed;
        });
    }

    /// What is filmed is on screen, or not.
    pub fn paused(&self, is_paused: bool) {
        self.clips.change(self.clip, |clip| {
            clip.info.state = if is_paused {
                ClipStateOwned::Paused
            } else {
                ClipStateOwned::Filming
            };
        });
    }

    /// The playhead goes another way from here on. The first stretches are told, up to the limit of a clip.
    pub fn shows(&self, stretch: ShownStretch) {
        self.clips.change(self.clip, |clip| {
            clip.info.shows = cut_list(clip.info.shows.iter().copied().chain([stretch]));
        });
    }

    /// Something of this kind is blanked on a frame.
    pub fn blanked(&self, why: BlankedWhy) {
        self.clips.change(self.clip, |clip| {
            if !clip.info.blanked.contains(&why) {
                clip.info.blanked = cut_list(clip.info.blanked.iter().copied().chain([why]));
            }
        });
    }

    /// The disk runs short: the person is asked, once for each film.
    pub fn ask_room(&self) {
        self.clips.change(self.clip, |clip| {
            clip.room.get_or_insert(RoomSaid::Nothing);
        });
    }

    /// What the person said since; the answer stays the same from then on.
    pub fn room_said(&self) -> RoomSaid {
        let held = self.clips.held();
        let clip = held.clips.iter().find(|held| held.info.clip == self.clip);
        clip.and_then(|clip| clip.room).unwrap_or(RoomSaid::Nothing)
    }

    /// Its file is whole, ended for `end`.
    pub fn ready(mut self, end: ClipEnd) {
        self.is_done = true;
        self.clips.change(self.clip, |clip| clip.info.state = ClipStateOwned::Ready(end));
    }

    /// There is no film, for the reason `why`.
    pub fn failed(mut self, why: &str) {
        self.fail(why);
    }

    fn fail(&mut self, why: &str) {
        self.is_done = true;
        self.clips.fail(self.clip, why);
    }
}

impl Drop for ClipTeller {
    fn drop(&mut self) {
        if !self.is_done {
            self.fail("the app stopped making it");
        }
    }
}
