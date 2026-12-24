//! The commands of the contract this build does not implement yet: each marked where it refuses (AI-39).

use wire_weaver::call::Error;

/// A command the contract has and this build refuses. The [unbuilt] that refuses the call submits it, so the mark goes
/// with the refusal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Unbuilt {
    /// Its dotted path.
    pub path: &'static str,
    /// What does the job today, or a part of it, in words that name commands; `None` where nothing does.
    pub instead: Option<&'static str>,
}

inventory::collect!(Unbuilt);

impl Unbuilt {
    /// What a call of it is refused with.
    #[expect(
        dead_code,
        reason = "every command of the contract is built; the next one ahead of its code uses it (AI-39)"
    )]
    pub(crate) fn refusal(&self) -> Error {
        Error::unimplemented(format!("{}: {self}", self.path))
    }
}

impl core::fmt::Display for Unbuilt {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("not built in this version, every call is refused.")?;
        self.instead.map_or(Ok(()), |instead| write!(f, " Instead: {instead}"))
    }
}

/// The commands this build does not implement, in no order.
pub fn unbuilt() -> impl Iterator<Item = &'static Unbuilt> {
    inventory::iter::<Unbuilt>()
}

/// The refusal of the command `$path`, which this build does not implement: marks it for [unbuilt()] too.
#[expect(
    unused_macros,
    reason = "every command of the contract is built; the next one ahead of its code uses it (AI-39)"
)]
macro_rules! refused_unbuilt {
    ($path:literal, $instead:expr) => {{
        const UNBUILT: $crate::unbuilt::Unbuilt = $crate::unbuilt::Unbuilt { path: $path, instead: $instead };
        inventory::submit!(UNBUILT);
        Err(UNBUILT.refusal().into())
    }};
}
#[expect(unused_imports, reason = "as for the macro")]
pub(crate) use refused_unbuilt;
