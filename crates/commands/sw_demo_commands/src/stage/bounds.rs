//! What a script on the start page's stage may call, and how much: the gate at each of its calls.

use super::StageDesk;
use crate::host::DemoHost;
use core::future::poll_fn;
use core::task::Poll;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, Weak};
use sw_api_types::{SessionSpan, SessionTime};
use sw_jobs::Host as _;
use sw_recording::RecordHost;
use sw_script::unasked;
use sw_session_host::lock::locked;
use wire_weaver::CallContext;
use wire_weaver::by_path::{ByPath, PathAnswer, PathOp};
use wire_weaver::call::{BoxFuture, Error};
use ww_self::ApiBundleOwned;
use ww_si::Nanos;

/// Most commands a second; one more waits.
pub const COMMANDS_MAX: i64 = 100;
/// Most tracks on the stage, each analysis started counted as one.
pub const STAGE_TRACKS_MAX: usize = 64;
/// Most tiles on the stage, the timeline among them.
pub const STAGE_TILES_MAX: usize = 6;

/// How much of the last second's commands may come at once.
const BURST: i64 = 1_000_000_000;

/// The commands the script may call, for as long as its session is there.
pub struct Bounded<B, H> {
    pub(super) root: B,
    pub(super) bounds: Arc<Bounds<H>>,
}

/// What the script used up of its limits.
pub(super) struct Bounds<H> {
    process: Weak<H>,
    desk: Arc<StageDesk<H>>,
    /// When the next command would be due if they came evenly.
    next: Mutex<i64>,
    /// The analyses started.
    analyses: AtomicUsize,
}

impl<H: DemoHost> Bounds<H> {
    pub(super) fn new(process: &Arc<H>, desk: Arc<StageDesk<H>>) -> Self {
        Self {
            process: Arc::downgrade(process),
            desk,
            next: Mutex::new(RecordHost::clock(&**process).now().raw()),
            analyses: AtomicUsize::new(0),
        }
    }

    fn process(&self) -> Result<Arc<H>, Error> {
        self.process.upgrade().ok_or_else(|| Error::unavailable("the start page closed"))
    }

    /// Waits until another command may come.
    async fn turn(&self) -> Result<(), Error> {
        let clock = RecordHost::clock(&*self.process()?).clone();
        let now = clock.now().raw();
        let due = {
            let mut next = locked(&self.next);
            let due = (*next).max(now);
            *next = due.saturating_add(BURST / COMMANDS_MAX);
            due
        };
        let wait = due.saturating_sub(now).saturating_sub(BURST);
        if wait > 0 {
            clock.sleep_until(SessionTime::new(Nanos::new(now)) + SessionSpan::new(wait)).await;
        }
        Ok(())
    }

    /// Refuses the call `op` of `ids` when the stage has no room for what it makes.
    fn room(&self, api: &ApiBundleOwned, ids: &[u32], op: &PathOp) -> Result<(), Error> {
        let name = unasked::name_of(api, ids);
        if name == "layouts.open_widget" && self.desk.is_full() {
            return Err(Error::denied(format!("a start page shows at most {STAGE_TILES_MAX} tiles")));
        }
        let more = match name.as_str() {
            "capture.create_tracks" | "capture.create_block_tracks" => {
                let args = unasked::args_of(api, ids, op).map_err(Error::denied)?;
                args.pointer("/tracks/tracks").and_then(serde_json::Value::as_array).map_or(1, Vec::len)
            }
            "session.analyses.start" => 1,
            _ => return Ok(()),
        };
        let made: usize = RecordHost::sessions(&*self.process()?)
            .iter()
            .map(|session| {
                let tapes = session.tapes();
                let runs = tapes.list().iter().flat_map(sw_session::Tape::runs);
                runs.filter_map(sw_session::Run::made).map(|made| made.tracks().len()).sum::<usize>()
            })
            .sum();
        if made + self.analyses.load(Ordering::Acquire) + more > STAGE_TRACKS_MAX {
            return Err(Error::denied(format!("a start page has at most {STAGE_TRACKS_MAX} tracks")));
        }
        if name == "session.analyses.start" {
            self.analyses.fetch_add(1, Ordering::AcqRel);
        }
        Ok(())
    }
}

impl<B: ByPath, H: DemoHost> ByPath for Bounded<B, H> {
    fn api(&self) -> Option<Arc<ApiBundleOwned>> {
        self.root.api()
    }

    fn request<'a>(&'a self, cx: &'a CallContext, path: &'a [u32], op: PathOp) -> BoxFuture<'a, Result<PathAnswer, Error>> {
        Box::pin(async move {
            let api = self.root.api().ok_or_else(|| Error::denied("the command API has no model"))?;
            unasked::check(&api, path, &op).map_err(Error::denied)?;
            self.bounds.turn().await?;
            self.bounds.room(&api, path, &op)?;
            let mut work = self.root.request(cx, path, op);
            // a widget it opens or closes is a tile at once: the call waits for that
            poll_fn(|cx| {
                let polled: Poll<_> = work.as_mut().poll(cx);
                self.bounds.desk.follow();
                polled
            })
            .await
        })
    }
}
