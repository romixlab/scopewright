//! How well the time of an item is known: what the maps from its clock to the session's say of their error (FILE-31).

use super::held::Found;
use eventfull_time::{At, ClockKey, Rounding, Tick};
use sw_capture::eventfull_store::ClockGraph;
use sw_delay::Delays;
use sw_session_clock::is_estimated;
use ww_si::Nanos;

/// The clocks of a project, against the one of its session.
pub(super) struct Clocks {
    pub(super) graph: ClockGraph,
    /// The session's own clock.
    pub(super) key: ClockKey,
    /// What the session measured of the sources it records now.
    pub(super) delays: Delays,
    pub(super) now: Tick,
}

impl Clocks {
    /// How far the place `placed` of an item of `found` may be off, which its own clock has at `own`; `None` where nobody
    /// knows: its clock has no map, or one guessed from the time of a file.
    ///
    /// An item is placed by one offset for its clock, as its lane shows it. Where the maps say more, such as another rate, what
    /// they differ by counts too.
    pub(super) fn error(&self, found: &Found, (own, placed): (Tick, Tick)) -> Option<Nanos<u64>> {
        let clock = found.clock.filter(|clock| !is_estimated(*clock))?;
        let on = self.graph.convert(At::new(clock, own), self.key, Rounding::NearestEven).ok()?;
        let off = on.mapped.at.tick.0.abs_diff(placed.0);
        let mapped = on.mapped.error.saturating_add(off);
        Some(Nanos::new(mapped.saturating_add(self.live(found).unwrap_or_default())))
    }

    /// The error of the clock of the device of `found` as it is read while it records, in nanoseconds.
    fn live(&self, found: &Found) -> Option<u64> {
        let source = found.info.source.as_ref().filter(|_| found.info.open)?;
        let reads = |role: &str, name: &str| role == source.role.0.as_str() && name == source.path.as_str();
        let reader = self.delays.readers().into_iter().find(|reader| reads(reader.role(), reader.name()))?;
        let error = reader.delay(self.now)?.error?;
        Some(error.get().unsigned_abs())
    }
}
