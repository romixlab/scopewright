//! `net`: the packets of the network captures of a session, read through [sw_net] (NET-1).

use crate::process::Process;
use std::sync::Arc;
use sw_api_types::TrackRef;
use sw_capture_api::ItemPlace;
use sw_net::Reply;
use sw_net_api::{PACKET_FIELDS_MAX, PACKET_FILTER_MAX, PacketDetailOwned, PacketFieldOwned, PacketPageOwned};
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;

/// The `net` area, as [Commands](crate::Commands) serves it.
pub struct NetArea<'a> {
    process: &'a Arc<Process>,
}

impl<'a> NetArea<'a> {
    pub(crate) fn new(process: &'a Arc<Process>) -> Self {
        Self { process }
    }
}

impl sw_net_api::Net for NetArea<'_> {
    async fn packets(
        &self,
        cx: &CallContext,
        track: TrackRef,
        filter: MaxLen<String, PACKET_FILTER_MAX>,
        after: Option<ItemPlace>,
        limit: u16,
    ) -> Reply<PacketPageOwned> {
        sw_net::packets(&*self.process.session(cx)?, track, &filter, (after, limit))
    }

    async fn packet(&self, cx: &CallContext, packet: ItemPlace) -> Reply<PacketDetailOwned> {
        sw_net::packet(&*self.process.session(cx)?, packet)
    }

    async fn check_filter(&self, _cx: &CallContext, filter: MaxLen<String, PACKET_FILTER_MAX>) -> Reply<()> {
        sw_net::check(&filter)
    }

    async fn fields(&self, _cx: &CallContext) -> Reply<MaxLen<Vec<PacketFieldOwned>, PACKET_FIELDS_MAX>> {
        Ok(sw_net::fields())
    }
}
