//! What the panel reads of the session.

use sw_api::Caller;
use sw_api::sw_api_types::TrackRef;
use sw_api::sw_capture_api::ItemPlace;
use sw_net_api::{Net as _, PACKETS_PAGE_MAX, PacketDetailOwned, PacketLineOwned};
use sw_panels::Failed;
use ww_api::prelude::MaxLen;
use ww_si::Count;
use ww_si::units::Item;

/// Packets the panel shows at first, and how many more a click adds.
pub(crate) const STEP: Count<Item, u32> = Count::new(PACKETS_PAGE_MAX as u32);
/// Pages one read asks for at most: a filter few packets pass gives short ones.
const PAGES_MAX: usize = 64;

/// What the panel asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Asked {
    /// The frames track.
    pub(crate) track: TrackRef,
    /// The filter in force.
    pub(crate) filter: String,
    /// How many packets.
    pub(crate) wanted: Count<Item, u32>,
    /// The packet shown in full.
    pub(crate) selected: Option<ItemPlace>,
}

impl Asked {
    /// The first packets of `track` that pass `filter`.
    pub(crate) fn of(track: TrackRef, filter: String) -> Self {
        Self { track, filter, wanted: STEP, selected: None }
    }
}

/// What a read gave.
pub(crate) struct Shown {
    pub(crate) packets: Vec<PacketLineOwned>,
    /// Whether packets after these were not looked at.
    pub(crate) has_more: bool,
    /// The packet selected, or why it does not show.
    pub(crate) detail: Option<Result<PacketDetailOwned, String>>,
}

/// Reads what `asked` asks for.
pub(crate) async fn read(api: Caller, asked: Asked) -> Result<Shown, Failed> {
    let (cx, net) = (api.cx(), api.net());
    let wanted = usize::try_from(asked.wanted.get()).unwrap_or(usize::MAX);
    let mut packets = Vec::new();
    let mut after = None;
    for _ in 0..PAGES_MAX {
        let limit = u16::try_from(wanted.saturating_sub(packets.len()).min(PACKETS_PAGE_MAX)).unwrap_or(u16::MAX);
        let filter = MaxLen::new(asked.filter.clone()).map_err(|error| error.to_string())?;
        let page = net.packets(&cx, asked.track, filter, after, limit).await?;
        packets.extend(page.packets.into_inner());
        after = page.next;
        if after.is_none() || packets.len() >= wanted {
            break;
        }
    }
    let detail = match asked.selected {
        Some(packet) => Some(net.packet(&cx, packet).await.map_err(|error| error.to_string())),
        None => None,
    };
    Ok(Shown { packets, has_more: after.is_some(), detail })
}
