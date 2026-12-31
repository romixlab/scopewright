//! What a dissector reads its layer through.

use crate::{Field, Segment, Sink, Value};
use alloc::vec;
use core::fmt;
use sw_net_items::{FrameNumber, IpAddress, Ipv4Address, Ipv6Address, LinkType, MacAddress, StreamNumber, TroubleKind};
use ww_api::prelude::SerializeShrinkWrap;
use ww_si::Bytes;

/// Most bytes of one header item: the longest, of a connection or a trouble, takes far fewer.
const ITEM_BYTES_MAX: usize = 256;

/// What ends a layer before its end, at the byte where it was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stop {
    /// What is wrong.
    pub kind: TroubleKind,
    /// Where in the frame.
    pub at: usize,
}

/// What the layers of one frame tell those within them.
#[derive(Debug, Clone, Copy)]
pub struct Facts {
    /// What the frame begins with, for a dissector that claims several.
    pub link: LinkType,
    /// The addresses of the innermost IP packet: from, to.
    pub addresses: Option<(IpAddress, IpAddress)>,
}

/// The bytes of one layer, read from the first on, each length checked. A value read is told to the [Sink] under its field.
pub struct Layer<'b, 's> {
    /// The frame as far as this layer may read.
    pub(crate) frame: &'b [u8],
    pub(crate) at: usize,
    /// Where the layer ends in the frame as it was on the wire: past the end of `frame` where the capture cut it.
    pub(crate) wire_end: usize,
    /// Whether the capture kept fewer bytes than the layer has: then a missing byte is [TroubleKind::Cut].
    pub(crate) is_cut: bool,
    pub(crate) number: FrameNumber,
    pub(crate) name: &'static str,
    pub(crate) facts: &'s mut Facts,
    pub(crate) sink: &'s mut dyn Sink,
}

impl core::fmt::Debug for Layer<'_, '_> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Layer").field("name", &self.name).field("at", &self.at).finish_non_exhaustive()
    }
}

impl<'b> Layer<'b, '_> {
    /// The frame, which the item of a header names.
    pub fn number(&self) -> FrameNumber {
        self.number
    }

    /// The byte of the frame read next.
    pub fn at(&self) -> usize {
        self.at
    }

    /// The bytes not read yet.
    pub fn rest(&self) -> &'b [u8] {
        self.frame.get(self.at..).unwrap_or_default()
    }

    /// How many bytes the layer has from here on, as the headers read so far say, those the capture cut included.
    pub fn length_left(&self) -> Bytes<u32> {
        Bytes::new(u32::try_from(self.wire_end.saturating_sub(self.at)).unwrap_or(u32::MAX))
    }

    /// Whether the capture kept fewer bytes than the layer has, so that a checksum over it says nothing.
    pub fn is_cut(&self) -> bool {
        self.is_cut
    }

    /// What the layers around this one told, and what this one tells those within.
    pub fn facts(&mut self) -> &mut Facts {
        self.facts
    }

    /// The next `N` bytes, told to nobody.
    ///
    /// # Errors
    ///
    /// The layer has fewer.
    pub fn take<const N: usize>(&mut self) -> Result<[u8; N], Stop> {
        let taken = self.rest().first_chunk().copied().ok_or_else(|| self.missing())?;
        self.at += N;
        Ok(taken)
    }

    /// The next `count` bytes, told to nobody.
    ///
    /// # Errors
    ///
    /// The layer has fewer.
    // spirit-level: allow(exact-units-plain-number) the length of a slice, which `get` takes as a usize
    pub fn bytes(&mut self, count: usize) -> Result<&'b [u8], Stop> {
        let taken = self.rest().get(..count).ok_or_else(|| self.missing())?;
        self.at += count;
        Ok(taken)
    }

    /// The next byte, as the number `field`.
    ///
    /// # Errors
    ///
    /// The layer has no more.
    pub fn u8(&mut self, field: &'static Field) -> Result<u8, Stop> {
        self.uint(field, u8::from_be_bytes)
    }

    /// The next 2 bytes, the highest first, as the number `field`.
    ///
    /// # Errors
    ///
    /// The layer has fewer.
    // spirit-level: allow(near-duplicate-fns) one call into uint for each width, so a dissector reads `layer.u16(..)`
    pub fn u16(&mut self, field: &'static Field) -> Result<u16, Stop> {
        self.uint(field, u16::from_be_bytes)
    }

    /// The next 4 bytes, the highest first, as the number `field`.
    ///
    /// # Errors
    ///
    /// The layer has fewer.
    // spirit-level: allow(near-duplicate-fns) one call into uint for each width, so a dissector reads `layer.u16(..)`
    pub fn u32(&mut self, field: &'static Field) -> Result<u32, Stop> {
        self.uint(field, u32::from_be_bytes)
    }

    /// The next `N` bytes, which `of` makes the number `field`.
    fn uint<const N: usize, T: Copy + Into<u64>>(&mut self, field: &'static Field, of: fn([u8; N]) -> T) -> Result<T, Stop> {
        let value = of(self.take()?);
        self.tell(field, N, Value::Number(value.into()));
        Ok(value)
    }

    /// The next 6 bytes, as the address `field`.
    ///
    /// # Errors
    ///
    /// The layer has fewer.
    pub fn mac(&mut self, field: &'static Field) -> Result<MacAddress, Stop> {
        let value = MacAddress(self.take()?);
        self.tell(field, 6, Value::Mac(value));
        Ok(value)
    }

    /// The next 4 bytes, as the address `field`.
    ///
    /// # Errors
    ///
    /// The layer has fewer.
    pub fn ipv4(&mut self, field: &'static Field) -> Result<Ipv4Address, Stop> {
        let value = Ipv4Address(self.take()?);
        self.tell(field, 4, Value::Ipv4(value));
        Ok(value)
    }

    /// The next 16 bytes, as the address `field`.
    ///
    /// # Errors
    ///
    /// The layer has fewer.
    pub fn ipv6(&mut self, field: &'static Field) -> Result<Ipv6Address, Stop> {
        let value = Ipv6Address(self.take()?);
        self.tell(field, 16, Value::Ipv6(value));
        Ok(value)
    }

    /// Tells `value` of `field`, which lies in the last `width` bytes read: a part of a number, a flag.
    pub fn tell(&mut self, field: &'static Field, width: usize, value: Value<'_>) {
        self.sink.field(field, self.at.saturating_sub(width)..self.at, value);
    }

    /// Tells `value` of `field` as [Self::tell] does, as the head of a group: the fields that follow are in it until
    /// [Self::end_group]. The head has a value of its own, or is a [Value::Group].
    pub fn group(&mut self, field: &'static Field, width: usize, value: Value<'_>) {
        self.tell(field, width, value);
        self.sink.begin_group();
    }

    /// Ends the group begun last.
    pub fn end_group(&mut self) {
        self.sink.end_group();
    }

    /// Tells the header as `item` of the track `track`, where somebody stores it. Tell it once its fields are read, before
    /// what may still stop the layer, such as its options.
    pub fn item(&mut self, track: &'static str, item: &impl SerializeShrinkWrap) {
        if !self.sink.takes_items() {
            return;
        }
        let mut buffer = vec![0; ITEM_BYTES_MAX];
        let written = item.to_ww_bytes(&mut buffer);
        debug_assert!(written.is_ok(), "a header item takes less than {ITEM_BYTES_MAX} bytes");
        if let Ok(bytes) = written {
            self.sink.item(track, bytes);
        }
    }

    /// Tells what the packet says in a few words, for a protocol whose fields do not say it at a glance.
    pub fn summary(&mut self, text: fmt::Arguments<'_>) {
        self.sink.summary(text);
    }

    /// Tells a packet of a connection, and gives the connection's number where somebody follows connections.
    pub fn segment(&mut self, segment: &Segment) -> Option<StreamNumber> {
        self.sink.segment(segment)
    }

    /// Tells that something is wrong at byte `at` of the frame; the layer reads on.
    pub fn trouble(&mut self, kind: TroubleKind, at: usize) {
        self.sink.trouble(self.name, kind, at);
    }

    /// Ends the layer for something wrong at byte `at` of the frame: `return Err(layer.stop(..))`.
    pub fn stop(&self, kind: TroubleKind, at: usize) -> Stop {
        Stop { kind, at }
    }

    /// The layer has `length` bytes from byte `from` of the frame on, by its own header: what follows, such as the padding
    /// of a short Ethernet frame, is not part of it. One longer than what holds it is told as [TroubleKind::Length],
    /// unless the capture cut it, and changes nothing.
    pub fn limit(&mut self, from: usize, length: usize) {
        let end = from.saturating_add(length);
        if end <= self.frame.len() {
            self.frame = self.frame.get(..end).unwrap_or_default();
            // whole up to its end, whatever the capture cut behind it
            self.is_cut = false;
            self.wire_end = end;
        } else if self.is_cut {
            self.wire_end = self.wire_end.min(end);
        } else {
            self.trouble(TroubleKind::Length, from);
        }
    }

    fn missing(&self) -> Stop {
        let kind = if self.is_cut { TroubleKind::Cut } else { TroubleKind::Short };
        Stop { kind, at: self.frame.len() }
    }
}
