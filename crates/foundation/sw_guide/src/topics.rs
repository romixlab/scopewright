//! What an agent is told of Scopewright (AI-31): a text at the start and one per topic, read when a job needs it.
//!
//! The texts are the Markdown files `guide/*.md`. Each worked call in them is a fenced `json` block,
//! an object with a `tool` and its `arguments`; `sw_mcp`'s tests run every one. A string in capitals, `"TRACK"`, stands
//! for a value of an earlier answer.

/// What an agent is told when its session opens: what the app is, its tools and areas, its words, how values
/// are written, the first calls.
pub const START: &str = include_str!("../guide/start.md");

/// A topic of the guide.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Topic {
    /// Its name, as an agent asks for it.
    pub name: &'static str,
    /// What it tells, in one line.
    pub about: &'static str,
    /// Its text, in Markdown.
    pub text: &'static str,
}

/// The topics, the commonest job first.
pub const TOPICS: &[Topic] = &[
    Topic {
        name: "app",
        about: "what the app can do, area by area, how to tell whether it can do something, its settings",
        text: include_str!("../guide/app.md"),
    },
    Topic {
        name: "find",
        about: "find items in a recording by text or value, read them, measure a track",
        text: include_str!("../guide/find.md"),
    },
    Topic {
        name: "questions",
        about: "ask for statistics, a shape over time, a histogram, a spectrum, tones, a comparison, what a result was made from",
        text: include_str!("../guide/questions.md"),
    },
    Topic {
        name: "record",
        about: "record sources, watch the recording grow, stop it",
        text: include_str!("../guide/record.md"),
    },
    Topic {
        name: "devices",
        about: "list a device's commands, read and write properties, call methods, send bytes",
        text: include_str!("../guide/devices.md"),
    },
    Topic {
        name: "panels",
        about: "write, check, open, read and use a panel file: values, fields, switches, buttons and charts of devices and settings",
        text: include_str!("../guide/panels.md"),
    },
    Topic {
        name: "buses",
        about: "read and send on UART, I2C, SPI and pins, record a register, capture lines with a logic analyzer and decode them",
        text: include_str!("../guide/buses.md"),
    },
    Topic {
        name: "can",
        about: "record a CAN bus, find frames by identifier, keep a range as a lane, signals of a DBC file, send a frame",
        text: include_str!("../guide/can.md"),
    },
    Topic {
        name: "power",
        about: "measure current and voltage, switch the supply, the charge that flowed, when it was over a limit, USB PD",
        text: include_str!("../guide/power.md"),
    },
    Topic {
        name: "analyses",
        about: "open a sound file, start an analysis, follow its job, see the results and the decoders",
        text: include_str!("../guide/analyses.md"),
    },
    Topic {
        name: "sound",
        about: "what is this sound: its bursts and their statistics, tones over time, samples in Python, export to WAV, FLAC, NumPy, CSV",
        text: include_str!("../guide/sound.md"),
    },
    Topic {
        name: "scripts",
        about: "write a script, check it, run it, follow what it prints, stop it",
        text: include_str!("../guide/scripts.md"),
    },
    Topic {
        name: "timeline",
        about: "tie scripts to places of the timeline: play over them, bench run, checks, triggers",
        text: include_str!("../guide/timeline.md"),
    },
    Topic {
        name: "tracks",
        about: "make tracks from a script: series of samples, events; write an analysis or a decoder",
        text: include_str!("../guide/tracks.md"),
    },
    Topic {
        name: "views",
        about: "link to a place, mark it, comment on it, open a view beside your tile",
        text: include_str!("../guide/views.md"),
    },
    Topic {
        name: "tiles",
        about: "see where the tiles are and how large, move, resize, enlarge, pop out, undo",
        text: include_str!("../guide/tiles.md"),
    },
    Topic {
        name: "film",
        about: "film what the app shows, draw a film of recorded time, look at it as one picture",
        text: include_str!("../guide/film.md"),
    },
    Topic {
        name: "charts",
        about: "draw a chart of numbers for a report: Bode plot, fit, eye, spectrum; read margins, peaks, errors",
        text: include_str!("../guide/charts.md"),
    },
    Topic {
        name: "chart-tiles",
        about: "open a chart in the app, of recorded tracks or a table: bus load, ladder, eye, fit; read it, change it",
        text: include_str!("../guide/chart-tiles.md"),
    },
    Topic {
        name: "network",
        about: "open a pcap or pcapng capture, filter its packets, read one packet in full, list its connections",
        text: include_str!("../guide/network.md"),
    },
    Topic {
        name: "cameras",
        about: "record a camera, read when its frames came, step from frame to frame, open its view, ask to see the frames",
        text: include_str!("../guide/cameras.md"),
    },
    Topic {
        name: "robots",
        about: "bind the joints of a robot file to tracks, find track, sign, ratio and zero from a move, the pose at a time",
        text: include_str!("../guide/robots.md"),
    },
    Topic {
        name: "data",
        about: "keep results as a table of the project with units, add rows, read tables page by page",
        text: include_str!("../guide/data.md"),
    },
    Topic {
        name: "steps",
        about: "list the steps and readers for tables, try a step on numbers of your own",
        text: include_str!("../guide/steps.md"),
    },
    Topic {
        name: "streams",
        about: "take a stream's items without a loss, feed a sink",
        text: include_str!("../guide/streams.md"),
    },
    Topic {
        name: "modules",
        about: "which programs add readers, formats, steps and decoders, how to use one, how to write one",
        text: include_str!("../guide/modules.md"),
    },
    Topic {
        name: "project",
        about: "what is open, save it, undo, settings of the project, open a second one, close it",
        text: include_str!("../guide/project.md"),
    },
    Topic {
        name: "report",
        about: "the app itself misbehaves: what to rule out first, fill in a bug report for the person",
        text: include_str!("../guide/report.md"),
    },
];

/// The topic called `name`.
pub fn topic(name: &str) -> Option<&'static Topic> {
    TOPICS.iter().find(|topic| topic.name == name)
}
