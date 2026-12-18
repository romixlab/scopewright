//! Session time as the ruler reads it, for the words a panel shows.

use sw_api::sw_api_types::SessionTime;
use ww_si::exact_units::Rounding;
use ww_si::exact_units::prefix::{Milli, One};
use ww_si::{Nanos, Secs};

/// `at` as the ruler reads session time: hours, minutes, seconds and thousandths, before the start with a minus.
pub fn text(at: SessionTime) -> String {
    const MINUTE: Secs<u64> = Secs::new(60);
    const HOUR: Secs<u64> = Secs::new(3600);
    let sign = if at.raw() < 0 { "-" } else { "" };
    let since = Nanos::<u64>::new(at.raw().unsigned_abs());
    let whole = since.to_saturating::<One, u64>(Rounding::Truncate);
    let frac = since.saturating_sub(whole.to_saturating(Rounding::Truncate));
    let frac = frac.to_saturating::<Milli, u64>(Rounding::Truncate).get();
    let (h, min, s) = (whole.get() / HOUR.get(), whole.get() % HOUR.get() / MINUTE.get(), whole.get() % MINUTE.get());
    format!("{sign}{h:02}:{min:02}:{s:02}.{frac:03}")
}
