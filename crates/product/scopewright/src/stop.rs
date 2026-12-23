//! The system asks the app to stop (PLAT-8): SIGTERM at a logout or a shutdown, SIGINT for Ctrl-C, SIGHUP when the
//! terminal closes, which systemd also sends right after the SIGTERM of a logout.
//!
//! A thread of its own closes the open projects as soon as the signal comes, so neither a hidden window that draws no
//! frame nor an ask nobody answers holds them open. Then the window closes. One that does not within [WINDOW_MAX]
//! is ended by the signal: the files are closed by then.

use exact_units::Millis;
use logweaver_marks::{info, warn};
use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};
use signal_hook::iterator::Signals;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use sw_commands::Commands;

/// How long the window may take to close after its projects did: far less than the 90 s systemd waits before it kills.
const WINDOW_MAX: Millis<u64> = Millis::new(5_000);

/// Whether the system stopped the app: set once every open project is closed.
#[derive(Clone, Default)]
pub(crate) struct Stopped(Arc<AtomicBool>);

impl Stopped {
    /// Whether the projects are closed and the window has to follow.
    pub(crate) fn is_set(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
}

/// Closes the projects of `commands` at the first signal to stop, then sets `stopped` and calls `wake`, which has the
/// window draw a frame.
pub(crate) fn follow(commands: Commands, stopped: Stopped, wake: impl FnOnce() + Send + 'static) -> std::io::Result<()> {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    // under nohup the app outlives its terminal
    let hangup = (!ignores(&status, SIGHUP)).then_some(SIGHUP);
    let mut signals = Signals::new([SIGTERM, SIGINT].into_iter().chain(hangup))?;
    let follow = move || {
        let Some(signal) = signals.forever().next() else { return };
        info!("asked to stop by signal {signal}", signal = signal);
        commands.quit();
        stopped.0.store(true, Ordering::Release);
        wake();
        std::thread::sleep(WINDOW_MAX.into());
        warn!("the window did not close after signal {signal}", signal = signal);
        // it fails for a signal without a default alone, and these have one
        let _ended = signal_hook::low_level::emulate_default_handler(signal);
    };
    std::thread::Builder::new().name("stop".to_owned()).spawn(follow).map(drop)
}

/// Whether the process with the Linux `/proc/PID/status` text `status` ignores `signal`; not where there is none.
fn ignores(status: &str, signal: i32) -> bool {
    let mask = status.lines().find_map(|line| line.strip_prefix("SigIgn:"));
    let mask = mask.and_then(|mask| u64::from_str_radix(mask.trim(), 16).ok());
    let bit = signal.checked_sub(1).and_then(|bit| u32::try_from(bit).ok());
    mask.zip(bit).is_some_and(|(mask, bit)| mask.checked_shr(bit).is_some_and(|rest| rest & 1 == 1))
}

#[cfg(test)]
mod tests {
    use super::{SIGHUP, SIGTERM, ignores};

    #[test]
    fn a_hangup_ignored_under_nohup_is_told_from_the_status() {
        let nohup = "Name:\tscopewright\nSigBlk:\t0000000000000000\nSigIgn:\t0000000000001001\n";
        assert!(ignores(nohup, SIGHUP), "bit 0 is signal 1");
        assert!(!ignores(nohup, SIGTERM), "only SIGHUP and SIGPIPE are ignored");
        assert!(!ignores("", SIGHUP), "no status, as on macOS");
    }
}
