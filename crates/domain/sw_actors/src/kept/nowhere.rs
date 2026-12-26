//! The list of the kept grants on a page of the web, where the app has no files: there is none.

use super::{ChangeError, Entry};
use core::time::Duration;
use sw_api_types::{SessionTime, WallTime};

/// No list.
pub(crate) enum Store {}

impl Store {
    pub(crate) fn wall(&self, _: SessionTime) -> WallTime {
        match *self {}
    }

    pub(crate) fn read(&self) -> Result<Vec<Entry>, String> {
        match *self {}
    }

    pub(crate) fn add(&self, _: &Entry, _: Duration) -> Result<Entry, ChangeError> {
        match *self {}
    }

    pub(crate) fn remove(&self, _: &Entry, _: Duration) -> Result<(), ChangeError> {
        match *self {}
    }

    pub(crate) fn used(&self, _: &Entry, _: WallTime) {
        match *self {}
    }
}
