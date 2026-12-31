//! USB packets, with the header their capture gives each: usbmon of Linux (Documentation/usb/usbmon.rst, link types 189
//! and 220), USBPcap of Windows (its description of the format, link type 249).
//!
//! Neither header is on the wire: it is what the system knows of the transfer. The data after it is what went over.

use crate::{Claim, Dissector, Field, Layer, Next, Stop, Value, ValueKind};
use alloc::format;
use sw_decode_api::{ItemType, Port};
use sw_net_items::{LinkType, TroubleKind};
use sw_usb_items::{ITEMS, USB_PATH, Usb, UsbPhase, UsbSetup, UsbTransfer};
use ww_si::Bytes;

/// The track of its headers.
pub(crate) const PORT: Port = Port::linked("usb", ItemType::of(&ITEMS, USB_PATH));

/// The bit of an endpoint's address that says it sends to the PC.
const IN: u8 = 0x80;
/// The bits that are its number.
const NUMBER: u8 = 0x0f;

static SOURCE: Field = Field::new("usb.src", "Source", ValueKind::Text).also(&["usb.addr"]);
static DESTINATION: Field = Field::new("usb.dst", "Destination", ValueKind::Text).also(&["usb.addr"]);
static TRANSFER: Field = Field::new("usb.urb_id", "Transfer", ValueKind::Hex);
static PHASE: Field = Field::new("usb.urb_type", "Phase", ValueKind::Text);
static KIND: Field = Field::new("usb.transfer_type", "Transfer type", ValueKind::Number);
static KIND_NAME: Field = Field::new("usb.transfer_type.name", "Name of the transfer type", ValueKind::Text);
static ENDPOINT: Field = Field::new("usb.endpoint_address", "Endpoint address", ValueKind::Hex);
static ENDPOINT_NUMBER: Field = Field::new("usb.endpoint_address.number", "Endpoint", ValueKind::Number);
static ENDPOINT_IN: Field = Field::new("usb.endpoint_address.direction", "Sends to the PC", ValueKind::Flag);
static DEVICE: Field = Field::new("usb.device_address", "Device", ValueKind::Number);
static BUS: Field = Field::new("usb.bus_id", "Bus", ValueKind::Number);
static STATUS_NAME: Field = Field::new("usb.status_name", "How it ended", ValueKind::Text);
static DATA_LENGTH: Field = Field::new("usb.data_len", "Data kept", ValueKind::Number);
static REQUEST_TYPE: Field = Field::new("usb.bmRequestType", "Request type", ValueKind::Hex);
static REQUEST: Field = Field::new("usb.setup.bRequest", "Request", ValueKind::Number);
static REQUEST_NAME: Field = Field::new("usb.setup.name", "Name of the request", ValueKind::Text);
static VALUE: Field = Field::new("usb.setup.wValue", "Value", ValueKind::Hex);
static INDEX: Field = Field::new("usb.setup.wIndex", "Index", ValueKind::Hex);
static LENGTH: Field = Field::new("usb.setup.wLength", "Most data", ValueKind::Number);
static PACKET: Field = Field::new("usb.iso", "Isochronous packet", ValueKind::Group);
static PACKET_STATUS: Field = Field::new("usb.iso.iso_status", "Status", ValueKind::Signed);
static PACKET_OFFSET: Field = Field::new("usb.iso.iso_off", "Offset", ValueKind::Number);
static PACKET_LENGTH: Field = Field::new("usb.iso.iso_len", "Length", ValueKind::Number);

pub(crate) static DISSECTOR: Dissector = Dissector {
    name: "usb",
    title: "USB",
    claims: &[
        Claim::Link(LinkType::USB_LINUX),
        Claim::Link(LinkType::USB_LINUX_MMAPPED),
        Claim::Link(LinkType::USBPCAP),
    ],
    fields: &[
        &SOURCE,
        &DESTINATION,
        &TRANSFER,
        &PHASE,
        &KIND,
        &KIND_NAME,
        &ENDPOINT,
        &ENDPOINT_NUMBER,
        &ENDPOINT_IN,
        &DEVICE,
        &BUS,
        &STATUS_NAME,
        &DATA_LENGTH,
        &REQUEST_TYPE,
        &REQUEST,
        &REQUEST_NAME,
        &VALUE,
        &INDEX,
        &LENGTH,
        &PACKET,
        &PACKET_STATUS,
        &PACKET_OFFSET,
        &PACKET_LENGTH,
        &usbmon::SETUP_FLAG,
        &usbmon::DATA_FLAG,
        &usbmon::SECONDS,
        &usbmon::MICROSECONDS,
        &usbmon::STATUS,
        &usbmon::URB_LENGTH,
        &usbmon::ERRORS,
        &usbmon::PACKETS,
        &usbmon::INTERVAL,
        &usbmon::START_FRAME,
        &usbmon::FLAGS,
        &usbmon::DESCRIPTORS,
        &usbpcap::HEADER_LENGTH,
        &usbpcap::STATUS,
        &usbpcap::FUNCTION,
        &usbpcap::INFO,
        &usbpcap::STAGE,
        &usbpcap::START_FRAME,
        &usbpcap::PACKETS,
        &usbpcap::ERRORS,
        &usbpcap::PACKET_STATUS,
    ],
    dissect,
};

fn dissect(layer: &mut Layer<'_, '_>) -> Result<Next, Stop> {
    let header = match layer.facts().link {
        LinkType::USB_LINUX => usbmon::header(layer, false),
        LinkType::USB_LINUX_MMAPPED => usbmon::header(layer, true),
        _ => usbpcap::header(layer),
    }?;
    tell(layer, &header);
    layer.item("usb", &header);
    Ok(Next::Done)
}

/// Tells who sent the packet of `header` to whom, and what it says.
fn tell(layer: &mut Layer<'_, '_>, header: &Usb) {
    let device = format!("{}", header.endpoint);
    let ends = if header.phase == UsbPhase::Submit { ["host", &device] } else { [&device, "host"] };
    layer.tell(&SOURCE, 0, Value::Text(ends[0]));
    layer.tell(&DESTINATION, 0, Value::Text(ends[1]));
    let direction = if header.endpoint.is_in { "in" } else { "out" };
    let ended = header.status.filter(|status| !status.is_well());
    if let Some(status) = header.status {
        layer.tell(&STATUS_NAME, 0, Value::Text(&format!("{status}")));
    }
    let (kind, phase, length) = (header.kind, header.phase, header.length.get());
    let request = header.setup.map_or_else(alloc::string::String::new, |setup| format!(", {setup}"));
    match ended {
        Some(status) => layer.summary(format_args!("{kind} {direction}, {phase}{request}, {status}, {length} B")),
        None => layer.summary(format_args!("{kind} {direction}, {phase}{request}, {length} B")),
    }
}

/// In which order the bytes of a number lie.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Order {
    Little,
    Big,
}

impl Order {
    /// The number whose bytes are `bytes`, at most 8 of them.
    fn number(self, bytes: &[u8]) -> u64 {
        let add = |number: u64, byte: &u8| number << 8 | u64::from(*byte);
        match self {
            Self::Little => bytes.iter().rev().fold(0, add),
            Self::Big => bytes.iter().fold(0, add),
        }
    }

    /// The next bytes as the number `field`, as many as a `T` has.
    fn read<T: TryFrom<u64>>(self, layer: &mut Layer<'_, '_>, field: &'static Field) -> Result<T, Stop> {
        let at = layer.at();
        let number = self.number(layer.bytes(size_of::<T>())?);
        layer.tell(field, size_of::<T>(), Value::Number(number));
        // it has no more bytes than `T`, so it fits
        T::try_from(number).map_err(|_| layer.stop(TroubleKind::Value, at))
    }

    /// The next 4 bytes as the number `field`, which may be below 0.
    fn i32(self, layer: &mut Layer<'_, '_>, field: &'static Field) -> Result<i32, Stop> {
        let number = match self {
            Self::Little => i32::from_le_bytes(layer.take()?),
            Self::Big => i32::from_be_bytes(layer.take()?),
        };
        layer.tell(field, 4, Value::Signed(number.into()));
        Ok(number)
    }
}

/// The next byte as the kind of the transfer: `None` for a number that names none.
fn kind(layer: &mut Layer<'_, '_>) -> Result<Option<UsbTransfer>, Stop> {
    let kind = match layer.u8(&KIND)? {
        0 => UsbTransfer::Isochronous,
        1 => UsbTransfer::Interrupt,
        2 => UsbTransfer::Control,
        3 => UsbTransfer::Bulk,
        _ => return Ok(None),
    };
    layer.tell(&KIND_NAME, 1, Value::Text(&format!("{kind}")));
    Ok(Some(kind))
}

/// The next byte as the address of an endpoint: its number, and whether it sends to the PC.
fn endpoint(layer: &mut Layer<'_, '_>) -> Result<(u8, bool), Stop> {
    let [address] = layer.take()?;
    let (number, is_in) = (address & NUMBER, address & IN != 0);
    layer.group(&ENDPOINT, 1, Value::Number(address.into()));
    layer.tell(&ENDPOINT_NUMBER, 1, Value::Number(number.into()));
    layer.tell(&ENDPOINT_IN, 1, Value::Flag(is_in));
    layer.end_group();
    Ok((number, is_in))
}

/// The next 8 bytes as the request of a control transfer.
fn setup(layer: &mut Layer<'_, '_>) -> Result<UsbSetup, Stop> {
    // the bytes of a request go over the wire with the low one first, whatever the PC
    let wire = Order::Little;
    let request_type = layer.u8(&REQUEST_TYPE)?;
    let request = layer.u8(&REQUEST)?;
    let setup = UsbSetup {
        request_type,
        request,
        value: wire.read::<u16>(layer, &VALUE)?,
        index: wire.read::<u16>(layer, &INDEX)?,
        length: Bytes::new(wire.read::<u16>(layer, &LENGTH)?),
    };
    layer.tell(&REQUEST_NAME, 8, Value::Text(&format!("{setup}")));
    Ok(setup)
}

/// A number that names nothing, in the byte read last.
fn unknown(layer: &Layer<'_, '_>) -> Stop {
    layer.stop(TroubleKind::Value, layer.at().saturating_sub(1))
}

/// The header of usbmon: 48 bytes, or 64 as programs read it from the ring of the kernel.
///
/// Its numbers lie in the order of the PC that captured, which the frame does not say. The bus tells it: no PC has more than
/// 255, so one of its two bytes is 0.
mod usbmon {
    use super::{
        BUS, DATA_LENGTH, DEVICE, Order, PACKET, PACKET_LENGTH, PACKET_OFFSET, PACKET_STATUS, PHASE, TRANSFER, endpoint, kind, setup, unknown,
    };
    use crate::{Field, Layer, Stop, Value, ValueKind};
    use sw_net_items::TroubleKind;
    use sw_usb_items::{Usb, UsbEndpoint, UsbPhase, UsbSetup, UsbStatus, UsbTransfer};
    use ww_si::units::Item;
    use ww_si::{Bytes, Count};

    /// Where the number of the bus lies in the header.
    const BUS_AT: usize = 12;
    /// Bytes of one descriptor of an isochronous packet.
    const DESCRIPTOR: usize = 16;
    /// Most descriptors usbmon writes of one transfer, as the kernel's `ISODESC_MAX`.
    const DESCRIPTORS_MAX: Count<Item, u32> = Count::new(128);

    pub(super) static SETUP_FLAG: Field = Field::new("usb.setup_flag", "Without a request", ValueKind::Hex);
    pub(super) static DATA_FLAG: Field = Field::new("usb.data_flag", "Without data", ValueKind::Hex);
    pub(super) static SECONDS: Field = Field::new("usb.urb_ts_sec", "Seconds", ValueKind::Number);
    pub(super) static MICROSECONDS: Field = Field::new("usb.urb_ts_usec", "Microseconds", ValueKind::Number);
    pub(super) static STATUS: Field = Field::new("usb.urb_status", "Status", ValueKind::Signed);
    pub(super) static URB_LENGTH: Field = Field::new("usb.urb_len", "Data of the transfer", ValueKind::Number);
    pub(super) static ERRORS: Field = Field::new("usb.iso.error_count", "Packets with an error", ValueKind::Number);
    pub(super) static PACKETS: Field = Field::new("usb.iso.numdesc", "Isochronous packets", ValueKind::Number);
    pub(super) static INTERVAL: Field = Field::new("usb.interval", "Interval", ValueKind::Number);
    pub(super) static START_FRAME: Field = Field::new("usb.start_frame", "First frame of the bus", ValueKind::Number);
    pub(super) static FLAGS: Field = Field::new("usb.copy_of_transfer_flags", "Flags of the transfer", ValueKind::Hex);
    pub(super) static DESCRIPTORS: Field = Field::new("usb.iso.descriptors", "Isochronous packets kept", ValueKind::Number);

    /// Reads the header, the `long` one of 64 bytes or the one of 48, and the descriptors after it.
    pub(super) fn header(layer: &mut Layer<'_, '_>, long: bool) -> Result<Usb, Stop> {
        let order = order(layer);
        let transfer = order.read::<u64>(layer, &TRANSFER)?;
        let (phase, kind, endpoint) = event(layer, order)?;
        let has_setup = layer.u8(&SETUP_FLAG)? == 0;
        let (status, length) = outcome(layer, order)?;
        let (setup, packets) = request(layer, order, (kind, has_setup))?;
        let kept = if long { extension(layer, order)? } else { packets.min(DESCRIPTORS_MAX) };
        if kind == UsbTransfer::Isochronous {
            descriptors(layer, order, kept)?;
        }
        Ok(Usb {
            frame: layer.number(),
            transfer,
            phase,
            kind,
            endpoint,
            length,
            status: (phase != UsbPhase::Submit).then_some(UsbStatus::Linux(status)),
            setup,
        })
    }

    /// What happened: the phase, and which kind of transfer with whom.
    fn event(layer: &mut Layer<'_, '_>, order: Order) -> Result<(UsbPhase, UsbTransfer, UsbEndpoint), Stop> {
        let phase = phase(layer)?;
        let kind = kind(layer)?.ok_or_else(|| unknown(layer))?;
        let (number, is_in) = endpoint(layer)?;
        let device = layer.u8(&DEVICE)?.into();
        let bus = order.read(layer, &BUS)?;
        Ok((phase, kind, UsbEndpoint { bus, device, number, is_in }))
    }

    /// When it happened, how it went, and how much data the transfer has.
    fn outcome(layer: &mut Layer<'_, '_>, order: Order) -> Result<(i32, Bytes<u32>), Stop> {
        layer.u8(&DATA_FLAG)?;
        order.read::<u64>(layer, &SECONDS)?;
        order.read::<u32>(layer, &MICROSECONDS)?;
        let status = order.i32(layer, &STATUS)?;
        let length = order.read(layer, &URB_LENGTH)?;
        order.read::<u32>(layer, &DATA_LENGTH)?;
        Ok((status, Bytes::new(length)))
    }

    /// The order of the numbers, told by the bus.
    fn order(layer: &Layer<'_, '_>) -> Order {
        match layer.rest().get(BUS_AT..) {
            Some([0, 1..=u8::MAX, ..]) => Order::Big,
            _ => Order::Little,
        }
    }

    /// The next byte as the phase, a letter.
    fn phase(layer: &mut Layer<'_, '_>) -> Result<UsbPhase, Stop> {
        let [letter] = layer.take()?;
        let (phase, name) = match letter {
            b'S' => (UsbPhase::Submit, "S"),
            b'C' => (UsbPhase::Complete, "C"),
            b'E' => (UsbPhase::Refused, "E"),
            _ => return Err(unknown(layer)),
        };
        layer.tell(&PHASE, 1, Value::Text(name));
        Ok(phase)
    }

    /// The next 8 bytes: the request of a control transfer that has one, else how many isochronous packets the transfer is.
    fn request(layer: &mut Layer<'_, '_>, order: Order, (kind, has_setup): (UsbTransfer, bool)) -> Result<(Option<UsbSetup>, Count<Item, u32>), Stop> {
        if kind == UsbTransfer::Isochronous {
            order.read::<u32>(layer, &ERRORS)?;
            return Ok((None, Count::new(order.read::<u32>(layer, &PACKETS)?)));
        }
        if kind == UsbTransfer::Control && has_setup {
            return Ok((Some(setup(layer)?), Count::new(0)));
        }
        layer.bytes(8)?;
        Ok((None, Count::new(0)))
    }

    /// The 16 bytes more of the long header; gives how many descriptors follow it.
    fn extension(layer: &mut Layer<'_, '_>, order: Order) -> Result<Count<Item, u32>, Stop> {
        order.read::<u32>(layer, &INTERVAL)?;
        order.read::<u32>(layer, &START_FRAME)?;
        order.read::<u32>(layer, &FLAGS)?;
        order.read::<u32>(layer, &DESCRIPTORS).map(Count::new)
    }

    /// The `count` descriptors of isochronous packets, before their data.
    fn descriptors(layer: &mut Layer<'_, '_>, order: Order, count: Count<Item, u32>) -> Result<(), Stop> {
        if count > DESCRIPTORS_MAX {
            return Err(layer.stop(TroubleKind::Value, layer.at()));
        }
        for _ in 0..count.get() {
            layer.group(&PACKET, 0, Value::Group);
            let read = descriptor(layer, order);
            layer.end_group();
            read?;
        }
        Ok(())
    }

    /// One descriptor, whose last 4 bytes are padding.
    fn descriptor(layer: &mut Layer<'_, '_>, order: Order) -> Result<(), Stop> {
        const { assert!(DESCRIPTOR == 4 * 4, "three numbers and the padding") };
        order.i32(layer, &PACKET_STATUS)?;
        order.read::<u32>(layer, &PACKET_OFFSET)?;
        order.read::<u32>(layer, &PACKET_LENGTH)?;
        layer.bytes(4)?;
        Ok(())
    }
}

/// The header of USBPcap: 27 bytes, and more by the kind of the transfer. It says its own length.
mod usbpcap {
    use super::{
        BUS, DATA_LENGTH, DEVICE, Order, PACKET, PACKET_LENGTH, PACKET_OFFSET, PHASE, TRANSFER, endpoint, kind, setup, unknown,
    };
    use crate::{Field, Layer, Stop, Value, ValueKind};
    use sw_net_items::TroubleKind;
    use sw_usb_items::{Usb, UsbEndpoint, UsbPhase, UsbSetup, UsbStatus, UsbTransfer};
    use ww_si::units::Item;
    use ww_si::{Bytes, Count};

    /// The bit of the info that says the packet comes back from the bus.
    const BACK: u8 = 1;
    /// The stage of a control transfer that begins it, whose data begins with the request.
    const SETUP_STAGE: u8 = 0;
    /// Most isochronous packets of one transfer, as Windows allows.
    const PACKETS_MAX: Count<Item, u32> = Count::new(1_024);

    pub(super) static HEADER_LENGTH: Field = Field::new("usb.usbpcap_header_len", "Header length", ValueKind::Number);
    pub(super) static STATUS: Field = Field::new("usb.usbd_status", "Status", ValueKind::Hex);
    pub(super) static FUNCTION: Field = Field::new("usb.function", "Function", ValueKind::Hex);
    pub(super) static INFO: Field = Field::new("usb.irp_info", "Comes from the bus", ValueKind::Flag);
    pub(super) static STAGE: Field = Field::new("usb.control_stage", "Stage of the control transfer", ValueKind::Number);
    pub(super) static START_FRAME: Field = Field::new("usb.win32.iso_frame", "First frame of the bus", ValueKind::Number);
    pub(super) static PACKETS: Field = Field::new("usb.win32.iso_num_packets", "Isochronous packets", ValueKind::Number);
    pub(super) static ERRORS: Field = Field::new("usb.win32.iso_error_count", "Packets with an error", ValueKind::Number);
    pub(super) static PACKET_STATUS: Field = Field::new("usb.win32.iso_status", "Status", ValueKind::Hex);

    /// Reads the header, and the request where the data begins with one.
    pub(super) fn header(layer: &mut Layer<'_, '_>) -> Result<Usb, Stop> {
        let order = Order::Little;
        let from = layer.at();
        let end = from + usize::from(order.read::<u16>(layer, &HEADER_LENGTH)?);
        let transfer = order.read::<u64>(layer, &TRANSFER)?;
        let status = order.read::<u32>(layer, &STATUS)?;
        order.read::<u16>(layer, &FUNCTION)?;
        let (phase, kind, endpoint) = event(layer, order)?;
        let length = order.read::<u32>(layer, &DATA_LENGTH)?;
        let setup = more(layer, kind, end)?;
        // the request is no data of the transfer
        let length = length.saturating_sub(if setup.is_some() { 8 } else { 0 });
        Ok(Usb {
            frame: layer.number(),
            transfer,
            phase,
            kind,
            endpoint,
            length: Bytes::new(length),
            status: (phase != UsbPhase::Submit).then_some(UsbStatus::Windows(status)),
            setup,
        })
    }

    /// What happened: the phase, and which kind of transfer with whom.
    fn event(layer: &mut Layer<'_, '_>, order: Order) -> Result<(UsbPhase, UsbTransfer, UsbEndpoint), Stop> {
        let phase = phase(layer)?;
        let bus = order.read(layer, &BUS)?;
        let device = order.read(layer, &DEVICE)?;
        let (number, is_in) = endpoint(layer)?;
        let kind = kind(layer)?.ok_or_else(|| unknown(layer))?;
        Ok((phase, kind, UsbEndpoint { bus, device, number, is_in }))
    }

    /// The next byte as the phase: a packet goes to the bus or comes back.
    fn phase(layer: &mut Layer<'_, '_>) -> Result<UsbPhase, Stop> {
        let [info] = layer.take()?;
        let is_back = info & BACK != 0;
        layer.tell(&INFO, 1, Value::Flag(is_back));
        layer.tell(&PHASE, 1, Value::Text(if is_back { "C" } else { "S" }));
        Ok(if is_back { UsbPhase::Complete } else { UsbPhase::Submit })
    }

    /// What a transfer of `kind` has more, up to the header's `end`, and the request behind it.
    fn more(layer: &mut Layer<'_, '_>, kind: UsbTransfer, end: usize) -> Result<Option<UsbSetup>, Stop> {
        let is_begin = match kind {
            UsbTransfer::Control => layer.u8(&STAGE)? == SETUP_STAGE,
            UsbTransfer::Isochronous => {
                packets(layer)?;
                false
            }
            _ => false,
        };
        // what a later version adds to the header is passed over
        let left = end.checked_sub(layer.at()).ok_or_else(|| layer.stop(TroubleKind::Length, layer.at()))?;
        layer.bytes(left)?;
        if is_begin { setup(layer).map(Some) } else { Ok(None) }
    }

    /// The packets of an isochronous transfer.
    fn packets(layer: &mut Layer<'_, '_>) -> Result<(), Stop> {
        let order = Order::Little;
        order.read::<u32>(layer, &START_FRAME)?;
        let count = Count::new(order.read::<u32>(layer, &PACKETS)?);
        order.read::<u32>(layer, &ERRORS)?;
        if count > PACKETS_MAX {
            return Err(layer.stop(TroubleKind::Value, layer.at()));
        }
        for _ in 0..count.get() {
            layer.group(&PACKET, 0, Value::Group);
            let read = packet(layer);
            layer.end_group();
            read?;
        }
        Ok(())
    }

    /// One packet of an isochronous transfer.
    fn packet(layer: &mut Layer<'_, '_>) -> Result<(), Stop> {
        let order = Order::Little;
        order.read::<u32>(layer, &PACKET_OFFSET)?;
        order.read::<u32>(layer, &PACKET_LENGTH)?;
        order.read::<u32>(layer, &PACKET_STATUS)?;
        Ok(())
    }
}
