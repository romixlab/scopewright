//! Scripts prepared ahead of their time, so that one starts on it.
// TODO(SCR-13): none is made ready yet; each starts its process when it is due.

use crate::engine::Entry;
use sw_api_types::EntryRef;
use sw_scripts::Prepared;
use ww_si::Nanos;

/// How long before its time a script is made ready.
pub(crate) const AHEAD_MAX: Nanos<i64> = Nanos::new(2_000_000_000);
/// How many scripts of a project stand ready at once.
pub(crate) const PREPARED_MAX: usize = 2;

/// The runs of a project that stand ready.
#[derive(Debug, Default)]
pub(crate) struct Ahead;

#[expect(clippy::unused_self, reason = "TODO(SCR-13): nothing stands ready yet")]
impl Ahead {
    /// Whether a run stands ready for `entry`; takes it.
    #[expect(dead_code, reason = "TODO(SCR-13): the start of an entry asks it")]
    pub(crate) const fn take(&self, _entry: &Entry) -> Option<Prepared> {
        None
    }

    /// Ends every run that stands ready but those for `still`.
    pub(crate) const fn keep(&self, _still: &[EntryRef]) {}

    /// Ends every run that stands ready.
    pub(crate) const fn stop(&self) {
        self.keep(&[]);
    }
}
