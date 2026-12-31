//! The header of a USB packet.

use super::{Told, WELL, WRONG, described, integer};
use sw_describe::{Description, FieldDef, FieldValue, Holds, Linked};
use sw_usb_items::{ITEMS_CRATE, USB_PATH, Usb};
use ww_api::prelude::DeserializeShrinkWrap as _;

inventory::submit!(Linked { make: || TOLD.linked() });

const TOLD: Told = Told {
    krate: ITEMS_CRATE,
    path: USB_PATH,
    holds: Holds {
        text: "USB packets",
        hover: "What the system says of each USB packet: its device, its transfer and how it ended.",
    },
    fields: &[
        FieldDef::integer("frame", ""),
        FieldDef::text("endpoint"),
        FieldDef::text("direction"),
        FieldDef::text("kind"),
        FieldDef::text("phase"),
        FieldDef::integer("length", "B"),
        FieldDef::text("status"),
        FieldDef::text("request"),
        FieldDef::integer("value", ""),
        FieldDef::integer("index", ""),
        FieldDef::text("transfer"),
    ],
    about: &[
        ("frame", "The number of the frame it is in."),
        (
            "endpoint",
            "The bus, the address of the device on it, and the number of the endpoint in the device.",
        ),
        ("direction", "Out goes to the device, in comes from it."),
        ("kind", "The kind of the transfer: control, bulk, interrupt or isochronous."),
        ("phase", "Submit as a program hands the transfer over, complete as it is over."),
        ("length", "The data asked for in a submit, the data that went over in a complete."),
        ("status", "How the transfer ended, in the words of the system."),
        ("request", "The request of a control transfer."),
        ("value", "The value of the request (wValue)."),
        ("index", "The index of the request (wIndex), often an interface or an endpoint."),
        ("transfer", "The number of the transfer, the same in its submit and its complete."),
    ],
    tell,
    row: None,
};

fn tell(payload: &[u8]) -> Option<Description> {
    let packet = Usb::from_ww_bytes(payload).ok()?;
    let direction = if packet.endpoint.is_in { "in" } else { "out" };
    let failed = packet.status.filter(|status| !status.is_well());
    let length = packet.length.get();
    let what = packet.setup.map_or_else(|| packet.kind.to_string(), |setup| setup.to_string());
    let mut line = format!("{} {direction} {what}, {}, {length} B", packet.endpoint, packet.phase);
    if let Some(status) = failed {
        line = format!("{line}, {status}");
    }
    let mut fields = vec![
        ("frame", integer(packet.frame.get(), "")),
        ("endpoint", FieldValue::Text(packet.endpoint.to_string())),
        ("direction", FieldValue::Text(direction.to_owned())),
        ("kind", FieldValue::Text(packet.kind.to_string())),
        ("phase", FieldValue::Text(packet.phase.to_string())),
        ("length", integer(length.into(), "B")),
    ];
    fields.extend(packet.status.map(|status| ("status", FieldValue::Text(status.to_string()))));
    if let Some(setup) = packet.setup {
        fields.push(("request", FieldValue::Text(setup.to_string())));
        fields.push(("value", integer(setup.value.into(), "")));
        fields.push(("index", integer(setup.index.into(), "")));
    }
    fields.push(("transfer", FieldValue::Text(format!("0x{:x}", packet.transfer))));
    let class = if failed.is_some() { WRONG } else { WELL };
    Some(described((line, "USB".to_owned(), class), "USB packet", fields))
}

#[cfg(test)]
mod tests {
    use super::{TOLD, tell};
    use sw_net_items::FrameNumber;
    use sw_usb_items::{Usb, UsbEndpoint, UsbPhase, UsbSetup, UsbStatus, UsbTransfer};
    use ww_api::prelude::SerializeShrinkWrap as _;
    use ww_si::Bytes;

    fn line(packet: &Usb) -> String {
        let mut buffer = [0; 128];
        let told = tell(packet.to_ww_bytes(&mut buffer).expect("a packet")).expect("told");
        assert!(
            told.fields().iter().all(|field| TOLD.fields.iter().any(|def| def.takes(field))),
            "{:?}",
            told.fields()
        );
        told.line
    }

    #[test]
    fn a_packet_is_told_by_its_request_and_how_it_ended() {
        let submit = Usb {
            frame: FrameNumber::try_new(7).expect("from 1"),
            transfer: 0xffff_8880_0000_1000,
            phase: UsbPhase::Submit,
            kind: UsbTransfer::Control,
            endpoint: UsbEndpoint { bus: 1, device: 5, number: 0, is_in: true },
            length: Bytes::new(18),
            status: None,
            setup: Some(UsbSetup::from_bytes([0x80, 6, 0, 1, 0, 0, 18, 0])),
        };
        assert_eq!(line(&submit), "1.5.0 in GET_DESCRIPTOR device, submit, 18 B");
        let stalled = Usb {
            phase: UsbPhase::Complete,
            length: Bytes::new(0),
            status: Some(UsbStatus::Linux(-32)),
            setup: None,
            ..submit
        };
        assert_eq!(line(&stalled), "1.5.0 in control, complete, 0 B, stalled (EPIPE)");
    }
}
