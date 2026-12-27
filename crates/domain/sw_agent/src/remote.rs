//! An agent on another PC (AI-32): what the person keeps of one, the `ssh` command that starts it, and how it gets the
//! tile's token.
//!
//! `ssh` runs with the person's own settings and asks its own questions in the tile's terminal. What it runs there is a
//! short `sh` script. The token is not in it, as everybody sees the arguments of a program: once the script has turned the
//! terminal's echo off it prints a mark of this start alone, and the app answers with the token ([Handover]).
//!
//! The script keeps the token, the bridge from stdio to the app and an MCP configuration in a folder of mode 0700, gone
//! once the command ends. The command finds them in its environment ([ADDRESS_VARIABLE] and the ones beside it).

use crate::command::{SERVER, claude_talk, codex_talk, gemini_talk};
use crate::remote_bridge::bridge;
use crate::remote_end::{ends, keeps};
use crate::{Command, Conversation, OtherPc, Preset, TILE_VARIABLE, Token, WINDOW_VARIABLE};
use serde::{Deserialize, Serialize};
use std::net::SocketAddr;
use std::path::Path;

/// The environment variable with the address of the app an agent on another PC connects to: `100.64.0.1:47290`.
pub const ADDRESS_VARIABLE: &str = "SCOPEWRIGHT_ADDRESS";

/// The variable there with the command line of Scopewright's MCP server.
pub const MCP_VARIABLE: &str = "SCOPEWRIGHT_MCP";

/// The variable there with the file that names that server, as `claude --mcp-config` takes it.
pub const CONFIG_VARIABLE: &str = "SCOPEWRIGHT_MCP_CONFIG";

/// The variable there with the folder of this start.
pub const RUN_VARIABLE: &str = "SCOPEWRIGHT_RUN";

/// Most agents on other PCs this PC keeps; the one kept longest goes first.
pub const REMOTES_MAX: usize = 64;

/// Most hosts taken from the settings of `ssh`.
pub const HOSTS_MAX: usize = 256;

/// The command that starts the person's shell on another PC. The login shell runs it, so it reads the shell's own files alone.
const SHELL: &str = r#"exec "${SHELL:-/bin/sh}""#;

/// Longest name of a host, in bytes, as DNS has it.
const HOST_LEN_MAX: usize = 253;

/// Longest name of a host in the name of an agent, in characters.
const SHORT_LEN_MAX: usize = 32;

/// An agent on another PC, as this PC keeps it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Remote {
    /// What the person calls it.
    pub name: String,
    /// The PC as `ssh` takes it: a name of its settings, or `user@host`.
    pub host: String,
    /// What the command starts, which decides its arguments.
    pub preset: Preset,
    /// The command line, which `sh` reads on that PC. The arguments of Claude and Codex follow it.
    pub command: String,
    /// The folder there; empty for the home folder.
    pub folder: String,
}

/// Why an agent on another PC is not started.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemoteError {
    /// No host is named.
    NoHost,
    /// The host has a character no name or address has.
    Host,
    /// No command is named.
    NoCommand,
    /// The command or the folder has a line break or another control character.
    Control,
}

impl RemoteError {
    /// It in words.
    pub const fn text(self) -> &'static str {
        match self {
            Self::NoHost => "Name the PC first: a host of your ssh settings, or user@host",
            Self::Host => "The host may have letters, digits and . - _ : @ [ ] alone, and starts with none of - and @",
            Self::NoCommand => "Type the command that starts the agent there first",
            Self::Control => "The command and the folder are one line each",
        }
    }
}

impl core::fmt::Display for RemoteError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(self.text())
    }
}

impl core::error::Error for RemoteError {}

impl Remote {
    /// The command that starts `preset` there where the person typed none; empty for [Preset::Other].
    pub fn own_command(preset: Preset) -> &'static str {
        match preset {
            Preset::Shell => SHELL,
            Preset::Claude | Preset::Codex | Preset::Gemini | Preset::Other => preset.program().unwrap_or_default(),
        }
    }

    /// Whether it starts its preset by [Self::own_command], so a PC without that program cannot start it.
    pub fn is_own_command(&self) -> bool {
        self.preset != Preset::Other && self.command.trim() == Self::own_command(self.preset)
    }

    /// Whether it may be started: its host is never read as an option of `ssh` or by a shell.
    ///
    /// # Errors
    ///
    /// [RemoteError].
    pub fn check(&self) -> Result<(), RemoteError> {
        checked_host(&self.host)?;
        if self.command.trim().is_empty() {
            return Err(RemoteError::NoCommand);
        }
        if [&self.command, &self.folder].iter().any(|text| text.trim().contains(char::is_control)) {
            return Err(RemoteError::Control);
        }
        Ok(())
    }

    /// The PC it runs on.
    pub fn pc(&self) -> OtherPc {
        OtherPc {
            short: self.short_host(),
            address: self.host.trim().to_owned(),
            is_typed: self.preset.program() != Some(self.command.trim()),
        }
    }

    /// The host in the name of its agent ([short_host]).
    pub fn short_host(&self) -> String {
        short_host(&self.host)
    }

    /// Whether `other` runs on the same PC in the same folder: then the last conversation there may be the other's.
    pub fn is_beside(&self, other: &Self) -> bool {
        (self.host.trim(), self.folder.trim()) == (other.host.trim(), other.folder.trim())
    }
}

/// The PC `host` in the name of an agent there: `build-1` of `ann@build-1.example.org`.
pub fn short_host(host: &str) -> String {
    let host = host.trim();
    let host = host.rsplit_once('@').map_or(host, |(_, host)| host);
    let is_address = host.contains([':', '[']) || host.chars().all(|c| c.is_ascii_digit() || c == '.');
    let first = if is_address { host } else { host.split('.').next().unwrap_or(host) };
    first.chars().take(SHORT_LEN_MAX).collect()
}

/// The PC `host` without the blanks around it, when `ssh` can only read it as one: never as an option, and no shell finds
/// anything in it.
///
/// # Errors
///
/// [RemoteError::NoHost] and [RemoteError::Host].
pub(crate) fn checked_host(host: &str) -> Result<&str, RemoteError> {
    let host = host.trim();
    if host.is_empty() {
        return Err(RemoteError::NoHost);
    }
    let is_plain = |c: char| c.is_ascii_alphanumeric() || ".-_:@[]".contains(c);
    if host.len() > HOST_LEN_MAX || host.starts_with(['-', '@']) || host.contains("@-") || !host.chars().all(is_plain) {
        return Err(RemoteError::Host);
    }
    Ok(host)
}

/// The hosts that `text`, the settings of `ssh`, names: no patterns and none that [Remote::check] refuses, each once, at most
/// [HOSTS_MAX].
pub fn hosts(text: &str) -> Vec<String> {
    let mut hosts: Vec<String> = Vec::new();
    for line in text.lines() {
        let mut words = line.split([' ', '\t', '=', '"']).filter(|word| !word.is_empty());
        if !words.next().is_some_and(|key| key.eq_ignore_ascii_case("host")) {
            continue;
        }
        for host in words.take_while(|word| !word.starts_with('#')) {
            if checked_host(host).is_ok() && hosts.len() < HOSTS_MAX && !hosts.iter().any(|known| known == host) {
                hosts.push(host.to_owned());
            }
        }
    }
    hosts
}

/// Hands the token to the script on the other PC, over the terminal that `ssh` made.
pub struct Handover {
    /// What the script prints once the terminal repeats nothing.
    mark: Vec<u8>,
    /// The end of what was printed, shorter than the mark.
    tail: Vec<u8>,
    /// What the script waits for; `None` once it was told.
    secret: Option<Vec<u8>>,
}

impl core::fmt::Debug for Handover {
    /// Without the secret.
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Handover").field("is_done", &self.secret.is_none()).finish_non_exhaustive()
    }
}

impl Handover {
    /// Looks for the mark in `printed`, the next bytes of the terminal; what to send, once.
    pub fn answer(&mut self, printed: &[u8]) -> Option<Vec<u8>> {
        self.secret.as_ref()?;
        self.tail.extend(printed);
        if self.tail.windows(self.mark.len()).any(|bytes| bytes == self.mark) {
            self.tail = Vec::new();
            return self.secret.take();
        }
        let over = self.tail.len().saturating_sub(self.mark.len() - 1);
        self.tail.drain(..over);
        None
    }
}

/// The start of an agent on another PC.
#[derive(Debug, Clone, Copy)]
pub struct Trip<'a> {
    /// The agent.
    pub remote: &'a Remote,
    /// The program `ssh` of this PC.
    pub ssh: &'a Path,
    /// Where the app takes the agent's connection.
    pub address: SocketAddr,
    /// The tile's token.
    pub token: &'a Token,
    /// Random, for every start of the tile: one ends what the others left running there.
    pub run: &'a Token,
    /// Random, for this start alone: a server that is not logged in to yet cannot print the mark.
    pub mark: &'a Token,
    /// The conversation.
    pub conversation: &'a Conversation,
    /// Whether a new conversation starts with a short prompt.
    pub greets: bool,
}

/// The command that starts `trip`, and what hands the token over.
///
/// It changes no trust: the person's settings of `ssh` hold, and `ssh` asks about an unknown host in the terminal. Two
/// options are set: the connection counts as lost after a minute without an answer, and no key of the terminal is read by
/// `ssh` itself, as a text pasted for the agent may hold its escape.
///
/// # Errors
///
/// [RemoteError], as [Remote::check].
pub fn remote_command(trip: &Trip<'_>) -> Result<(Command, Handover), RemoteError> {
    trip.remote.check()?;
    let options = [
        "-t",
        "-e",
        "none",
        "-o",
        "ServerAliveInterval=15",
        "-o",
        "ServerAliveCountMax=4",
        "--",
    ];
    let mut args: Vec<String> = options.map(str::to_owned).to_vec();
    args.push(trip.remote.host.trim().to_owned());
    // The login shell there may be fish, which reads no `sh`.
    args.push(format!("exec /bin/sh -c {}", quoted(&script(trip))));
    let command = Command { program: trip.ssh.to_owned(), args, env: Vec::new() };
    let mark = format!("\u{1b}]7502;{}\u{7}", trip.mark.to_text()).into_bytes();
    // The first line end closes what the person may have typed ahead.
    let secret = format!("\nSCOPEWRIGHT-TILE {}\n", trip.token.to_text()).into_bytes();
    Ok((command, Handover { mark, tail: Vec::new(), secret: Some(secret) }))
}

/// `text` as one word of `sh`, bash, zsh and fish. Fish reads a backslash in single quotes, so none stands there.
pub(crate) fn quoted(text: &str) -> String {
    let mut word = String::from("'");
    for c in text.chars() {
        match c {
            '\'' => word.push_str(r#"'"'"'"#),
            '\\' => word.push_str(r#"'"\\"'"#),
            other => word.push(other),
        }
    }
    word.push('\'');
    word
}

/// `folder` as a word of `sh`, a leading `~` as the home folder there.
fn folder_word(folder: &str) -> String {
    let folder = folder.trim();
    match folder.strip_prefix('~') {
        _ if folder.is_empty() => r#""$HOME""#.to_owned(),
        Some(below) if below.is_empty() || below.starts_with('/') => format!(r#""$HOME"{}"#, quoted(below)),
        _ => quoted(folder),
    }
}

/// What the script runs in the end, as a script of its own: the folder and the command.
fn start(trip: &Trip<'_>) -> String {
    let command = trip.remote.command.trim();
    let server = match trip.remote.preset {
        Preset::Claude => format!(r#" --mcp-config "${CONFIG_VARIABLE}""#),
        Preset::Codex => {
            format!(r#" -c 'mcp_servers.{SERVER}.command="/bin/sh"' -c "mcp_servers.{SERVER}.args=[\"${RUN_VARIABLE}/bridge\"]""#)
        }
        // Gemini takes no server for one start: the variables alone name it.
        Preset::Gemini | Preset::Shell | Preset::Other => String::new(),
    };
    let talk = match trip.remote.preset {
        Preset::Claude => claude_talk(trip.conversation, trip.greets),
        Preset::Codex => codex_talk(trip.conversation, trip.greets),
        Preset::Gemini => gemini_talk(trip.conversation),
        Preset::Shell | Preset::Other => Vec::new(),
    };
    let talk: String = talk.iter().map(|word| format!(" {}", quoted(word))).collect();
    format!("cd -- {} || exit 1\n{command}{server}{talk}\n", folder_word(&trip.remote.folder))
}

/// What `ssh` runs.
fn script(trip: &Trip<'_>) -> String {
    let (mark, address) = (trip.mark.to_text(), trip.address);
    let (bridge, start) = (quoted(&bridge(address)), quoted(&start(trip)));
    let (keeps, ends) = (keeps(trip.run), ends(trip.run));
    format!(
        r#"umask 077
unset {WINDOW_VARIABLE}
run=$(mktemp -d "${{XDG_RUNTIME_DIR:-/tmp}}/scopewright-XXXXXX" 2>/dev/null || mktemp -d /tmp/scopewright-XXXXXX) || exit 1
trap 'rm -rf "$run"' EXIT
trap 'exit 129' HUP
trap 'exit 143' TERM
case $run in *[!A-Za-z0-9/._-]*) echo "Scopewright: the folder $run has a character it cannot use"; exit 1;; esac
{keeps}
was=$(stty -g) && stty -echo || exit 1
printf '\033]7502;%s\007' {mark}
token=
while IFS= read -r line; do
  case $line in "SCOPEWRIGHT-TILE "*) token=${{line#* }}; break;; esac
done
stty "$was"
[ -n "$token" ] || exit 1
{ends}
printf '%s\n' "$token" >"$run/token"
printf '%s' {bridge} >"$run/bridge"
printf '%s' {start} >"$run/start"
printf '{{"mcpServers":{{"{SERVER}":{{"command":"/bin/sh","args":["%s/bridge"]}}}}}}\n' "$run" >"$run/mcp.json"
{RUN_VARIABLE}=$run {ADDRESS_VARIABLE}={address} {TILE_VARIABLE}=$token
{MCP_VARIABLE}="/bin/sh $run/bridge" {CONFIG_VARIABLE}=$run/mcp.json
export {RUN_VARIABLE} {ADDRESS_VARIABLE} {TILE_VARIABLE} {MCP_VARIABLE} {CONFIG_VARIABLE}
command -v scopewright >/dev/null 2>&1 || command -v socat >/dev/null 2>&1 || command -v nc >/dev/null 2>&1 ||
  echo 'Scopewright: this PC has none of scopewright, socat and nc, so the agent cannot connect'
"${{SHELL:-/bin/sh}}" -l -i -c 'exec /bin/sh "${RUN_VARIABLE}/start"'
"#
    )
}

#[cfg(test)]
mod tests {
    use super::{Handover, Remote, RemoteError, Trip, folder_word, hosts, quoted, remote_command};
    use crate::{Command, Conversation, Preset, Token};
    use std::net::SocketAddr;
    use std::path::Path;

    const ID: &str = "6f1c1f0e-6b7e-4b52-9a39-0d5a5a0c7f11";

    fn remote(host: &str, preset: Preset, command: &str) -> Remote {
        Remote {
            name: "build".to_owned(),
            host: host.to_owned(),
            preset,
            command: command.to_owned(),
            folder: "~/it's here".to_owned(),
        }
    }

    #[test]
    fn only_the_presets_own_command_is_known_to_be_its_program() {
        let is_typed = |preset, command| remote("build", preset, command).pc().is_typed;
        assert!(!is_typed(Preset::Claude, " claude "));
        assert!(!is_typed(Preset::Codex, "codex"));
        for command in ["codex", "claude --model opus", "./claude", "env X=1 claude", "claude; other"] {
            assert!(is_typed(Preset::Claude, command), "{command}");
        }
        assert!(is_typed(Preset::Other, "claude"));
    }

    fn started(remote: &Remote, conversation: &Conversation) -> Result<(Command, Handover), RemoteError> {
        remote_command(&Trip {
            remote,
            ssh: Path::new("/usr/bin/ssh"),
            address: SocketAddr::from(([100, 64, 0, 1], 47290)),
            token: &Token::new([7; 16]),
            run: &Token::new([8; 16]),
            mark: &Token::new([9; 16]),
            conversation,
            greets: true,
        })
    }

    #[test]
    fn a_host_is_never_an_option_or_read_by_a_shell() {
        let new = Conversation::New(ID.to_owned());
        for (host, why) in [
            ("", RemoteError::NoHost),
            ("-oProxyCommand=x", RemoteError::Host),
            ("ann@-oProxyCommand", RemoteError::Host),
            ("@build", RemoteError::Host),
            ("a b", RemoteError::Host),
            ("$(id)", RemoteError::Host),
            ("a;id", RemoteError::Host),
            ("a%h", RemoteError::Host),
        ] {
            assert_eq!(started(&remote(host, Preset::Claude, "claude"), &new).err(), Some(why), "{host}");
        }
        let lines = remote("build", Preset::Other, "a\nb");
        assert_eq!(lines.check(), Err(RemoteError::Control));
        assert_eq!(remote("build", Preset::Other, " ").check(), Err(RemoteError::NoCommand));
        assert_eq!(remote("ann@build-1.example.org", Preset::Claude, "claude").check(), Ok(()));
    }

    #[test]
    fn gemini_and_a_shell_get_the_variables_and_no_argument_of_a_server() {
        let script = |preset, conversation: &Conversation| {
            let remote = Remote {
                folder: String::new(),
                ..remote("build", preset, Remote::own_command(preset))
            };
            assert!(remote.is_own_command(), "{preset:?}");
            let (command, _handover) = started(&remote, conversation).expect("it starts");
            command.args.last().expect("a script").clone()
        };
        let new = Conversation::New(String::new());
        for (preset, last) in [(Preset::Gemini, "gemini"), (Preset::Shell, r#"exec "${SHELL:-/bin/sh}""#)] {
            let trip = script(preset, &new);
            assert!(trip.contains(last) && trip.contains(super::MCP_VARIABLE), "{trip}");
            assert!(!trip.contains("mcp_servers") && !trip.contains("--mcp-config"), "{trip}");
        }
        assert!(script(Preset::Gemini, &Conversation::Resume(None)).contains("--resume"));
    }

    #[test]
    fn only_a_program_of_the_presets_own_can_be_missing() {
        assert!(!remote("build", Preset::Codex, "~/bin/codex").is_own_command());
        assert!(!remote("build", Preset::Other, "").is_own_command());
        assert!(!remote("build", Preset::Shell, "fish").is_own_command());
    }

    #[test]
    fn the_token_is_in_no_argument_and_no_debug_text() {
        let claude = remote("build", Preset::Claude, "claude");
        let (command, handover) = started(&claude, &Conversation::New(ID.to_owned())).expect("it starts");
        let token = Token::new([7; 16]).to_text();
        assert!(!command.args.join(" ").contains(&token) && command.env.is_empty());
        assert!(!format!("{command:?}{handover:?}").contains(&token));
        assert!(
            command.args.iter().all(|arg| !arg.contains("StrictHostKeyChecking")),
            "the person's own setting holds"
        );
        let at = command.args.iter().position(|arg| arg == "--").expect("the options end");
        assert_eq!(command.args.get(at + 1).map(String::as_str), Some("build"));
    }

    #[test]
    fn the_mark_is_found_across_two_reads_and_answered_once() {
        let claude = remote("build", Preset::Claude, "claude");
        let (command, mut handover) = started(&claude, &Conversation::Pick).expect("it starts");
        let script = command.args.last().expect("a script").clone();
        assert_eq!(handover.answer(script.as_bytes()), None, "the script printed is not the mark");
        let mark = format!("welcome\r\n\u{1b}]7502;{}\u{7}more", Token::new([9; 16]).to_text());
        let (first, second) = mark.as_bytes().split_at(20);
        assert_eq!(handover.answer(first), None);
        let secret = handover.answer(second).expect("the mark is whole");
        assert_eq!(secret, format!("\nSCOPEWRIGHT-TILE {}\n", Token::new([7; 16]).to_text()).into_bytes());
        assert_eq!(handover.answer(mark.as_bytes()), None, "once");
    }

    #[test]
    fn the_agents_name_has_the_first_part_of_the_host() {
        let short = |host| remote(host, Preset::Claude, "claude").short_host();
        assert_eq!(short("ann@build-1.example.org"), "build-1");
        assert_eq!(short("100.64.0.9"), "100.64.0.9");
        assert_eq!(short("[fd7a::1]"), "[fd7a::1]");
    }

    #[test]
    fn hosts_come_without_patterns_and_comments() {
        let text = "Host * !github.com\n  User ann\nHost build-1 lab?\nhost = build-1 \"desk\" # mine\nHostName no\nHost -oProxyCommand a;id ann@-x\n";
        assert_eq!(hosts(text), ["build-1", "desk"], "and none that ssh could read as an option");
    }

    #[test]
    fn a_word_holds_no_backslash_in_single_quotes() {
        assert_eq!(quoted("it's"), r#"'it'"'"'s'"#);
        assert_eq!(quoted(r"a\b"), r#"'a'"\\"'b'"#);
        assert_eq!(folder_word(" "), r#""$HOME""#);
        assert_eq!(folder_word("~/a b"), r#""$HOME"'/a b'"#);
        assert_eq!(folder_word("~ann"), "'~ann'");
    }
}
