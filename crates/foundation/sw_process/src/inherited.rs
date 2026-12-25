//! What the host has open and the program must not get: a file, a socket or a pipe passes to a started program.
//!
//! Rust opens everything closed for started programs, a C library in the host may not. What closes files and network
//! to the program looks at opening only, so what is open already would pass it.

#[cfg(target_os = "linux")]
use std::{fs, io};

/// The first number after the input, the output and the standard error, which the program gets.
const FIRST: i32 = 3;

/// The host's side: marks everything it has open besides those three as closed for the programs it starts.
pub(crate) fn close_for_programs() {
    close_fds::set_fds_cloexec(FIRST, &[]);
}

/// The program's side: fails when it has more open than those three, or when the system does not tell. Another thread
/// of the host may have opened it between the marking and the start.
#[cfg(target_os = "linux")]
pub(crate) fn check() -> io::Result<()> {
    for entry in fs::read_dir("/proc/self/fdinfo")? {
        let entry = entry?;
        let name = entry.file_name();
        let number: i32 = name
            .to_str()
            .and_then(|name| name.parse().ok())
            .ok_or_else(|| io::Error::other("an open file has no number"))?;
        // what this program opened itself, the list among it, has the mark
        if number >= FIRST && !closes_for_programs(&fs::read_to_string(entry.path())?) {
            return Err(io::Error::other(format!("it was started with the open file {number}")));
        }
    }
    Ok(())
}

/// Whether what the system says of an open file has the mark. No flags at all count as none.
#[cfg(target_os = "linux")]
fn closes_for_programs(info: &str) -> bool {
    let flags = info.lines().find_map(|line| line.strip_prefix("flags:"));
    let flags = flags.and_then(|flags| u32::from_str_radix(flags.trim(), 8).ok());
    flags.is_some_and(|flags| flags & rustix::fs::OFlags::CLOEXEC.bits() != 0)
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    #[test]
    fn the_mark_is_read_from_the_flags() {
        assert!(closes_for_programs("pos:\t0\nflags:\t02100000\nmnt_id:\t25\n"));
        assert!(!closes_for_programs("pos:\t0\nflags:\t0100002\nmnt_id:\t25\n"));
        assert!(!closes_for_programs("pos:\t0\n"));
        assert!(!closes_for_programs("flags:\tnone\n"));
    }
}
