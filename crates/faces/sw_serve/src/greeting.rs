//! The line before the MCP messages that says which tile's agent connects (AI-27): the bridge writes it, the host reads it.
//!
//! `SCOPEWRIGHT-TILE`, a space, the token and a line feed. A message of MCP starts with `{`, so a client that sends no such
//! line is told apart by its first byte, and what was read of it is served as if nothing had been.

use core::time::Duration;
use std::io;
use sw_agent::{TOKEN_TEXT_LEN, Token};
use sw_mcp::OPEN_WAIT_MAX;
use tokio::io::{AsyncRead, AsyncReadExt as _};
use tokio::time::timeout;
use ww_si::Millis;

/// What the line starts with.
const PREFIX: &[u8] = b"SCOPEWRIGHT-TILE ";

/// Longest line, its end included.
const LINE_MAX: usize = PREFIX.len() + TOKEN_TEXT_LEN + 1;

/// How long the rest of the line may take once its first byte came. The bridge writes the line at once, so a client that
/// stops in the middle of it gives its place up long before one that has not said anything yet.
const LINE_WAIT_MAX: Millis<u32> = Millis::new(2_000);

/// How long the whole line may take from another PC, whose way may go through a relay.
const OUTSIDE_WAIT_MAX: Millis<u32> = Millis::new(5_000);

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

/// Reads how a connection begins from `input`, no further than the line. The first byte may take [OPEN_WAIT_MAX], the
/// rest of the line [LINE_WAIT_MAX].
///
/// # Errors
///
/// When the read fails, [`io::ErrorKind::TimedOut`] past those times, and [`io::ErrorKind::InvalidData`] for a line that
/// begins as one of a tile and holds no token.
pub(crate) async fn read(input: &mut (impl AsyncRead + Unpin)) -> io::Result<Greeting> {
    let mut first = [0];
    if timeout(Duration::from(OPEN_WAIT_MAX), input.read(&mut first)).await?? == 0 {
        return Ok(Greeting::Plain(Vec::new())); // the client left; the session finds the end
    }
    timeout(Duration::from(LINE_WAIT_MAX), read_line(input, first)).await?
}

/// Reads the line of a tile's agent on another PC, whose bridge writes it at once: no client without one is served there.
///
/// # Errors
///
/// As [read], and [io::ErrorKind::InvalidData] for a client that says anything else first.
pub(crate) async fn read_tile(input: &mut (impl AsyncRead + Unpin)) -> io::Result<Token> {
    let line = async {
        let first = input.read_u8().await?;
        read_line(input, [first]).await
    };
    match timeout(Duration::from(OUTSIDE_WAIT_MAX), line).await?? {
        Greeting::Tile(token) => Ok(token),
        Greeting::Plain(_) => Err(io::Error::new(io::ErrorKind::InvalidData, "it said no token first")),
    }
}

/// [read] after the `first` byte.
async fn read_line(input: &mut (impl AsyncRead + Unpin), first: [u8; 1]) -> io::Result<Greeting> {
    let mut read = Vec::with_capacity(LINE_MAX);
    read.extend(first);
    while PREFIX.starts_with(&read) || read.starts_with(PREFIX) {
        if read.len() == LINE_MAX {
            return token_of(&read).map(Greeting::Tile);
        }
        let mut byte = [0];
        if input.read(&mut byte).await? == 0 {
            break; // the client left; the session finds the end
        }
        read.extend(byte);
    }
    Ok(Greeting::Plain(read))
}

/// The token in the whole `line`.
fn token_of(line: &[u8]) -> io::Result<Token> {
    let text = line.strip_prefix(PREFIX).and_then(|rest| rest.strip_suffix(b"\n"));
    let token = text.and_then(|text| core::str::from_utf8(text).ok()).and_then(Token::parse);
    // The error never quotes the line: it may hold most of a token.
    token.ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "the line of a tile's agent holds no token"))
}

#[cfg(test)]
mod tests {
    use super::{Greeting, LINE_WAIT_MAX, OPEN_WAIT_MAX, line, read};
    use core::time::Duration;
    use std::io::ErrorKind;
    use sw_agent::Token;
    use tokio::io::AsyncWriteExt as _;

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

    #[tokio::test]
    async fn from_another_pc_only_a_token_is_taken() {
        let token = Token::new([7; 16]);
        assert_eq!(super::read_tile(&mut line(&token).as_slice()).await.expect("a token"), token);
        for other in [b"{\"jsonrpc\":1}\n".as_slice(), b"GET / HTTP/1.1\r\n", b"", b"SCOPEWRIGHT-TILE 00"] {
            assert!(super::read_tile(&mut &*other).await.is_err());
        }
    }

    #[tokio::test]
    async fn a_refused_line_is_never_quoted() {
        let almost = Token::new([0xab; 16]).to_text().replace('b', "g");
        let sent = format!("SCOPEWRIGHT-TILE {almost}\n");
        let (greeting, _) = begins(sent.as_bytes()).await;
        let error = greeting.expect_err("no token");
        assert_eq!(error.kind(), ErrorKind::InvalidData);
        assert!(!format!("{error:?}").contains(&almost), "{error:?}");
    }

    #[tokio::test]
    async fn a_client_that_left_in_the_line_has_no_tile() {
        let (greeting, _) = begins(b"SCOPEWRIGHT-TILE 00").await;
        assert_eq!(greeting.expect("read"), Greeting::Plain(b"SCOPEWRIGHT-TILE 00".to_vec()));
        let (greeting, _) = begins(b"").await;
        assert_eq!(greeting.expect("read"), Greeting::Plain(Vec::new()));
    }

    /// How long a client that sends `bytes` and then nothing is waited for, on paused time.
    async fn waited(bytes: &[u8]) -> Duration {
        let (mut client, mut host) = tokio::io::duplex(64);
        client.write_all(bytes).await.expect("room for it");
        let start = tokio::time::Instant::now();
        let error = read(&mut host).await.expect_err("it says no more");
        assert_eq!(error.kind(), ErrorKind::TimedOut);
        start.elapsed()
    }

    #[tokio::test(start_paused = true)]
    async fn half_a_line_is_waited_for_shortly_and_silence_longer() {
        // The timer has a granularity of a millisecond.
        let slack = Duration::from_millis(5);
        let (line_max, open_max) = (Duration::from(LINE_WAIT_MAX), Duration::from(OPEN_WAIT_MAX));
        for half in [b"S".as_slice(), b"SCOPEWRIGHT-TILE 0011"] {
            let waited = waited(half).await;
            assert!((line_max..=line_max + slack).contains(&waited), "{waited:?}");
        }
        let waited = waited(b"").await;
        assert!((open_max..=open_max + slack).contains(&waited), "{waited:?}");
    }
}
