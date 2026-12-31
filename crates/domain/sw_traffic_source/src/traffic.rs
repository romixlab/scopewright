//! The source: a capture in, packets and interfaces out.

use crate::TrafficSettings;
use core::time::Duration;
use eventfull_pipeline::{Going, Group, Info, Opened, Outputs, Planning, Port, Result, Source, Turn, failed};
use eventfull_time::Tick;
use sw_net_items::definitions::SOURCE_BUNDLE;
use sw_net_items::{FRAME_PATH, FRAMES_LABEL, INTERFACE_PATH, INTERFACES_LABEL};
use sw_os_traffic::OPENER;
use sw_pcap::{Live, LivePacket, items_of};
use ww_si::{Bytes, Nanos};
use ww_tape::{ClockKey, ClockOrigin, ClockRate, ClockResolution, Magnitude};

/// The output of the packets.
pub const PACKETS: Port = Port(0);
/// The output of the interfaces.
pub const INTERFACES: Port = Port(1);
/// The counter of the clock: the time of day of the PC.
const TIME_OF_DAY: ClockKey = ClockKey::new(1);
/// Most bytes put out in one turn; the rest follows in the next.
const TURN_BYTES_MAX: Bytes<u64> = Bytes::new(4 << 20);
/// How long nothing came until what waits for the packets is told that none is on its way.
const QUIET: Duration = Duration::from_secs(1);
/// How long a packet is on its way from the kernel at most.
const WAY_MAX: Nanos<i64> = Nanos::new(1_000_000_000);

/// Packets of network cards and USB buses, as they come.
#[derive(Debug)]
pub struct Traffic {
    live: Live,
    /// The packets have the times of the card, which say nothing about how far the kernel is.
    has_card_times: bool,
    /// Bytes came since the last turn.
    is_news: bool,
    /// Since when nothing came, and the time of day then, until it was told.
    quiet: Option<(Duration, Nanos<i64>)>,
    /// The time of day at the last turn.
    utc: Nanos<i64>,
}

impl Source for Traffic {
    type Settings = TrafficSettings;

    fn info() -> Info {
        Info::new(
            "traffic",
            "Live traffic",
            "Takes the packets of network cards and USB buses of this PC while they come.",
        )
        .source()
        .opens(OPENER, TrafficSettings::ID, "sources")
        .gives_type("packets", FRAMES_LABEL, items_of(FRAME_PATH), SOURCE_BUNDLE.to_vec(), None)
        .gives_type("interfaces", INTERFACES_LABEL, items_of(INTERFACE_PATH), SOURCE_BUNDLE.to_vec(), None)
    }

    fn plan(settings: &TrafficSettings, plan: &mut Planning) -> Result<()> {
        let options = settings.options().map_err(|(_, why)| failed(why))?;
        let second = Magnitude::pow10(9);
        let nanosecond = ClockResolution::new(Magnitude::pow10(-9));
        plan.clock(TIME_OF_DAY, "utc", ClockOrigin::UnixEpoch, ClockRate::new(second), nanosecond);
        plan.options(0, options.to_bytes());
        if settings.is_without_source() {
            plan.note("Choose a network card or a USB bus.");
        }
        Ok(())
    }

    fn start(settings: TrafficSettings) -> Result<Self> {
        if settings.is_without_source() {
            return Err(failed("Choose a network card or a USB bus."));
        }
        Ok(Self {
            live: Live::default(),
            has_card_times: settings.card_times,
            is_news: false,
            quiet: None,
            utc: Nanos::new(0),
        })
    }

    fn opened(&mut self, _: u16, news: Opened<'_>, out: &mut Outputs) -> Result<()> {
        match news {
            Opened::Open | Opened::End(None) => Ok(()),
            Opened::Bytes(bytes) => {
                self.is_news = true;
                self.live.feed(bytes).map_err(failed)
            }
            // the capture is one stream of blocks, so nothing after a hole in it can be read
            Opened::Lost(_) => {
                out.lost(PACKETS, None)?;
                Err(failed("A piece of the capture is missing."))
            }
            Opened::End(Some(why)) => Err(failed(why)),
        }
    }

    fn poll(&mut self, turn: &mut Turn<'_>, out: &mut Outputs) -> Result<Going> {
        let now = turn.now();
        if let Some(utc) = turn.utc() {
            self.utc = Nanos::new(i64::try_from(utc.as_nanos()).map_err(failed)?);
        }
        self.put_interfaces(out)?;
        let mut taken = Bytes::<u64>::new(0);
        while let Some(packet) = self.live.take(now) {
            let more = u64::try_from(packet.item.len()).unwrap_or(u64::MAX);
            taken = Bytes::new(taken.get().saturating_add(more));
            put(out, &packet)?;
            if taken > TURN_BYTES_MAX {
                turn.wake_at(now);
                return Ok(Going::On);
            }
        }
        if let Some(due) = self.live.due_at() {
            turn.wake_at(due);
        }
        self.tell_quiet(turn, out)?;
        Ok(Going::On)
    }

    fn finish(mut self, out: &mut Outputs) -> Result<()> {
        self.put_interfaces(out)?;
        while let Some(packet) = self.live.take_next() {
            put(out, &packet)?;
        }
        let lost = self.live.lost_since();
        if lost.get() > 0 {
            out.lost(PACKETS, Some(lost.get()))?;
        }
        self.live.end().map_err(failed)
    }
}

impl Traffic {
    fn put_interfaces(&mut self, out: &mut Outputs) -> Result<()> {
        let at = Tick(self.utc.get());
        self.live.interfaces().iter().try_for_each(|item| out.put_bytes(INTERFACES, at, item))
    }

    /// Says how far the packets are complete, once nothing came for [QUIET].
    fn tell_quiet(&mut self, turn: &mut Turn<'_>, out: &mut Outputs) -> Result<()> {
        if self.has_card_times {
            return Ok(());
        }
        if core::mem::take(&mut self.is_news) {
            self.quiet = Some((turn.now(), self.utc));
        }
        let Some((since, utc)) = self.quiet else { return Ok(()) };
        let told_at = since.saturating_add(QUIET);
        if turn.now() < told_at {
            turn.wake_at(told_at);
            return Ok(());
        }
        self.quiet = None;
        out.reached(PACKETS, Tick(utc.get().saturating_sub(WAY_MAX.get())))
    }
}

/// Puts out a packet, after a gap where some before it were lost.
fn put(out: &mut Outputs, packet: &LivePacket) -> Result<()> {
    if packet.lost.get() > 0 {
        out.lost(PACKETS, Some(packet.lost.get()))?;
    }
    out.put_bytes(PACKETS, Tick(packet.at.get()), &packet.item)
}
