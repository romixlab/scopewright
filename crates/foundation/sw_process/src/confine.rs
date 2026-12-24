//! The program's side: it takes from itself what it does not need, before it reads anything of its host.

use core::fmt;
use std::io;
use ww_si::Bytes;

/// The program could not confine itself: it must not go on then.
#[derive(Debug)]
pub enum ConfineError {
    /// The system refused a limit, or did not say how much memory is in use.
    Limit(io::Error),
    /// Landlock refused its rules.
    #[cfg(target_os = "linux")]
    Landlock(landlock::RulesetError),
}

impl fmt::Display for ConfineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Limit(error) => write!(f, "the process could not be limited: {error}"),
            #[cfg(target_os = "linux")]
            Self::Landlock(error) => write!(f, "the process could not be confined: {error}"),
        }
    }
}

impl core::error::Error for ConfineError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Limit(error) => Some(error),
            #[cfg(target_os = "linux")]
            Self::Landlock(error) => Some(error),
        }
    }
}

/// Who holds this process to its memory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MemoryHeld {
    /// The limits this process set on itself.
    Itself,
    /// The job object its host put it in.
    Host,
    /// Nobody: this system documents no such limit.
    Nobody,
}

/// This process after [confine].
#[derive(Debug)]
pub struct Confined {
    /// The system's count of this process's memory, opened while files could still be opened.
    #[cfg(target_os = "linux")]
    memory: std::fs::File,
}

/// Takes files, the network and core dumps from this process, as far as the system can. Threads started later are
/// confined too, those that run already are not, so call it first.
///
/// # Errors
///
/// [ConfineError] when the system has the means and refuses them.
pub fn confine() -> Result<Confined, ConfineError> {
    #[cfg(unix)]
    {
        use rustix::process::{Resource, Rlimit, setrlimit};
        // a program that runs out of memory aborts: no file of its memory is left on the disk
        let none = Rlimit { current: Some(0), maximum: Some(0) };
        setrlimit(Resource::Core, none).map_err(|error| ConfineError::Limit(error.into()))?;
    }
    #[cfg(target_os = "linux")]
    {
        let memory = std::fs::File::open("/proc/self/statm").map_err(ConfineError::Limit)?;
        linux::shut_in().map_err(ConfineError::Landlock)?;
        Ok(Confined { memory })
    }
    #[cfg(not(target_os = "linux"))]
    Ok(Confined {})
}

impl Confined {
    /// Lets this process take `room` more memory than it has now; what goes past it fails to allocate, which ends the
    /// process. The stacks of threads count, so call it once they run.
    ///
    /// # Errors
    ///
    /// [ConfineError] when the system refuses.
    #[cfg_attr(
        not(target_os = "linux"),
        expect(clippy::unused_self, clippy::unnecessary_wraps, reason = "Linux alone needs both")
    )]
    pub fn limit_memory(&self, room: Bytes<u64>) -> Result<MemoryHeld, ConfineError> {
        #[cfg(target_os = "linux")]
        {
            linux::limit(&self.memory, room).map_err(ConfineError::Limit)?;
            Ok(MemoryHeld::Itself)
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = room;
            Ok(if cfg!(windows) { MemoryHeld::Host } else { MemoryHeld::Nobody })
        }
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use landlock::{ABI, Access, AccessFs, AccessNet, Ruleset, RulesetAttr, RulesetError, Scope};
    use rustix::process::{Resource, Rlimit, setrlimit};
    use std::fs::File;
    use std::io;
    use std::os::unix::fs::FileExt as _;
    use ww_si::Bytes;

    /// Address space over the memory itself: what allocators reserve and never touch.
    const RESERVED_MAX: Bytes<u64> = Bytes::new(1 << 30);

    /// Every right Landlock knows, with no exception given: nothing is opened, connected or signalled any more. A
    /// kernel that knows fewer enforces those.
    pub(super) fn shut_in() -> Result<(), RulesetError> {
        const RIGHTS: ABI = ABI::V6;
        Ruleset::default()
            .handle_access(AccessFs::from_all(RIGHTS))?
            .handle_access(AccessNet::from_all(RIGHTS))?
            .scope(Scope::from_all(RIGHTS))?
            .create()?
            .restrict_self()?;
        Ok(())
    }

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
