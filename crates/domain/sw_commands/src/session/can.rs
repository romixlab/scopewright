//! `session.can`: frames sent on a CAN bus (CAN-7), and the DBC files of the project that name its signals (CAN-6).

use super::can_acts::{self, Acts};
use super::decoders::attach_kept;
use super::{Reply, dbc};
use crate::can_calls;
use crate::process::Process;
use std::sync::Arc;
use sw_api_types::{DataPathOwned, OutcomeOwned, SourceRefOwned};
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
        let acts = Acts::of(self.process, cx, can_calls::SENDING);
        let sent = can_frames::send(&**self.process, cx, &bus, frame).await;
        if let Some(acts) = acts {
            acts.answered(&bus, &sent);
        }
        sent
    }

    async fn send_every(&self, cx: &CallContext, bus: SourceRefOwned, frame: FrameOwned, every: Millis<u32>) -> Reply<CanTimerId> {
        let acts = Acts::of(self.process, cx, can_calls::SENDING_EVERY);
        let of = self.process.fixed(cx)?;
        let asked = can_timers::Asked {
            bus: bus.clone(),
            frame,
            every,
            over: can_acts::on_over(acts.clone()),
        };
        let begun = can_timers::start(self.process, cx, &of, asked).await;
        if let Some(acts) = acts {
            acts.answered(&bus, &begun);
        }
        begun
    }

    async fn stop_sending(&self, cx: &CallContext, timer: CanTimerId) -> Reply<()> {
        let acts = Acts::of(self.process, cx, can_calls::STOPPING);
        let stopped = can_timers::stop(&**self.process, self.process.fixed(cx)?.0, timer)?;
        if let Some(acts) = acts {
            acts.ended(&stopped, OutcomeOwned::Ok);
        }
        Ok(())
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
        let lanes = lanes.into_inner().into_iter().map(MaxLen::into_inner).collect();
        let made = dbc::made(&self.process.session(cx)?, &file, lanes).await?;
        attach_kept(self.process, cx, (Decoded::Made(made), None), (vec![frames], Vec::new())).await
    }
}
