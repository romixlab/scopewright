//! The abilities of the app, a row for each `agents` block of `features/`. Written by `tests/it/table.rs`; do not edit.

use crate::ability::Ability;

/// The abilities, in the order of the features.
pub(crate) const ABILITIES: &[Ability] = &[
    Ability { feature: "CAN-1", area: "can", can: "Record a bus, each frame an event that can be read by identifier, data or time.", reach: &["capture.record", "capture.items"], lacks: Some("It reads J1939 and CANopen only as far as a DBC file names their signals."), words: &["id", "arbitration", "traffic"] },
    Ability { feature: "CAN-2", area: "can", can: "Keep the frames of a bus with identifiers in a range as a lane of their own.", reach: &["session.analyses.start#Filter"], lacks: None, words: &["id", "filter", "select"] },
    Ability { feature: "CAN-3", area: "can", can: "Write the frames of buses as a candump, Vector ASC or pcapng log that other programs open.", reach: &["session.exports"], lacks: None, words: &["export", "save", "replay"] },
    Ability { feature: "CAN-5", area: "can", can: "Show a bus as a table, a row per identifier with count, period and last data.", reach: &["layouts.open_widget#can-bus"], lacks: Some("Only the person's hand filters and sorts that table, and it does not show the errors of the bus."), words: &["id", "panel", "monitor", "filter", "sort"] },
    Ability { feature: "CAN-6", area: "can", can: "Turn frames into messages and signals by a DBC file, chosen signals as lanes.", reach: &["session.can.dbc", "session.can.attach_dbc"], lacks: None, words: &["J1939", "decode", "speed"] },
    Ability { feature: "CAN-7", area: "can", can: "Send a frame on a bus once or on a timer, which may ask the person first.", reach: &["session.can.send", "session.can.send_every"], lacks: None, words: &["transmit", "write", "periodic", "cyclic"] },
    Ability { feature: "CAN-8", area: "can", can: "Open a candump, Vector ASC or pcapng log as a track of frames for each bus.", reach: &["session.tapes.open_file"], lacks: None, words: &["import", "load"] },
    Ability { feature: "CAN-9", area: "can", can: "Show lost frames as a gap, and a bus's errors and state as lanes where the device offers them.", reach: &["capture.record"], lacks: None, words: &["bus off", "passive", "warning", "counter"] },
];
