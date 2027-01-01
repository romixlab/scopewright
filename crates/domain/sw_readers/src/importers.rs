//! The importers of the app itself (FILE-26): the readers of [built_in](crate::built_in) as a person finds them in
//! File > Import and as `data.importers` lists them.
//!
//! A new one is a reader of the module and one row of [IMPORTERS]. The extensions of its files are those its reader gives.

use crate::{CAN_LOG, CSV, FST, GHW, LABSPEC, MCAP, PACKETS, SALEAE, SIGROK, SOUND, SOUND_RAW, VCD};

/// What an importer makes of a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Makes {
    /// Tracks on the timeline.
    Tracks,
    /// Tables in the project's data.
    Tables,
    /// Tracks and tables.
    Both,
}

/// An importer of the app itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OwnImporter {
    /// The id of its reader, which is also its own. It never changes.
    pub reader: &'static str,
    /// Its name for a person.
    pub name: &'static str,
    /// What it reads, in one line.
    pub about: &'static str,
    /// What it makes.
    pub makes: Makes,
    /// Whether it works in a browser too.
    pub is_on_page: bool,
}

/// The importers of the app, those that make tracks first.
pub const IMPORTERS: &[OwnImporter] = &[
    OwnImporter {
        reader: SOUND,
        name: "Audio",
        about: "Sound files (WAV, FLAC, Ogg, Opus, MP3, M4A, AIFF, CAF, W64), each as a track of the session",
        makes: Makes::Tracks,
        is_on_page: false,
    },
    OwnImporter {
        reader: PACKETS,
        name: "pcap",
        about: "A network capture (pcap, pcapng) with its packets on the timeline",
        makes: Makes::Tracks,
        is_on_page: false,
    },
    OwnImporter {
        reader: CAN_LOG,
        name: "CAN log",
        about: "A log of candump, a Vector ASC file or a capture of CAN frames, a track for each bus",
        makes: Makes::Tracks,
        is_on_page: false,
    },
    OwnImporter {
        reader: MCAP,
        name: "MCAP",
        about: "An MCAP file of Foxglove, ROS 2 or Rerun: its numbers, states, log lines and CAN frames, a group for each topic",
        makes: Makes::Tracks,
        is_on_page: false,
    },
    OwnImporter {
        reader: VCD,
        name: "VCD",
        about: "Waveforms of a simulation or a logic analyzer (VCD): each signal as a lane, a group for each scope",
        makes: Makes::Tracks,
        is_on_page: false,
    },
    OwnImporter {
        reader: FST,
        name: "FST",
        about: "Waveforms of a simulation (FST of GTKWave, Verilator and others): each signal as a lane, a group for each scope",
        makes: Makes::Tracks,
        is_on_page: false,
    },
    OwnImporter {
        reader: GHW,
        name: "GHW",
        about: "Waveforms of a VHDL simulation (GHW of GHDL): each signal as a lane, a group for each scope",
        makes: Makes::Tracks,
        is_on_page: false,
    },
    OwnImporter {
        reader: SIGROK,
        name: "sigrok",
        about: "A capture of sigrok or PulseView (.sr): its digital channels as a lane, its analog channels as curves",
        makes: Makes::Tracks,
        is_on_page: false,
    },
    OwnImporter {
        reader: SALEAE,
        name: "Saleae Logic 2",
        about: "Raw data exported from Saleae Logic 2 as Binary or CSV: digital channels as a lane, analog ones as curves",
        makes: Makes::Tracks,
        is_on_page: false,
    },
    OwnImporter {
        reader: SOUND_RAW,
        name: "Raw samples",
        about: "A file of nothing but samples as a track: rate, channels and kind of number are asked for",
        makes: Makes::Tracks,
        is_on_page: false,
    },
    OwnImporter {
        reader: CSV,
        name: "Data file",
        about: "Tables from one file or many (CSV, or what a reader takes) into the project's data",
        makes: Makes::Tables,
        is_on_page: true,
    },
    OwnImporter {
        reader: LABSPEC,
        name: "LabSpec spectrum",
        about: "A spectrum from an .ngs file of LabSpec, with its settings as conditions",
        makes: Makes::Tables,
        is_on_page: true,
    },
];

#[cfg(test)]
mod tests {
    use super::{IMPORTERS, Makes};
    use std::collections::BTreeSet;

    #[test]
    fn each_reader_of_the_app_is_one_importer() {
        let module = crate::built_in();
        let readers: BTreeSet<String> = module.readers().readers.iter().map(|info| info.id.clone()).collect();
        let importers: BTreeSet<String> = IMPORTERS.iter().map(|importer| importer.reader.to_owned()).collect();
        assert_eq!(importers, readers, "a new reader needs a row, and a row needs its reader");
        assert_eq!(IMPORTERS.len(), importers.len(), "no reader has two rows");
        let names: BTreeSet<&str> = IMPORTERS.iter().map(|importer| importer.name).collect();
        assert_eq!(names.len(), IMPORTERS.len(), "each has a name of its own");
        for info in &module.readers().readers {
            assert!(!info.extensions.is_empty(), "{} says which files are its own", info.id);
        }
    }

    #[test]
    fn those_that_make_tracks_stand_first() {
        let first_of_tables = IMPORTERS.iter().position(|importer| importer.makes != Makes::Tracks).expect("some make tables");
        assert!(IMPORTERS[first_of_tables..].iter().all(|importer| importer.makes != Makes::Tracks));
    }
}
