//! How the timeline plays, told to the session: at each start, stop, jump and turn, so a script starts on time also between
//! two frames ([Teller]). And the play the card holds until the person saw what the scripts do ([Resume]).

use eventfull_view::{Speed, ViewState};
use std::collections::VecDeque;
use sw_across::Across;
use sw_api::sw_api_types::CursorId;
use sw_api_types::{ActorId, SessionTime, TimeRange};
use sw_capture::{Tick, TickSpan};
use sw_commands::{Asked, PlayAsk};
use sw_panels::{Api, Failed, Started};
use sw_script_track::{Course, OFF_COURSE_MAX};
use sw_view_api::{PlayCourse, PlayTold};
use ww_si::Nanos;

/// How far off its course within one frame, in the time of a play at 1x, the playhead was put elsewhere: it did not go
/// there.
const JUMP: Nanos<i64> = Nanos::new(100_000_000);
/// Most tellings that wait for the session: past it the oldest go, and the newest say how it plays.
const TOLD_MAX: usize = 16;

/// `at` on the session's clock.
pub(crate) fn time(at: Tick) -> SessionTime {
    SessionTime::new(Nanos::new(at.0))
}

/// `at` in session time, for a sentence.
pub(crate) fn when(at: Tick) -> String {
    format!("{:#}", Nanos::new(at.0))
}

/// Who asked the timeline to play, when it was no click at the window: an agent or a script, by a command of `view`.
#[derive(Debug, Default)]
pub struct Asker {
    by: Option<ActorId>,
    /// Where it pauses, as `view.play` said.
    to: Option<Tick>,
    /// It plays anew, also when it played already.
    is_anew: bool,
    /// The person at the window put the playhead elsewhere with the bottom bar.
    pub is_put: bool,
}

impl Asker {
    /// Takes who `asked`, before the timeline does it.
    pub fn take(&mut self, asked: &Asked) {
        self.by = asked.by;
        self.to = None;
        if let PlayAsk::Play { to, .. } = asked.ask {
            self.to = to.map(|to| Tick(to.raw()));
            self.is_anew = true;
        }
    }
}

/// What the session was told last of how the timeline plays.
#[derive(Debug, Default)]
pub(crate) struct Teller {
    /// The course told; `None` while it does not play.
    told: Option<Course>,
    /// Where it was at the last frame.
    last: Option<Course>,
}

impl Teller {
    /// What to tell of a timeline that plays as `now` says, `is_anew` where it was started again; `None` while what was told
    /// holds.
    fn tell(&mut self, now: Option<PlayCourse>, is_anew: bool) -> Option<PlayTold> {
        let last = std::mem::replace(&mut self.last, now.and_then(Course::new));
        let Some((now, course)) = now.zip(self.last) else {
            return self.told.take().map(|_| PlayTold::Paused);
        };
        let is_other = |told: &Course| told.told().asked_by != now.asked_by || told.is_backwards() != course.is_backwards();
        let jumped = last.is_some_and(|last| jumps(&last, &now));
        if is_anew || jumped || self.told.as_ref().is_none_or(is_other) {
            self.told = Some(course);
            return Some(PlayTold::Playing(now));
        }
        let was = self.told?;
        let is_same = (was.told().speed, was.told().looped, was.told().until) == (now.speed, now.looped, now.until);
        if is_same && was.ahead(now.at, now.when).get().saturating_abs() <= OFF_COURSE_MAX.get() {
            return None;
        }
        self.told = Some(course);
        Some(PlayTold::Corrected(now))
    }

    /// Whether the session was told that it plays.
    const fn plays(&self) -> bool {
        self.told.is_some()
    }
}

/// Whether the playhead was put elsewhere since the frame of `last`: one that stands still, as while a sound opens, was not.
fn jumps(last: &Course, now: &PlayCourse) -> bool {
    let most = JUMP.get().saturating_mul(i64::from(last.told().speed.unsigned_abs()));
    now.at != last.told().at && last.ahead(now.at, now.when).get().saturating_abs() > most
}

/// How a play went on that was held, for when it goes on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum How {
    /// To the end of a recorded stretch.
    Stretch,
    /// Around the selection.
    Loop,
    /// To the end of the run.
    Through,
}

/// A play held at its start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Resume {
    speed: Speed,
    how: How,
}

impl Resume {
    /// Stops the play of `view` where it began, to go on later; `None` when it does not play.
    pub(crate) fn hold(view: &mut ViewState) -> Option<Self> {
        let transport = view.transport();
        let speed = transport.playing()?;
        let how = if transport.is_looping() {
            How::Loop
        } else if transport.plays_stretch() {
            How::Stretch
        } else {
            How::Through
        };
        let began = view.stop_to();
        view.pause();
        if began.is_some() {
            view.set_cursor(began);
        }
        Some(Self { speed, how })
    }

    /// Plays `view` as it was to.
    pub(crate) fn go(self, view: &mut ViewState) -> Result<(), String> {
        view.transport_mut().play(self.speed);
        match self.how {
            How::Stretch => view.play_stretch().map(drop).map_err(|error| error.to_string()),
            How::Loop => {
                view.toggle_loop();
                Ok(())
            }
            How::Through => Ok(()),
        }
    }
}

/// The calls that tell of a timeline which is gone, kept until they are made.
#[derive(Default)]
struct Leaving(Started<()>);

/// Whether the session is still to hear of a play that ended as its timeline went, in any window of the app of `ctx`.
pub fn is_leaving(ctx: &egui::Context) -> bool {
    Across::of(ctx).with(|Leaving(calls)| {
        calls.poll();
        !calls.is_empty()
    })
}

/// How the timeline plays, from frame to frame.
#[derive(Default)]
pub(crate) struct Play {
    teller: Teller,
    /// Whose play it is; `None` for the person at the window.
    by: Option<ActorId>,
    to: Option<Tick>,
    was_playing: bool,
    /// What the session was not told yet, in order.
    waits: VecDeque<PlayTold>,
    telling: Started<()>,
    /// Where the last word goes when the timeline goes while it plays.
    left_on: Option<(Across, Api)>,
}

/// What a frame knows of the timeline it follows.
#[derive(Clone, Copy)]
pub(crate) struct Playhead {
    /// The session's time.
    pub(crate) now: SessionTime,
    /// The run shown.
    pub(crate) run: Option<TickSpan>,
    /// Whether the session records: the run has no end yet.
    pub(crate) records: bool,
}

impl Play {
    /// Takes who asked for the play of `view`, and pauses it where they said; whether the person at the window started it
    /// in this frame.
    pub(crate) fn start(&mut self, view: &mut ViewState, asker: &mut Asker) -> (bool, bool) {
        let asker = std::mem::take(asker);
        let plays = view.transport().playing().is_some();
        let starts = plays && !self.was_playing;
        if starts || (plays && asker.is_anew) {
            self.by = asker.by;
            self.to = asker.to;
        } else if !plays {
            self.to = None;
        }
        self.pause_there(view);
        self.was_playing = view.transport().playing().is_some();
        (starts && self.by.is_none(), plays && asker.is_anew)
    }

    /// Pauses `view` where its play was to end, once it is there.
    fn pause_there(&mut self, view: &mut ViewState) {
        let (Some(to), Some(at), Some(speed)) = (self.to, view.cursor(), view.transport().playing()) else {
            return;
        };
        let is_there = if speed.is_reverse() { at <= to } else { at >= to };
        if is_there {
            view.pause();
            view.set_cursor(Some(to));
            self.to = None;
        }
    }

    /// Notes that the play of this frame was held.
    pub(crate) fn held(&mut self) {
        self.was_playing = false;
    }

    /// Tells the session over `api` how `view` plays as of `head`, where that is news.
    pub(crate) fn tell(&mut self, (ctx, api): (&egui::Context, Option<&Api>), (view, head): (&mut ViewState, Playhead), is_anew: bool) {
        let course = self.course(view, head);
        if let Some(told) = self.teller.tell(course, is_anew) {
            if self.waits.len() == TOLD_MAX {
                self.waits.pop_front();
            }
            self.waits.push_back(told);
        }
        self.left_on = api.filter(|_| self.teller.plays()).map(|api| (Across::of(ctx), api.clone()));
        // told in order: one call at a time
        for refused in self.telling.poll().into_iter().filter_map(Result::err) {
            sw_panels::notice::raise(ctx, "The scripts of the timeline may not start", refused.to_string());
        }
        if self.waits.is_empty() || !self.telling.is_empty() {
            return;
        }
        let Some(api) = api else {
            self.waits.clear();
            return;
        };
        if is_leaving(ctx) {
            // the pause of a timeline that went comes before the play of this one
            ctx.request_repaint();
            return;
        }
        let told = std::mem::take(&mut self.waits);
        if self
            .telling
            .start(|| sw_panels::spawn(api, "view.set_play", |caller| tell_all(caller, told)))
            .is_err()
        {
            // none is under way, so there is room
            ctx.request_repaint();
        }
    }

    /// Where `view` is and how it goes on; `None` while it does not play.
    fn course(&self, view: &mut ViewState, head: Playhead) -> Option<PlayCourse> {
        if !view.leads() {
            return None;
        }
        let speed = view.transport().playing()?;
        // TODO(TL-390): the session is told whole speeds alone, so below real time no script starts by itself
        let whole = speed.whole()?;
        let looped = view.loop_span().map(|span| TimeRange { start: time(span.start()), end: time(span.end()) });
        let of_run = |run: TickSpan| if speed.is_reverse() { run.start() } else { run.end() };
        // a run that is recorded goes on, so play does too
        let end = head.run.filter(|_| !head.records || speed.is_reverse()).map(of_run);
        let ends = [view.play_until(), self.to, end].into_iter().flatten();
        let until = if speed.is_reverse() { ends.max() } else { ends.min() };
        Some(PlayCourse {
            at: time(view.cursor()?),
            when: head.now,
            speed: whole,
            looped,
            until: until.filter(|_| looped.is_none()).map(time),
            asked_by: self.by,
        })
    }
}

/// Tells each of `told` in order.
async fn tell_all(api: sw_api::Caller, told: VecDeque<PlayTold>) -> Result<(), Failed> {
    for told in told {
        api.view().set_play(&api.cx(), told).await?;
    }
    Ok(())
}

/// Tells that play stopped `at` this time, as its timeline went.
async fn tell_left(api: sw_api::Caller, at: Option<SessionTime>) -> Result<(), Failed> {
    let (cx, view) = (api.cx(), api.view());
    let put = view.set_cursor(&cx, CursorId::Playhead, at).await;
    view.set_play(&cx, PlayTold::Paused).await?;
    Ok(put?)
}

impl Drop for Play {
    /// A timeline closed while it plays starts nothing any more, and leaves the session's playhead where it was.
    fn drop(&mut self) {
        let Some((across, api)) = self.left_on.take() else { return };
        let at = self.teller.last.map(|last| last.told().at);
        across.with(|Leaving(calls)| {
            calls.poll();
            // as many wait only while the session answers none
            calls.start(|| sw_panels::spawn(&api, "view.set_play", |caller| tell_left(caller, at))).ok();
        });
    }
}

#[cfg(test)]
mod tests {
    use super::{Teller, time};
    use sw_api_types::ActorId;
    use sw_capture::Tick;
    use sw_view_api::{PlayCourse, PlayTold};

    const MS: i64 = 1_000_000;

    /// A play that is `at` ms at `when` ms, at `speed`.
    fn plays(at: i64, when: i64, speed: i8) -> PlayCourse {
        PlayCourse {
            at: time(Tick(at * MS)),
            when: time(Tick(when * MS)),
            speed,
            looped: None,
            until: None,
            asked_by: None,
        }
    }

    #[test]
    fn a_play_on_its_course_is_told_once_and_its_end_once() {
        let mut teller = Teller::default();
        assert_eq!(teller.tell(None, false), None, "nothing plays at first, which is no news");
        let first = plays(0, 1_000, 1);
        assert_eq!(teller.tell(Some(first), false), Some(PlayTold::Playing(first)));
        assert_eq!(teller.tell(Some(plays(16, 1_016, 1)), false), None);
        assert_eq!(teller.tell(Some(plays(40, 1_033, 1)), false), None, "7 ms ahead is on its course");
        assert_eq!(teller.tell(None, false), Some(PlayTold::Paused));
        assert_eq!(teller.tell(None, false), None);
    }

    #[test]
    fn a_drift_corrects_the_course_and_a_jump_begins_another() {
        let mut teller = Teller::default();
        teller.tell(Some(plays(0, 0, 1)), false);
        let drifted = plays(130, 100, 1);
        assert_eq!(teller.tell(Some(drifted), false), Some(PlayTold::Corrected(drifted)));
        let jumped = plays(5_000, 116, 1);
        assert_eq!(teller.tell(Some(jumped), false), Some(PlayTold::Playing(jumped)));
        let stands = plays(5_000, 416, 1);
        assert_eq!(
            teller.tell(Some(stands), false),
            Some(PlayTold::Corrected(stands)),
            "a playhead that waits did not jump"
        );
    }

    #[test]
    fn a_speed_corrects_and_another_way_or_another_player_begins_anew() {
        let mut teller = Teller::default();
        teller.tell(Some(plays(0, 0, 1)), false);
        let faster = plays(16, 16, 4);
        assert_eq!(teller.tell(Some(faster), false), Some(PlayTold::Corrected(faster)));
        let back = plays(80, 32, -1);
        assert_eq!(teller.tell(Some(back), false), Some(PlayTold::Playing(back)));
        let by_agent = PlayCourse { asked_by: Some(ActorId(7)), ..plays(64, 48, -1) };
        assert_eq!(teller.tell(Some(by_agent), false), Some(PlayTold::Playing(by_agent)));
        let again = PlayCourse { asked_by: Some(ActorId(7)), ..plays(48, 64, -1) };
        assert_eq!(teller.tell(Some(again), true), Some(PlayTold::Playing(again)), "asked for again");
    }
}
