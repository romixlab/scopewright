//! `scopewright-capture`: the one program of Scopewright with a right to capture (NET-8).
//!
//! The app and its modules run without rights, so this program opens the network cards and USB buses for them. It
//!
//! 1. takes a closed list of arguments, [Request](sw_os_traffic::Request), and refuses anything else;
//! 2. opens the sources, for reading;
//! 3. gives up every right for good, and then every system call but those that read these sources, write its output and
//!    end it;
//! 4. writes the packets to its output, a pipe, as pcapng, until its input ends or anything comes on it.
//!
//! A card's packets come through a ring that the kernel shares, or one by one where there can be none.
//!
//! What it reads of the packets is their length and the time the kernel gives, and the kind of a CAN frame. It decodes no
//! protocol, and it can't send, open a file or start a program once a packet reaches it.
//!
//! The README says how it gets the right, and what each way lets other programs do.

#[cfg(target_os = "linux")]
mod card;
mod failure;
#[cfg(target_os = "linux")]
mod pcapng;
#[cfg(target_os = "linux")]
mod rights;
#[cfg(target_os = "linux")]
mod run;
#[cfg(target_os = "linux")]
mod tap;
#[cfg(target_os = "linux")]
mod usb;

use failure::Failure;
use std::process::ExitCode;

#[expect(clippy::print_stderr, reason = "the one place that says why it did not capture")]
fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(failure) => {
            eprintln!("scopewright-capture: {failure}");
            ExitCode::from(failure.refused.code())
        }
    }
}

#[cfg(target_os = "linux")]
fn run() -> Result<(), Failure> {
    run::run(std::env::args_os().skip(1))
}

#[cfg(not(target_os = "linux"))]
fn run() -> Result<(), Failure> {
    Err(Failure::new(sw_os_traffic::Refused::NoSource, "captures run on Linux only"))
}
