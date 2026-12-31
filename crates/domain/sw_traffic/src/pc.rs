//! The PC that is captured, as a port: a test brings one of its own.

use std::path::PathBuf;
use sw_os_traffic::{Found, Request, Way};

/// What a capture needs of a PC.
pub trait Pc: Send + Sync + 'static {
    /// Its network cards and USB buses.
    fn sources(&self) -> Vec<Found>;

    /// How a capture gets its rights.
    fn way(&self) -> Way;

    /// The program that captures `request`, and its arguments; `None` where nothing can.
    fn command(&self, request: &Request) -> Option<(PathBuf, Vec<String>)>;
}

/// This PC.
#[derive(Debug, Clone, Copy, Default)]
pub struct ThisPc;

impl Pc for ThisPc {
    fn sources(&self) -> Vec<Found> {
        sw_os_traffic::sources()
    }

    fn way(&self) -> Way {
        sw_os_traffic::way()
    }

    fn command(&self, request: &Request) -> Option<(PathBuf, Vec<String>)> {
        self.way().command(request)
    }
}
