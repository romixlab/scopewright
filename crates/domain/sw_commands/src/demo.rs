//! `session.demo`: the start page's demo opened as an untitled project to explore (PLAT-60).
//!
//! The session is new, as `session.new` makes one, named [`sw_demo::NAME`]; its store carries the CAN frames' bundle,
//! so a filter and a heat map read the frames' identifiers. Each scene ([Take]) is written whole as a file's run on a
//! tape of its own, the scenes one after another on the session's clock, [GAP] apart, without the tapes' lock, which
//! the app takes every frame. Then what the loop shows over a scene runs as the caller's analyses: the sound's
//! spectrogram, the frames' filter lanes and their heat map; the PWM outputs open in the XY view. Only then does the
//! caller move to it, as to a project on `session.open`: its first frame has every scene, and the timeline opens on
//! their span. The empty session the caller left closes. For the person a pretend dongle comes with it
//! ([crate::demo_dongle]), where the devices' port has one; an agent gets the scenes alone.

use crate::layouts::LayoutsArea;
use crate::opening;
use crate::process::Process;
use crate::state::Session;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use sw_api_types::{ActorId, ActorKind, RunId, SeriesChannel, SessionId, SessionTime, TrackPair, TrackRef, WidgetSourceOwned};
use sw_demo::{Take, Written};
use sw_layouts_api::{LayoutError, Layouts as _};
use sw_session::{FileRun, Joins};
use sw_session_api::SessionError;
use sw_session_host::calls::{connection, tape_error};
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;
use ww_si::Nanos;

/// The name of the write of the scenes, run through [Tasks::blocking](sw_session_host::Tasks::blocking).
pub const DEMO_TASK: &str = "sw-demo";

/// The time between one scene's end and the next one's start on the session's clock.
const GAP: Nanos<i64> = Nanos::new(1_000_000_000);

/// What a session command answers.
type Reply<T> = Result<T, CallError<SessionError>>;

/// Opens the demo in a new session, binds the caller to it, and closes the empty session the caller left.
pub(crate) async fn open(process: &Arc<Process>, cx: &CallContext) -> Reply<SessionId> {
    let left = process.session(cx);
    let me = process.actors.me(connection(cx)).map_err(|e| Error::denied(e.to_string()))?;
    let name = MaxLen::new(sw_demo::NAME.to_owned()).expect("the name is short");
    let session = opening::make((process, cx), name, |record| opening::untitled(process, record, sw_can::carrying_frames))?;
    // Before a window shows the session: the window lays the demo out apart from the person's tiles.
    session.is_demo.store(true, Ordering::Release);
    session.set_maker(process.actors.arrival(connection(cx)));
    if let Err(error) = fill(process, cx, (&session, me.id)).await {
        // no one is on it, and it has not all the scenes
        drop(process.remove(session.id));
        return Err(error);
    }
    opening::enter(process, cx, session.id)?;
    opening::replace_empty(process, cx, (&left, session.id));
    if me.kind == ActorKind::Person {
        crate::demo_dongle::plug_in(process, &session).await?;
    }
    Ok(session.id)
}

/// Writes the scenes into `session`, starts their analyses as jobs of `actor`, and opens the XY view of the PWM
/// outputs.
async fn fill(process: &Arc<Process>, cx: &CallContext, (session, actor): (&Arc<Session>, ActorId)) -> Reply<()> {
    let writer = Arc::clone(session);
    let written = sw_session_host::host::blocking(&*session.tasks, DEMO_TASK, move || write(&writer)).await??;
    analyse((session, actor), &written)?;
    open_xy(process, cx, &written).await
}

/// Writes each scene whole on a file's run of `session`, a tape each, one after another from now: each scene's run
/// with the tracks it wrote.
fn write(session: &Session) -> Reply<Vec<(RunId, Written)>> {
    let mut at = session.clock.now();
    let mut written = Vec::with_capacity(Take::ALL.len());
    for take in Take::ALL {
        let joins = Joins::Own(Some(MaxLen::new(take.name().to_owned()).expect("a scene's name fits a tape's")));
        let mut run = session.tapes().begin_file(&joins, None, at).map_err(tape_error)?;
        run.name(MaxLen::new(take.name().to_owned()).expect("a scene's name fits a file's"));
        let id = run.capture().id();
        let tracks = match take.write(run.capture()) {
            Ok(tracks) => tracks,
            Err(error) => return Err(dropped(run, &error)),
        };
        let span = take.span();
        session.change_tapes(|tapes| tapes.add_file(run, joins, span)).map_err(tape_error)?;
        written.push((id, tracks));
        at = SessionTime::new(Nanos::new(at.raw() + span.end().0 + GAP.get()));
    }
    Ok(written)
}

/// Drops `run`, whose scene was not written for `error`, and says so.
fn dropped(run: FileRun, error: &sw_demo::DemoError) -> CallError<SessionError> {
    crate::marks::demo_failed("a scene was not written", error);
    if let Err(left) = run.abort() {
        crate::marks::demo_failed("a scene was not dropped", &left);
    }
    Error::internal(error.to_string()).into()
}

/// Starts, as jobs of the caller, what the loop shows over the scenes `written`: the sound's spectrogram, and the
/// frames' filter lanes and heat map.
fn analyse(me: (&Arc<Session>, ActorId), written: &[(RunId, Written)]) -> Reply<()> {
    for &(run, tracks) in written {
        match tracks {
            Written::Sound(track) => spectrogram(me, TrackRef { run, track })?,
            Written::Frames(track) => {
                let input = TrackRef { run, track };
                for settings in sw_demo::can_filters() {
                    let settings = sw_jobs::filter::wire(settings).expect("the demo's filters fit the wire");
                    sw_jobs::filter::start(me, (input, None, None), settings)?;
                }
                let settings = sw_jobs::heat_map::wire(sw_demo::can_heat_map()).expect("the demo's heat map fits the wire");
                sw_jobs::heat_map::start(me, (input, None, None), settings)?;
            }
            Written::Bits(_) | Written::Pwm(_) => {}
        }
    }
    Ok(())
}

/// Starts the spectrogram of the sound `input` with the app's default settings.
#[cfg(not(target_arch = "wasm32"))]
fn spectrogram(me: (&Arc<Session>, ActorId), input: TrackRef) -> Reply<()> {
    let settings = sw_session_api::SpectrogramSettings::DEFAULT;
    sw_jobs::spectrogram::start(me, (input, None, None), settings).map(drop)
}

/// Starts no spectrogram: the browser computes none.
#[cfg(target_arch = "wasm32")]
fn spectrogram(_: (&Arc<Session>, ActorId), _: TrackRef) -> Reply<()> {
    Ok(())
}

/// Opens the XY view of the PWM outputs of `written`, where the process draws one: a process without the view, such
/// as a command line, opens none.
async fn open_xy(process: &Arc<Process>, cx: &CallContext, written: &[(RunId, Written)]) -> Reply<()> {
    let Some((run, (x, y))) = written.iter().find_map(|&(run, tracks)| Some((run, tracks.xy()?))) else {
        return Ok(());
    };
    let pair = TrackPair {
        x: SeriesChannel { run, track: x, channel: 0 },
        y: SeriesChannel { run, track: y, channel: 0 },
    };
    let kind = MaxLen::new(sw_jobs::xy::XY_VIEW.to_owned()).expect("a widget's kind fits");
    match LayoutsArea::new(process)
        .open_widget(cx, kind, Some(WidgetSourceOwned::Pair(pair)), None, None, None)
        .await
    {
        Ok(_) | Err(CallError::Api(LayoutError::UnknownWidgetKind)) => Ok(()),
        Err(error) => Err(Error::internal(format!("the XY view did not open: {error}")).into()),
    }
}
