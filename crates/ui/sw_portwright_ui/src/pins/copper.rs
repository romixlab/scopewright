//! The copper of the board that carries VBUS and USB: what the dongle's switches let through, seen on the board.

use crate::board::{HEADER, contact_tone, plug_tone};
use sw_portwright::pins::Pins;
use ve_device::Copper;

/// How wide the copper of VBUS is drawn, points.
const POWER: f32 = 3.6;
/// How wide the copper to the header's VBUS pin is drawn, points.
const HEADER_POWER: f32 = 2.2;
/// How wide one line of USB is drawn, points.
const LINE: f32 = 1.2;

// Every path is in millimetres on the board and runs between the parts.
/// VBUS from the receptacle along the lower edge to the plug's switch.
const VBUS_IN: [[f32; 2]; 4] = [[46.5, 22.0], [45.25, 22.0], [45.25, 31.0], [20.75, 31.0]];
/// From the plug's switch to the shunt of the meter.
const VBUS_SWITCHED: [[f32; 2]; 3] = [[17.375, 31.0], [6.25, 31.0], [6.25, 28.875]];
/// From the shunt to the plug.
const VBUS_OUT: [[f32; 2]; 3] = [[6.25, 25.75], [6.25, 22.5], [7.25, 22.5]];
/// VBUS up to the header's switch.
const HEADER_IN: [[f32; 2]; 3] = [[45.25, 22.0], [45.25, 5.5], [50.5, 5.5]];
/// From the header's switch to its pin VB.
const HEADER_OUT: [[f32; 2]; 4] = [[51.8, 3.9], [51.8, 3.4], [47.2, 3.4], [47.2, 2.667]];
/// The two lines of USB from the receptacle to the hub.
const COMPUTER_USB: [[[f32; 2]; 2]; 2] = [[[46.25, 18.375], [37.875, 18.375]], [[46.25, 19.0], [37.875, 19.0]]];
/// From the hub to the switch of the plug's data lines.
const HUB_USB: [[[f32; 2]; 6]; 2] = [
    [
        [31.625, 20.75],
        [30.5, 20.75],
        [30.5, 26.0],
        [13.75, 26.0],
        [13.75, 24.5],
        [12.75, 24.5],
    ],
    [
        [31.625, 21.375],
        [29.875, 21.375],
        [29.875, 25.375],
        [14.375, 25.375],
        [14.375, 23.875],
        [12.75, 23.875],
    ],
];
/// From that switch to the plug.
const PLUG_USB: [[[f32; 2]; 4]; 2] = [
    [[10.375, 23.875], [9.0, 23.875], [9.0, 19.125], [7.5, 19.125]],
    [[10.375, 24.5], [8.375, 24.5], [8.375, 19.75], [7.5, 19.75]],
];

/// VBUS and USB, each piece in the tone of the contact it leads to. The receptacle's side is live whenever the dongle
/// answers; what lies behind a switch follows the switch.
pub(super) fn power_and_data(pins: &Pins) -> [Copper<'static>; 11] {
    let supply = contact_tone(pins, "J401", "A4");
    let computer = contact_tone(pins, "J401", "A6");
    let (vbus, data) = (plug_tone(pins, "A4"), plug_tone(pins, "A6"));
    let header = contact_tone(pins, HEADER, "10");
    let [computer_plus, computer_minus] = &COMPUTER_USB;
    let [hub_plus, hub_minus] = &HUB_USB;
    let [plug_plus, plug_minus] = &PLUG_USB;
    [
        Copper { path: &VBUS_IN, tone: supply, width: POWER },
        Copper { path: &VBUS_SWITCHED, tone: vbus, width: POWER },
        Copper { path: &VBUS_OUT, tone: vbus, width: POWER },
        Copper { path: &HEADER_IN, tone: supply, width: HEADER_POWER },
        Copper { path: &HEADER_OUT, tone: header, width: HEADER_POWER },
        Copper { path: computer_plus, tone: computer, width: LINE },
        Copper { path: computer_minus, tone: computer, width: LINE },
        Copper { path: hub_plus, tone: computer, width: LINE },
        Copper { path: hub_minus, tone: computer, width: LINE },
        Copper { path: plug_plus, tone: data, width: LINE },
        Copper { path: plug_minus, tone: data, width: LINE },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use portwright_api::{DataPath, VbusState};
    use ve_device::{BandTone, Kind};

    fn tone(pins: &Pins, path: &[[f32; 2]]) -> Option<BandTone> {
        power_and_data(pins).iter().find(|copper| copper.path == path).map(|copper| copper.tone)
    }

    #[test]
    fn copper_behind_a_switch_is_lit_by_that_switch() {
        let mut pins = Pins {
            vbus: Some(VbusState::Off),
            data: Some(DataPath::Cut),
            ..Pins::default()
        };
        assert_eq!(tone(&pins, &VBUS_IN), Some(BandTone::On));
        assert_eq!(tone(&pins, &VBUS_OUT), Some(BandTone::Off));
        assert_eq!(tone(&pins, &PLUG_USB[0]), Some(BandTone::Off));
        pins.vbus = Some(VbusState::On);
        pins.data = Some(DataPath::Connected);
        assert_eq!(tone(&pins, &VBUS_OUT), Some(BandTone::On));
        assert_eq!(tone(&pins, &HEADER_OUT), Some(BandTone::Off));
        assert_eq!(tone(&pins, &PLUG_USB[0]), Some(BandTone::Kind(Kind::Data)));
    }
}
