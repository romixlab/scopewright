//! What the demos of `session.demo` have in common: the work that writes a scene, its analyses and its view (PLAT-60).

use crate::process::Process;
use crate::state::Session;
use std::sync::Arc;
use sw_api_types::{ActorId, RunId, TrackRef, WidgetSourceOwned};
use sw_demo::Written;
use sw_layout_commands::layouts::LayoutsArea;
use sw_layouts_api::LayoutError;
use sw_session::FileRun;
use sw_session_api::SessionError;
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;

/// The name of the write of the scenes, run through [Tasks::blocking](sw_session_host::Tasks::blocking).
pub const DEMO_TASK: &str = "sw-demo";

/// What a session command answers.
pub(crate) type Reply<T> = Result<T, CallError<SessionError>>;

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

/// Opens the view `kind` of `source`, where the process draws one: a process without the view, such as a command line, opens
/// none.
pub(crate) fn open_view(process: &Arc<Process>, on: (&CallContext, &Session), (kind, source): (&str, WidgetSourceOwned)) -> Reply<()> {
    let wire = MaxLen::new(kind.to_owned()).expect("a widget's kind fits");
    match LayoutsArea::new(process).open_on(on, (wire, Some(source)), (None, None, None)) {
        Ok(_) | Err(CallError::Api(LayoutError::UnknownWidgetKind)) => Ok(()),
        Err(error) => Err(Error::internal(format!("the view {kind} did not open: {error}")).into()),
    }
}
