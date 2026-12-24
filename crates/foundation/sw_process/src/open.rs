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
}

impl fmt::Display for OpenPart {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Files => "files",
            Self::Network => "the network",
            Self::Programs => "other programs",
        })
    }
}

/// What this system does not close to a program that calls [confine](crate::confine), each part once. Empty on a Linux
/// whose kernel has all that is asked for; Windows and macOS close none.
#[must_use]
pub fn stays_open() -> Vec<OpenPart> {
    #[cfg(target_os = "linux")]
    {
        let open = eventfull_module_host::stays_open(&nothing()).into_iter().filter_map(part);
        let parts: std::collections::BTreeSet<_> = open.collect();
        parts.into_iter().collect()
    }
    #[cfg(not(target_os = "linux"))]
    {
        vec![OpenPart::Files, OpenPart::Network, OpenPart::Programs]
    }
}

/// What a program may reach that reads its input, writes its output and needs nothing else. Its memory it
/// limits later.
#[cfg(unix)]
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
#[cfg(target_os = "linux")]
fn part(open: eventfull_module_host::OpenPart) -> Option<OpenPart> {
    use eventfull_module_host::OpenPart as Open;
    match open {
        // names, sizes and times of files, not their contents: no system closes that. The program limits its memory
        // itself, once its threads run. And only one that may become another program outlives the app.
        Open::FileDetails | Open::Memory | Open::OutlivesApp => None,
        Open::ReadFiles | Open::WriteFiles | Open::FileModes | Open::Devices | Open::Gpu | Open::Disk => Some(OpenPart::Files),
        Open::Tcp | Open::Udp | Open::OtherNetwork | Open::LocalSockets => Some(OpenPart::Network),
        // and what a newer version adds: better named roughly than kept quiet
        _ => Some(OpenPart::Programs),
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use eventfull_module_host::OpenPart as Open;

    #[test]
    fn a_part_is_named_by_what_the_person_knows_it_as() {
        assert_eq!(part(Open::WriteFiles), Some(OpenPart::Files));
        assert_eq!(part(Open::LocalSockets), Some(OpenPart::Network));
        assert_eq!(part(Open::Signals), Some(OpenPart::Programs));
        assert_eq!((part(Open::FileDetails), part(Open::Memory)), (None, None), "no word on these");
    }
}
