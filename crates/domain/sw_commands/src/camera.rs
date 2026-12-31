//! `camera`: the frames of the recorded cameras of a session, read through [sw_camera], and an agent's leave to see them
//! (CAM-1, CAM-3). The cameras of this PC as inputs are in [camera_inputs] (CAM-4).

use crate::camera_inputs::{self, Opening};
use crate::process::Process;
use crate::state::Session;
use crate::view::hand_on;
use std::sync::Arc;
use sw_api_types::{ActorKind, SessionTime, SourceRefOwned, TimeRange, TrackRef, WidgetSourceOwned};
use sw_camera::{Reply, cut};
use sw_camera_api::{CameraErrorOwned, CameraFrame, CameraInputOwned, CameraInputsOwned, CameraMoment, CameraSetUp, FrameStep};
use sw_layout_commands::layouts::LayoutsArea;
use sw_layouts_api::{Layouts as _, OpenedWidgetOwned, WidgetPlace};
use sw_session::Mover;
use sw_session_host::calls::{connection, invalid};
use sw_session_host::lock::locked;
use sw_tiling::CameraLeave;
use sw_view_api::ViewError;
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};

/// The kind of the Camera view among the widgets.
const PANEL: &str = "camera";

/// The `camera` area, as [Commands](crate::Commands) serves it.
pub struct CameraArea<'a> {
    process: &'a Arc<Process>,
}

impl<'a> CameraArea<'a> {
    pub(crate) fn new(process: &'a Arc<Process>) -> Self {
        Self { process }
    }

    /// Moves the playhead of `session` to the start of `frame` for the caller of `cx`, and shows it.
    fn go_to(&self, cx: &CallContext, session: &Session, frame: CameraFrame) -> Reply<CameraFrame> {
        let me = self.process.actors.me(connection(cx)).map_err(|e| Error::denied(e.to_string()))?;
        let by = Mover { actor: me.id, kind: me.kind };
        let at = TimeRange { start: frame.start, end: frame.start };
        sw_links::point_out(&**self.process, session, by, at).map_err(|error| match error {
            ViewError::NotFollowed => CallError::Api(CameraErrorOwned::NotFollowed),
            other => Error::unavailable(other.to_string()).into(),
        })?;
        if me.kind == ActorKind::Person {
            hand_on(session);
        }
        Ok(frame)
    }
}

/// Why a call gets nothing of a camera's frames.
const NOT_SEEN: &str = "the frames of this camera are not for you to see yet: ask the person with camera.see_frames";

/// Whether the caller of `cx` may not have the frames of one of `tracks` of `session`: one is a camera, and the person did not
/// let the caller see those of its project (CAM-3). Every command that hands the bytes of items out asks here.
///
/// # Errors
///
/// When nobody calls on the connection of `cx`, or its project closed.
pub(crate) fn hides(process: &Process, cx: &CallContext, (session, tracks): (&Session, &[TrackRef])) -> Result<bool, Error> {
    if sw_pictures::cameras(process, cx)?.sees(Some(session.id)) {
        return Ok(false);
    }
    let captures = session.tapes().captures().clone();
    Ok(tracks.iter().any(|track| sw_camera::may_be_camera(captures.store(), *track)))
}

/// Refuses a call of the caller of `cx` that gives the items of `tracks` of `session` away, where one [hides].
///
/// # Errors
///
/// It does.
pub(crate) fn let_read(process: &Process, cx: &CallContext, of: (&Session, &[TrackRef])) -> Result<(), Error> {
    if hides(process, cx, of)? {
        return Err(Error::denied(NOT_SEEN.to_owned()));
    }
    Ok(())
}

/// Where the playhead of `session` stands.
fn playhead(session: &Session) -> Reply<SessionTime> {
    let at = session.view().get().cursors.playhead;
    at.ok_or(CallError::Api(CameraErrorOwned::NoPlayhead))
}

impl sw_camera_api::Camera for CameraArea<'_> {
    async fn frame(&self, cx: &CallContext, track: TrackRef, at: Option<SessionTime>) -> Reply<CameraMoment> {
        let session = self.process.session(cx)?;
        let at = at.map_or_else(|| playhead(&session), Ok)?;
        sw_camera::moment(&*session, track, at)
    }

    async fn step(&self, cx: &CallContext, track: TrackRef, way: FrameStep) -> Reply<CameraFrame> {
        let session = self.process.session(cx)?;
        let here = sw_camera::moment(&*session, track, playhead(&session)?)?;
        let next = match way {
            FrameStep::Back => here.before,
            FrameStep::Forward => here.after,
            FrameStep::Unknown(_) => return Err(invalid(1, "a way to step this version does not know")),
        };
        let next = next.ok_or(CallError::Api(CameraErrorOwned::NoFrameFurther))?;
        let frame = sw_camera::moment(&*session, track, next)?.frame;
        // a frame is on from its own start; one that is not was removed between the two reads
        let frame = frame.ok_or(CallError::Api(CameraErrorOwned::NoFrameFurther))?;
        self.go_to(cx, &session, frame)
    }

    async fn jump(&self, cx: &CallContext, track: TrackRef) -> Reply<CameraFrame> {
        let session = self.process.session(cx)?;
        let here = sw_camera::moment(&*session, track, playhead(&session)?)?;
        self.go_to(cx, &session, here.frame.ok_or(CallError::Api(CameraErrorOwned::NoFrameHere))?)
    }

    async fn open(&self, cx: &CallContext, track: TrackRef, place: Option<WidgetPlace>) -> Reply<OpenedWidgetOwned> {
        let session = self.process.session(cx)?;
        // a track that is no camera is refused here, before a view opens on it
        let at = playhead(&session).unwrap_or_default();
        sw_camera::moment(&*session, track, at)?;
        let source = Some(WidgetSourceOwned::Track(track));
        let opened = LayoutsArea::new(self.process).open_widget(cx, cut(PANEL), source, place, None, None).await;
        opened.map_err(|error| match error {
            CallError::Api(why) => CallError::Api(CameraErrorOwned::NotOpened { why: cut(&why.to_string()) }),
            CallError::Common(common) => CallError::Common(common),
            other => Error::unavailable(other.to_string()).into(),
        })
    }

    async fn sees_frames(&self, cx: &CallContext) -> Reply<bool> {
        Ok(sw_pictures::cameras(&**self.process, cx)? != CameraLeave::None)
    }

    async fn see_frames(&self, cx: &CallContext) -> Reply<()> {
        // the gate asked the person, each time until they said yes (crate::reaching)
        let (project, _) = self.process.fixed(cx)?;
        locked(&self.process.works).allow_frames(connection(cx), project);
        Ok(())
    }

    async fn inputs(&self, _cx: &CallContext) -> Reply<CameraInputsOwned> {
        camera_inputs::inputs(self.process).await
    }

    async fn ask_offers(&self, cx: &CallContext, source: SourceRefOwned) -> Reply<CameraInputOwned> {
        camera_inputs::open(self.process, cx, (Opening::Offers, source)).await
    }

    async fn preview(&self, cx: &CallContext, source: SourceRefOwned) -> Reply<CameraInputOwned> {
        camera_inputs::open(self.process, cx, (Opening::Preview, source)).await
    }

    async fn end_preview(&self, _cx: &CallContext, source: SourceRefOwned) -> Reply<()> {
        camera_inputs::end_preview(self.process, source).await
    }

    async fn close(&self, cx: &CallContext, source: SourceRefOwned) -> Reply<()> {
        camera_inputs::close(self.process, cx, source).await
    }

    async fn set_up(&self, _cx: &CallContext, source: SourceRefOwned, set_up: CameraSetUp) -> Reply<()> {
        camera_inputs::set_up(self.process, source, set_up).await
    }
}
