//! The reader of captures behind the contract a reader module has: the worker runs it, so a damaged file ends no session.
//!
//! A capture is one recording with a track of [Frame](sw_net_items::Frame)s, in the order of their times. It starts at its
//! first packet and counts nanoseconds from there. A pcapng file has a second track, its [Interface]s, all at the start.

use crate::queue::{Due, Queue};
use crate::{COMMENT_MAX, EXTENSIONS, Interface, PcapError, Reader, Text};
use eventfull_reader_module::api::{
    FileHeadOwned, FoundClockOwned, FoundOwned, FoundTrackOwned, LeftOutOwned, ReaderInfoOwned, RecordingOwned, RequestOwned, RestOwned,
    SignatureOwned, StartOwned, Sure,
};
use eventfull_reader_module::tables::{NoteLevel, NoteOwned, Place, name, sentence};
use eventfull_reader_module::{BundleOwned, Desk, EventItems, Module, Reader as FileReader, Result as ReadResult, Work, unfit};
use eventfull_time::{ClockDefOwned, ClockKey, ClockOrigin, Rate, Tick};
use sw_items::tape::{FILE_DIMENSION, is_date};
use sw_net_items::definitions::{SOURCE_API_HASH, SOURCE_BUNDLE};
use sw_net_items::{FRAME_BYTES_MAX, FRAME_PATH, FRAMES_LABEL, INTERFACE_NAME_MAX, INTERFACE_PATH, INTERFACES_LABEL, ITEMS_VERSION, WIRE};
use ww_api::prelude::{MaxLen, SerializeShrinkWrap as _};
use ww_si::units::Item;
use ww_si::{Bytes, Count, Nanos, Ppm};
use ww_tape::{
    ClockNum, DimensionOwned, Ends, EventsDef, ItemsOwned, Magnitude, MagnitudeOf, Segment, TrackDefOwned, TrackKindOwned, TrackNum,
    TrackRepeat, TypeRefOwned, track_key,
};

/// The id of the reader.
pub const PACKETS: &str = "packets";

/// The track of the frames.
const FRAMES: TrackNum = TrackNum::new(1);
/// The track of the interfaces.
const INTERFACES: TrackNum = TrackNum::new(2);
/// The clock of the capture.
const CLOCK: ClockNum = ClockNum::new(1);
/// The root of the keys of a session's tracks, as `sw_capture` has it: the track gets the key it has in a session.
const TRACK_KEY_ROOT: u64 = 0x5357_5472_6163_6b73;
/// Most bytes of an interface's item.
const INTERFACE_MAX: usize = INTERFACE_NAME_MAX + 2 * COMMENT_MAX + 64;
/// Bytes of items that are written at once.
const PIECE: usize = 256 << 10;
/// What a file begins with: a section of pcapng, or the magic of pcap in either byte order and resolution.
const SIGNATURES: [[u8; 4]; 5] = [
    [0x0a, 0x0d, 0x0d, 0x0a],
    [0xa1, 0xb2, 0xc3, 0xd4],
    [0xd4, 0xc3, 0xb2, 0xa1],
    [0xa1, 0xb2, 0x3c, 0x4d],
    [0x4d, 0x3c, 0xb2, 0xa1],
];

/// `module` with the reader of captures.
pub fn add(module: Module) -> Module {
    module.reader(Packets)
}

/// Reads captures.
struct Packets;

impl FileReader for Packets {
    fn info(&self) -> ReaderInfoOwned {
        ReaderInfoOwned {
            id: PACKETS.to_owned(),
            label: "Network capture".to_owned(),
            about: "Reads the packets of pcap and pcapng files, of any link type, all interfaces on one track.".to_owned(),
            extensions: EXTENSIONS.iter().map(|extension| (*extension).to_owned()).collect(),
            signatures: SIGNATURES.map(|bytes| SignatureOwned { at: 0, bytes: bytes.to_vec() }).to_vec(),
            settings: vec![],
        }
    }

    fn recognise(&self, file: &FileHeadOwned) -> Option<(Sure, String)> {
        let first = SIGNATURES.iter().position(|signature| file.head.starts_with(signature))?;
        let format = if first == 0 { "pcapng" } else { "pcap" };
        Some((Sure::Sure, format!("The file begins as {format} files do.")))
    }

    fn read(&self, request: RequestOwned, mut desk: Desk) -> Work<ReadResult<RestOwned>> {
        Box::pin(async move {
            let mut queue = Queue::new(Bytes::new(desk.size()));
            while let Some(part) = queue.lacks() {
                queue.feed(&desk.bytes(part.start, part.end - part.start).await?);
            }
            let Some(start) = queue.next_at() else {
                return Err(unfit(Place::All, no_packets(&queue)));
            };
            let wanted = desk.choose(found(&request.file.name, (start, queue.reader()))).await;
            match wanted.recordings.first() {
                Some(recording) => write(desk.open(recording).await?, (queue, start)).await,
                None => Ok(RestOwned::default()),
            }
        })
    }
}

/// Why there are none in the file of `queue`.
fn no_packets(queue: &Queue) -> String {
    if let Some(error) = queue.error() {
        told(&error)
    } else if queue.reader().unknown_sections().get() > 0 {
        "The capture is of a version of pcapng that is not known.".to_owned()
    } else {
        "The capture holds no packets.".to_owned()
    }
}

/// Writes what `queue` reads of the file, whose first packet stands at `start`, on `out`.
async fn write(mut out: eventfull_reader_module::Recording<'_>, (mut queue, start): (Queue, Nanos<i64>)) -> ReadResult<RestOwned> {
    write_packets(&mut out, &mut queue, start).await?;
    if queue.reader().tells_interfaces() {
        write_interfaces(&mut out, queue.reader().interfaces()).await?;
    }
    out.finish().await?;
    Ok(rest(&queue))
}

/// Writes the packets of `queue`, the first of which stands at `start`, on `out`.
async fn write_packets(out: &mut eventfull_reader_module::Recording<'_>, queue: &mut Queue, start: Nanos<i64>) -> ReadResult<()> {
    let mut piece = EventItems::default();
    loop {
        while let Some(part) = queue.lacks() {
            queue.feed(&out.bytes(part.start, part.end - part.start).await?);
        }
        let due = queue.take();
        let is_last = due.is_none();
        if let Some(due) = due {
            put(&mut piece, &due, start);
        }
        if piece.payload.len() >= PIECE || is_last {
            out.item_columns(FRAMES, core::mem::take(&mut piece)).await?;
            out.rest(Some(share_read(queue.read()))).await;
        }
        if is_last {
            return Ok(());
        }
    }
}

/// Writes `interfaces` on `out`, all at the start of the recording. They are written last, as a file may tell of one
/// between its packets.
async fn write_interfaces(out: &mut eventfull_reader_module::Recording<'_>, interfaces: &[Interface]) -> ReadResult<()> {
    let mut piece = EventItems::default();
    for (number, interface) in (0..).zip(interfaces) {
        push(&mut piece, 0, &item(number, interface));
        if piece.payload.len() >= PIECE {
            out.item_columns(INTERFACES, core::mem::take(&mut piece)).await?;
        }
    }
    out.item_columns(INTERFACES, piece).await
}

/// `interface`, the file's `number`, as an item of the interfaces track.
pub(crate) fn item(number: u32, interface: &Interface) -> Vec<u8> {
    /// What is kept of `text`, which the reader cuts to `MAX` bytes.
    fn kept<const MAX: usize>(text: Option<&Text>) -> Option<MaxLen<&str, MAX>> {
        text.map(|text| MaxLen::new(text.kept.as_str()).expect("the reader cuts it to MAX"))
    }
    let item = sw_net_items::Interface {
        number,
        link: interface.link,
        name: kept(interface.name.as_ref()),
        description: kept(interface.description.as_ref()),
        comment: kept(interface.comment.as_ref()),
    };
    let mut buffer = [0; INTERFACE_MAX];
    item.to_ww_bytes(&mut buffer).expect("INTERFACE_MAX holds the longest texts").to_vec()
}

/// Adds the packet `due` to `piece`, on a clock whose 0 is at `start`.
fn put(piece: &mut EventItems, due: &Due, start: Nanos<i64>) {
    push(piece, due.at.get().saturating_sub(start.get()), &due.item);
}

/// Adds the instant `item` at `tick` to `piece`.
fn push(piece: &mut EventItems, tick: i64, item: &[u8]) {
    piece.starts.push(tick);
    piece.ends.push(tick);
    piece.flags.push(0);
    piece.lengths.push(u32::try_from(item.len()).expect("an item is cut to far less"));
    piece.payload.extend_from_slice(item);
}

/// How much of a file of `size` is read, of which `read` is.
pub fn share_read((read, size): (Bytes<u64>, Bytes<u64>)) -> Ppm<u32> {
    let done = u128::from(read.get()) * 1_000_000 / u128::from(size.get().max(1));
    Ppm::new(u32::try_from(done).unwrap_or(1_000_000).min(1_000_000))
}

/// What only the reading of the whole file showed.
fn rest(queue: &Queue) -> RestOwned {
    let late = note(queue.late(), |late| {
        format!("{late} packets lie far behind later ones in the file, and stand later than they came.")
    });
    let kept = queue.cut();
    let frames = note(kept.frames, |frames| {
        format!("{frames} packets are longer than {FRAME_BYTES_MAX} bytes and are cut to that.")
    });
    let comments = note(kept.comments, |comments| {
        format!("The comments of {comments} packets are longer than {COMMENT_MAX} bytes and are cut.")
    });
    let interfaces = queue.reader().interfaces().iter().filter(|interface| interface.is_cut()).count();
    let interfaces = note(Count::new(interfaces as u64), |interfaces| {
        format!("The names or comments of {interfaces} interfaces are too long and are cut.")
    });
    let lost = queue
        .reader()
        .interfaces()
        .iter()
        .map(|interface| interface.lost.get())
        .fold(0, u64::saturating_add);
    let lost = note(Count::new(lost), |lost| {
        format!("The capture lost {lost} packets as it was made. A packet's comment says where, if the file does.")
    });
    let cut = queue.error().map(|error| LeftOutOwned { text: told(&error), at: None });
    let unknown = queue.reader().unknown_sections().get();
    let unknown = (unknown > 0).then(|| LeftOutOwned {
        text: format!("Not read: {unknown} sections of a version of pcapng that is not known."),
        at: None,
    });
    RestOwned {
        notes: [late, lost, frames, comments, interfaces].into_iter().flatten().collect(),
        left_out: cut.into_iter().chain(unknown).collect(),
        ..RestOwned::default()
    }
}

/// The note `text` makes of `count`, unless that is 0.
fn note(count: Count<Item, u64>, text: impl FnOnce(u64) -> String) -> Option<NoteOwned> {
    (count.get() > 0).then(|| NoteOwned {
        level: NoteLevel::Doubtful,
        place: Place::All,
        text: text(count.get()),
    })
}

/// `error` as a sentence.
fn told(error: &PcapError) -> String {
    let text = error.to_string();
    let mut letters = text.chars();
    let first: String = letters.next().map(|first| first.to_uppercase().collect()).unwrap_or_default();
    sentence(&format!("{first}{}.", letters.as_str()))
}

/// What the capture called `file_name` holds, whose first packet stands at `start`, as far as `reader` got.
fn found(file_name: &str, (start, reader): (Nanos<i64>, &Reader)) -> FoundOwned {
    let file_name = name(file_name);
    // a capture of a board that has no calendar counts from 1970
    let start = is_date(&start).then(|| StartOwned::Utc { at: Tick(start.get()), known_to: resolution(reader) });
    let mut tracks = vec![track(&file_name, (FRAMES, FRAMES_LABEL, FRAME_PATH))];
    if reader.tells_interfaces() {
        tracks.push(track(&file_name, (INTERFACES, INTERFACES_LABEL, INTERFACE_PATH)));
    }
    let recording = RecordingOwned {
        name: file_name,
        conditions: vec![],
        start,
        about: None,
        clocks: vec![FoundClockOwned { number: CLOCK, clock: clock() }],
        bundles: vec![BundleOwned { hash: SOURCE_API_HASH.to_vec(), bytes: SOURCE_BUNDLE.to_vec() }],
        tracks: tracks.into_iter().map(|def| FoundTrackOwned { def, amount: None }).collect(),
    };
    FoundOwned { recordings: vec![recording], ..FoundOwned::default() }
}

/// How exactly the file says its times: those of its first interface.
fn resolution(reader: &Reader) -> Nanos<u64> {
    let steps = reader.interfaces().first().map_or(1, |interface| interface.clock.steps_per_second);
    Nanos::new(u64::try_from(1_000_000_000 / steps.max(1)).unwrap_or(1).max(1))
}

/// A clock that counts nanoseconds from the start of a file, such as its first packet.
pub fn clock() -> ClockDefOwned {
    const PER_SECOND: u64 = 1_000_000_000;
    ClockDefOwned {
        key: ClockKey(1),
        origin: ClockOrigin::RunStart,
        rate: Rate::new(Magnitude::new(PER_SECOND, 1, 0, 0, 0)),
        resolution: MagnitudeOf::new(Magnitude::new(1, PER_SECOND, 0, 0, 0)),
        label: "nanoseconds".to_owned(),
    }
}

/// The type `path` of the items of a capture: [FRAME_PATH] or [INTERFACE_PATH]. Its definition is [SOURCE_BUNDLE].
pub fn items_of(path: &str) -> TypeRefOwned {
    TypeRefOwned {
        bundle: SOURCE_API_HASH.to_vec(),
        krate: ITEMS_VERSION.make_owned(),
        path: path.to_owned(),
        wire: Some(WIRE),
    }
}

/// The track `number` of the capture called `file_name`, as a session has it: its `label`, and the `path` of its items' type.
fn track(file_name: &str, (number, label, path): (TrackNum, &str, &str)) -> TrackDefOwned {
    TrackDefOwned {
        number,
        key: track_key(TRACK_KEY_ROOT, &[Segment::Name(label), Segment::Name(file_name)]),
        clock: CLOCK,
        dimensions: vec![DimensionOwned { name: FILE_DIMENSION.to_owned(), value: file_name.to_owned() }],
        items: ItemsOwned::ShrinkWrap(items_of(path)),
        label: label.to_owned(),
        repeat: TrackRepeat::Stream,
        kind: TrackKindOwned::Events(EventsDef { ends: Ends::Instants, flags: false }),
        owner: [0; 32],
        relations: vec![],
        defined_twice: false,
    }
}

#[cfg(test)]
mod tests {
    use super::{no_packets, rest};
    use crate::queue::Queue;
    use sw_net_items::FrameOwned;
    use ww_api::prelude::DeserializeShrinkWrapOwned as _;
    use ww_si::Bytes;

    /// The block a section of version 1.`minor` begins with.
    fn section(minor: u32) -> Vec<u8> {
        let words = [0x0a0d_0d0a, 28, 0x1a2b_3c4d, 0x0001_0000 | minor, u32::MAX, u32::MAX, 28];
        words.iter().flat_map(|word| word.to_be_bytes()).collect()
    }

    /// The queue after all of `file`, which holds no packets.
    fn read(file: &[u8]) -> Queue {
        let mut queue = Queue::new(Bytes::new(file.len() as u64));
        while let Some(part) = queue.lacks() {
            queue.feed(file.get(part.start as usize..part.end as usize).expect("within the file"));
        }
        assert!(queue.take().is_none(), "no packets");
        queue
    }

    #[test]
    fn sections_of_an_unknown_version_are_told_as_left_out() {
        let queue = read(&[section(1), section(0), section(3)].concat());
        assert_eq!(no_packets(&queue), "The capture is of a version of pcapng that is not known.");
        let texts: Vec<_> = rest(&queue).left_out.into_iter().map(|left| left.text).collect();
        assert_eq!(texts, ["Not read: 2 sections of a version of pcapng that is not known."]);
    }

    /// `words` as a block of a pcapng file.
    fn block(words: &[u32]) -> Vec<u8> {
        words.iter().flat_map(|word| word.to_be_bytes()).collect()
    }

    #[test]
    fn what_is_cut_of_packets_and_interfaces_is_told() {
        // a name of 68 bytes, of which 64 are kept
        let mut interface = vec![1, 92, 0x0001_0000, 0, 0x0002_0044];
        interface.extend([0x6161_6161; 17]);
        interface.push(92);
        // a comment of 1028 bytes, of which 1024 are kept
        let mut packet = vec![6, 1_064, 0, 0, 0, 0, 0, 0x0001_0404];
        packet.extend([0x6161_6161; 257]);
        packet.push(1_064);
        let file = [section(0), block(&interface), block(&packet)].concat();
        let mut queue = Queue::new(Bytes::new(file.len() as u64));
        while let Some(part) = queue.lacks() {
            queue.feed(file.get(part.start as usize..part.end as usize).expect("within the file"));
        }
        assert!(queue.take().is_some(), "a packet");
        assert_eq!(queue.error(), None);
        let texts: Vec<_> = rest(&queue).notes.into_iter().map(|note| note.text).collect();
        let comments = "The comments of 1 packets are longer than 1024 bytes and are cut.";
        assert_eq!(texts, [comments, "The names or comments of 1 interfaces are too long and are cut."]);
    }

    #[test]
    fn packets_the_capture_lost_are_told() {
        // the option 4 of a packet: 0x1_0000_0002 lost before it; its comment stands behind that
        let packet = vec![6, 56, 0, 0, 0, 0, 0, 0x0004_0008, 1, 2, 0x0001_0002, 0x6869_0000, 0, 56];
        let file = [section(0), block(&[1, 20, 0x0001_0000, 0, 20]), block(&packet)].concat();
        let mut queue = Queue::new(Bytes::new(file.len() as u64));
        while let Some(part) = queue.lacks() {
            queue.feed(file.get(part.start as usize..part.end as usize).expect("within the file"));
        }
        let item = queue.take().expect("a packet").item;
        let frame = FrameOwned::from_ww_bytes_owned(&item).expect("a frame");
        assert_eq!(
            frame.comment.expect("a comment").as_str(),
            "The capture lost 4294967298 packets before this one.\nhi"
        );
        let texts: Vec<_> = rest(&queue).notes.into_iter().map(|note| note.text).collect();
        assert_eq!(
            texts,
            ["The capture lost 4294967298 packets as it was made. A packet's comment says where, if the file does."]
        );
    }

    #[test]
    fn a_capture_without_packets_says_so() {
        let queue = read(&section(0));
        assert_eq!(no_packets(&queue), "The capture holds no packets.");
        assert!(rest(&queue).left_out.is_empty(), "nothing is left out");
    }
}
