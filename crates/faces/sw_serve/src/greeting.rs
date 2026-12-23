//! The line before the MCP messages that says which tile's agent connects (AI-27): the bridge writes it, the host reads it.
//!
//! `SCOPEWRIGHT-TILE`, a space, the token and a line feed. A message of MCP starts with `{`, so a client that sends no such
//! line is told apart by its first byte, and what was read of it is served as if nothing had been.

use std::io;
use sw_agent::{TOKEN_TEXT_LEN, Token};
use tokio::io::{AsyncRead, AsyncReadExt as _};

/// What the line starts with.
const PREFIX: &[u8] = b"SCOPEWRIGHT-TILE ";

/// Longest line, its end included.
const LINE_MAX: usize = PREFIX.len() + TOKEN_TEXT_LEN + 1;

/// How a connection begins.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Greeting {
    /// An agent of a tile, which has `Token`.
    Tile(Token),
    /// A client of no tile; these first bytes of its messages were read already.
    Plain(Vec<u8>),
}

/// The line for `token`.
pub(crate) fn line(token: &Token) -> Vec<u8> {
    [PREFIX, token.to_text().as_bytes(), b"\n"].concat()
}

/// Reads how a connection begins from `input`, no further than the line.
///
/// # Errors
///
/// When the read fails, and [`io::ErrorKind::InvalidData`] for a line that begins as one of a tile and holds no token.
pub(crate) async fn read(input: &mut (impl AsyncRead + Unpin)) -> io::Result<Greeting> {
    let mut read = Vec::with_capacity(LINE_MAX);
    while read.len() < LINE_MAX {
        let mut byte = [0];
        if input.read(&mut byte).await? == 0 {
            return Ok(Greeting::Plain(read)); // the client left; the session finds the end
        }
        read.push(byte[0]);
        if !PREFIX.starts_with(&read) && !read.starts_with(PREFIX) {
            return Ok(Greeting::Plain(read));
        }
    }
    let token = read
        .strip_prefix(PREFIX)
        .and_then(|rest| rest.strip_suffix(b"\n"))
        .and_then(|token| core::str::from_utf8(token).ok());
    let token = token.and_then(Token::parse);
    token
        .map(Greeting::Tile)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "the line of a tile's agent holds no token"))
}

#[cfg(test)]
mod tests {
    use super::{Greeting, line, read};
    use sw_agent::Token;

    /// How a connection that sends `bytes` begins, and what is left to read of it.
    async fn begins(mut bytes: &[u8]) -> (std::io::Result<Greeting>, &[u8]) {
        let greeting = read(&mut bytes).await;
        (greeting, bytes)
    }

    #[tokio::test]
    async fn a_token_is_read_and_nothing_after_it() {
        let token = Token::new([7; 16]);
        let sent = [line(&token).as_slice(), b"{\"id\":1}\n"].concat();
        let (greeting, rest) = begins(&sent).await;
        assert_eq!(greeting.expect("a token"), Greeting::Tile(token));
        assert_eq!(rest, b"{\"id\":1}\n");
    }

    #[tokio::test]
    async fn the_bytes_of_a_client_without_a_tile_are_kept() {
        let (greeting, rest) = begins(b"{}\n").await;
        assert_eq!((greeting.expect("read"), rest), (Greeting::Plain(b"{".to_vec()), b"}\n".as_slice()));
        let (greeting, _) = begins(b"SCOPE{").await;
        assert_eq!(greeting.expect("read"), Greeting::Plain(b"SCOPE{".to_vec()), "a part of the prefix too");
    }

    #[tokio::test]
    async fn a_line_without_a_token_is_refused() {
        let (greeting, _) = begins(&[b"SCOPEWRIGHT-TILE ".as_slice(), &[b'x'; 40]].concat()).await;
        assert!(greeting.is_err());
    }
}
