//! What a program and a window say to each other on `api.sock` before the messages of the command API (SCR-3).
//!
//! The program writes lines of text, the last one empty:
//!
//! ```text
//! SCOPEWRIGHT-API 1
//! wire w0.0
//! name bench test
//! version 1.2.0
//! tile 000102030405060708090a0b0c0d0eff
//! project motor bench
//!
//! ```
//!
//! `version`, `tile` and `project` may be missing, and a line of another word is skipped. The window answers one line with its
//! version, the wire version of its API and `ok` with the time it last had the focus, or `no` and why:
//!
//! ```text
//! SCOPEWRIGHT-API 1 0.37.0 w0.0 ok 1766750000000
//! ```
//!
//! A program that found its window writes `go`; the window takes it among the actors, answers once more, and wire_weaver's
//! connection follows on the same stream. One that only looked closes the stream and was never an actor.

use core::fmt::{Display, Formatter};
use core::str::FromStr as _;
use futures_util::io::{AsyncRead, AsyncReadExt as _, AsyncWrite, AsyncWriteExt as _};
use std::io;
use sw_api::sw_api_types::ACTOR_NAME_MAX;
use wire_weaver::ww_version::WireVersion;
use ww_si::Millis;

/// Longest message of the command API on the socket, in bytes.
pub const MESSAGE_LEN_MAX: usize = 1024 * 1024;

/// Longest hello of a program, in bytes.
pub const HELLO_LEN_MAX: usize = 1024;

/// Longest answer of a window, in bytes.
const ANSWER_LEN_MAX: usize = 256;

/// Longest version text of a program or an app, in bytes.
const VERSION_LEN_MAX: usize = 64;

/// Longest name of a project, in bytes.
const PROJECT_LEN_MAX: usize = 512;

/// What both sides begin with: the word, and the number of this form of the hello.
const HEAD: &str = "SCOPEWRIGHT-API 1";

/// What a program writes once it takes the window.
const GO: &[u8] = b"go\n";

/// The digits of a tile's token.
const TOKEN_LEN: usize = 32;

/// The token of a tile as text. Whoever has it speaks as the tile's agent, so it is never shown.
#[derive(Clone, PartialEq, Eq)]
pub struct TileToken(String);

impl TileToken {
    /// The token in `text`; `None` for anything but 32 hexadecimal digits.
    pub fn parse(text: &str) -> Option<Self> {
        let is_one = text.len() == TOKEN_LEN && text.bytes().all(|byte| byte.is_ascii_hexdigit());
        is_one.then(|| Self(text.to_owned()))
    }

    /// Its digits, for the window alone.
    pub fn as_text(&self) -> &str {
        &self.0
    }
}

impl core::fmt::Debug for TileToken {
    fn fmt(&self, f: &mut Formatter<'_>) -> core::fmt::Result {
        f.write_str("TileToken(hidden)")
    }
}

/// What a program says about itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hello {
    /// The wire version of the command API it was built with.
    pub wire: WireVersion,
    /// Its name, as the person reads it in the app.
    pub name: String,
    /// Its own version; may be empty.
    pub version: String,
    /// The tile it runs in.
    pub tile: Option<TileToken>,
    /// The project its calls are for, by name or number.
    pub project: Option<String>,
}

/// Why a hello or an answer was not taken. The text never quotes what was read: it may hold a token.
#[derive(Debug)]
pub enum HelloError {
    /// It begins as another program, or another form of the hello.
    Head,
    /// This part is missing, comes twice, or holds what it may not.
    Part(&'static str),
    /// It is longer than [HELLO_LEN_MAX].
    TooLong,
    /// The connection failed or closed.
    Lost(io::Error),
}

impl Display for HelloError {
    fn fmt(&self, f: &mut Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Head => f.write_str("the other side does not speak this form of Scopewright's hello"),
            Self::Part(part) => write!(f, "the {part} is missing, comes twice, is too long or holds control characters"),
            Self::TooLong => f.write_str("the hello is too long"),
            Self::Lost(error) => write!(f, "the connection was lost: {error}"),
        }
    }
}

impl core::error::Error for HelloError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Lost(error) => Some(error),
            Self::Head | Self::Part(_) | Self::TooLong => None,
        }
    }
}

impl From<io::Error> for HelloError {
    fn from(error: io::Error) -> Self {
        Self::Lost(error)
    }
}

impl Hello {
    /// Its lines.
    ///
    /// # Errors
    ///
    /// When a part holds a line feed or another control character, or is too long.
    pub fn to_text(&self) -> Result<String, HelloError> {
        let mut text = format!("{HEAD}\nwire {}\nname {}\n", self.wire, line_of("name", &self.name, ACTOR_NAME_MAX)?);
        if !self.version.is_empty() {
            text += &format!("version {}\n", line_of("version", &self.version, VERSION_LEN_MAX)?);
        }
        if let Some(tile) = &self.tile {
            text += &format!("tile {}\n", tile.as_text());
        }
        if let Some(project) = &self.project {
            text += &format!("project {}\n", line_of("project", project, PROJECT_LEN_MAX)?);
        }
        text.push('\n');
        Ok(text)
    }

    /// The hello in `text`, all its lines with the empty one.
    ///
    /// # Errors
    ///
    /// When it is none.
    pub fn parse(text: &str) -> Result<Self, HelloError> {
        let mut lines = text.lines();
        if lines.next() != Some(HEAD) {
            return Err(HelloError::Head);
        }
        let mut parts = Parts::default();
        for (word, value) in lines.filter_map(|line| line.split_once(' ')) {
            parts.take(word, value)?;
        }
        parts.whole()
    }

    /// Reads a program's hello from `input`, no further than its empty line.
    ///
    /// # Errors
    ///
    /// When it is none, or longer than [HELLO_LEN_MAX]; the caller bounds the time.
    pub async fn read(input: &mut (impl AsyncRead + Unpin)) -> Result<Self, HelloError> {
        Self::parse(&read_to(input, b"\n\n", HELLO_LEN_MAX).await?)
    }
}

/// The parts of a hello read so far.
#[derive(Default)]
struct Parts<'a> {
    wire: Option<WireVersion>,
    name: Option<&'a str>,
    version: Option<&'a str>,
    tile: Option<TileToken>,
    project: Option<&'a str>,
}

impl<'a> Parts<'a> {
    /// Takes the line of `word` with its `value`.
    fn take(&mut self, word: &str, value: &'a str) -> Result<(), HelloError> {
        match word {
            "wire" => once("wire version", &mut self.wire, WireVersion::from_str(value).ok()),
            "name" => once("name", &mut self.name, line_of("name", value, ACTOR_NAME_MAX).ok()),
            "version" => once("version", &mut self.version, line_of("version", value, VERSION_LEN_MAX).ok()),
            "tile" => once("tile", &mut self.tile, TileToken::parse(value)),
            "project" => once("project", &mut self.project, line_of("project", value, PROJECT_LEN_MAX).ok()),
            // a newer program says more
            _ => Ok(()),
        }
    }

    /// The hello of these parts, once every line is read.
    fn whole(self) -> Result<Hello, HelloError> {
        Ok(Hello {
            wire: self.wire.ok_or(HelloError::Part("wire version"))?,
            name: self.name.ok_or(HelloError::Part("name"))?.to_owned(),
            version: self.version.unwrap_or_default().to_owned(),
            tile: self.tile,
            project: self.project.map(str::to_owned),
        })
    }
}

/// Puts `value` in `part` named `name`, which holds nothing yet.
fn once<T>(name: &'static str, part: &mut Option<T>, value: Option<T>) -> Result<(), HelloError> {
    match (&part, value) {
        (None, Some(value)) => *part = Some(value),
        _ => return Err(HelloError::Part(name)),
    }
    Ok(())
}

/// `text` as the value of the line `name`: something, without control characters, at most `max` bytes.
fn line_of<'a>(name: &'static str, text: &'a str, max: usize) -> Result<&'a str, HelloError> {
    let is_line = !text.trim().is_empty() && text.len() <= max && !text.chars().any(char::is_control);
    is_line.then_some(text).ok_or(HelloError::Part(name))
}

/// Reads `input` up to and with the first `end`, at most `max` bytes. It takes one byte at a time, since what follows is not text.
async fn read_to(input: &mut (impl AsyncRead + Unpin), end: &[u8], max: usize) -> Result<String, HelloError> {
    let mut read = Vec::new();
    while !read.ends_with(end) {
        if read.len() == max {
            return Err(HelloError::TooLong);
        }
        let mut byte = [0];
        input.read_exact(&mut byte).await?;
        read.extend(byte);
    }
    String::from_utf8(read).ok().ok_or(HelloError::Head)
}

/// Why a window does not take a program.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// As many programs are connected as it takes.
    Full,
    /// It does not know the program's hello.
    Hello,
    /// No program runs in a tile with that token.
    Tile,
    /// No open project has that name or number, or several have the name.
    Project,
    /// Its actors take no more.
    Actors,
    /// A newer window's reason, which this version has no word for.
    Other,
}

impl Refusal {
    /// Each with its word on the socket.
    const WORDS: [(Self, &'static str); 5] = [
        (Self::Full, "full"),
        (Self::Hello, "hello"),
        (Self::Tile, "tile"),
        (Self::Project, "project"),
        (Self::Actors, "actors"),
    ];

    /// Its word on the socket.
    pub fn word(self) -> &'static str {
        Self::WORDS.iter().find(|(refusal, _)| *refusal == self).map_or("other", |(_, word)| word)
    }

    fn of_word(word: &str) -> Self {
        Self::WORDS.iter().find(|(_, known)| *known == word).map_or(Self::Other, |(refusal, _)| *refusal)
    }
}

impl Display for Refusal {
    fn fmt(&self, f: &mut Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            Self::Full => "as many programs are connected as it takes",
            Self::Hello => "it does not know this program's hello",
            Self::Tile => "the program's tile ended: start the program again from a tile",
            Self::Project => "no open project has that name or number, or several have the name",
            Self::Actors => "it takes no more agents and programs",
            Self::Other => "it gives a reason this version does not know",
        })
    }
}

/// What a window answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answer {
    /// The version of the app.
    pub app_version: String,
    /// The wire version of its command API.
    pub wire: WireVersion,
    /// When the window last had the focus, since 1 January 1970 UTC; or why it does not take the program.
    pub outcome: Result<Millis<u64>, Refusal>,
}

impl Answer {
    /// Its line.
    pub fn to_text(&self) -> String {
        let (version, wire) = (&self.app_version, self.wire);
        match self.outcome {
            Ok(focused) => format!("{HEAD} {version} {wire} ok {}\n", focused.get()),
            Err(refusal) => format!("{HEAD} {version} {wire} no {}\n", refusal.word()),
        }
    }

    /// The answer in `line`.
    ///
    /// # Errors
    ///
    /// When it is none.
    pub fn parse(line: &str) -> Result<Self, HelloError> {
        let rest = line.strip_prefix(HEAD).ok_or(HelloError::Head)?;
        let mut words = rest.split_whitespace();
        let app_version = words.next().and_then(|text| line_of("version", text, VERSION_LEN_MAX).ok());
        let app_version = app_version.ok_or(HelloError::Part("app's version"))?.to_owned();
        let wire = words.next().and_then(|text| WireVersion::from_str(text).ok());
        let outcome = match (words.next(), words.next()) {
            (Some("ok"), Some(focused)) => Ok(Millis::new(focused.parse().ok().ok_or(HelloError::Part("time"))?)),
            (Some("no"), Some(word)) => Err(Refusal::of_word(word)),
            _ => return Err(HelloError::Part("answer")),
        };
        Ok(Self {
            app_version,
            wire: wire.ok_or(HelloError::Part("wire version"))?,
            outcome,
        })
    }

    /// Reads a window's answer from `input`, no further than its line.
    ///
    /// # Errors
    ///
    /// When it is none; the caller bounds the time.
    // spirit-level: allow(near-duplicate-fns) another message: an answer ends with its line, a hello with an empty one, each with its own limit
    pub async fn read(input: &mut (impl AsyncRead + Unpin)) -> Result<Self, HelloError> {
        Self::parse(&read_to(input, b"\n", ANSWER_LEN_MAX).await?)
    }
}

/// Writes that the program takes the window.
///
/// # Errors
///
/// When the write fails.
pub async fn write_go(output: &mut (impl AsyncWrite + Unpin)) -> io::Result<()> {
    output.write_all(GO).await?;
    output.flush().await
}

/// Waits until the program takes the window; `false` when it only looked, or writes something else.
pub async fn read_go(input: &mut (impl AsyncRead + Unpin)) -> bool {
    let mut read = [0; GO.len()];
    input.read_exact(&mut read).await.is_ok() && read == GO
}

#[cfg(test)]
mod tests {
    use super::{Answer, HELLO_LEN_MAX, Hello, HelloError, Refusal, TileToken, WireVersion};
    use futures_util::io::{AsyncReadExt as _, Cursor};
    use ww_si::Millis;

    const TOKEN: &str = "000102030405060708090a0b0c0d0eff";

    fn hello() -> Hello {
        Hello {
            wire: WireVersion::new(0, 3),
            name: "bench test".to_owned(),
            version: "1.2.0".to_owned(),
            tile: TileToken::parse(TOKEN),
            project: Some("motor bench".to_owned()),
        }
    }

    /// `text` read as a hello.
    fn read(text: &str) -> Result<Hello, HelloError> {
        futures_lite::future::block_on(Hello::read(&mut Cursor::new(text)))
    }

    #[test]
    fn a_hello_is_read_back_and_nothing_after_it() {
        let text = hello().to_text().expect("it can be said");
        let mut input = Cursor::new([text.as_bytes(), b"\0rest"].concat());
        let read = futures_lite::future::block_on(async {
            let read = Hello::read(&mut input).await;
            let mut rest = Vec::new();
            input.read_to_end(&mut rest).await.expect("bytes in memory");
            assert_eq!(rest, b"\0rest");
            read
        });
        assert_eq!(read.expect("a hello"), hello());
    }

    #[test]
    fn a_program_of_no_tile_and_a_newer_one_are_understood() {
        let read = read("SCOPEWRIGHT-API 1\nwire w0.0\nname x\nmood good\n\n").expect("a hello");
        assert_eq!((read.tile, read.project, read.version.as_str()), (None, None, ""));
    }

    #[test]
    fn what_is_no_hello_is_refused() {
        for text in [
            "GET / HTTP/1.1\r\n\r\n\n\n",
            "SCOPEWRIGHT-API 2\nwire w0.0\nname x\n\n",
            "SCOPEWRIGHT-API 1\nname x\n\n",
            "SCOPEWRIGHT-API 1\nwire w0.0\n\n",
            "SCOPEWRIGHT-API 1\nwire w0.0\nname x\nname y\n\n",
            "SCOPEWRIGHT-API 1\nwire w0.0\nname x\u{1b}[2J\n\n",
            "SCOPEWRIGHT-API 1\nwire w0.0\nname x\ntile 0001\n\n",
            "SCOPEWRIGHT-API 1\nwire w0.0\nname x\n",
        ] {
            assert!(read(text).is_err(), "{text:?}");
        }
        assert!(matches!(read(&"x".repeat(HELLO_LEN_MAX + 1)), Err(HelloError::TooLong)));
    }

    #[test]
    fn a_name_cannot_add_a_line() {
        let faked = Hello { name: format!("x\ntile {TOKEN}"), ..hello() };
        assert!(matches!(faked.to_text(), Err(HelloError::Part("name"))));
    }

    #[test]
    fn a_token_is_never_shown() {
        assert!(!format!("{:?}", hello()).contains(TOKEN));
        let almost = TOKEN.replace('f', "g");
        let error = read(&format!("SCOPEWRIGHT-API 1\nwire w0.0\nname x\ntile {almost}\n\n")).expect_err("no token");
        assert!(!format!("{error:?} {error}").contains(&almost));
    }

    #[test]
    fn an_answer_is_read_back() {
        let taken = Answer {
            app_version: "0.37.0-beta.2".to_owned(),
            wire: WireVersion::new(0, 0),
            outcome: Ok(Millis::new(1_766_750_000_000)),
        };
        let refusals = [
            Refusal::Full,
            Refusal::Hello,
            Refusal::Tile,
            Refusal::Project,
            Refusal::Actors,
            Refusal::Other,
        ];
        let refused = refusals.map(|why| Answer { outcome: Err(why), ..taken.clone() });
        for answer in refused.iter().chain([&taken]) {
            assert_eq!(&Answer::parse(&answer.to_text()).expect("an answer"), answer);
        }
        assert!(Answer::parse("HTTP/1.1 400 Bad Request\n").is_err());
    }
}
