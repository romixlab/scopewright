//! Holds a program to its memory from outside, where the system has no limit for it (macOS): its size is looked at a
//! few times a second, and one past the limit is ended.
//!
//! The system's own programs tell the size: asking the kernel takes `unsafe`. `ps` tells what lies in memory, and
//! `footprint` also what the system compressed or swapped out. The larger of the two counts; where one tells nothing,
//! the other one. Between two looks a program can grow past the limit, by what it fills in that time.

use crate::group::Group;
use rustix::process::Pid;
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::Duration;
use ww_si::{Bytes, Millis};

/// How often the size is looked at.
const LOOK_EVERY: Millis<u32> = Millis::new(200);
/// `footprint` is asked at every so many looks: it takes longer than `ps`, and the system compresses little at a time.
const FOOTPRINT_EVERY: usize = 5;
/// The line of `footprint` with the size.
const FOOTPRINT: &str = "phys_footprint:";

/// Looks at the program of `group` until `over` closes. Past `max` it ends the group and sets `is_full`. So it does when
/// nobody tells the size of a program that runs: one without a limit does not go on.
pub(crate) fn watch(group: &Group, max: Bytes<u64>, is_full: &Arc<AtomicBool>, over: &Receiver<()>) {
    let mut look = 0_usize;
    watch_by(group, max, (is_full, over), |program| {
        let compressed = if look.is_multiple_of(FOOTPRINT_EVERY) {
            footprint(program)
        } else {
            None
        };
        look = look.wrapping_add(1);
        resident(program).max(compressed)
    });
}

/// [watch], where `size` tells the size; `None` when nobody does.
fn watch_by(
    group: &Group,
    max: Bytes<u64>,
    (is_full, over): (&Arc<AtomicBool>, &Receiver<()>),
    mut size: impl FnMut(Pid) -> Option<Bytes<u64>>,
) {
    while let Err(RecvTimeoutError::Timeout) = over.recv_timeout(Duration::from(LOOK_EVERY)) {
        let Some(program) = group.leader() else {
            return;
        };
        let told = size(program);
        // one that ended by itself during the look has no size
        if told.is_none() && group.is_over() {
            return;
        }
        if told.is_none_or(|size| size > max) {
            is_full.store(true, Ordering::Release);
            group.kill();
            return;
        }
    }
}

/// What of `program` lies in memory; `None` when `ps` does not say.
fn resident(program: Pid) -> Option<Bytes<u64>> {
    let told = said("/bin/ps", &["-o", "rss=", "-p", &program.as_raw_nonzero().to_string()])?;
    let kib = told.trim().parse::<u64>().ok()?;
    kib.checked_mul(1_024).map(Bytes::new)
}

/// What the system counts as the memory of `program`, compressed and swapped out as well; `None` when `footprint` does
/// not say.
fn footprint(program: Pid) -> Option<Bytes<u64>> {
    let told = said("/usr/bin/footprint", &["-f", "bytes", "-p", &program.as_raw_nonzero().to_string()])?;
    footprint_of(&told)
}

/// The size in what `footprint` wrote: a whole number with its unit, bytes without one.
fn footprint_of(told: &str) -> Option<Bytes<u64>> {
    let size = told.lines().find_map(|line| line.trim().strip_prefix(FOOTPRINT))?;
    let mut words = size.split_whitespace();
    let number = words.next()?.parse::<u64>().ok()?;
    let unit: u64 = match words.next() {
        None | Some("B" | "bytes") => 1,
        Some("KB") => 1 << 10,
        Some("MB") => 1 << 20,
        Some("GB") => 1 << 30,
        Some(_) => return None,
    };
    number.checked_mul(unit).map(Bytes::new)
}

/// What the system's program `path` writes when run with `args`.
fn said(path: &str, args: &[&str]) -> Option<String> {
    let mut command = Command::new(path);
    command.args(args).env_clear().stdin(Stdio::null()).stderr(Stdio::null());
    String::from_utf8(command.output().ok()?.stdout).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Child;
    use std::sync::mpsc::channel;

    fn waiting() -> (Child, Group) {
        let mut command = Command::new("/bin/cat");
        command.stdin(Stdio::piped()).stdout(Stdio::null());
        crate::group::apart(&mut command);
        let child = command.spawn().expect("it starts");
        let group = Group::of(&child);
        (child, group)
    }

    #[test]
    fn a_program_past_its_size_is_ended_and_said_to_be_full() {
        let (mut child, group) = waiting();
        let is_full = Arc::new(AtomicBool::new(false));
        let (_goes_on, over) = channel();
        watch(&group, Bytes::new(1), &is_full, &over);
        assert!(is_full.load(Ordering::Acquire), "a byte is less than any program has");
        assert!(!group.end(&mut child).expect("it is gone").success(), "it did not end by itself");
    }

    #[test]
    fn a_program_within_its_size_goes_on() {
        let (mut child, group) = waiting();
        let size = resident(group.leader().expect("it runs")).expect("the system tells it");
        assert!((100_000..1_000_000_000).contains(&size.get()), "{size:?}");
        let is_full = Arc::new(AtomicBool::new(false));
        let (goes_on, over) = channel();
        std::thread::scope(|scope| {
            let (group, is_full) = (&group, &is_full);
            scope.spawn(move || watch(group, Bytes::new(1 << 40), is_full, &over));
            // a few looks
            std::thread::sleep(3 * Duration::from(LOOK_EVERY));
            drop(goes_on);
        });
        assert!(!is_full.load(Ordering::Acquire), "it is small");
        drop(child.stdin.take());
        assert!(child.wait().expect("it ends").success(), "it ended by itself");
    }

    /// Whether [watch_by] calls the program full whose size `size` tells, by its group.
    fn is_full_by(mut size: impl FnMut(&mut Child, &Group) -> Option<Bytes<u64>>) -> bool {
        let (mut child, group) = waiting();
        let is_full = Arc::new(AtomicBool::new(false));
        let (goes_on, over) = channel();
        let mut goes_on = Some(goes_on);
        watch_by(&group, Bytes::new(1 << 20), (&is_full, &over), |_| {
            // one look
            goes_on = None;
            size(&mut child, &group)
        });
        group.end(&mut child).expect("it is gone");
        is_full.load(Ordering::Acquire)
    }

    #[test]
    fn a_program_that_ended_during_the_look_is_not_full() {
        let ended = is_full_by(|child, group| {
            drop(child.stdin.take());
            while !group.is_over() {
                std::thread::yield_now();
            }
            None
        });
        assert!(!ended, "it ended by itself");
        assert!(is_full_by(|_, _| None), "one that runs and has no size does not go on");
    }

    #[test]
    fn the_footprint_is_read_with_its_unit() {
        let told = |size: &str| {
            format!("cat [77]: 64-bit    Footprint: 2 MB\n\nAuxiliary data:\n    phys_footprint: {size}\n    phys_footprint_peak: 9 GB\n")
        };
        for (size, bytes) in [
            ("2154496 B", 2_154_496),
            ("2104 KB", 2_154_496),
            ("3 MB", 3 << 20),
            ("1 GB", 1 << 30),
            ("7", 7),
        ] {
            assert_eq!(footprint_of(&told(size)), Some(Bytes::new(bytes)), "{size}");
        }
        for unread in ["much", "3 XB", "18446744073709551615 KB"] {
            assert_eq!(footprint_of(&told(unread)), None, "{unread}");
        }
        assert_eq!(footprint_of("no process of that number"), None);
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn the_system_tells_the_footprint_of_a_program() {
        let (mut child, group) = waiting();
        let size = footprint(group.leader().expect("it runs")).expect("the system tells it");
        assert!((100_000..1_000_000_000).contains(&size.get()), "{size:?}");
        group.end(&mut child).expect("it is gone");
    }
}
