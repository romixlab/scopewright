//! What takes back a thing a run left on.

use sw_script_api::LeftOnOwned;

/// What takes back one thing a run left on: a command, or the value a property had before.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Back {
    /// A command that switches it off.
    Call {
        /// Its path.
        path: String,
    },
    /// A property that gets its value from before the run.
    Write {
        /// Its path.
        path: String,
        /// The value, as JSON.
        before: String,
    },
}

impl Back {
    /// What takes `left` back; `None` when nothing is known to.
    pub(crate) fn of(left: &LeftOnOwned) -> Option<Self> {
        let write = || {
            let before = left.before.as_ref()?.to_string();
            Some(Self::Write { path: left.path.to_string(), before })
        };
        left.off.as_ref().map(|off| Self::Call { path: off.to_string() }).or_else(write)
    }

    /// What to say once it was done.
    pub(crate) fn said(&self) -> String {
        match self {
            Self::Call { path } => format!("Called `{path}`"),
            Self::Write { path, .. } => format!("Put back `{path}`"),
        }
    }
}
