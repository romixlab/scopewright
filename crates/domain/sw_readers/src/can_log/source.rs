//! What a CAN log tells, piece by piece, whichever of the formats it has.

use core::ops::Range;
use eventfull_reader_module::tables::sentence;
use sw_can::log::{LineCutter, LogFormat, LogLines, Logged, LostLines, captured, format_of, reader};
use sw_pcap::{LinkType, PcapError, Step};
use ww_si::units::Item;
use ww_si::{Bytes, Count, Nanos};

/// Bytes of the file that tell its format.
pub(super) const HEAD: Bytes<u64> = Bytes::new(64 << 10);
/// Bytes of the file that are asked for at once.
const PART: Bytes<u64> = Bytes::new(256 << 10);

/// The format of a CAN log.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Format {
    /// A text, read by lines.
    Text(LogFormat),
    /// A pcapng or pcap file of CAN frames alone.
    Capture,
}

impl Format {
    /// The format of the file that begins with `head`; `None` where it is no CAN log.
    pub(super) fn of(head: &[u8]) -> Option<Self> {
        format_of(head).map(Self::Text).or_else(|| is_capture(head).then_some(Self::Capture))
    }

    /// Why a file is taken for one of this format.
    pub(super) const fn reason(self) -> &'static str {
        match self {
            Self::Text(LogFormat::Candump) => "The file begins with a line of candump.",
            Self::Text(LogFormat::Asc) => "The file begins as ASC logs do.",
            Self::Capture => "The file is a capture of CAN frames.",
        }
    }

    /// Whether its times count from the date in its head, else from 1970.
    pub(super) fn counts_from_date(self) -> bool {
        self == Self::Text(LogFormat::Asc)
    }
}

/// Whether `head` begins a capture whose interfaces, up to its first packet, all give CAN frames.
fn is_capture(head: &[u8]) -> bool {
    let mut packets = sw_pcap::Reader::default();
    packets.feed(head);
    if packets.step().is_err() {
        return false;
    }
    let interfaces = packets.interfaces();
    !interfaces.is_empty() && interfaces.iter().all(|interface| interface.link == LinkType::CAN_SOCKETCAN)
}

/// Reads a log once, from its first byte to its last.
///
/// Whoever has the file brings the bytes that [Self::lacks] names, until it lacks none.
pub(super) struct Source {
    log: Log,
    size: Bytes<u64>,
    /// Bytes of the file it was given.
    given: Bytes<u64>,
}

/// The reader of a format, and what of the log it could not read.
enum Log {
    Text {
        lines: Box<dyn LogLines>,
        cutter: LineCutter,
        lost: LostLines,
    },
    Capture(Box<Capture>),
}

/// Reads the packets of a capture.
struct Capture {
    packets: sw_pcap::Reader,
    /// The time of the packet read last, for one that has none.
    before: Option<Nanos<i64>>,
    /// Packets that are no CAN frame.
    lost: Count<Item, u64>,
    damage: Option<PcapError>,
}

impl Source {
    /// A log of `format` in a file of `size`.
    pub(super) fn new(format: Format, size: Bytes<u64>) -> Self {
        let log = match format {
            Format::Text(format) => Log::Text {
                lines: reader(format),
                cutter: LineCutter::default(),
                lost: LostLines::default(),
            },
            Format::Capture => Log::Capture(Box::new(Capture {
                packets: sw_pcap::Reader::default(),
                before: None,
                lost: Count::new(0),
                damage: None,
            })),
        };
        Self { log, size, given: Bytes::new(0) }
    }

    /// The bytes of the file it reads next; none at the end of the file and past a damage.
    pub(super) fn lacks(&self) -> Option<Range<u64>> {
        let is_damaged = matches!(&self.log, Log::Capture(capture) if capture.damage.is_some());
        let given = self.given.get();
        let end = self.size.get().min(given.saturating_add(PART.get()));
        (given < end && !is_damaged).then_some(given..end)
    }

    /// What the `bytes` that [Self::lacks] named tell of the buses, in the order of the file.
    pub(super) fn feed(&mut self, bytes: &[u8]) -> Vec<Logged> {
        self.given = Bytes::new(self.given.get().saturating_add(bytes.len() as u64));
        let is_last = self.given.get() >= self.size.get();
        let mut told = Vec::new();
        match &mut self.log {
            Log::Text { lines, cutter, lost } => {
                let mut each = |number, line: &[u8]| match lines.line(line) {
                    Ok(logged) => told.extend(logged),
                    Err(fault) => lost.add(number, fault),
                };
                cutter.feed(bytes, &mut each);
                if is_last {
                    cutter.end(&mut each);
                }
            }
            Log::Capture(capture) => {
                capture.packets.feed(bytes);
                if is_last {
                    capture.packets.end();
                }
                capture.read(&mut told);
            }
        }
        told
    }

    /// The date in the head of the log, once that was read.
    pub(super) fn date(&self) -> Option<&str> {
        match &self.log {
            Log::Text { lines, .. } => lines.date(),
            Log::Capture(_) => None,
        }
    }

    /// How much of the file it read, and its size.
    pub(super) const fn read(&self) -> (Bytes<u64>, Bytes<u64>) {
        (self.given, self.size)
    }

    /// Why the file did not read to its end, in a sentence, where it did not.
    pub(super) fn damage(&self) -> Option<String> {
        let Log::Capture(capture) = &self.log else { return None };
        capture.damage.map(|error| sentence(&format!("The capture does not read to its end: {error}.")))
    }

    /// What of the file could not be read, a sentence each.
    pub(super) fn lost(self) -> Vec<String> {
        let damage = self.damage();
        match self.log {
            Log::Text { lost, .. } => lost.sentences(),
            Log::Capture(capture) => {
                let lost = capture.lost.get();
                let packets = (lost > 0).then(|| format!("{lost} packets are left out, as they do not read as CAN frames."));
                packets.into_iter().chain(damage).collect()
            }
        }
    }
}

impl Capture {
    /// Adds what the packets that came whole say to `told`.
    fn read(&mut self, told: &mut Vec<Logged>) {
        loop {
            let packet = match self.packets.step() {
                Ok(Step::Packet(packet)) => packet,
                Ok(Step::Hungry | Step::End) => return,
                Err(error) => {
                    self.damage = Some(error);
                    return;
                }
            };
            let event = (packet.link == LinkType::CAN_SOCKETCAN).then(|| captured(packet.data).ok()).flatten();
            let interface = packet.interface;
            // a packet without a time stands with the one before
            let at = packet.time.or(self.before).unwrap_or(Nanos::new(0));
            self.before = Some(at);
            match event {
                Some(event) => told.push(Logged { at, bus: self.bus(interface), event }),
                None => self.lost = Count::new(self.lost.get().saturating_add(1)),
            }
        }
    }

    /// The name of the bus on `interface`: its own, or its number where the capture names none.
    fn bus(&self, interface: u32) -> String {
        let place = usize::try_from(interface).ok();
        let named = place.and_then(|place| self.packets.interfaces().get(place)?.name.as_ref());
        named.map_or_else(|| format!("interface-{interface}"), |name| name.kept.clone())
    }
}
