//! What a program that confined itself still reaches: each system closes another part.

use core::fmt;

/// Something a confined program still reaches with the person's own rights.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum OpenPart {
    /// The person's files and devices.
    Files,
    /// The internet, the local network and the sockets of other programs.
    Network,
    /// The person's other programs: starting, ending or slowing them.
    Programs,
    /// Files on drives that keep no permissions, such as most USB sticks.
    PlainDrives,
    /// What the programs of the desktop share.
    Desktop,
    /// Services of the system and of other programs that answer every confined program of Windows.
    Services,
}

impl fmt::Display for OpenPart {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Files => "files",
            Self::Network => "the network",
            Self::Programs => "other programs",
            Self::PlainDrives => "files on USB sticks and memory cards",
            Self::Desktop => "the clipboard and the screen",
            Self::Services => "some services of the system",
        })
    }
}

/// What this system does not close to a program that [start](crate::start) started, each part once.
///
/// The program calls [confine](crate::confine) first. Empty on a Linux whose kernel has all that is asked for. Windows keeps a
/// program from the person's files, the network and other programs, and leaves a few smaller ways; macOS closes none.
#[must_use]
pub fn stays_open() -> Vec<OpenPart> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        named(&eventfull_module_host::stays_open(&nothing()), cfg!(windows))
    }
    // a browser starts no program
    #[cfg(target_arch = "wasm32")]
    {
        vec![OpenPart::Files, OpenPart::Network, OpenPart::Programs]
    }
}

/// The parts that `open` belongs to, each once.
#[cfg(not(target_arch = "wasm32"))]
fn named(open: &[eventfull_module_host::OpenPart], is_windows: bool) -> Vec<OpenPart> {
    let mut parts: std::collections::BTreeSet<_> = open.iter().filter_map(|open| part(*open, is_windows)).collect();
    // all files are named already
    if parts.contains(&OpenPart::Files) {
        parts.remove(&OpenPart::PlainDrives);
    }
    parts.into_iter().collect()
}

/// What a program may reach that reads its input, writes its output and needs nothing else. Its memory it
/// limits later.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn nothing() -> eventfull_module_host::Confinement {
    eventfull_module_host::Confinement {
        memory: None,
        read: Vec::new(),
        write: Vec::new(),
        written: None,
        network: false,
        gpu: false,
        devices: Vec::new(),
    }
}

/// Which part `open` belongs to; `None` for what is not worth a word or does not hold here.
#[cfg(not(target_arch = "wasm32"))]
fn part(open: eventfull_module_host::OpenPart, is_windows: bool) -> Option<OpenPart> {
    use eventfull_module_host::OpenPart as Open;
    match open {
        // a small store of the container's own, not the person's files
        Open::Disk if is_windows => None,
        Open::Gpu if is_windows => Some(OpenPart::Desktop),
        Open::LocalSockets if is_windows => Some(OpenPart::Services),
        Open::PlainDrives => Some(OpenPart::PlainDrives),
        Open::Desktop => Some(OpenPart::Desktop),
        // names, sizes and times of files, not their contents: no system closes that. The program limits its memory
        // itself, once its threads run. And only one that may become another program outlives the app.
        Open::FileDetails | Open::Memory | Open::OutlivesApp => None,
        Open::ReadFiles | Open::WriteFiles | Open::FileModes | Open::Devices | Open::Gpu | Open::Disk => Some(OpenPart::Files),
        Open::Tcp | Open::Udp | Open::OtherNetwork | Open::LocalSockets => Some(OpenPart::Network),
        // and what a newer version adds: better named roughly than kept quiet
        _ => Some(OpenPart::Programs),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eventfull_module_host::OpenPart as Open;

    #[test]
    fn a_part_is_named_by_what_the_person_knows_it_as() {
        assert_eq!(part(Open::WriteFiles, false), Some(OpenPart::Files));
        assert_eq!(part(Open::LocalSockets, false), Some(OpenPart::Network));
        assert_eq!(part(Open::Signals, false), Some(OpenPart::Programs));
        assert_eq!((part(Open::FileDetails, false), part(Open::Memory, false)), (None, None), "no word on these");
    }
    #[test]
    fn windows_names_what_a_container_leaves_and_no_files() {
        let open = [
            Open::FileDetails,
            Open::LocalSockets,
            Open::Gpu,
            Open::Memory,
            Open::Disk,
            Open::PlainDrives,
            Open::Desktop,
        ];
        assert_eq!(named(&open, true), [OpenPart::PlainDrives, OpenPart::Desktop, OpenPart::Services]);
        let all = [Open::ReadFiles, Open::PlainDrives, Open::Tcp];
        assert_eq!(named(&all, false), [OpenPart::Files, OpenPart::Network], "all files are named once");
    }
}
