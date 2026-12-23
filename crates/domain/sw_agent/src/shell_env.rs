//! The environment of the person's login shell: an app started from the desktop has not the `PATH` a terminal has.
//!
//! The shell is asked once, off the UI's thread, for its variables between two markers. Its own output around them, such
//! as a greeting, is thrown away. Windows gives every program the same environment, so it asks nothing there.

use crate::{ADDRESS_VARIABLE, CONFIG_VARIABLE, MCP_VARIABLE, RUN_VARIABLE, TILE_VARIABLE, WINDOW_VARIABLE};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use ww_si::Millis;

/// How long the shell may take: then the app's own environment is used, and a notice says so.
pub const ENV_WAIT_MAX: Millis<u32> = Millis::new(5_000);

/// The variables of the place this app was started from: another app's tile, whose token is that tile's alone, and another
/// terminal. A program also inherits the app's own variables, so one the app has is given empty, not only left out.
const OF_ANOTHER_PLACE: [&str; 12] = [
    WINDOW_VARIABLE,
    TILE_VARIABLE,
    ADDRESS_VARIABLE,
    MCP_VARIABLE,
    CONFIG_VARIABLE,
    RUN_VARIABLE,
    "TERM_PROGRAM",
    "TERM_PROGRAM_VERSION",
    "TMUX",
    "TERMINFO",
    "COLUMNS",
    "LINES",
];

/// The variables that are only left out: the tile's terminal sets the first two itself, and a shell the others.
const LEFT_OUT: [&str; 6] = ["TERM", "COLORTERM", "PWD", "OLDPWD", "SHLVL", "_"];

/// The variables a program in a tile gets.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct ShellEnv {
    /// By name.
    pub variables: HashMap<String, String>,
    /// Why it is the app's own environment instead of the login shell's.
    pub fallback: Option<ShellEnvError>,
}

impl core::fmt::Debug for ShellEnv {
    /// Without the values: an environment holds keys and passwords.
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("ShellEnv")
            .field("variables", &self.variables.len())
            .field("fallback", &self.fallback)
            .finish()
    }
}

/// Why the login shell did not say its environment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShellEnvError {
    /// It took longer than [ENV_WAIT_MAX].
    TimedOut,
    /// It did not start.
    NotStarted,
    /// It printed no environment between the markers.
    Unread,
}

impl core::fmt::Display for ShellEnvError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::TimedOut => write!(f, "the login shell took longer than {ENV_WAIT_MAX}"),
            Self::NotStarted => f.write_str("the login shell did not start"),
            Self::Unread => f.write_str("the login shell printed no environment"),
        }
    }
}

impl core::error::Error for ShellEnvError {}

impl ShellEnv {
    /// The app's own environment, and why it is used; a variable that is not UTF-8 stays out.
    pub fn of_app(fallback: Option<ShellEnvError>) -> Self {
        let variables = std::env::vars_os().filter_map(|(name, value)| Some((name.into_string().ok()?, value.into_string().ok()?)));
        Self {
            variables: for_a_program(variables.collect(), is_the_apps),
            fallback,
        }
    }

    /// Asks the person's login shell; blocks up to [ENV_WAIT_MAX], so never on the UI's thread.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn ask() -> Self {
        match asked() {
            Some(Ok(variables)) => Self { variables: for_a_program(variables, is_the_apps), fallback: None },
            Some(Err(why)) => Self::of_app(Some(why)),
            None => Self::of_app(None),
        }
    }

    /// Its `PATH`.
    pub fn path(&self) -> Option<&str> {
        self.variables.iter().find(|(name, _)| is_path(name)).map(|(_, value)| value.as_str())
    }

    /// The variables for the file `program`: its folder stands last in `PATH`. A program found in an installer's folder
    /// may be a script whose interpreter lies beside it, as with npm and Homebrew.
    pub fn for_program(&self, program: &Path) -> HashMap<String, String> {
        let mut variables = self.variables.clone();
        let folder = program.parent().filter(|folder| folder.is_absolute());
        let path = variables.iter_mut().find(|(name, _)| is_path(name)).map(|(_, value)| value);
        if let Some((folder, path)) = folder.zip(path) {
            let mut folders: Vec<PathBuf> = std::env::split_paths(path.as_str()).collect();
            if !folders.iter().any(|on_path| on_path == folder) {
                folders.push(folder.to_owned());
                // A folder with the separator in its name cannot stand in `PATH`, which stays as it is then.
                if let Some(longer) = std::env::join_paths(folders).ok().and_then(|path| path.into_string().ok()) {
                    *path = longer;
                }
            }
        }
        variables
    }
}

/// Whether `name` is `PATH`, which Windows writes `Path`.
fn is_path(name: &str) -> bool {
    if cfg!(windows) {
        name.eq_ignore_ascii_case("PATH")
    } else {
        name == "PATH"
    }
}

/// Whether the app itself has the variable `name`.
fn is_the_apps(name: &str) -> bool {
    std::env::var_os(name).is_some()
}

/// `variables` without those of [LEFT_OUT] and [OF_ANOTHER_PLACE]; one of the second is empty where a program would
/// inherit it, as `is_inherited` says.
fn for_a_program(mut variables: HashMap<String, String>, is_inherited: impl Fn(&str) -> bool) -> HashMap<String, String> {
    variables.retain(|name, _| !LEFT_OUT.contains(&name.as_str()) && !OF_ANOTHER_PLACE.contains(&name.as_str()));
    let inherited = OF_ANOTHER_PLACE.into_iter().filter(|name| is_inherited(name));
    variables.extend(inherited.map(|name| (name.to_owned(), String::new())));
    variables
}

/// What the login shell says; `None` where the app's own environment is as good.
#[cfg(unix)]
fn asked() -> Option<Result<HashMap<String, String>, ShellEnvError>> {
    let in_terminal = asking::is_in_terminal();
    // `setsid`, which an interactive shell needs there, comes with Linux alone. Elsewhere an app started in a terminal has
    // the terminal's environment already.
    if in_terminal && !cfg!(target_os = "linux") {
        return None;
    }
    let shell = std::env::var_os("SHELL").unwrap_or_else(|| "/bin/sh".into());
    let asking = asking::Asking::start(shell.as_ref(), in_terminal);
    Some(asking.and_then(|mut asking| asking.answer(ENV_WAIT_MAX)))
}

/// Nothing to ask: the system gives every program the same environment.
#[cfg(not(any(unix, target_arch = "wasm32")))]
const fn asked() -> Option<Result<HashMap<String, String>, ShellEnvError>> {
    None
}

/// The run of the login shell that prints its environment.
#[cfg(unix)]
mod asking {
    use super::{ShellEnvError, parse};
    use rustix::process::{Pid, Signal, kill_process_group};
    use std::collections::HashMap;
    use std::io::{BufRead as _, BufReader, Read};
    use std::os::unix::process::CommandExt as _;
    use std::path::Path;
    use std::process::{Child, Command, Stdio};
    use std::sync::mpsc::{Receiver, RecvTimeoutError, sync_channel};
    use ww_si::{Bytes, Millis};

    /// Most that is read of what the shell prints: Linux gives a program at most 2 MiB of arguments and environment.
    const OUTPUT_MAX: Bytes<u64> = Bytes::new(4 << 20);

    /// A login shell that was asked for its environment.
    pub(super) struct Asking {
        /// The shell, the first of a process group of its own.
        shell: Child,
        /// What it printed up to the second marker, or to its end.
        pub(super) output: Receiver<Vec<u8>>,
        /// Stands before and after the environment.
        marker: String,
    }

    /// Whether the app was started in a terminal.
    pub(super) fn is_in_terminal() -> bool {
        std::fs::File::open("/dev/tty").is_ok()
    }

    impl Asking {
        /// Starts `shell`. In a terminal an interactive shell takes the keyboard from the app, or stops when it cannot, so
        /// it gets a session of its own there.
        ///
        /// # Errors
        ///
        /// [ShellEnvError::NotStarted], also when the system gives no random marker.
        pub(super) fn start(shell: &Path, in_terminal: bool) -> Result<Self, ShellEnvError> {
            let mut bytes = [0; 16];
            getrandom::fill(&mut bytes).ok().ok_or(ShellEnvError::NotStarted)?;
            let marker = format!("{:032x}", u128::from_be_bytes(bytes));
            let mut command = if in_terminal {
                let mut command = Command::new("setsid");
                command.arg(shell);
                command
            } else {
                let mut command = Command::new(shell);
                command.process_group(0);
                command
            };
            command.args(["-l", "-i", "-c", &question(&marker)]);
            command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
            let mut shell = command.spawn().ok().ok_or(ShellEnvError::NotStarted)?;
            let printed = shell.stdout.take();
            let (sender, output) = sync_channel(1);
            let end = marker.clone();
            let reader = std::thread::Builder::new().name("login-shell".to_owned()).spawn(move || {
                let read = printed.map(|printed| read(printed, &end)).unwrap_or_default();
                // Nobody waits any more once the time is over.
                let _taken = sender.send(read);
            });
            let mut asking = Self { shell, output, marker };
            if reader.is_err() {
                asking.end();
                return Err(ShellEnvError::NotStarted);
            }
            Ok(asking)
        }

        /// The variables it says within `wait`; then the shell and all it started are gone.
        ///
        /// # Errors
        ///
        /// [ShellEnvError::TimedOut] or [ShellEnvError::Unread].
        pub(super) fn answer(&mut self, wait: Millis<u32>) -> Result<HashMap<String, String>, ShellEnvError> {
            let output = self.output.recv_timeout(wait.into());
            self.end();
            match output {
                Ok(output) => parse(&output, &self.marker),
                Err(RecvTimeoutError::Timeout) => Err(ShellEnvError::TimedOut),
                Err(RecvTimeoutError::Disconnected) => Err(ShellEnvError::Unread),
            }
        }

        /// Kills the shell and what it started, which may hold the pipe open. One that is gone already needs no signal.
        fn end(&mut self) {
            // Before the wait: until then no other process gets the number.
            let _signalled = kill_process_group(Pid::from_child(&self.shell), Signal::KILL);
            let _killed = self.shell.kill();
            let _waited = self.shell.wait();
        }
    }

    /// The command that prints the environment between two of `marker`, the second ended by a zero byte.
    ///
    /// `/bin/sh` takes the shell's place, so every kind of shell reads the same few words. The marker is in two halves: a
    /// shell that prints each command it runs, for the title of a window, does not print the marker.
    fn question(marker: &str) -> String {
        let (first, second) = marker.split_at(marker.len() / 2);
        let mark = format!("{first} {second}");
        format!(r#"exec /bin/sh -c 'printf "%s%s\n" {mark}; /usr/bin/env -0; printf "%s%s\0" {mark}'"#)
    }

    /// What `printed` holds up to the second `marker`, its end or [OUTPUT_MAX]. A program the shell left behind keeps the
    /// pipe open, so the end may never come.
    fn read(printed: impl Read, marker: &str) -> Vec<u8> {
        let mut printed = BufReader::new(printed.take(OUTPUT_MAX.get()));
        let mut output = Vec::new();
        loop {
            let mut piece = Vec::new();
            // A pipe that breaks ends the text; without its second marker it is refused.
            let is_over = !matches!(printed.read_until(0, &mut piece), Ok(1..));
            let is_marker = piece.strip_suffix(&[0]) == Some(marker.as_bytes());
            output.append(&mut piece);
            if is_over || is_marker {
                return output;
            }
        }
    }
}

/// The variables in `output` between two lines `marker`, each ended by a zero byte; one that is not UTF-8 stays out.
///
/// # Errors
///
/// [ShellEnvError::Unread] when a marker is missing or nothing lies between.
pub fn parse(output: &[u8], marker: &str) -> Result<HashMap<String, String>, ShellEnvError> {
    let text = String::from_utf8_lossy(output);
    let (_greeting, rest) = text.split_once(marker).ok_or(ShellEnvError::Unread)?;
    let (between, _farewell) = rest.split_once(marker).ok_or(ShellEnvError::Unread)?;
    let utf8 = between.split('\0').filter(|pair| !pair.contains(char::REPLACEMENT_CHARACTER));
    let pairs = utf8.filter_map(|pair| pair.trim_start_matches('\n').split_once('='));
    let variables: HashMap<String, String> = pairs.map(|(name, value)| (name.to_owned(), value.to_owned())).collect();
    if variables.is_empty() {
        Err(ShellEnvError::Unread)
    } else {
        Ok(variables)
    }
}

#[cfg(test)]
mod tests {
    use super::{ShellEnv, ShellEnvError, TILE_VARIABLE, for_a_program, parse};
    use std::collections::HashMap;
    use std::path::Path;

    #[test]
    fn a_greeting_around_the_markers_is_left_out() {
        let output = b"welcome A=1\n--m--\nPATH=/bin:/usr/bin\0TEXT=two\nlines=yes\0--m--\nbye";
        let read = parse(output, "--m--").expect("two markers");
        assert_eq!(read.get("PATH").map(String::as_str), Some("/bin:/usr/bin"));
        assert_eq!(read.get("TEXT").map(String::as_str), Some("two\nlines=yes"));
        assert_eq!(read.len(), 2);
    }

    #[test]
    fn an_environment_without_both_markers_is_refused() {
        for output in ["A=1", "--m--\nA=1\0", "--m--\n--m--\0", ""] {
            assert_eq!(parse(output.as_bytes(), "--m--"), Err(ShellEnvError::Unread), "{output:?}");
        }
    }

    #[test]
    fn a_variable_that_is_no_text_stays_out() {
        let read = parse(b"--m--\nA=\xff\0B=2\0--m--\0", "--m--").expect("two markers");
        assert_eq!(read, HashMap::from([("B".to_owned(), "2".to_owned())]));
    }

    #[test]
    fn the_token_of_another_tile_and_the_values_stay_hidden() {
        let variables = [(TILE_VARIABLE, "of another app"), ("PWD", "/there"), ("KEY", "secret")];
        let variables = for_a_program(variables.map(|(name, value)| (name.to_owned(), value.to_owned())).into(), |_| false);
        assert_eq!(variables.keys().collect::<Vec<_>>(), ["KEY"]);
        let shown = format!("{:?}", ShellEnv { variables, fallback: None });
        assert!(!shown.contains("secret"), "{shown}");
    }

    #[test]
    fn what_a_program_would_inherit_of_another_tile_is_empty() {
        let variables = HashMap::from([(TILE_VARIABLE.to_owned(), "of another app".to_owned())]);
        let variables = for_a_program(variables, |name| name == TILE_VARIABLE || name == "PWD");
        assert_eq!(variables, HashMap::from([(TILE_VARIABLE.to_owned(), String::new())]));
    }

    #[test]
    fn the_terminal_the_app_was_started_from_is_not_the_programs() {
        let variables = [
            "TERM",
            "COLORTERM",
            "TERMINFO",
            "COLUMNS",
            "LINES",
            "TERM_PROGRAM",
            "TERM_PROGRAM_VERSION",
            "TMUX",
        ];
        let variables = variables.map(|name| (name.to_owned(), "of kitty".to_owned())).into();
        assert_eq!(for_a_program(variables, |_| false), HashMap::new());
        let inherited = for_a_program(HashMap::new(), |_| true);
        assert!(!inherited.contains_key("TERM"), "an empty one would keep the tile's terminal from setting its own");
    }

    #[test]
    fn the_folder_of_a_program_is_last_in_its_path_and_only_once() {
        let root = std::env::temp_dir();
        let [first, second, tools] = ["first", "second", "tools"].map(|name| root.join(name));
        let text = |folders: &[&Path]| std::env::join_paths(folders).expect("a PATH").into_string().expect("text");
        let variables = HashMap::from([("PATH".to_owned(), text(&[&first, &second]))]);
        let env = ShellEnv { variables, fallback: None };
        let path = |program: &Path| env.for_program(program).remove("PATH").expect("it stays");
        assert_eq!(path(&tools.join("codex")), text(&[&first, &second, &tools]));
        assert_eq!(path(&first.join("codex")), text(&[&first, &second]), "it is there already");
        assert_eq!(path(Path::new("codex")), text(&[&first, &second]), "a name has no folder");
    }

    /// Shells of the tests' own: small scripts that get the arguments a login shell gets.
    #[cfg(unix)]
    mod shells {
        use super::super::asking::Asking;
        use super::ShellEnvError;
        use core::time::Duration;
        use std::os::unix::fs::PermissionsExt as _;
        use std::path::PathBuf;
        use std::time::Instant;
        use tempfile::TempDir;
        use ww_si::Millis;

        /// The wait after which something that never comes fails its test.
        const WAIT_MAX: Millis<u32> = Millis::new(20_000);

        /// A shell that runs `text`, in a folder of its own.
        fn shell(text: &str) -> (TempDir, PathBuf) {
            let folder = tempfile::tempdir().expect("a scratch folder");
            let shell = folder.path().join("shell");
            std::fs::write(&shell, format!("#!/bin/sh\n{text}\n")).expect("the script");
            std::fs::set_permissions(&shell, std::fs::Permissions::from_mode(0o755)).expect("it may be run");
            (folder, shell)
        }

        #[test]
        fn a_shell_says_what_its_files_set() {
            // It greets, prints the command it runs, and leaves a program behind that holds its output open.
            let text = "echo 'welcome A=1'\nexport FROM_FILE='two\nlines'\nsleep 600 &\necho \"$4\"\neval \"$4\"";
            let (_folder, shell) = shell(text);
            let mut asking = Asking::start(&shell, false).expect("it starts");
            let variables = asking.answer(WAIT_MAX).expect("its environment");
            assert_eq!(variables.get("FROM_FILE").map(String::as_str), Some("two\nlines"));
            assert!(variables.contains_key("PATH"), "the app's own come with it");
            assert!(!variables.keys().any(|name| name.contains("welcome")), "the greeting is left out");
        }

        #[test]
        fn a_shell_that_hangs_is_killed_with_its_children() {
            let (folder, shell) = shell("sleep 600 &\n: > \"$0.ready\"\nwait");
            let mut asking = Asking::start(&shell, false).expect("it starts");
            let start = Instant::now();
            while !folder.path().join("shell.ready").exists() {
                assert!(start.elapsed() < Duration::from(WAIT_MAX), "never: its child runs");
                std::thread::yield_now();
            }
            assert_eq!(asking.answer(Millis::new(0)), Err(ShellEnvError::TimedOut));
            // The pipe ends once nobody holds it: neither the shell nor its child.
            assert!(asking.output.recv_timeout(WAIT_MAX.into()).is_ok(), "both are gone");
        }

        #[test]
        fn a_shell_that_fails_is_told_from_one_that_is_missing() {
            let (folder, shell) = shell("echo broken\nexit 3");
            let mut asking = Asking::start(&shell, false).expect("it starts");
            assert_eq!(asking.answer(WAIT_MAX), Err(ShellEnvError::Unread));
            let missing = Asking::start(&folder.path().join("none"), false).map(|_| ());
            assert_eq!(missing, Err(ShellEnvError::NotStarted));
        }
    }
}
