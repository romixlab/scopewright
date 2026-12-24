//! How a connection from another PC begins (AI-32): each end proves that it knows the token of the tile, the app first.
//!
//! The agent's bridge says `SCOPEWRIGHT-AGENT`, the token's label and a number used once. The app answers `SCOPEWRIGHT-APP`, a
//! number of its own and its proof. The bridge ends with `SCOPEWRIGHT-PROOF` and its own proof, and MCP follows. The token is
//! never sent, and what listens in the app's place after its end learns nothing that opens another.

use crate::host::refusal;
use core::net::IpAddr;
use std::io;
use sw_agent::{Agents, End, Held, HoldError, Nonces, PROOF_TEXT_LEN, TOKEN_TEXT_LEN, Token};
use tokio::io::{AsyncRead, AsyncReadExt as _, AsyncWrite, AsyncWriteExt as _};
use tokio::time::timeout;
use ww_si::Secs;

/// What the line of the agent starts with.
const AGENT: &str = "SCOPEWRIGHT-AGENT";

/// What the answer of the app starts with.
const APP: &str = "SCOPEWRIGHT-APP";

/// What the agent's last line starts with.
const PROOF: &str = "SCOPEWRIGHT-PROOF";

/// Longest line without its end: the app's, the longest of the three.
const LINE_MAX: usize = APP.len() + 1 + TOKEN_TEXT_LEN + 1 + PROOF_TEXT_LEN;

/// How long all of it may take. The way may go through a relay, and a bridge in `sh` starts programs for each step.
const WAIT_MAX: Secs<u32> = Secs::new(10);

/// Why the bridge does not trust what it reached.
#[derive(Debug)]
pub(crate) enum MeetError {
    /// The connection failed, or nothing was said in time.
    Lost(io::Error),
    /// The other end closed before it said who it is.
    Closed,
    /// The other end does not know the token.
    Unproven,
}

/// Reads one line of `input`, its end left out and nothing after it read.
///
/// # Errors
///
/// When the read fails or the input ends, and [io::ErrorKind::InvalidData] past [LINE_MAX] or for what is no text.
async fn line(input: &mut (impl AsyncRead + Unpin)) -> io::Result<String> {
    let mut read = Vec::with_capacity(LINE_MAX);
    loop {
        match input.read_u8().await? {
            b'\n' => break,
            _ if read.len() == LINE_MAX => return Err(io::ErrorKind::InvalidData.into()),
            byte => read.push(byte),
        }
    }
    String::from_utf8(read).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error.utf8_error()))
}

/// The two words after `first` in `line`.
fn words<'a>(line: &'a str, first: &str) -> Option<(&'a str, &'a str)> {
    line.strip_prefix(first)?.strip_prefix(' ')?.split_once(' ')
}

/// The app's end: the seat of the agent at the other end of `stream`, which comes `from` there.
///
/// # Errors
///
/// Why it gets none, in words.
pub(crate) async fn meet_agent(
    stream: &mut (impl AsyncRead + AsyncWrite + Unpin),
    agents: &Agents,
    from: IpAddr,
) -> Result<Held, &'static str> {
    let token = match timeout(WAIT_MAX.into(), prove_app(stream, agents)).await {
        Ok(proven) => proven.map_err(|error| refusal(error.kind()))?,
        Err(_late) => return Err(refusal(io::ErrorKind::TimedOut)),
    };
    agents.hold_outside(&token.ok_or(HoldError::Unknown.text())?, from).map_err(HoldError::text)
}

/// The token that the other end of `stream` proved to know, after the app proved it too; `None` for one of no agent.
async fn prove_app(stream: &mut (impl AsyncRead + AsyncWrite + Unpin), agents: &Agents) -> io::Result<Option<Token>> {
    let said = line(stream).await?;
    let (label, nonce) = words(&said, AGENT).ok_or(io::ErrorKind::InvalidData)?;
    let agent = Token::parse(nonce).ok_or(io::ErrorKind::InvalidData)?;
    let Some(token) = agents.labelled(label) else { return Ok(None) };
    let nonces = Nonces { agent, app: Token::random()? };
    let answer = format!("{APP} {} {}\n", nonces.app.to_text(), token.proof(End::App, &nonces));
    stream.write_all(answer.as_bytes()).await?;
    let said = line(stream).await?;
    let proof = said.strip_prefix(PROOF).and_then(|rest| rest.strip_prefix(' ')).ok_or(io::ErrorKind::InvalidData)?;
    Ok(token.is_proven(proof, (End::Agent, &nonces)).then_some(token))
}

/// The bridge's end: makes sure that the app of `token` is at the other end of `stream`, then proves itself.
pub(crate) async fn meet_app(stream: &mut (impl AsyncRead + AsyncWrite + Unpin), token: &Token) -> Result<(), MeetError> {
    let met = timeout(WAIT_MAX.into(), prove_agent(stream, token)).await;
    met.unwrap_or_else(|late| Err(MeetError::Lost(late.into())))
}

async fn prove_agent(stream: &mut (impl AsyncRead + AsyncWrite + Unpin), token: &Token) -> Result<(), MeetError> {
    let agent = Token::random().map_err(|error| MeetError::Lost(error.into()))?;
    let hello = format!("{AGENT} {} {}\n", token.label(), agent.to_text());
    stream.write_all(hello.as_bytes()).await.map_err(MeetError::Lost)?;
    let said = line(stream).await.map_err(|error| match error.kind() {
        io::ErrorKind::UnexpectedEof => MeetError::Closed,
        io::ErrorKind::InvalidData => MeetError::Unproven,
        _ => MeetError::Lost(error),
    })?;
    let (app, proof) = words(&said, APP).ok_or(MeetError::Unproven)?;
    let nonces = Nonces { agent, app: Token::parse(app).ok_or(MeetError::Unproven)? };
    if !token.is_proven(proof, (End::App, &nonces)) {
        return Err(MeetError::Unproven);
    }
    let own = format!("{PROOF} {}\n", token.proof(End::Agent, &nonces));
    stream.write_all(own.as_bytes()).await.map_err(MeetError::Lost)
}
