//! What the app can do, a line each, and the areas those lines are told in.

/// The [`Ability::reach`] of what only a person's hand does in the window.
pub const WINDOW: &str = "window";

/// One thing the app can do today, as the `agents` block of its feature file says it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ability {
    /// The feature whose file says it, such as `CAN-6`.
    pub feature: &'static str,
    /// The [Area] it is told in, by name.
    pub area: &'static str,
    /// One sentence that starts with a verb.
    pub can: &'static str,
    /// How it is reached: a command or a prefix of commands, with `#Variant` where one variant does it, a call of the
    /// command line (`scopewright export`), or [WINDOW].
    pub reach: &'static [&'static str],
    /// One sentence on a part that a reader would otherwise take for granted.
    pub lacks: Option<&'static str>,
    /// Other words a person may use for it.
    pub words: &'static [&'static str],
}

impl Ability {
    /// Whether no command does it, only a person's hand.
    pub(crate) fn is_by_hand(&self) -> bool {
        self.reach.iter().all(|reach| *reach == WINDOW)
    }

    /// Its line in a list, without a line end.
    pub(crate) fn line(&self) -> String {
        let mut line = String::from(if self.is_by_hand() { "- Window only: " } else { "- " });
        line.push_str(self.can);
        let commands: Vec<String> = self.reach.iter().filter(|reach| **reach != WINDOW).map(|reach| told(reach)).collect();
        if !commands.is_empty() {
            line.push(' ');
            line.push_str(&commands.join(", "));
            if self.reach.contains(&WINDOW) {
                line.push_str(", in part by hand in the window");
            }
        }
        if let Some(lacks) = self.lacks {
            line.push_str(if commands.is_empty() { " " } else { ". " });
            line.push_str(lacks);
        }
        line
    }
}

/// A `reach` as it is shown: a variant stands behind its command, `` `session.analyses.start` (`Filter`) ``.
fn told(reach: &str) -> String {
    match reach.split_once('#') {
        Some((command, variant)) => format!("`{command}` (`{variant}`)"),
        None => format!("`{reach}`"),
    }
}

/// A part of the app, as an agent asks for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Area {
    /// Its name, one lower-case word.
    pub name: &'static str,
    /// What it holds, in a few words.
    pub about: &'static str,
    /// The topics with worked calls for it, the first one first to read.
    pub topics: &'static [&'static str],
}

/// The areas, in the order they are told. A feature file names one of them; no other is known.
pub const AREAS: &[Area] = &[
    Area {
        name: "record",
        about: "sources, runs and tapes",
        topics: &["record"],
    },
    Area {
        name: "buses",
        about: "UART, I2C, SPI, GPIO, logic lines",
        topics: &["buses", "devices", "record", "streams"],
    },
    Area {
        name: "can",
        about: "CAN buses and logs",
        topics: &["can", "analyses", "record", "find"],
    },
    Area {
        name: "power",
        about: "voltage, current, USB PD, ADC",
        topics: &["power", "devices", "record"],
    },
    Area {
        name: "network",
        about: "packets and connections",
        topics: &["network"],
    },
    Area {
        name: "sound",
        about: "sound files and inputs",
        topics: &["sound"],
    },
    Area {
        name: "read",
        about: "search, measure, compare",
        topics: &["find", "questions"],
    },
    Area {
        name: "analyse",
        about: "rate, filter, spectrogram, decoders",
        topics: &["analyses", "tracks"],
    },
    Area {
        name: "views",
        about: "tiles, links, comments, films",
        topics: &["views", "tiles", "film", "cameras"],
    },
    Area {
        name: "charts",
        about: "charts for a report or in a tile",
        topics: &["charts", "chart-tiles"],
    },
    Area {
        name: "data",
        about: "tables, steps, files kept in the project",
        topics: &["data", "steps"],
    },
    Area {
        name: "robots",
        about: "a robot file moved by tracks",
        topics: &["robots"],
    },
    Area {
        name: "scripts",
        about: "scripts, checks, triggers",
        topics: &["scripts", "timeline", "tracks"],
    },
    Area {
        name: "modules",
        about: "programs that add readers, formats, steps",
        topics: &["modules", "steps"],
    },
    Area {
        name: "devices",
        about: "find, name, connect, update, command",
        topics: &["devices", "panels", "streams"],
    },
    Area {
        name: "files",
        about: "file formats to open and to export",
        topics: &["data", "report", "network"],
    },
    Area {
        name: "project",
        about: "projects, undo, settings, the app itself",
        topics: &["project", "app", "report"],
    },
    Area {
        name: "agents",
        about: "who may do what, what asks the person",
        topics: &["app"],
    },
];
