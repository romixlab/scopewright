//! How the app and an agent on another PC show each other that they know the agent's token, without saying it (AI-32).
//!
//! Each side names a number used once, and the SHA-256 of both numbers with the token proves it. The app proves itself first:
//! whoever else listens at its address learns nothing that opens the app. The bridge in `sh` ([crate::remote_bridge]) builds
//! the same texts.

use crate::Token;
use sha2::{Digest as _, Sha256};

/// The word a bridge begins its proof with. The help of `scopewright mcp` holds it: a Scopewright of another PC that has it
/// there proves the token and never sends it.
pub const PROOF_WORD: &str = "SCOPEWRIGHT-PROOF";

/// The length of a proof as text: 64 hexadecimal digits.
pub const PROOF_TEXT_LEN: usize = 64;

/// Which end proves that it knows the token.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    /// The app.
    App,
    /// The agent on the other PC.
    Agent,
}

/// The numbers used once of a connection, random.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Nonces {
    /// The agent's.
    pub agent: Token,
    /// The app's.
    pub app: Token,
}

/// The SHA-256 of `text`, as hexadecimal digits.
fn digest(text: &str) -> String {
    let (high, low) = Sha256::digest(text.as_bytes())
        .iter()
        .fold((0_u128, 0_u128), |(high, low), byte| (high << 8 | low >> 120, low << 8 | u128::from(*byte)));
    format!("{high:032x}{low:032x}")
}

impl Token {
    /// What names this token to the app; nobody finds the token from it.
    pub fn label(&self) -> String {
        let mut label = digest(&format!("scopewright-name {}", self.to_text()));
        label.truncate(crate::TOKEN_TEXT_LEN);
        label
    }

    /// What proves that `end` knows this token, in the connection of `nonces`.
    pub fn proof(&self, end: End, nonces: &Nonces) -> String {
        let word = match end {
            End::App => "scopewright-app",
            End::Agent => "scopewright-agent",
        };
        digest(&format!("{word} {} {} {}", nonces.agent.to_text(), nonces.app.to_text(), self.to_text()))
    }

    /// Whether `said` is [Self::proof]. It compares every byte whatever the first ones are.
    pub fn is_proven(&self, said: &str, (end, nonces): (End, &Nonces)) -> bool {
        let proof = self.proof(end, nonces);
        said.len() == proof.len() && crate::token::is_same(said.as_bytes(), proof.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::{End, Nonces, PROOF_TEXT_LEN};
    use crate::Token;

    #[test]
    fn a_proof_is_of_one_end_one_token_and_one_connection() {
        let nonces = |agent, app| Nonces { agent: Token::new([agent; 16]), app: Token::new([app; 16]) };
        let (token, here) = (Token::new([7; 16]), nonces(1, 2));
        let proof = token.proof(End::App, &here);
        assert_eq!(proof.len(), PROOF_TEXT_LEN);
        assert!(token.is_proven(&proof, (End::App, &here)));
        assert!(!token.is_proven(&proof, (End::Agent, &here)));
        assert!(!token.is_proven(&proof, (End::App, &nonces(1, 3))) && !token.is_proven(&proof, (End::App, &nonces(2, 1))));
        assert!(!Token::new([8; 16]).is_proven(&proof, (End::App, &here)));
        assert!(!token.is_proven("", (End::App, &here)));
        assert!(![proof, token.label()].iter().any(|said| said.contains(&token.to_text())));
    }
}
