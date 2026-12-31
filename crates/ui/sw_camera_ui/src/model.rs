//! What the view follows and asks for: the playhead, the frame there, and the steps.

use egui::Context;
use sw_api::sw_camera_api::Camera as _;
use sw_api::sw_session_api::ChangeKind;
use sw_api_types::{SessionId, SessionTime, TrackRef};
use sw_camera_api::{CameraFrame, CameraMoment, FrameStep};
use sw_commands::Commands;
use sw_panels::{Api, Changes, Failed, Started};
use ve_basics::calls::Trigger as _;
use ve_basics::calls::im_promise::{Promise, Spec};
use ww_si::Millis;

/// How often the playhead is looked at while it moves in a window that draws nothing else.
const FRAME: Millis<u32> = Millis::new(16);

/// Where the playhead stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Head {
    pub(crate) at: SessionTime,
    /// The timeline plays: it moves by itself.
    pub(crate) plays: bool,
}

/// A move the person asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Go {
    Step(FrameStep),
    /// To the start of the frame at the playhead.
    Start,
}

/// The frames of one camera as the view knows them.
pub(crate) struct Model {
    api: Api,
    track: TrackRef,
    /// The project in front, which the calls go to.
    project: SessionId,
    changes: Changes,
    /// What the camera saw at the time last read.
    seen: Option<CameraMoment>,
    reading: Option<(SessionTime, Promise<CameraMoment, Failed>)>,
    /// The project changed since the last read started.
    is_stale: bool,
    /// Why the last read failed, and the time it was of.
    failed: Option<(SessionTime, String)>,
    moves: Started<CameraFrame>,
    /// A move asked for while another one runs; it starts after that one, so it begins where that one ended.
    next: Option<Go>,
    /// Why the last move failed.
    unmoved: Option<String>,
}

/// Whether a change of `kind` can bring a frame of a camera, take one away, or move the playhead.
const fn shows(kind: &ChangeKind) -> bool {
    matches!(
        kind,
        ChangeKind::Items { .. } | ChangeKind::Tapes | ChangeKind::Capture | ChangeKind::Sessions | ChangeKind::View | ChangeKind::Gap
    )
}

impl Model {
    pub(crate) fn new(api: Api, project: SessionId, track: TrackRef) -> Self {
        Self {
            changes: sw_panels::change_feed(api.clone(), shows),
            api,
            track,
            project,
            seen: None,
            reading: None,
            is_stale: false,
            failed: None,
            moves: Started::with_max(1),
            next: None,
            unmoved: None,
        }
    }

    /// Takes what came since the last frame and reads the frame at the playhead, which this tells.
    pub(crate) fn follow(&mut self, ctx: &Context, commands: &Commands) -> Option<Head> {
        let project = commands.focused();
        if core::mem::replace(&mut self.project, project) != project {
            (self.seen, self.reading, self.failed) = (None, None, None);
        }
        if self.changes.start(ctx) {
            // the read below is no part of the feed: a frame that came meanwhile makes the next one due
            self.changes.done(ctx);
            self.is_stale = true;
        }
        self.moved();
        let playing = sw_timeline_ui::playing_now(ctx, project).and_then(|playing| playing.at);
        if playing.is_some() {
            ctx.request_repaint_after(FRAME.into());
        }
        let head = playing.or_else(|| commands.playhead()).map(|at| Head { at, plays: playing.is_some() });
        self.read(head?.at);
        head
    }

    /// Takes the answer of the last read, and reads `at` where nothing known covers it.
    fn read(&mut self, at: SessionTime) {
        if let Some((asked, reading)) = &mut self.reading
            && !reading.is_waiting()
        {
            let asked = *asked;
            match reading.take() {
                Some(Ok(moment)) => (self.seen, self.failed) = (Some(moment), None),
                Some(Err(why)) => (self.seen, self.failed) = (None, Some((asked, why.to_string()))),
                None => {}
            }
            self.reading = None;
        }
        let is_known = self.seen.is_some_and(|seen| covers(&seen, at)) || self.failed.as_ref().is_some_and(|(of, _)| *of == at);
        if self.reading.is_some() || (is_known && !self.is_stale) {
            return;
        }
        self.is_stale = false;
        let track = self.track;
        let call = move |caller: sw_api::Caller| async move {
            let moment = caller.camera().frame(&caller.cx(), track, Some(at)).await;
            moment.map_err(Failed::from)
        };
        self.reading = Some((at, sw_panels::run(&self.api, Spec::read("camera.frame"), call)));
    }

    /// Takes the answer of the last move, and starts the one that waited for it.
    fn moved(&mut self) {
        for done in self.moves.poll() {
            self.unmoved = done.err().map(|why| why.to_string());
        }
        if let Some(go) = self.next.take() {
            self.go(go);
        }
    }

    /// Starts the move `go`; one that finds another running waits for it.
    pub(crate) fn go(&mut self, go: Go) {
        let (api, track) = (&self.api, self.track);
        let started = self.moves.start(|| {
            sw_panels::spawn(api, "camera.step", move |caller| async move {
                let (cx, camera) = (caller.cx(), caller.camera());
                let moved = match go {
                    Go::Step(way) => camera.step(&cx, track, way).await,
                    Go::Start => camera.jump(&cx, track).await,
                };
                moved.map_err(Failed::from)
            })
        });
        if started.is_err() {
            self.next = Some(go);
        }
    }

    /// What the camera saw at the time last read; `None` before the first answer.
    pub(crate) fn seen(&self) -> Option<&CameraMoment> {
        self.seen.as_ref()
    }

    /// Why the frame could not be read, else why the last move failed.
    pub(crate) fn failure(&self) -> Option<&str> {
        self.failed.as_ref().map(|(_, why)| why.as_str()).or(self.unmoved.as_deref())
    }

    pub(crate) fn track(&self) -> TrackRef {
        self.track
    }
}

/// Whether what the camera saw at the time of `seen` is what it saw at `at` too.
fn covers(seen: &CameraMoment, at: SessionTime) -> bool {
    let at = at.raw();
    match seen.frame {
        Some(frame) => frame.start.raw() <= at && at < frame.end.raw(),
        None => seen.at.raw() <= at && seen.after.is_none_or(|after| at < after.raw()),
    }
}

/// Why `go` does nothing from `head`, where the camera saw `seen`; `None` where it does.
pub(crate) fn why_not(go: Go, head: Option<Head>, seen: Option<&CameraMoment>) -> Option<&'static str> {
    let Some(head) = head else {
        return Some("The timeline has no playhead. Click its ruler to put it there.");
    };
    if head.plays {
        return Some("The timeline plays. Pause it to go from frame to frame.");
    }
    let Some(seen) = seen else {
        return Some("The frames are not read.");
    };
    match go {
        Go::Step(FrameStep::Back) if seen.before.is_none() => Some("The camera has no frame before this time."),
        Go::Step(FrameStep::Forward) if seen.after.is_none() => Some("The camera has no frame after this time."),
        Go::Start if seen.frame.is_none() => Some("No frame here. Go a frame back or on to reach one."),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ww_si::{Bytes, IndexFrom1, Nanos};

    fn at(ns: i64) -> SessionTime {
        SessionTime::new(Nanos::new(ns))
    }

    /// What a camera with frames of 10 ns from 100 to 120 and from 150 saw at `ns`.
    fn moment(ns: i64) -> CameraMoment {
        let frame = |number: u64, start: i64| CameraFrame {
            number: IndexFrom1::try_new(number).expect("from 1"),
            start: at(start),
            end: at(start + 10),
            is_key: false,
            size: Bytes::new(1),
            width: None,
            height: None,
        };
        let (frame, before, after) = match ns {
            ..100 => (None, None, Some(100)),
            100..110 => (Some(frame(1, 100)), None, Some(110)),
            110..120 => (Some(frame(2, 110)), Some(100), Some(150)),
            120..150 => (None, Some(110), Some(150)),
            _ => (Some(frame(3, 150)), Some(110), None),
        };
        CameraMoment { at: at(ns), frame, before: before.map(at), after: after.map(at) }
    }

    #[test]
    fn a_frame_is_read_once_for_all_the_time_it_was_on() {
        assert!(covers(&moment(112), at(110)));
        assert!(covers(&moment(112), at(119)));
        assert!(!covers(&moment(112), at(120)));
        assert!(!covers(&moment(112), at(109)));
        assert!(covers(&moment(130), at(149)), "a gap up to the next frame");
        assert!(!covers(&moment(130), at(150)));
        assert!(!covers(&moment(130), at(119)));
    }

    #[test]
    fn a_move_that_does_nothing_says_why() {
        let (back, forward) = (Go::Step(FrameStep::Back), Go::Step(FrameStep::Forward));
        let why = |go, ns| why_not(go, Some(Head { at: at(ns), plays: false }), Some(&moment(ns)));
        assert!(why(back, 100).is_some_and(|why| why.contains("before")));
        assert_eq!(why(forward, 100), None);
        assert_eq!(why(back, 130), None, "a gap is left at both ends");
        assert_eq!(why(forward, 130), None);
        assert!(why(Go::Start, 130).is_some_and(|why| why.starts_with("No frame here")));
        assert!(why(forward, 155).is_some_and(|why| why.contains("after")));
        let playing = Head { at: at(100), plays: true };
        assert!(why_not(forward, Some(playing), Some(&moment(100))).is_some_and(|why| why.contains("plays")));
        assert!(why_not(forward, None, None).is_some_and(|why| why.contains("playhead")));
    }
}
