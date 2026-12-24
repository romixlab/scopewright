//! How the timeline shows the gaps where no track has data (TL-50): a session of dated runs folds those of at least
//! `session.fold_from` and its ruler reads dates in UTC; one of undated runs shows true time on session time (FILE-13).

use eventfull_time::{FloatSecs, Tick};
use eventfull_view::{IdleMode, ViewState};
use sw_api_types::ww_si::Secs;
use sw_commands::Commands;

/// How a session's gaps show by default: folded from a length, for a dated session, or in true time, for an undated
/// one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Folds {
    /// A dated session.
    From {
        /// Gaps of at least this length fold into a band.
        from: Secs<u32>,
        /// The UTC of session time 0, ns after the Unix epoch: the ruler reads dates from it.
        wall_zero: Tick,
    },
    /// An undated session: time stays proportional, and the ruler reads session time.
    TrueTime,
}

impl Folds {
    /// How the gaps of the session `commands` shows fold by default.
    pub(crate) fn of(commands: &Commands) -> Self {
        if commands.dated() {
            Self::From {
                from: commands.fold_from(),
                wall_zero: commands.captures().session().wall_zero(),
            }
        } else {
            Self::TrueTime
        }
    }

    /// The UTC of session time 0 the ruler reads dates from; `None` where it reads session time. The menu of a selection
    /// asks for it, which the web build does without.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn wall_zero(self) -> Option<Tick> {
        match self {
            Self::From { wall_zero, .. } => Some(wall_zero),
            Self::TrueTime => None,
        }
    }

    /// Shows `view`'s gaps so, in place of what the person chose in the timeline's gear before, and its ruler.
    ///
    /// # Errors
    ///
    /// The reason the view refused the threshold.
    pub(crate) fn apply(self, view: &mut ViewState) -> Result<(), String> {
        match self {
            Self::From { from, wall_zero } => {
                let from = FloatSecs::of(f64::from(from.get()));
                let settings = view.settings().with_idle_min(from).map_err(|e| e.to_string())?;
                view.set_settings(settings).map_err(|e| e.to_string())?;
                view.set_idle(IdleMode::Folded);
                view.set_wall_zero(Some(wall_zero));
            }
            Self::TrueTime => {
                view.set_idle(IdleMode::TrueTime);
                view.set_wall_zero(None);
            }
        }
        Ok(())
    }
}
