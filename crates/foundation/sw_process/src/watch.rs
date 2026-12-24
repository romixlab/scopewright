//! Holds a program to its memory from outside, where the system has no limit for it (macOS): its size is looked at a
//! few times a second, and one past the limit is ended.
//!
//! The system's own `ps` tells the size: asking the kernel takes `unsafe`. Between two looks a program can grow past the
//! limit, by what it fills in that time.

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

/// Looks at the program of `group` until `over` closes. Past `max` it ends the group and sets `is_full`. So it does when
/// nobody tells the size: a program without a limit does not go on.
pub(crate) fn watch(group: &Group, max: Bytes<u64>, is_full: &Arc<AtomicBool>, over: &Receiver<()>) {
    while let Err(RecvTimeoutError::Timeout) = over.recv_timeout(Duration::from(LOOK_EVERY)) {
        let Some(program) = group.leader() else {
            return;
        };
        if size(program).is_none_or(|size| size > max) {
            is_full.store(true, Ordering::Release);
            group.kill();
            return;
        }
    }
}

/// The memory `program` has in use; `None` when the system does not say.
fn size(program: Pid) -> Option<Bytes<u64>> {
    let mut ps = Command::new("/bin/ps");
    ps.args(["-o", "rss=", "-p", &program.as_raw_nonzero().to_string()]);
    let told = ps.env_clear().stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    let kib = String::from_utf8(told.stdout).ok()?.trim().parse::<u64>().ok()?;
    kib.checked_mul(1_024).map(Bytes::new)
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
        let size = size(group.leader().expect("it runs")).expect("the system tells it");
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
}
