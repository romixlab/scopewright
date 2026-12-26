//! The program's side: it takes from itself what it does not need, before it reads anything of its host.

use core::fmt;
use std::io;
use ww_si::Bytes;

/// The program could not confine itself: it must not go on then.
#[derive(Debug)]
pub enum ConfineError {
    /// The system refused a limit, or did not say how much memory is in use.
    Limit(io::Error),
    /// The last argument is not the number of the host's process: [start](crate::start) did not start this program.
    NoHost,
    /// The host left more open for this process than its input, output and standard error.
    #[cfg(target_os = "linux")]
    Inherited(io::Error),
    /// The system refused what closes files, network and other programs, or the host has ended.
    #[cfg(unix)]
    System(eventfull_module_host::ConfineError),
}

impl fmt::Display for ConfineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Limit(error) => write!(f, "the process could not be limited: {error}"),
            Self::NoHost => f.write_str("the app starts this program, nobody else"),
            #[cfg(target_os = "linux")]
            Self::Inherited(error) => write!(f, "the process has files of the app: {error}"),
            #[cfg(unix)]
            Self::System(error) => write!(f, "the process could not be confined: {error}"),
        }
    }
}

impl core::error::Error for ConfineError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Limit(error) => Some(error),
            Self::NoHost => None,
            #[cfg(target_os = "linux")]
            Self::Inherited(error) => Some(error),
            #[cfg(unix)]
            Self::System(error) => Some(error),
        }
    }
}

/// Who holds this process to its memory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MemoryHeld {
    /// The limits this process set on itself.
    Itself,
    /// Its host: by the job object it put this process in, or by looking at its size now and then.
    Host,
}

/// This process after [confine].
#[derive(Debug)]
pub struct Confined {
    /// The system's count of this process's memory, opened while files could still be opened.
    #[cfg(target_os = "linux")]
    memory: std::fs::File,
}

/// Takes files, network, other programs and core dumps from this process, as far as the system can.
///
/// On Windows [start](crate::start) did that before the program ran, so nothing is left to do here.
/// [stays_open](crate::stays_open) says what the system cannot. Threads started later are confined too, those that run already
/// are not, so call it first. From here on the process also ends with its host.
///
/// # Errors
///
/// [ConfineError] when [start](crate::start) did not start this program, or the system has the means and refuses them.
pub fn confine() -> Result<Confined, ConfineError> {
    #[cfg(target_os = "linux")]
    crate::inherited::check().map_err(ConfineError::Inherited)?;
    #[cfg(target_os = "linux")]
    let memory = std::fs::File::open("/proc/self/statm").map_err(ConfineError::Limit)?;
    #[cfg(unix)]
    {
        let last = std::env::args_os().next_back();
        let host = last.and_then(|arg| arg.to_str()?.parse().ok()).ok_or(ConfineError::NoHost)?;
        eventfull_module_host::confine_self(&crate::open::nothing(), host).map_err(ConfineError::System)?;
    }
    Ok(Confined {
        #[cfg(target_os = "linux")]
        memory,
    })
}

impl Confined {
    /// Lets this process take `room` more memory than it has now; what goes past it fails to allocate, which ends the
    /// process. The stacks of threads count, so call it once they run.
    ///
    /// # Errors
    ///
    /// [ConfineError] when the system refuses.
    pub fn limit_memory(&self, room: Bytes<u64>) -> Result<MemoryHeld, ConfineError> {
        #[cfg(target_os = "linux")]
        {
            linux::limit(&self.memory, room).map_err(ConfineError::Limit)?;
            Ok(MemoryHeld::Itself)
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = room;
            Ok(MemoryHeld::Host)
        }
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use rustix::process::{Resource, Rlimit, setrlimit};
    use std::fs::File;
    use std::io;
    use std::os::unix::fs::FileExt as _;
    use ww_si::Bytes;

    /// Address space over the memory itself: what allocators reserve and never touch.
    const RESERVED_MAX: Bytes<u64> = Bytes::new(1 << 30);

    /// The address space is limited too: memory shared with nobody yet counts there alone.
    pub(super) fn limit(memory: &File, room: Bytes<u64>) -> io::Result<()> {
        let (space, data) = in_use(memory)?;
        let room = room.get();
        set(Resource::Data, data.saturating_add(room))?;
        set(Resource::As, space.saturating_add(room).saturating_add(RESERVED_MAX.get()))
    }

    fn set(of: Resource, bytes: u64) -> io::Result<()> {
        Ok(setrlimit(of, Rlimit { current: Some(bytes), maximum: Some(bytes) })?)
    }

    /// The address space of this process and its private writable memory, in bytes: the first and the sixth number of
    /// `/proc/self/statm`, in pages.
    fn in_use(memory: &File) -> io::Result<(u64, u64)> {
        let mut text = [0; 256];
        let len = memory.read_at(&mut text, 0)?;
        let text = String::from_utf8_lossy(text.get(..len).unwrap_or_default());
        let page = u64::try_from(rustix::param::page_size()).unwrap_or(u64::MAX);
        let bytes = |nth| {
            let pages = text.split_whitespace().nth(nth)?.parse::<u64>().ok()?;
            pages.checked_mul(page)
        };
        bytes(0)
            .zip(bytes(5))
            .ok_or_else(|| io::Error::other("the system does not say how much memory is in use"))
    }
}
