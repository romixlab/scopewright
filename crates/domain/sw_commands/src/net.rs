//! `net`: the packets of the network captures of a session, read through [sw_net] (NET-1).

use crate::process::Process;
use std::sync::Arc;
use sw_api_types::{TrackRef, WidgetSourceOwned};
use sw_capture_api::ItemPlace;
use sw_layout_commands::layouts::LayoutsArea;
use sw_layouts_api::{Layouts as _, OpenedWidgetOwned, WidgetPlace};
use sw_net::{Asked, Reply, cut};
use sw_net_api::{
    NetErrorOwned, PACKET_FIELDS_MAX, PACKET_FILTER_MAX, PacketDetailOwned, PacketFieldOwned, PacketPageOwned, PacketsOfOwned,
};
use wire_weaver::CallContext;
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;

/// The kind of the Packets panel among the widgets.
const PANEL: &str = "packets";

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

    async fn open(
        &self,
        cx: &CallContext,
        track: TrackRef,
        filter: MaxLen<String, PACKET_FILTER_MAX>,
        asks: bool,
        place: Option<WidgetPlace>,
    ) -> Reply<OpenedWidgetOwned> {
        sw_net::openable(&*self.process.session(cx)?, track, &filter)?;
        let asked = Asked { filter: filter.into_inner(), asks };
        let panels = &self.process.packet_panels;
        panels.leave(track, asked.clone());
        let source = Some(WidgetSourceOwned::Track(track));
        let opened = LayoutsArea::new(self.process).open_widget(cx, cut(PANEL), source, place, None, None).await;
        opened.map_err(|error| {
            panels.take_back(track, &asked);
            match error {
                CallError::Api(why) => CallError::Api(NetErrorOwned::NotOpened { why: cut(&why.to_string()) }),
                CallError::Common(common) => CallError::Common(common),
                other => wire_weaver::call::Error::unavailable(other.to_string()).into(),
            }
        })
    }

    async fn connection(&self, cx: &CallContext, item: ItemPlace) -> Reply<PacketsOfOwned> {
        sw_net::connection(&*self.process.session(cx)?, item)
    }
}
