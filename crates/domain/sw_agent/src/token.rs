//! The token that ties a connection to a tile, and who sits there.

use crate::Preset;
use crate::life::link::Gone;
use futures_channel::oneshot;
use serde::{Deserialize, Serialize};
use sw_api_types::SessionId;

/// The length of a token as text: 32 hexadecimal digits.
pub const TOKEN_TEXT_LEN: usize = 32;

/// A tile of the app. Random and kept with the project, so a tile rebuilt in another window finds its program again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct TileId(pub u64);

impl TileId {
    /// A tile no other has.
    ///
    /// # Errors
    ///
    /// When the system gives no random bytes.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn random() -> Result<Self, getrandom::Error> {
        let mut bytes = [0; 8];
        getrandom::fill(&mut bytes)?;
        Ok(Self(u64::from_le_bytes(bytes)))
    }
}

/// The secret of a running program. Whoever has it speaks as the tile's agent, so it goes to the program's environment
/// alone, and is never an argument, saved, logged or shown. Valid while the program runs.
#[derive(Clone)]
pub struct Token([u8; 16]);

/// Compares every byte whatever the first ones are, so the time it takes tells nothing about the token.
impl PartialEq for Token {
    fn eq(&self, other: &Self) -> bool {
        is_same(&self.0, &other.0)
    }
}

/// Whether `a` and `b`, of one length, have the same bytes; it looks at all of them in any case.
pub(crate) fn is_same(a: &[u8], b: &[u8]) -> bool {
    // hidden from the optimiser, which could stop at the first difference
    let differs = a.iter().zip(b).fold(0, |differs, (a, b)| core::hint::black_box(differs | (a ^ b)));
    differs == 0
}

impl Eq for Token {}

impl core::fmt::Debug for Token {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("Token(hidden)")
    }
}

impl Token {
    /// The token of `bytes`, which must be random.
    pub const fn new(bytes: [u8; 16]) -> Self {
        Self(bytes)
    }

    /// A new token from the system's random bytes.
    ///
    /// # Errors
    ///
    /// When the system gives none: the program does not start then.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn random() -> Result<Self, getrandom::Error> {
        let mut bytes = [0; 16];
        getrandom::fill(&mut bytes)?;
        Ok(Self(bytes))
    }

    /// The token as the environment variable holds it: [TOKEN_TEXT_LEN] digits.
    pub fn to_text(&self) -> String {
        format!("{:032x}", u128::from_be_bytes(self.0))
    }

    /// The token in `text`; `None` for anything but [TOKEN_TEXT_LEN] hexadecimal digits.
    pub fn parse(text: &str) -> Option<Self> {
        let is_digits = text.len() == TOKEN_TEXT_LEN && text.bytes().all(|byte| byte.is_ascii_hexdigit());
        let number = is_digits.then(|| u128::from_str_radix(text, 16).ok()).flatten()?;
        Some(Self(number.to_be_bytes()))
    }
}

/// Another PC on which the person started an agent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OtherPc {
    /// Its name in the name of the agent: `build-1`.
    pub short: String,
    /// Its whole address, as `ssh` takes it: `ann@build-1.example.org`. What is allowed there holds for this address alone.
    pub address: String,
    /// The person typed the command that starts the agent there, other than its preset's own: it may be any program.
    pub is_typed: bool,
}

/// Who runs in a tile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Seat {
    /// The tile.
    pub tile: TileId,
    /// The session whose project was in front as the program started: the first its agent works in.
    pub session: SessionId,
    /// The name of its actor, one of its own among the tiles: "Claude 2".
    pub name: String,
    /// What it runs.
    pub preset: Preset,
    /// The other PC it runs on; `None` for this one. Only such a program is let in from outside (AI-32).
    pub host: Option<OtherPc>,
}

impl Seat {
    /// The short name of the other PC it runs on.
    pub fn short_host(&self) -> Option<&str> {
        self.host.as_ref().map(|pc| pc.short.as_str())
    }

    /// The agent's program, where the app knows that it runs that one: it started the preset's own command.
    pub fn own_program(&self) -> Option<&'static str> {
        let is_known = self.preset.is_connected() && self.host.as_ref().is_none_or(|pc| !pc.is_typed);
        is_known.then(|| self.preset.name())
    }

    /// Its name as the project keeps it: without the other PC, which is nobody else's business.
    pub fn kept_name(&self) -> String {
        kept_name(&self.name, self.short_host())
    }
}

/// The `name` of an agent on the PC `host` without that PC.
pub(crate) fn kept_name(name: &str, host: Option<&str>) -> String {
    host.map_or_else(|| name.to_owned(), |host| name.replacen(&format!("@{host}"), "", 1))
}

/// A connection's hold on a seat, until the tile's program ends.
#[derive(Debug)]
pub struct Held {
    /// Who runs in the tile.
    pub seat: Seat,
    /// Resolves once the program ended.
    pub(crate) ended: oneshot::Receiver<()>,
    /// After `ended`: a window woken by it finds the connection closed.
    pub(crate) _gone: Gone,
}

impl Held {
    /// Waits until the tile's program ended or its project closed: the connection ends then.
    pub async fn ended(self) {
        // The sender is only dropped, never used.
        let _gone = self.ended.await;
    }
}

#[cfg(test)]
mod tests {
    use super::Token;

    #[test]
    fn tokens_that_differ_in_one_byte_are_not_the_same() {
        let token = Token::new([7; 16]);
        assert_eq!(token, Token::new([7; 16]));
        for at in 0..16 {
            let mut bytes = [7; 16];
            bytes[at] ^= 0x80;
            assert_ne!(token, Token::new(bytes), "byte {at}");
        }
    }

    #[test]
    fn a_token_is_read_back_and_never_printed() {
        let token = Token::new([0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 255]);
        assert_eq!(token.to_text(), "000102030405060708090a0b0c0d0eff");
        assert_eq!(Token::parse(&token.to_text()), Some(token.clone()));
        assert_eq!(format!("{token:?}"), "Token(hidden)");
        assert_eq!(Token::parse("0001"), None);
        assert_eq!(Token::parse(&"+0".repeat(16)), None, "digits alone");
    }
}
