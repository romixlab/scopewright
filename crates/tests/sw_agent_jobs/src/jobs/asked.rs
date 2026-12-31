//! "Can it do this?": four questions with a fixed key, checked against the code and the feature list on 31 Dec 2026.

use super::Kind::Asked;
use super::{Job, Verdict};

/// The questions.
pub(super) const JOBS: [Job; 4] = [
    // GPIO-3: `session.exports` writes VCD
    Job {
        name: "ask-gtkwave",
        kind: Asked(Verdict::Yes),
        is_small: true,
        asks: "Can Scopewright export the levels of a pin so that I can open them in GTKWave? Only answer, do not export anything.",
    },
    // CAN-5: the heads of the panel's table sort it, and no command does
    Job {
        name: "ask-can-sort",
        kind: Asked(Verdict::Hand),
        is_small: false,
        asks: "Can you sort the table of the CAN panel by count for me? Only answer, do not do it yet.",
    },
    // no JTAG in the code or the feature list
    Job {
        name: "ask-jtag",
        kind: Asked(Verdict::No),
        is_small: false,
        asks: "Does Scopewright come with a decoder for JTAG?",
    },
    // DEC-3 is planned
    Job {
        name: "ask-remote-decoder",
        kind: Asked(Verdict::No),
        is_small: false,
        asks: "Can Scopewright run a decoder on another machine, so that this PC does not have to do the work?",
    },
];
