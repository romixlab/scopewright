//! The secret of a link.

use core::fmt;
use zeroize::Zeroizing;

/// The secret of a link: whoever sends it may ask to look. It prints blanked and is wiped when dropped.
#[derive(Clone)]
pub(crate) struct Secret(Zeroizing<[u8; Self::LEN]>);

impl Secret {
    /// How many bytes it has: no one guesses 128 random bits.
    pub(crate) const LEN: usize = 16;

    /// A new one from the system's random source.
    pub(crate) fn random() -> Result<Self, getrandom::Error> {
        let mut bytes = Zeroizing::new([0; Self::LEN]);
        getrandom::fill(&mut *bytes)?;
        Ok(Self(bytes))
    }

    /// The secret whose bytes a link or a kept file holds; `None` for another length.
    pub(crate) fn of(bytes: &[u8]) -> Option<Self> {
        bytes.try_into().ok().map(|bytes| Self(Zeroizing::new(bytes)))
    }

    /// Its bytes, for the link's text, the first message and the comparison alone.
    pub(crate) fn bytes(&self) -> &[u8; Self::LEN] {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(blanked)")
    }
}

#[cfg(test)]
mod tests {
    use super::Secret;

    #[test]
    fn a_secret_prints_blanked() {
        let secret = Secret::of(&[171; 16]).expect("16 bytes");
        assert_eq!(format!("{secret:?}"), "Secret(blanked)");
        assert!(Secret::of(&[171; 15]).is_none(), "a shorter one is none");
    }
}
