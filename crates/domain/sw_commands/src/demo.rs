//! `session.demo`: a demo opened as an untitled project to explore (PLAT-60), the start page's or the robot arm of
//! [crate::demo_arm] (PLAT-87).
//!
//! The session is new, as `session.new` makes one, named [`sw_demo::NAME`]. Of the start page's demo each scene
//! ([Take]) is written whole as a file's run on a tape of its own, the scenes one after another on the session's
//! clock, [GAP] apart, without the tapes' lock, which the app takes every frame. Then what the loop shows over a
//! scene runs as the caller's analyses: the sound's spectrogram, the frames' filter lanes and their heat map; the PWM
//! outputs open in the XY view. Only then does the caller move to it, as to a project on `session.open`: its first
//! frame has every scene, and the timeline opens on their span. The empty session the caller left closes. For the
//! person a pretend dongle comes with it ([crate::demo_dongle]), where the devices' port has one; an agent gets the
//! scenes alone.
//!
//! With the setting `start.script_tour` the loop's tour comes along as scripts over stretches of the timeline (SCR-13). The
//! scenes then lie at the loop's times, so each is recorded while its script shows it, and the XY view opens in its stretch.
//! A script writes them then ([crate::demo_fill]), which comes along too; without a language for scripts [write] does.

use crate::attaching;
use crate::making;
use crate::process::Process;
use crate::state::Session;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use sw_api_types::{ActorId, ActorKind, RunId, SeriesChannel, SessionId, SessionTime, TimeRange, TrackPair, TrackRef, WidgetSourceOwned};
use sw_demo::{Take, TourPart, TourStretch, Written};
use sw_items::project_script::{ScriptPurpose, StoredScriptOwned};
use sw_items::script_entry::{EntryPasses, EntryRuns, EntryWays, ScriptEntryOwned};
use sw_layout_commands::layouts::LayoutsArea;
use sw_layouts_api::LayoutError;
use sw_script::shipped::{self, Shipped};
use sw_script::store::Name;
use sw_script_api::ScriptId;
use sw_session::{FileRun, Joins};
use sw_session_api::{DemoKind, SessionError};
use sw_session_host::calls::{connection, invalid, tape_error};
use sw_session_host::lock::locked;
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;
use ww_si::{Micros, Nanos};

/// The name of the write of the scenes, run through [Tasks::blocking](sw_session_host::Tasks::blocking).
pub const DEMO_TASK: &str = "sw-demo";

/// The time between one scene's end and the next one's start on the session's clock.
const GAP: Nanos<i64> = Nanos::new(1_000_000_000);

/// The number in the project of the script that writes the data, past those of the tour.
const DATA_ID: u32 = 7;
const _: () = assert!(sw_demo::TOUR.len() < 7, "each script has a number of its own");

/// What a session command answers.
pub(crate) type Reply<T> = Result<T, CallError<SessionError>>;

/// Opens the demo `which` in a new session, binds the caller to it, and closes the empty session the caller left.
pub(crate) async fn open(process: &Arc<Process>, cx: &CallContext, which: DemoKind) -> Reply<SessionId> {
    if matches!(which, DemoKind::Unknown(_)) {
        return Err(invalid(0, "a demo of a newer version: this one has Scenes and RobotArm"));
    }
    let left = attaching::leaving(process, cx);
    let me = process.actors.me(connection(cx)).map_err(|e| Error::denied(e.to_string()))?;
    let name = MaxLen::new(sw_demo::NAME.to_owned()).expect("the name is short");
    let session = making::make((process, cx), name, |record| making::untitled(process, record))?;
    // Before a window shows the session: the window lays the demo out apart from the person's tiles.
    session.is_demo.store(true, Ordering::Release);
    session.set_maker(process.actors.arrival(connection(cx)));
    let filled = match which {
        DemoKind::RobotArm => crate::demo_arm::fill(process, cx, &session).await,
        DemoKind::Scenes | DemoKind::Unknown(_) => fill(process, cx, (&session, me.id)).await,
    };
    if let Err(error) = filled {
        // no one is on it, and it has not all it shows
        drop(process.remove(session.id));
        return Err(error);
    }
    attaching::enter(process, cx, session.id)?;
    making::replace_empty(process, left, session.id);
    if me.kind == ActorKind::Person && which == DemoKind::Scenes {
        crate::demo_dongle::plug_in(process, &session).await?;
    }
    Ok(session.id)
}

/// Writes the scenes into `session`, starts their analyses as jobs of `actor`, and opens the XY view of the PWM
/// outputs.
async fn fill(process: &Arc<Process>, cx: &CallContext, (session, actor): (&Arc<Session>, ActorId)) -> Reply<()> {
    let has_tour = has_tour(process, session);
    let language = process.scripts.language().filter(|_| has_tour);
    let (from, written) = match language {
        Some(language) => {
            let made = crate::demo_fill::fill(process, cx, (session, ScriptId(DATA_ID)), language).await;
            made.inspect_err(|error| crate::marks::demo_failed("its data was not made", error))?
        }
        None => {
            let (writer, from) = (Arc::clone(session), session.clock.now());
            let work = move || write(&writer, from, has_tour);
            let written = sw_session_host::host::blocking(&*session.tasks, DEMO_TASK, work).await??;
            analyse((session, actor), &written)?;
            (from, written)
        }
    };
    if !has_tour {
        return open_xy(process, (cx, session), &written);
    }
    session.tapes().bring_tour(&tour_scripts(), &tour_entries(from), from).map_err(|error| {
        crate::marks::demo_failed("its tour was not put on the timeline", &error);
        Error::internal(error.to_string())
    })?;
    // a session shows one demo, filled once
    let _ = session.tour_from.set(from);
    sw_scripts::project_changed(&**process, session, actor).await;
    Ok(())
}

/// Whether the demo of `session` comes with its tour as scripts: the setting says so, and this build runs scripts.
fn has_tour(process: &Process, session: &Session) -> bool {
    cfg!(not(target_arch = "wasm32")) && locked(&process.settings).settings_of(session.id).start.script_tour
}

/// The script that plays `part` of the tour.
fn script_of(part: TourPart) -> Shipped {
    match part {
        TourPart::Word => shipped::TOUR_WORD,
        TourPart::Mark => shipped::TOUR_MARK,
        TourPart::Sound => shipped::TOUR_SOUND,
        TourPart::Pwm => shipped::TOUR_PWM,
        TourPart::Xy => shipped::TOUR_XY,
        TourPart::Can => shipped::TOUR_CAN,
    }
}

/// The parts of the tour with the number of the script of each.
fn numbered() -> impl Iterator<Item = (u32, TourStretch)> {
    (1..).zip(sw_demo::TOUR)
}

/// The scripts of the tour and the one that wrote the data, each with its name.
pub(crate) fn tour_scripts() -> Vec<(Name, StoredScriptOwned)> {
    let script = |(id, Shipped { name, text }): (u32, Shipped)| {
        let script = StoredScriptOwned {
            id,
            used_as: ScriptPurpose::Program,
            revision: 1,
            text: MaxLen::new(text.to_owned()).expect("a shipped script fits a project"),
        };
        (MaxLen::new(name.to_owned()).expect("its name is short"), script)
    };
    let tour = numbered().map(|(id, stretch)| (id, script_of(stretch.part)));
    tour.chain([(DATA_ID, shipped::DEMO_DATA)]).map(script).collect()
}

/// The stretches of the tour of a demo whose first scene begins at `from`. Play starts the script of each forwards only.
pub(crate) fn tour_entries(from: SessionTime) -> Vec<(TimeRange, ScriptEntryOwned)> {
    let entry = |(script, stretch): (u32, TourStretch)| {
        let range = TimeRange { start: later(from, stretch.from), end: later(from, stretch.to) };
        let entry = ScriptEntryOwned {
            script,
            runs: EntryRuns::InPlay,
            ways: EntryWays::Forwards,
            passes: EntryPasses::Each,
            is_on: true,
            settings: MaxLen::new(String::new()).expect("nothing fits"),
        };
        (range, entry)
    };
    numbered().map(entry).collect()
}

/// The time `by` after `at`.
fn later(at: SessionTime, by: Micros<u32>) -> SessionTime {
    SessionTime::new(Nanos::new(at.raw() + i64::from(by.get()) * 1_000))
}

/// Writes each scene whole on a file's run of `session`, a tape each, one after another from `from`, or at the loop's times
/// for a tour: each scene's run with the tracks it wrote.
fn write(session: &Session, from: SessionTime, has_tour: bool) -> Reply<Vec<(RunId, Written)>> {
    let mut at = from;
    let mut written = Vec::with_capacity(Take::ALL.len());
    for take in Take::ALL {
        if has_tour {
            at = later(from, sw_demo::scene_start(take));
        }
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
pub(crate) fn dropped(run: FileRun, error: &sw_demo::DemoError) -> CallError<SessionError> {
    crate::marks::demo_failed("a scene was not written", error);
    if let Err(left) = run.abort() {
        crate::marks::demo_failed("a scene was not dropped", &left);
    }
    Error::internal(error.to_string()).into()
}

/// Starts, as jobs of the caller, what the loop shows over the scenes `written`: the sound's spectrogram, and the
/// frames' filter lanes and heat map.
pub(crate) fn analyse(me: (&Arc<Session>, ActorId), written: &[(RunId, Written)]) -> Reply<()> {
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
    let settings = sw_analyses_api::SpectrogramSettings::DEFAULT;
    sw_jobs::spectrogram::start(me, (input, None, None), settings).map(drop)
}

/// Starts no spectrogram: the browser computes none.
#[cfg(target_arch = "wasm32")]
fn spectrogram(_: (&Arc<Session>, ActorId), _: TrackRef) -> Reply<()> {
    Ok(())
}

/// Opens the XY view of the PWM outputs of `written`.
fn open_xy(process: &Arc<Process>, on: (&CallContext, &Session), written: &[(RunId, Written)]) -> Reply<()> {
    let Some((run, (x, y))) = written.iter().find_map(|&(run, tracks)| Some((run, tracks.xy()?))) else {
        return Ok(());
    };
    let pair = TrackPair {
        x: SeriesChannel { run, track: x, channel: 0 },
        y: SeriesChannel { run, track: y, channel: 0 },
    };
    open_view(process, on, (sw_jobs::xy::XY_VIEW, WidgetSourceOwned::Pair(pair)))
}

/// Opens the view `kind` of `source`, where the process draws one: a process without the view, such as a command line, opens
/// none.
pub(crate) fn open_view(process: &Arc<Process>, on: (&CallContext, &Session), (kind, source): (&str, WidgetSourceOwned)) -> Reply<()> {
    let wire = MaxLen::new(kind.to_owned()).expect("a widget's kind fits");
    match LayoutsArea::new(process).open_on(on, (wire, Some(source)), (None, None, None)) {
        Ok(_) | Err(CallError::Api(LayoutError::UnknownWidgetKind)) => Ok(()),
        Err(error) => Err(Error::internal(format!("the view {kind} did not open: {error}")).into()),
    }
}
