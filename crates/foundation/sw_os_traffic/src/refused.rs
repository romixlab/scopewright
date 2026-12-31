//! Why the helper did not capture, as its exit code.

/// Why the capture helper ended without being stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    /// The arguments are not a [Request](crate::Request).
    Arguments,
    /// It has no right to open the source.
    Rights,
    /// The system has no such source, or the source went away.
    NoSource,
    /// The system failed at something else.
    Failed,
}

impl Refused {
    /// Every one of them.
    pub const ALL: [Self; 4] = [Self::Arguments, Self::Rights, Self::NoSource, Self::Failed];

    /// The exit code that says it. 126 and 127 are what `pkexec` ends with when nobody gave the right.
    pub const fn code(self) -> u8 {
        match self {
            Self::Arguments => 2,
            Self::Rights => 3,
            Self::NoSource => 4,
            Self::Failed => 5,
        }
    }

    /// What an exit code of the helper, or of `pkexec` in front of it, says; `None` for 0, the end after a stop.
    pub fn of_code(code: i32) -> Option<Self> {
        match code {
            0 => None,
            126 | 127 => Some(Self::Rights),
            code => Some(Self::ALL.into_iter().find(|refused| i32::from(refused.code()) == code).unwrap_or(Self::Failed)),
        }
    }
}
