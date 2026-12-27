//! The commands of the contract this build does not implement yet: each marked where it refuses (AI-39).

#[doc(hidden)]
pub use inventory;
use wire_weaver::call::Error;

/// A command the contract has and this build refuses. The [refused_unbuilt](crate::refused_unbuilt) that refuses the call submits it, so the mark goes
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
    pub fn refusal(&self) -> Error {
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

/// The refusal of the command `$path`, which this build does not implement: marks it for
/// [unbuilt()](crate::unbuilt::unbuilt) too.
#[macro_export]
macro_rules! refused_unbuilt {
    ($path:literal, $instead:expr) => {{
        const UNBUILT: $crate::unbuilt::Unbuilt = $crate::unbuilt::Unbuilt { path: $path, instead: $instead };
        $crate::unbuilt::inventory::submit!(UNBUILT);
        Err(UNBUILT.refusal().into())
    }};
}
