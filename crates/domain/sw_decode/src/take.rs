//! The signals of a bank in one run, on the clock of the session, and a row of a lane over all runs it shows.

use crate::in_turn::in_turn;
use crate::levels::LevelsError;
use eventfull_signal::{SignalRead, joined_mapped};
use eventfull_signal_store::{BankSignals, RunSignals};
use std::sync::Arc;
use sw_capture::eventfull_store::Store;
use sw_capture::{ClockKey, ClockMap, RunId, Tick, Ticks, TrackId};
use ww_si::Index;
use ww_si::units::Channel;

/// A bank of signals as one run holds it now. What comes later is in one opened later.
#[derive(Debug)]
pub struct BankTake {
    bank: BankSignals,
    onto: ClockKey,
    shift: Ticks,
}

impl BankTake {
    /// Opens the bank `track` of `run` in `store`, its times given on the clock `onto`, `shift` after those of the run.
    ///
    /// # Errors
    ///
    /// [LevelsError] when the run does not read or has no such bank.
    pub fn open(store: &Store, (run, track): (RunId, TrackId), (onto, shift): (ClockKey, Ticks)) -> Result<Self, LevelsError> {
        let bank = RunSignals::open(store, run)?.bank(store, track)?;
        Ok(Self { bank, onto, shift })
    }

    /// Signal `channel` of the bank.
    fn signal(&self, channel: Index<Channel, u16>) -> Result<Arc<dyn SignalRead>, LevelsError> {
        let signal: Arc<dyn SignalRead> = Arc::new(self.bank.signal(Index::new(u32::from(channel.get())))?);
        let clock = signal.info().clock;
        if clock == self.onto && self.shift == Ticks(0) {
            return Ok(signal);
        }
        let map = ClockMap::offset(clock, self.onto, Tick(0), Tick(self.shift.0));
        Ok(joined_mapped(&[(signal, map)], self.onto)?)
    }
}

/// Signal `channel` of a bank over `takes`, the runs of a lane, as one signal; `None` while nothing is known of it.
///
/// # Errors
///
/// [LevelsError] when a take has no such signal or does not read.
pub fn signal_over(takes: &[&BankTake], channel: Index<Channel, u16>) -> Result<Option<Arc<dyn SignalRead>>, LevelsError> {
    let signals = takes.iter().map(|take| take.signal(channel)).collect::<Result<Vec<_>, _>>()?;
    Ok(in_turn(&signals)?)
}
