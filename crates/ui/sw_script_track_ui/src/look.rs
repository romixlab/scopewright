//! How a script on the timeline stands, as its flag looks, and what tells it.

use egui::{Color32, Context};
use eventfull_timeline::theme::Theme;
use sw_script_api::{ChecksOwned, EntriesSwitch};
use ve_theme::Tokens;
use ve_theme::icons::ph;

/// How much of its colour the result of a check keeps once it is old.
const OLD: f32 = 0.5;

/// How a script stands, as its flag looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Look {
    Quiet,
    Runs,
    /// A recording has it wait for what it looks for.
    Live,
    Went,
    Warns,
    Fails,
    /// A check found all as it should be; one that is old is of data, a script or settings that changed since.
    Passed {
        is_old: bool,
    },
    /// A check found some of it not so.
    Broke {
        is_old: bool,
    },
}

impl Look {
    pub(crate) fn colour(self, theme: &Theme, ctx: &Context) -> Color32 {
        let c = &theme.colors;
        match self {
            Self::Quiet => c.ink3,
            Self::Runs => c.accent,
            Self::Live => Tokens::of(ctx, ctx.theme()).colors.good,
            Self::Went => c.ink2,
            Self::Warns => c.warn,
            Self::Fails | Self::Broke { is_old: false } => c.error,
            Self::Broke { is_old: true } => c.error.gamma_multiply(OLD),
            Self::Passed { is_old } => {
                let good = Tokens::of(ctx, ctx.theme()).colors.good;
                if is_old { good.gamma_multiply(OLD) } else { good }
            }
        }
    }

    pub(crate) const fn icon(self) -> &'static str {
        match self {
            Self::Quiet => ph::CODE,
            Self::Runs => ph::PLAY,
            Self::Live => ph::PULSE,
            Self::Went | Self::Passed { .. } => ph::CHECK,
            Self::Warns => ph::WARNING,
            Self::Fails | Self::Broke { .. } => ph::WARNING_OCTAGON,
        }
    }
}

/// What tells how the entries stand: whether play starts any, what the checks found, and what those wait for that a recording
/// starts.
#[derive(Clone, Copy)]
pub(crate) struct Told<'a> {
    pub(crate) switch: EntriesSwitch,
    pub(crate) checks: Option<&'a ChecksOwned>,
    /// Whether the person agreed to what the scripts do; `None` until it is read.
    pub(crate) is_agreed: Option<bool>,
    /// A recording goes on.
    pub(crate) records: bool,
}
