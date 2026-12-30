//! `session.can`: frames sent on a CAN bus (CAN-7), and the DBC files of the project that name its signals (CAN-6).

use super::sources::attach_in;
use super::{Reply, dbc};
use crate::process::Process;
use std::sync::Arc;
use sw_api_types::{DataPathOwned, SourceRefOwned};
use sw_attach::Decoded;
use sw_recording::{can_frames, can_timers};
use sw_session_api::{Attached, CAN_TIMERS_LISTED_MAX, CanTimerId, CanTimerOwned, DBC_LANE_NAME_MAX, DBC_LANES_MAX, DbcPageOwned};
use sw_session_host::calls::too_many;
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;
use ww_can_bus::FrameOwned;
use ww_si::units::Item;
use ww_si::{Index, Millis};

/// The `can` level of `session`, as [Commands](crate::Commands) serves it.
pub struct CanLevel<'a> {
    process: &'a Arc<Process>,
}

impl<'a> CanLevel<'a> {
    pub(super) fn new(process: &'a Arc<Process>) -> Self {
        Self { process }
    }
}

impl sw_session_api::can::Can for CanLevel<'_> {
    async fn send(&self, cx: &CallContext, bus: SourceRefOwned, frame: FrameOwned) -> Reply<()> {
        can_frames::send(&**self.process, cx, &bus, frame).await
    }

    async fn send_every(&self, cx: &CallContext, bus: SourceRefOwned, frame: FrameOwned, every: Millis<u32>) -> Reply<CanTimerId> {
        let of = self.process.fixed(cx)?;
        can_timers::start(self.process, cx, &of, can_timers::Asked { bus, frame, every })
    }

    async fn stop_sending(&self, cx: &CallContext, timer: CanTimerId) -> Reply<()> {
        can_timers::stop(&**self.process, self.process.fixed(cx)?.0, timer)
    }

    async fn sending(&self, cx: &CallContext) -> Reply<MaxLen<Vec<CanTimerOwned>, CAN_TIMERS_LISTED_MAX>> {
        let timers = can_timers::list(&**self.process, self.process.fixed(cx)?.0);
        MaxLen::new(timers).map_err(|_more| too_many(CAN_TIMERS_LISTED_MAX))
    }

    async fn dbc(&self, cx: &CallContext, file: DataPathOwned, from: Option<Index<Item, u32>>) -> Reply<DbcPageOwned> {
        let bytes = dbc::file(&self.process.session(cx)?, &file).await?;
        dbc::page(&sw_dbc::parse(&bytes), from.unwrap_or(Index::new(0)))
    }

    async fn attach_dbc(
        &self,
        cx: &CallContext,
        frames: SourceRefOwned,
        file: DataPathOwned,
        lanes: MaxLen<Vec<MaxLen<String, DBC_LANE_NAME_MAX>>, DBC_LANES_MAX>,
    ) -> Reply<Attached> {
        let bytes = dbc::file(&self.process.session(cx)?, &file).await?;
        let lanes: Vec<&str> = lanes.iter().map(|lane| lane.as_str()).collect();
        let kind = dbc::decoder(&file, &bytes, &lanes)?;
        attach_in(self.process, cx, (Decoded::Made(Arc::new(kind)), None), vec![frames]).await
    }
}
