//! The File menu's actions that open and import files.

use ve_basics::actions::Action;

/// The File menu's Open: a project, asked for in a dialog.
pub const OPEN: &str = "session.tapes.open_file";
/// The File, Import menu's Any file…: files of any kind an importer reads, asked for in one dialog.
pub const IMPORT_ANY: &str = "session.import_any";
/// The File, Import menu's Audio…: a sound file, asked for in a dialog.
pub const IMPORT_AUDIO: &str = "session.import_audio";
/// The File, Import menu's Data file…: a file with tables for the project's data (DATA-6), asked for in a dialog.
pub const IMPORT_DATA: &str = "data.import_file";
/// The File, Import menu's pcap…: a network capture (NET-2), asked for in a dialog.
pub const IMPORT_PCAP: &str = "session.import_pcap";

/// The File, Import menu's Robot or mesh…: a robot with its meshes, or one mesh (FILE-32), asked for in a dialog.
pub const IMPORT_MODEL: &str = "poses.import_file";

/// The File menu's Open, and its Import submenu.
pub fn actions() -> [Action; 6] {
    [
        Action::new(OPEN, "Open file")
            .group("File")
            .order(10)
            .keys(&["Ctrl+O"])
            .help("Open a project (.wwt) as the session, or look at a saved bug report (.zip): pick it in a dialog"),
        Action::new(IMPORT_ANY, "Any file…")
            .group("File/Import")
            .order(11)
            .help("Import files of any kind: sounds, captures, tables and what a module reads. Each goes to the importer that reads it"),
        Action::new(IMPORT_AUDIO, "Audio…")
            .group("File/Import")
            .order(12)
            .help("Import a sound file (WAV, FLAC, Ogg, Opus, MP3, M4A, AIFF, CAF, W64) as a track of the session: pick it in a dialog"),
        Action::new(IMPORT_DATA, "Data file…")
            .group("File/Import")
            .order(15)
            .help("Import tables from one file or many (CSV, or what a reader takes) into the project's data: pick them in a dialog"),
        Action::new(IMPORT_MODEL, "Robot or mesh…")
            .group("File/Import")
            .order(18)
            .help("Import a robot (URDF, SDF, MJCF) with the meshes it names, or one mesh, into the project: pick its file in a dialog"),
        Action::new(IMPORT_PCAP, "pcap…")
            .group("File/Import")
            .order(13)
            .help("Import a network capture (pcap, pcapng) with its packets on the timeline: pick it in a dialog"),
    ]
}
