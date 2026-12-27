//! The one look at another PC before an agent starts there (AI-32): which of the agents' programs its login shell finds.
//!
//! `ssh` runs without a terminal and asks nothing: where it would ask, the look ends, and the tile's own `ssh` asks later. It
//! takes in no key of an unknown host. What it runs there is one fixed command, and nothing of the answer but a yes or a no
//! for each program is taken.

#[cfg(any(unix, windows))]
pub use asking::look_there;

use crate::{Preset, RemoteError};
use ww_si::Millis;

/// How long a look may take, the login included.
pub const LOOK_WAIT_MAX: Millis<u32> = Millis::new(10_000);

/// The line before the answer, and the one after it.
#[cfg(any(unix, windows, test))]
const BEGIN: &str = "SCOPEWRIGHT-LOOK";
#[cfg(any(unix, windows, test))]
const END: &str = "SCOPEWRIGHT-END";

/// The programs of agents that another PC has.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FarPrograms {
    found: Vec<Preset>,
}

impl FarPrograms {
    /// A PC with the programs of `found`.
    pub const fn new(found: Vec<Preset>) -> Self {
        Self { found }
    }

    /// Whether `preset` can start there: its program was found, or it is one every PC has.
    pub fn has(&self, preset: Preset) -> bool {
        preset.program().is_none() || self.found.contains(&preset)
    }
}

/// Why a look says nothing of the programs.
#[derive(Debug)]
pub enum LookError {
    /// The PC is none that `ssh` may be given.
    Host(RemoteError),
    /// `ssh` did not start.
    Start(std::io::Error),
    /// `ssh` did not get in: it would ask something, or it did not reach the PC.
    NoLogin,
    /// It took longer than [LOOK_WAIT_MAX].
    TimedOut,
    /// What came is not the answer.
    Unread,
}

impl core::fmt::Display for LookError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Host(why) => why.fmt(f),
            Self::Start(error) => write!(f, "ssh did not start: {error}"),
            Self::NoLogin => f.write_str("ssh did not get in without a question"),
            Self::TimedOut => write!(f, "no answer came within {} s", core::time::Duration::from(LOOK_WAIT_MAX).as_secs()),
            Self::Unread => f.write_str("its shell did not say which programs it has"),
        }
    }
}

impl core::error::Error for LookError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Host(why) => Some(why),
            Self::Start(error) => Some(error),
            Self::NoLogin | Self::TimedOut | Self::Unread => None,
        }
    }
}

/// The programs in `output`: between the two lines one for each program, in the order asked for, and nothing else. A greeting
/// before them is passed over.
#[cfg(any(unix, windows, test))]
fn parse(output: &[u8]) -> Option<FarPrograms> {
    let text = String::from_utf8_lossy(output);
    let mut lines = text.lines().skip_while(|line| *line != BEGIN).skip(1);
    let mut found = Vec::new();
    for preset in Preset::ALL {
        let Some(program) = preset.program() else { continue };
        match lines.next()?.strip_prefix(program)? {
            " yes" => found.push(preset),
            " no" => {}
            _ => return None,
        }
    }
    (lines.next()? == END).then_some(FarPrograms { found })
}

/// The run of `ssh` that looks.
#[cfg(any(unix, windows))]
mod asking {
    use super::{END, FarPrograms, LOOK_WAIT_MAX, LookError, parse};
    use crate::remote::{checked_host, quoted};
    use crate::{Preset, ShellEnv, alone};
    use core::time::Duration;
    use std::io::{BufRead as _, BufReader, Read};
    use std::path::Path;
    use std::process::{Child, Command, Stdio};
    use std::sync::mpsc::{Receiver, RecvTimeoutError, sync_channel};
    use std::time::Instant;
    use ww_si::{Bytes, Millis};

    /// Most that is read of what comes: a greeting and a few short lines.
    const OUTPUT_MAX: Bytes<u64> = Bytes::new(64 * 1024);

    /// The exit code of `ssh` itself, for a PC it did not get into.
    const SSH_FAILED: i32 = 255;

    /// How often the look asks whether `ssh` is over, once its output is.
    const OVER_EVERY: Duration = Duration::from_millis(10);

    /// What `ssh` is told: no terminal and no question, no key taken in, and nothing else that the person's settings let a
    /// session of theirs do, such as a forwarded port or a shared connection that stays.
    const OPTIONS: [&str; 19] = [
        "-T",
        "-n",
        "-a",
        "-x",
        "-o",
        "BatchMode=yes",
        "-o",
        "StrictHostKeyChecking=yes",
        "-o",
        "UpdateHostKeys=no",
        "-o",
        "ClearAllForwardings=yes",
        "-o",
        "ControlMaster=no",
        "-o",
        "PermitLocalCommand=no",
        "-o",
        "RemoteCommand=none",
        // the host is no option, whatever its name
        "--",
    ];

    /// Which programs of agents the PC `host` has, as its login shell finds them, by the program `ssh` of this PC with the
    /// variables of `env`. It blocks up to [LOOK_WAIT_MAX], so never on the UI's thread.
    ///
    /// # Errors
    ///
    /// [LookError].
    pub fn look_there(ssh: &Path, host: &str, env: &ShellEnv) -> Result<FarPrograms, LookError> {
        look_within((ssh, env), host, LOOK_WAIT_MAX)
    }

    /// As [look_there], for at most `wait`.
    pub(super) fn look_within((ssh, env): (&Path, &ShellEnv), host: &str, wait: Millis<u32>) -> Result<FarPrograms, LookError> {
        let host = checked_host(host).map_err(LookError::Host)?;
        let until = Instant::now() + Duration::from(wait);
        let mut command = quiet(ssh);
        command.args(OPTIONS).arg(host).arg(question());
        // The ssh of a PC on the way there hears no BatchMode: it has no terminal, and opens no window to ask in.
        command.envs(env.for_program(ssh)).env("SSH_ASKPASS_REQUIRE", "never");
        Look::start(command)?.answer(until)
    }

    /// The command that runs `ssh` away from the terminal the app was started in.
    #[cfg(unix)]
    fn quiet(ssh: &Path) -> Command {
        alone::command(ssh, cfg!(target_os = "linux") && alone::is_in_terminal())
    }

    /// The command that runs `ssh`.
    #[cfg(windows)]
    fn quiet(ssh: &Path) -> Command {
        alone::command(ssh)
    }

    /// The one command that a look runs. The login shell there finds the programs, as it does for a start.
    ///
    /// Each line of the answer is its own `echo`, and the markers are in two parts: a shell that prints the command it runs
    /// prints no marker.
    pub(super) fn question() -> String {
        let programs: Vec<&str> = Preset::ALL.into_iter().filter_map(Preset::program).collect();
        let look = format!(
            r#"echo; echo SCOPEWRIGHT-"LOOK"; for p in {}; do if command -v "$p" >/dev/null 2>&1; then echo "$p yes"; else echo "$p no"; fi; done; echo SCOPEWRIGHT-"END""#,
            programs.join(" ")
        );
        let look = format!("exec /bin/sh -c {}", quoted(&look));
        let shell = format!(r#"exec "${{SHELL:-/bin/sh}}" -l -i -c {}"#, quoted(&look));
        format!("exec /bin/sh -c {}", quoted(&shell))
    }

    /// An `ssh` that looks; it is gone once this is dropped, with what it started.
    struct Look {
        ssh: Child,
        /// What it printed up to the last line of the answer, or to its end.
        output: Receiver<Vec<u8>>,
        /// It was waited for: its number may be another program's.
        is_over: bool,
    }

    impl Drop for Look {
        fn drop(&mut self) {
            if !self.is_over {
                alone::end(&mut self.ssh);
            }
        }
    }

    impl Look {
        fn start(mut command: Command) -> Result<Self, LookError> {
            command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
            let mut ssh = command.spawn().map_err(LookError::Start)?;
            let printed = ssh.stdout.take();
            let (sender, output) = sync_channel(1);
            let look = Self { ssh, output, is_over: false };
            let reader = std::thread::Builder::new().name("ssh-look".to_owned()).spawn(move || {
                let read = printed.map(read).unwrap_or_default();
                // Nobody waits any more once the time is over.
                let _taken = sender.send(read);
            });
            reader.map_err(LookError::Start)?;
            Ok(look)
        }

        /// What it says before `until`.
        fn answer(&mut self, until: Instant) -> Result<FarPrograms, LookError> {
            let output = self.output.recv_timeout(until.saturating_duration_since(Instant::now()));
            match output {
                Ok(output) => match parse(&output) {
                    Some(programs) => Ok(programs),
                    None => Err(self.why(until)),
                },
                Err(RecvTimeoutError::Timeout) => Err(LookError::TimedOut),
                Err(RecvTimeoutError::Disconnected) => Err(LookError::Unread),
            }
        }

        /// Why its output holds no answer, which its exit code tells.
        fn why(&mut self, until: Instant) -> LookError {
            loop {
                match self.ssh.try_wait() {
                    Ok(Some(status)) => {
                        self.is_over = true;
                        let is_ssh = status.code() == Some(SSH_FAILED);
                        return if is_ssh { LookError::NoLogin } else { LookError::Unread };
                    }
                    Ok(None) if Instant::now() < until => std::thread::sleep(OVER_EVERY),
                    Ok(None) => return LookError::TimedOut,
                    Err(_unknown) => return LookError::Unread,
                }
            }
        }
    }

    /// What `printed` holds up to the last line of the answer, its end or [OUTPUT_MAX]. A program that the login shell left
    /// behind keeps the output open, so the end may never come.
    fn read(printed: impl Read) -> Vec<u8> {
        let mut printed = BufReader::new(printed.take(OUTPUT_MAX.get()));
        let mut output = Vec::new();
        loop {
            let begin = output.len();
            // An output that breaks ends the text; without its last line it is no answer.
            let is_over = !matches!(printed.read_until(b'\n', &mut output), Ok(1..));
            let is_last = output.get(begin..).is_some_and(|line| line.trim_ascii_end() == END.as_bytes());
            if is_over || is_last {
                return output;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{FarPrograms, parse};
    use crate::Preset;

    #[test]
    fn a_yes_or_a_no_for_each_program_is_read_after_a_greeting() {
        let answer = b"Welcome!\nclaude yes\n\xff\n\nSCOPEWRIGHT-LOOK\nclaude yes\ncodex no\ngemini yes\nSCOPEWRIGHT-END\nbye";
        let programs = parse(answer).expect("an answer");
        assert_eq!(programs, FarPrograms::new(vec![Preset::Claude, Preset::Gemini]));
        assert!(programs.has(Preset::Claude) && !programs.has(Preset::Codex));
        assert!(programs.has(Preset::Shell), "every PC has a shell");
    }

    #[test]
    fn anything_else_is_no_answer() {
        for answer in [
            "",
            "SCOPEWRIGHT-LOOK\n",
            "claude yes\ncodex yes\ngemini yes\nSCOPEWRIGHT-END\n",
            "SCOPEWRIGHT-LOOK\nclaude yes\ncodex yes\ngemini yes\n",
            "SCOPEWRIGHT-LOOK\nclaude yes\ncodex yes\nSCOPEWRIGHT-END\n",
            "SCOPEWRIGHT-LOOK\ncodex yes\nclaude yes\ngemini yes\nSCOPEWRIGHT-END\n",
            "SCOPEWRIGHT-LOOK\nclaude yes\ncodex yes\ngemini yes\nmore\nSCOPEWRIGHT-END\n",
            "SCOPEWRIGHT-LOOK\nclaude maybe\ncodex yes\ngemini yes\nSCOPEWRIGHT-END\n",
            "SCOPEWRIGHT-LOOK\nclaude yes \ncodex yes\ngemini yes\nSCOPEWRIGHT-END\n",
            "SCOPEWRIGHT-LOOK\nclaude\ncodex yes\ngemini yes\nSCOPEWRIGHT-END\n",
        ] {
            assert_eq!(parse(answer.as_bytes()), None, "{answer:?}");
        }
    }

    /// An `ssh` of the tests' own: a script that gets the arguments of a look.
    #[cfg(unix)]
    mod with_ssh {
        use super::super::asking::{look_within, question};
        use super::super::{FarPrograms, LookError};
        use crate::{Preset, RemoteError, ShellEnv};
        use std::os::unix::fs::PermissionsExt as _;
        use std::path::{Path, PathBuf};
        use tempfile::TempDir;
        use ww_si::Millis;

        /// The wait after which something that never comes fails its test.
        const WAIT_MAX: Millis<u32> = Millis::new(20_000);

        fn script(file: &Path, text: &str) {
            std::fs::write(file, format!("#!/bin/sh\n{text}\n")).expect("a scratch file");
            std::fs::set_permissions(file, std::fs::Permissions::from_mode(0o700)).expect("it may be run");
        }

        /// An `ssh` that runs `text`, in a folder of its own.
        fn ssh(text: &str) -> (TempDir, PathBuf) {
            let folder = tempfile::tempdir().expect("a scratch folder");
            let ssh = folder.path().join("ssh");
            script(&ssh, text);
            (folder, ssh)
        }

        fn look(ssh: &Path, host: &str) -> Result<FarPrograms, LookError> {
            look_within((ssh, &ShellEnv::default()), host, WAIT_MAX)
        }

        #[test]
        fn the_login_shell_there_says_what_it_finds() {
            // The shell of that PC greets, prints the command it runs, and finds one program.
            let (folder, ssh) = ssh("printf '%s\\n' \"$@\" >\"$0.args\"\nfor word; do last=$word; done\n\
                                     SHELL=\"${0%/*}/shell\" exec /bin/sh -c \"$last\"");
            let bin = folder.path().join("bin");
            std::fs::create_dir(&bin).expect("a scratch folder");
            script(&bin.join("codex"), "exit 1");
            script(
                &folder.path().join("shell"),
                "printf 'Welcome. '\necho \"$4\"\nPATH=\"${0%/*}/bin\"\nexport PATH\nexec /bin/sh -c \"$4\"",
            );
            let programs = look(&ssh, " ann@build ").expect("an answer");
            assert_eq!(programs, FarPrograms::new(vec![Preset::Codex]));

            let args = std::fs::read_to_string(folder.path().join("ssh.args")).expect("it ran");
            let args: Vec<&str> = args.lines().collect();
            let at = args.iter().position(|arg| *arg == "--").expect("the options end");
            assert_eq!(args.get(at + 1..), Some(["ann@build", question().as_str()].as_slice()));
            for option in ["BatchMode=yes", "StrictHostKeyChecking=yes", "-T"] {
                assert!(args.iter().take(at).any(|arg| *arg == option), "{option}");
            }
        }

        #[test]
        fn a_host_that_looks_like_an_option_starts_nothing() {
            let (folder, ssh) = ssh(": >\"$0.ran\"");
            for host in ["-oProxyCommand=x", " -F/tmp/x", "ann@-oProxyCommand", "a;id", "$(id)", "a b"] {
                assert!(matches!(look(&ssh, host), Err(LookError::Host(RemoteError::Host))), "{host}");
            }
            assert!(matches!(look(&ssh, " "), Err(LookError::Host(RemoteError::NoHost))));
            assert!(!folder.path().join("ssh.ran").exists());
        }

        #[test]
        fn one_that_would_ask_is_told_from_one_that_answers_nonsense() {
            let (_folder, asks) = ssh("exit 255");
            assert!(matches!(look(&asks, "build"), Err(LookError::NoLogin)));
            let (_folder, other) = ssh("echo no such command\nexit 1");
            assert!(matches!(look(&other, "build"), Err(LookError::Unread)));
            let none = other.with_file_name("none");
            assert!(look(&none, "build").is_err(), "there is no ssh");
        }

        #[test]
        fn an_endless_answer_is_cut() {
            let (_folder, ssh) = ssh("while echo SCOPEWRIGHT-LOOK; do :; done 2>/dev/null");
            assert!(look(&ssh, "build").is_err());
        }

        #[test]
        fn one_that_hangs_ends_with_the_time() {
            let (_folder, ssh) = ssh("sleep 600 &\nwait");
            let ended = look_within((&ssh, &ShellEnv::default()), "build", Millis::new(0));
            assert!(matches!(ended, Err(LookError::TimedOut)));
        }

        #[test]
        fn a_program_left_behind_does_not_hold_the_answer() {
            let (_folder, ssh) = ssh("sleep 600 &\n\
                                      printf 'SCOPEWRIGHT-LOOK\\nclaude no\\ncodex no\\ngemini no\\nSCOPEWRIGHT-END\\n'");
            assert_eq!(look(&ssh, "build").expect("an answer"), FarPrograms::default());
        }
    }
}
