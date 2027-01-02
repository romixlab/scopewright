//! What a reader of this crate makes of a file it opened.

use crate::coded::Coded;
use crate::head::{Damage, Head};
use crate::pcm::Pcm;

/// A sound a reader of this crate opened.
pub(crate) struct Opened {
    pub(crate) head: Head,
    pub(crate) body: Body,
    pub(crate) damage: Damage,
}

/// What gives the samples of a file, apart from its bytes.
pub(crate) enum Body {
    Pcm(Pcm),
    Coded(Box<Coded>),
}

impl From<Pcm> for Body {
    fn from(pcm: Pcm) -> Self {
        Self::Pcm(pcm)
    }
}

impl From<Coded> for Body {
    fn from(coded: Coded) -> Self {
        Self::Coded(Box::new(coded))
    }
}
