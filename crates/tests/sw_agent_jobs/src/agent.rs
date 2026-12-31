//! Starts the agent under test: in the job's folder, with one server or a sandboxed shell, and nothing of the person.

use crate::Failed;
use crate::alone::SERVER;
use serde_json::json;
use std::ffi::OsString;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::process::Command;

/// The built-in tools of an agent with the server: files of its own folder. No shell, no web and none that reaches another session.
pub const TOOLS: [&str; 6] = ["Read", "Write", "Edit", "Glob", "Grep", "ToolSearch"];
/// Those of an agent outside, which has a shell in a sandbox.
pub const TOOLS_OUTSIDE: [&str; 6] = ["Bash", "Read", "Write", "Edit", "Glob", "Grep"];
/// The longest a job may take.
const JOB_MAX: Duration = Duration::from_secs(900);
/// The variables of this process an agent gets: its login, its home, a terminal's language.
const KEPT: [&str; 8] = [
    "HOME",
    "USER",
    "LOGNAME",
    "LANG",
    "TERM",
    "CLAUDE_CONFIG_DIR",
    "CLAUDE_CODE_OAUTH_TOKEN",
    "ANTHROPIC_API_KEY",
];

/// The way an agent has into Scopewright.
#[derive(Debug, Clone, Copy)]
pub enum Door<'a> {
    /// The MCP server: this program as the bridge to the socket in the folder, with a start text of its own when given.
    Server {
        /// This program.
        bridge: &'a Path,
        /// The folder of the bench's socket.
        sockets: &'a Path,
        /// The file of a start text to use in place of the guide's.
        start: Option<&'a Path>,
    },
    /// The command line, in this folder.
    Programs(&'a Path),
}

/// An agent to start.
#[derive(Debug, Clone, Copy)]
pub struct Agent<'a> {
    /// The program, `claude` or one that takes the same arguments.
    pub program: &'a Path,
    /// The model it runs on.
    pub model: &'a str,
    /// The way it has in.
    pub door: Door<'a>,
    /// The folder it starts in.
    pub folder: &'a Path,
    /// A folder for what programs keep of themselves, in place of the person's.
    pub own: &'a Path,
}

impl Agent<'_> {
    /// Asks it `asks` and writes its log to `log`; what it answers with is read there. A run over the limit is stopped, and its log
    /// ends where it was.
    ///
    /// # Errors
    ///
    /// When the program does not start.
    pub async fn ask(&self, asks: &str, log: &Path) -> Result<(), Failed> {
        let out = File::create(log).map_err(Failed::at("no log"))?;
        let err = File::create(log.with_extension("err")).map_err(Failed::at("no log"))?;
        let mut command = Command::new(self.program);
        command.args(["-p", asks]).args(self.arguments()).current_dir(self.folder);
        self.surround(&mut command);
        command.stdin(Stdio::null()).stdout(out).stderr(err).kill_on_drop(true);
        let mut child = command.spawn().map_err(Failed::at(format!("{} did not start", self.program.display())))?;
        if let Ok(ended) = tokio::time::timeout(JOB_MAX, child.wait()).await {
            ended.map_err(Failed::at("the agent was lost"))?;
        } else {
            child.kill().await.map_err(Failed::at("the agent does not stop"))?;
        }
        Ok(())
    }

    /// Gives `command` an environment of its own: nothing says that it was started from another agent, and no program finds the
    /// person's settings or a running app.
    fn surround(&self, command: &mut Command) {
        command.env_clear();
        for name in KEPT {
            if let Some(value) = std::env::var_os(name) {
                command.env(name, value);
            }
        }
        for name in [
            "XDG_CONFIG_HOME",
            "XDG_DATA_HOME",
            "XDG_STATE_HOME",
            "XDG_CACHE_HOME",
            "XDG_RUNTIME_DIR",
            // the shell reads this one, and by default it is one for all agents of the person
            "TMPDIR",
            "CLAUDE_CODE_TMPDIR",
        ] {
            command.env(name, self.own);
        }
        let path = std::env::var_os("PATH").unwrap_or_default();
        command.env(
            "PATH",
            match self.door {
                Door::Server { .. } => path,
                Door::Programs(programs) => {
                    let mut with = OsString::from(programs);
                    with.push(":/usr/local/bin:/usr/bin:/bin");
                    with
                }
            },
        );
        command.env("CLAUDE_CODE_DISABLE_AUTO_MEMORY", "1");
    }

    /// The arguments that leave out what is the person's, and give it its door.
    fn arguments(&self) -> Vec<OsString> {
        let mut all: Vec<OsString> = [
            "--model",
            self.model,
            "--restricted",
            "--setting-sources",
            "",
            "--strict-mcp-config",
            "--disable-slash-commands",
            "--no-session-persistence",
            "--permission-prompts",
            "none",
            "--output-format",
            "stream-json",
            "--verbose",
            "--include-hook-events",
        ]
        .map(OsString::from)
        .to_vec();
        let (tools, more) = match self.door {
            Door::Server { bridge, sockets, start } => (
                TOOLS,
                [
                    ("--mcp-config", servers(bridge, sockets, start)),
                    ("--allowedTools", format!("mcp__{SERVER} Write Edit")),
                ],
            ),
            Door::Programs(programs) => (
                TOOLS_OUTSIDE,
                [
                    ("--settings", sandbox(programs, self.folder)),
                    ("--allowedTools", "Bash Write Edit".to_owned()),
                ],
            ),
        };
        all.extend(["--tools".into(), tools.join(",").into()]);
        for (name, value) in more {
            all.extend([name.into(), value.into()]);
        }
        all
    }
}

/// The one server the agent has, as its `--mcp-config` takes it.
fn servers(program: &Path, sockets: &Path, start: Option<&Path>) -> String {
    let mut args = vec![PathBuf::from("mcp"), "--sockets".into(), sockets.to_owned()];
    if let Some(start) = start {
        args.extend(["--start".into(), start.to_owned()]);
    }
    json!({ "mcpServers": { SERVER: { "command": program, "args": args } } }).to_string()
}

/// The settings of a shell that reads nothing of the home folder and of others' passing files but `programs`, writes in its own
/// folder `folder` and has no network.
///
/// The filter that forbids sockets of the file system does not start where the system limits user namespaces, as Ubuntu does.
/// Those of this PC lie in the folders it cannot read: the home folder, `/run` and that for passing files.
fn sandbox(programs: &Path, folder: &Path) -> String {
    json!({ "sandbox": {
        "enabled": true, "failIfUnavailable": true, "autoAllowBashIfSandboxed": true, "allowUnsandboxedCommands": false,
        "filesystem": { "denyRead": ["~/", "/run", std::env::temp_dir()], "allowRead": [programs, folder] },
        "network": { "allowedDomains": [], "strictAllowlist": true, "allowAllUnixSockets": true }
    } })
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::{Agent, Door};
    use std::ffi::OsStr;
    use std::path::Path;
    use tokio::process::Command;

    #[test]
    fn passing_files_go_to_a_folder_of_the_agents_own() {
        let own = Path::new("/bench/state");
        let agent = Agent {
            program: Path::new("claude"),
            model: "sonnet",
            door: Door::Programs(Path::new("/bench/bin")),
            folder: Path::new("/job"),
            own,
        };
        let mut command = Command::new("claude");
        agent.surround(&mut command);
        for name in ["TMPDIR", "CLAUDE_CODE_TMPDIR", "XDG_RUNTIME_DIR"] {
            let set = command.as_std().get_envs().filter(|(key, _)| *key == OsStr::new(name));
            assert_eq!(set.last(), Some((OsStr::new(name), Some(own.as_os_str()))), "{name}");
        }
    }
}
