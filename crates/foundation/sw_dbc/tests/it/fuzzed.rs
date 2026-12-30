//! Any bytes as a DBC file, for the fuzz target `dbc` and the replay of its corpus.

use sw_dbc::{Database, LABELS_MAX, MESSAGES_MAX, PROBLEMS_MAX, RANGES_MAX, parse};
use sw_items::can::CAN_SIGNALS_MAX;

/// Reads `file`, then every signal of every message out of frames with nothing and with everything set.
///
/// # Panics
///
/// When a list outgrows its limit or a signal does not lie in its message: what the fuzzer looks for.
pub fn read(file: &[u8]) -> Database {
    let database = parse(file);
    assert!(database.problems.len() <= PROBLEMS_MAX, "too many problems kept");
    assert!(database.messages.len() <= MESSAGES_MAX, "too many messages");
    for message in database.messages.values() {
        assert!(message.signals.len() <= CAN_SIGNALS_MAX, "too many signals of {}", message.name);
        for data in [[0x00; 64], [0xFF; 64]] {
            let data = &data[..usize::from(message.length.get())];
            assert!(message.picked(data).count() <= message.signals.len(), "a signal picked twice");
            for signal in &message.signals {
                assert!(signal.labels.len() <= LABELS_MAX, "too many labels of {}", signal.name);
                let ranges = signal.multiplex.by.as_ref().map_or(0, |by| by.values.len());
                assert!(ranges <= RANGES_MAX, "too many ranges of {}", signal.name);
                let raw = signal.raw(data).expect("a signal lies in its message");
                let _told = (signal.value(raw), signal.label(raw), signal.is_outside(0.0));
            }
        }
    }
    database
}
