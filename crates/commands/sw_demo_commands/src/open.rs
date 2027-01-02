//! `session.demo`: a demo opened as an untitled project to explore (PLAT-60), the start page's or the robot arm of
//! [crate::arm] (PLAT-87).
//!
//! The session is new, as `session.new` makes one, named [`sw_demo::NAME`]. Of the start page's demo each scene
//! ([Take]) is written whole as a file's run on a tape of its own, the scenes one after another on the session's
//! clock, [GAP] apart, without the tapes' lock, which the app takes every frame. Then what the loop shows over a
//! scene runs as the caller's analyses: the sound's spectrogram, the frames' filter lanes and their heat map; the PWM
//! outputs open in the XY view. Only then does the caller move to it, as to a project on `session.open`: its first
//! frame has every scene, and the timeline opens on their span. The empty session the caller left closes. For the
//! person a pretend dongle comes with it ([crate::dongle]), where the devices' port has one; an agent gets the
//! scenes alone.
//!
//! With the setting `start.script_tour` the loop's tour comes along as scripts over stretches of the timeline (SCR-13). The
//! scenes then lie at the loop's times, so each is recorded while its script shows it, and the XY view opens in its stretch.
//! A script writes them then ([crate::fill]), which comes along too; without a language for scripts [write] does.

use crate::host::{DemoHost, DemoSession, Reply, SessionOf};
use crate::marks::demo_failed;
use crate::steps::{DEMO_TASK, analyse, dropped, open_view};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use sw_api_types::{ActorId, ActorKind, RunId, SeriesChannel, SessionId, SessionTime, TimeRange, TrackPair, WidgetSourceOwned};
use sw_demo::{Take, TourPart, TourStretch, Written};
use sw_items::project_script::{ScriptPurpose, StoredScriptOwned};
use sw_items::script_entry::{EntryPasses, EntryRuns, EntryWays, ScriptEntryOwned};
use sw_jobs::Host as _;
use sw_recording::RecordHost;
use sw_recording::RecordedSession as _;
use sw_script::shipped::{self, Shipped};
use sw_script::store::Name;
use sw_script_api::ScriptId;
use sw_session::Joins;
use sw_session_api::DemoKind;
use sw_session_host::calls::{connection, invalid, tape_error};
use sw_session_host::lock::locked;
use wire_weaver::CallContext;
use wire_weaver::call::Error;
use ww_api::prelude::MaxLen;
use ww_si::{Micros, Nanos};

/// The time between one scene's end and the next one's start on the session's clock.
const GAP: Nanos<i64> = Nanos::new(1_000_000_000);

/// The number in the project of the script that writes the data, past those of the tour.
const DATA_ID: u32 = 7;
const _: () = assert!(sw_demo::TOUR.len() < 7, "each script has a number of its own");

/// Opens the demo `which` in a new session, binds the caller to it, and closes the empty session the caller left.
///
/// # Errors
///
/// For a demo this version does not know, when no more sessions may be open, and when its data was not written.
pub async fn open<H: DemoHost>(process: &Arc<H>, cx: &CallContext, which: DemoKind) -> Reply<SessionId> {
    if matches!(which, DemoKind::Unknown(_)) {
        return Err(invalid(0, "a demo of a newer version: this one has Scenes and RobotArm"));
    }
    let left = process.leaving(cx);
    let me = RecordHost::actors(&**process).me(connection(cx)).map_err(|e| Error::denied(e.to_string()))?;
    let name = MaxLen::new(sw_demo::NAME.to_owned()).expect("the name is short");
    let session = process.make(cx, name)?;
    // Before a window shows the session: the window lays the demo out apart from the person's tiles.
    session.is_demo().store(true, Ordering::Release);
    process.made_by(cx, &session);
    let filled = match which {
        DemoKind::RobotArm => crate::arm::fill(process, cx, &session).await,
        DemoKind::Scenes | DemoKind::Unknown(_) => fill(process, cx, (&session, me.id)).await,
    };
    if let Err(error) = filled {
        // no one is on it, and it has not all it shows
        process.remove(session.id());
        return Err(error);
    }
    process.enter(cx, session.id())?;
    process.replace_empty(left, session.id());
    if me.kind == ActorKind::Person && which == DemoKind::Scenes {
        crate::dongle::plug_in(process, &session).await?;
    }
    Ok(session.id())
}

/// Writes the scenes into `session`, starts their analyses as jobs of `actor`, and opens the XY view of the PWM
/// outputs.
async fn fill<H: DemoHost>(process: &Arc<H>, cx: &CallContext, (session, actor): (&Arc<SessionOf<H>>, ActorId)) -> Reply<()> {
    let has_tour = has_tour(&**process, session);
    let language = process.scripting().language().filter(|_| has_tour);
    let (from, written) = match language {
        Some(language) => {
            let made = crate::fill::fill(process, cx, (session, ScriptId(DATA_ID)), language).await;
            made.inspect_err(|error| demo_failed("its data was not made", error))?
        }
        None => {
            let (writer, from) = (Arc::clone(session), session.clock().now());
            let work = move || write(&*writer, from, has_tour);
            let written = sw_session_host::host::blocking(&**session.tasks(), DEMO_TASK, work).await??;
            analyse((session, actor), &written)?;
            (from, written)
        }
    };
    if !has_tour {
        return open_xy(process, (cx, session), &written);
    }
    session.tapes().bring_tour(&tour_scripts(), &tour_entries(from), from).map_err(|error| {
        demo_failed("its tour was not put on the timeline", &error);
        Error::internal(error.to_string())
    })?;
    // a session shows one demo, filled once
    let _ = session.tour_from().set(from);
    sw_scripts::project_changed(&**process, session, actor).await;
    Ok(())
}

/// Whether the demo of `session` comes with its tour as scripts: the setting says so, and this build runs scripts.
fn has_tour<H: DemoHost>(process: &H, session: &SessionOf<H>) -> bool {
    cfg!(not(target_arch = "wasm32")) && locked(process.settings()).settings_of(session.id()).start.script_tour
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
fn write(session: &impl DemoSession, from: SessionTime, has_tour: bool) -> Reply<Vec<(RunId, Written)>> {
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

/// Opens the XY view of the PWM outputs of `written`.
fn open_xy<H: DemoHost>(process: &Arc<H>, on: (&CallContext, &SessionOf<H>), written: &[(RunId, Written)]) -> Reply<()> {
    let Some((run, (x, y))) = written.iter().find_map(|&(run, tracks)| Some((run, tracks.xy()?))) else {
        return Ok(());
    };
    let pair = TrackPair {
        x: SeriesChannel { run, track: x, channel: 0 },
        y: SeriesChannel { run, track: y, channel: 0 },
    };
    open_view(process, on, (sw_jobs::xy::XY_VIEW, WidgetSourceOwned::Pair(pair)))
}
