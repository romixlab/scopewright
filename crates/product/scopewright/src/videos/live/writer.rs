//! The thread of a film: it reads the frames of the window, keeps the good ones and writes the file.

use eventfull_export_video::{FilmSettings, VideoError};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use sw_api::sw_api_types::{BlankedWhy, SessionTime};
use sw_api::sw_picture_api::PictureError;
use sw_api::sw_picture_api::video::{CLIP_FRAMES_MAX, ClipEnd, ClipSpan};
use sw_video::{
    Began, ClipTeller, Disk as _, DiskWatch, FRAMES_QUEUED_MAX, Film, FilmError, Progress, Room, RoomSaid, SystemDisk, free_name, mend,
};
use ww_si::units::Frame;
use ww_si::{Bytes, Count, Millis, Nanos};

use super::films::Answer;
use super::notes::{Good, Judged};
use super::plays::Plays;
use super::sound::{Sounding, Until};
use super::take::{Exposed, Standing, Take, nanos, passed, step};
use crate::videos::camera::{Developed, FilmSize, Look, develop_frame};

/// Why there is no film: the call that asked for it ended first.
pub(super) const UNHEARD: &str = "nobody waited for its first frame";

/// Why there is no film: it was stopped too early.
pub(super) const STOPPED: &str = "it was stopped before its first frame";

/// How long a film waits for its subject to be drawn.
const SENT_MAX: Millis<u32> = Millis::new(1_000);

/// How long it waits for a first frame in which the subject stands still.
const FIRST_MAX: Millis<u32> = Millis::new(5_000);

/// How long a window that draws nothing is waited for.
const UNDRAWN_MAX: Millis<u32> = Millis::new(60_000);

/// Past this the film of a window that draws nothing is told as paused: at rest a window draws once a second.
const PAUSED_MIN: Millis<u32> = Millis::new(2_500);

/// How often the sound is written and the disk looked at.
const TICK: Millis<u32> = Millis::new(1_000);

/// How often the clip is told how far the film is.
const TOLD: Millis<u32> = Millis::new(250);

/// How often another name is looked for when a film of the same name begins at the same moment.
const NAMES_MAX: u8 = 3;

/// Why there is no film.
enum Fault {
    /// Its subject gives none.
    Refused(PictureError),
    /// It was stopped, or nobody waits for it.
    GivenUp(&'static str),
    File(FilmError),
}

impl From<FilmError> for Fault {
    fn from(error: FilmError) -> Self {
        Self::File(error)
    }
}

/// Films `take` until it ends, and tells `teller`; `answer` hears of the first frame.
pub(super) fn film(take: &Arc<Take>, teller: ClipTeller, answer: Answer) {
    // also when this thread panics: the window then films no more, and the teller says that there is no film
    let _over = Over(Arc::clone(take));
    let mut writer = Writer::new(take, teller, answer);
    loop {
        match writer.round() {
            Ok(None) => take.wait(),
            Ok(Some(end)) => return writer.finish(end),
            Err(fault) => return writer.fail(fault),
        }
    }
}

/// Closes a film when its thread ends.
struct Over(Arc<Take>);

impl Drop for Over {
    fn drop(&mut self) {
        self.0.close();
    }
}

struct Writer<'a> {
    take: &'a Take,
    teller: ClipTeller,
    /// `None` once the film began.
    answer: Option<Answer>,
    sounding: Sounding,
    plays: Plays,
    /// The passes whose playhead was looked at.
    played: Count<Frame, u64>,
    /// The frames whose passes are not all noted.
    pending: VecDeque<Exposed>,
    /// The frames left out.
    missed: u64,
    /// The breaks after which the sound went on.
    runs: u64,
    is_paused: bool,
    asked: SessionTime,
    ticked: SessionTime,
    told: SessionTime,
    file: Option<Filming>,
}

/// The file of a film that began.
struct Filming {
    film: Film,
    path: PathBuf,
    size: FilmSize,
    disk: DiskWatch,
    /// The moment of its last frame.
    last: ClipSpan,
    frames: Count<Frame, u32>,
    /// What was told to be blanked on it.
    blanked: Vec<BlankedWhy>,
}

impl<'a> Writer<'a> {
    fn new(take: &'a Take, teller: ClipTeller, answer: Answer) -> Self {
        let now = take.commands.now();
        Self {
            take,
            teller,
            answer: Some(answer),
            sounding: Sounding::open(&take.commands, &take.wanted),
            plays: Plays::default(),
            played: Count::new(0),
            pending: VecDeque::new(),
            missed: 0,
            runs: 0,
            is_paused: false,
            // a card may take its time to open: that is not the window's
            asked: take.commands.now(),
            ticked: now,
            told: now,
            file: None,
        }
    }

    /// Does what there is to do; why the film ends, when it does.
    fn round(&mut self) -> Result<Option<ClipEnd>, Fault> {
        self.frames()?;
        let standing = self.take.standing();
        if self.file.is_none() {
            return self.wait_for_first(&standing).map(|()| None);
        }
        self.sounding.mute(self.take.mutes());
        self.follow_playhead();
        self.follow_breaks(&standing)?;
        let now = self.take.commands.now();
        let ticked = self.tick(&standing, now)?;
        self.tell(&standing, now);
        Ok(self.end(&standing, now).or(ticked))
    }

    /// Writes the good ones of the frames that came.
    fn frames(&mut self) -> Result<(), Fault> {
        let queued_max = usize::from(FRAMES_QUEUED_MAX.get());
        loop {
            while self.pending.len() < queued_max {
                let Some(exposed) = self.take.next_frame() else { break };
                self.missed += exposed.frame.missed;
                self.pending.push_back(exposed);
            }
            let Some(exposed) = self.pending.pop_front() else { return Ok(()) };
            let is_used = match self.take.judge(&exposed) {
                Judged::Later => {
                    self.pending.push_front(exposed);
                    return Ok(());
                }
                Judged::Good(good) => self.write(&exposed, &good)?,
                Judged::Dropped => false,
            };
            if !is_used && self.pending.is_empty() {
                self.take.again();
            }
        }
    }

    /// Writes `exposed`, which shows `good`; whether there was anything to see. The first one begins the file.
    fn write(&mut self, exposed: &Exposed, good: &Good) -> Result<bool, Fault> {
        let take = self.take;
        let longest = take.wanted.how.longest.map(|longest| longest.get().saturating_mul(1_000_000));
        let is_late = longest.is_some_and(|longest| good.film.get() >= longest);
        if self.file.as_ref().is_some_and(|file| is_late || good.film <= file.last) {
            return Ok(true);
        }
        let look = Look { scale: take.wanted.how.scale, ground: take.ground };
        let size = self.file.as_ref().map(|file| file.size);
        let Some(developed) = develop_frame(&exposed.frame.shot, &good.framing, look, size) else {
            return Ok(false);
        };
        if self.file.is_none() {
            self.begin(good, &developed)?;
        }
        let Some(file) = &mut self.file else { return Ok(false) };
        // the first frame is the film's zero
        let at = if file.frames.get() == 0 { ClipSpan::new(0) } else { good.film };
        file.film.frame(Duration::from_nanos(at.get()), &developed.rgba)?;
        file.last = at;
        file.frames = Count::new(file.frames.get().saturating_add(1));
        for why in developed.blanked {
            if !file.blanked.contains(&why) {
                file.blanked.push(why);
                self.teller.blanked(why);
            }
        }
        if let Some(answer) = self.answer.take() {
            // one that went at this very moment finds the film in the list
            let _unheard = answer.send(Ok(()));
        }
        Ok(true)
    }

    /// Begins the file of the film with its first frame.
    fn begin(&mut self, good: &Good, first: &Developed) -> Result<(), Fault> {
        if self.answer.as_ref().is_some_and(Answer::is_canceled) {
            return Err(Fault::GivenUp(UNHEARD));
        }
        let wanted = &self.take.wanted;
        let (sounds, tracks) = self.sounding.tracks();
        let settings = FilmSettings {
            size: first.size,
            rate_max: u32::from(wanted.how.rate.get()),
            sounds,
        };
        let mut tries = 1;
        let (path, film) = loop {
            let path = free_name(&wanted.folder, &good.title, wanted.at);
            match Film::begin(path.clone(), settings) {
                Ok(film) => break (path, film),
                Err(FilmError::Taken) if tries < NAMES_MAX => tries += 1,
                Err(error) => return Err(error.into()),
            }
        };
        self.take.begin_at(good.film);
        let standing = self.take.standing();
        self.runs = standing.runs.0;
        self.sounding.go_on(standing.film.unwrap_or(ClipSpan::new(0)));
        self.teller.began(Began {
            title: good.title.clone(),
            file: path.clone(),
            // at most the encoder's side
            size: first.size.map(|side| u16::try_from(side).unwrap_or(u16::MAX)),
            sounds: tracks,
        });
        let keep = self.take.commands.settings_of(wanted.session).data.keep_free;
        self.file = Some(Filming {
            film,
            path,
            size: first.size,
            disk: DiskWatch::new(keep),
            last: ClipSpan::new(0),
            frames: Count::new(0),
            blanked: Vec::new(),
        });
        self.look_at_disk();
        Ok(())
    }

    /// Whether there is still a first frame to wait for.
    fn wait_for_first(&self, standing: &Standing) -> Result<(), Fault> {
        if standing.end.is_some() {
            return Err(Fault::GivenUp(STOPPED));
        }
        if self.answer.as_ref().is_some_and(Answer::is_canceled) {
            return Err(Fault::GivenUp(UNHEARD));
        }
        let waited = passed(self.asked, self.take.commands.now());
        if waited >= nanos(SENT_MAX) && !standing.is_shown {
            return Err(Fault::Refused(standing.fault.unwrap_or(PictureError::Hidden)));
        }
        if waited >= nanos(FIRST_MAX) {
            return Err(Fault::Refused(standing.fault.unwrap_or(PictureError::Late)));
        }
        Ok(())
    }

    /// Takes what the playhead did since the last round.
    fn follow_playhead(&mut self) {
        let (played, count) = self.take.played(self.played);
        self.played = count;
        for (at, playing) in played {
            if let Some(stretch) = self.plays.pass(at, playing) {
                self.teller.shows(stretch);
            }
        }
    }

    /// After a break the sound goes on where the film does.
    fn follow_breaks(&mut self, standing: &Standing) -> Result<(), Fault> {
        let (runs, since) = standing.runs;
        if runs != self.runs {
            self.runs = runs;
            self.write_sound(since, false)?;
            self.sounding.go_on(standing.film.unwrap_or(since));
        }
        Ok(())
    }

    /// Once a second: the sound, a card that is back, the disk, and whether the project is open.
    fn tick(&mut self, standing: &Standing, now: SessionTime) -> Result<Option<ClipEnd>, Fault> {
        if passed(self.ticked, now) < nanos(TICK) {
            return Ok(None);
        }
        self.ticked = now;
        if let Some(film) = standing.film {
            self.write_sound(self.cut(film), false)?;
            self.sounding.look_for_card(film);
        }
        if self.take.commands.session_info(self.take.wanted.session).is_none() {
            return Ok(Some(ClipEnd::ProjectClosed));
        }
        Ok(self.look_at_disk())
    }

    /// Whether the disk has room; the person is asked once when it runs short.
    fn look_at_disk(&mut self) -> Option<ClipEnd> {
        let file = self.file.as_mut()?;
        match file.disk.look(SystemDisk.free(&self.take.wanted.folder)) {
            Room::Enough => None,
            Room::Ask => {
                self.teller.ask_room();
                None
            }
            Room::Full => Some(ClipEnd::Disk),
        }
    }

    /// Writes the sound of the film, which is at `film`.
    fn write_sound(&mut self, film: ClipSpan, is_end: bool) -> Result<(), FilmError> {
        let Some(file) = &mut self.file else { return Ok(()) };
        let written = self.sounding.written();
        let parts = self.take.parts([written, film]);
        let heard = self.plays.heard(written);
        self.sounding.write(&mut file.film, &Until { film, is_end, heard, parts: &parts })
    }

    /// `film`, no longer than the film may be.
    fn cut(&self, film: ClipSpan) -> ClipSpan {
        let longest = self.take.wanted.how.longest;
        longest.map_or(film, |longest| film.min(ClipSpan::new(longest.get().saturating_mul(1_000_000))))
    }

    /// Tells the clip and the chip how the film stands.
    fn tell(&mut self, standing: &Standing, now: SessionTime) {
        let undrawn = standing.drawn.map_or(Nanos::new(0), |drawn| passed(drawn, now));
        let is_paused = !standing.is_shown || undrawn >= nanos(PAUSED_MIN);
        if is_paused != self.is_paused {
            self.is_paused = is_paused;
            self.teller.paused(is_paused);
        }
        if passed(self.told, now) < nanos(TOLD) {
            return;
        }
        self.told = now;
        self.take.set_voice(self.sounding.voice_now());
        if let Some(file) = &self.file {
            let length = self.cut(standing.film.unwrap_or(file.last)).max(file.last);
            self.teller.grew(progress(length, (file.film.bytes(), file.frames), self.missed));
        }
    }

    /// Why the film ends now, when it does.
    fn end(&self, standing: &Standing, now: SessionTime) -> Option<ClipEnd> {
        if standing.end.is_some() {
            return standing.end;
        }
        let longest = self.take.wanted.how.longest.map(|longest| longest.get().saturating_mul(1_000_000));
        let is_longest = longest.zip(standing.film).is_some_and(|(longest, film)| film.get() >= longest);
        let is_undrawn = standing.drawn.is_some_and(|drawn| passed(drawn, now) >= nanos(UNDRAWN_MAX));
        if is_longest {
            Some(ClipEnd::Longest)
        } else if self.file.as_ref().is_some_and(|file| file.frames >= CLIP_FRAMES_MAX) {
            Some(ClipEnd::Frames)
        } else if self.teller.room_said() == RoomSaid::Stop {
            Some(ClipEnd::Disk)
        } else {
            is_undrawn.then_some(ClipEnd::TileGone)
        }
    }

    /// Ends the file for `end`: the film is kept.
    fn finish(mut self, end: ClipEnd) {
        self.sounding.mute(self.take.mutes());
        self.follow_playhead();
        let film = self.take.standing().film;
        let Some(last) = self.file.as_ref().map(|file| file.last) else {
            return self.fail(Fault::GivenUp(STOPPED));
        };
        let after = ClipSpan::new(last.get().saturating_add(step(&self.take.wanted).get()));
        // the last frame is seen for its time also where the film was to end with it
        let length = self.cut(film.unwrap_or(after).max(after)).max(ClipSpan::new(last.get().saturating_add(1)));
        // without its last sound the film is still one
        let sounded = self.write_sound(length, true);
        // before the file is closed and anybody is told
        self.sounding.close();
        let Self { file, teller, missed, .. } = self;
        let Some(Filming { film, path, frames, .. }) = file else { return };
        let bytes = film.bytes();
        match film.end(Duration::from_nanos(length.get())) {
            Ok(filmed) => {
                teller.grew(progress(length, (Bytes::new(filmed.bytes), Count::new(filmed.frames)), missed));
                teller.ready(if sounded.is_ok() { end } else { ClipEnd::Disk });
            }
            // the encoder gives up a film whose picture the disk refused; what was written before is one
            Err(_) if end == ClipEnd::Disk && mend(&path) => {
                teller.grew(progress(length, (bytes, frames), missed));
                teller.ready(ClipEnd::Disk);
            }
            Err(error) => teller.failed(&error.to_string()),
        }
    }

    /// Says why there is no film. One whose disk failed is kept as far as it goes.
    fn fail(mut self, fault: Fault) {
        let is_disk = matches!(fault, Fault::File(FilmError::File(_) | FilmError::Film(VideoError::Io(_))));
        if is_disk && self.file.is_some() {
            return self.finish(ClipEnd::Disk);
        }
        let (why, refused) = match fault {
            Fault::Refused(why) => (why.to_string(), why),
            Fault::GivenUp(why) => (why.to_owned(), PictureError::Late),
            Fault::File(error) => (error.to_string(), PictureError::NotWritten),
        };
        // first the clip: who hears the answer finds none in the list
        let answer = self.answer.take();
        self.sounding.close();
        self.teller.failed(&why);
        if let Some(answer) = answer {
            let _unheard = answer.send(Err(refused));
        }
    }
}

/// How far a film is that is `length` long.
fn progress(length: ClipSpan, (bytes, frames): (Bytes<u64>, Count<Frame, u32>), missed: u64) -> Progress {
    Progress {
        length,
        bytes,
        frames,
        missed: Count::new(u32::try_from(missed).unwrap_or(u32::MAX)),
    }
}
