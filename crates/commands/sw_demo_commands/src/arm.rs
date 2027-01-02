//! The robot demo of `session.demo` (PLAT-87): the arm of [sw_demo::arm], its joints recorded on one tape until the encoder of
//! the elbow loses a step.
//!
//! The robot's file and the pose set are the app's own entries, as the scripts of the other demo are: nothing to save, and an
//! undo leaves them. So is what the numbers of the sensor on its hand mean. The playhead opens on the lost step, with the Robot view of the pose set where the process draws one.

use crate::host::{DemoHost, DemoSession, Reply, SessionOf};
use crate::steps::{DEMO_TASK, dropped, open_view};
use std::sync::Arc;
use sw_api_types::{DataPathOwned, DataPlaceOwned, DataRefOwned, SessionTime, WidgetSourceOwned};
use sw_capture::Actor;
use sw_capture::eventfull_store::Store;
use sw_data::files::FileWriter;
use sw_data_api::DataError;
use sw_demo::arm;
use sw_layout_commands::LayoutSession as _;
use sw_poses::{ROBOT_VIEW, kept};
use sw_recording::RecordedSession as _;
use sw_session::Joins;
use sw_session_api::SessionError;
use sw_session_host::calls::tape_error;
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;
use ww_si::Nanos;

/// Fills `session` with the arm, puts its playhead on the lost step, and opens the Robot view.
pub(crate) async fn fill<H: DemoHost>(process: &Arc<H>, cx: &CallContext, session: &Arc<SessionOf<H>>) -> Reply<()> {
    let (writer, from) = (Arc::clone(session), session.clock().now());
    let work = move || {
        bring_robot(&*writer)?;
        record(&*writer, from)
    };
    sw_session_host::host::blocking(&**session.tasks(), DEMO_TASK, work).await??;
    let lost_at = from.raw() + i64::from(arm::LOST_AT.get()) * 1_000;
    session.change_view(|view| view.opens_at(SessionTime::new(Nanos::new(lost_at))));
    let set = kept::path_of(arm::POSE_SET).map_err(|error| failed("its pose set has no path", &error))?;
    let source = DataRefOwned {
        place: DataPlaceOwned::Project,
        path: DataPathOwned(MaxLen::new(set).expect("a short path")),
    };
    open_view(process, (cx, session), (ROBOT_VIEW, WidgetSourceOwned::Data(source)))
}

/// The project of `session`, and the app as who writes it.
fn project_of(session: &impl DemoSession) -> (Arc<Store>, Actor) {
    let tapes = session.tapes();
    (Arc::clone(tapes.captures().store()), tapes.captures().actor())
}

/// Puts the robot's file and its pose set into the project of `session`, as the app.
fn bring_robot(session: &impl DemoSession) -> Reply<()> {
    let (store, app) = project_of(session);
    let robot = || -> Result<(), DataError> {
        let mut file = FileWriter::begin(&store, arm::ROBOT_PATH, false)?;
        file.write(arm::ROBOT.as_bytes())?;
        file.finish(app, None).map(drop)
    };
    robot().map_err(|error| failed("its robot was not written", &error))?;
    let set = kept::write(&store, app, (arm::POSE_SET, arm::POSES));
    set.map(drop).map_err(|error| failed("its pose set was not written", &error))
}

/// Writes the joints on a file's run of `session`, which starts at `from`.
fn record(session: &impl DemoSession, from: SessionTime) -> Reply<()> {
    let joins = Joins::Own(Some(MaxLen::new(arm::POSE_SET.to_owned()).expect("the name fits a tape's")));
    let mut run = session.tapes().begin_file(&joins, None, from).map_err(tape_error)?;
    run.name(MaxLen::new(arm::POSE_SET.to_owned()).expect("the name fits a file's"));
    let sensor = match arm::write(run.capture()) {
        Ok(sensor) => sensor,
        Err(error) => return Err(dropped(run, &error)),
    };
    session.change_tapes(|tapes| tapes.add_file(run, joins, arm::span())).map_err(tape_error)?;
    let (store, app) = project_of(session);
    let kept = sw_turns::keep(&store, app, sensor, sw_turns::wxyz());
    kept.map_err(|error| failed("what its sensor says was not written", &error))
}

/// `what` went wrong because of `error`: told in the log, and to the caller.
fn failed(what: &str, error: &dyn core::fmt::Display) -> CallError<SessionError> {
    crate::marks::demo_failed(what, error);
    Error::internal(format!("the robot demo: {what}: {error}")).into()
}
