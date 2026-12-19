//! How the timeline shows the gaps where no track has data (TL-50): a session of dated runs folds those of at least
//! `session.fold_from`, one of undated runs shows true time (FILE-13).

use eventfull_time::FloatSecs;
use eventfull_view::{IdleMode, ViewState};
use sw_api_types::ww_si::Secs;
use sw_commands::Commands;

/// How a session's gaps show by default: folded from a length, for a dated session, or in true time, for an undated
/// one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Folds {
    /// Gaps of at least this length fold into a band.
    From(Secs<u32>),
    /// Time stays proportional.
    TrueTime,
}

impl Folds {
    /// How the gaps of the session `commands` shows fold by default.
    pub(crate) fn of(commands: &Commands) -> Self {
        if commands.dated() {
            Self::From(commands.fold_from())
        } else {
            Self::TrueTime
        }
    }

    /// Shows `view`'s gaps so, in place of what the person chose in the timeline's gear before.
    ///
    /// # Errors
    ///
    /// The reason the view refused the threshold.
    pub(crate) fn apply(self, view: &mut ViewState) -> Result<(), String> {
        match self {
            Self::From(from) => {
                let from = FloatSecs::of(f64::from(from.get()));
                let settings = view.settings().with_idle_min(from).map_err(|e| e.to_string())?;
                view.set_settings(settings).map_err(|e| e.to_string())?;
                view.set_idle(IdleMode::Folded);
            }
            Self::TrueTime => view.set_idle(IdleMode::TrueTime),
        }
        Ok(())
    }
}
