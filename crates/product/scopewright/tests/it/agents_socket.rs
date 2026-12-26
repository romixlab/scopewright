//! The socket the window takes agents on (AI-12): a connected agent joins the window's session, and a socket that is
//! off or cannot be made. `scopewright mcp` carries an agent's stdio to it.

use egui_kittest::kittest::Queryable as _;
use std::io::{BufRead as _, BufReader, Write as _};
use std::os::unix::net::UnixStream;
use std::process::{Command, Stdio};
use sw_serve::{Window, running};
use sw_settings::McpSettings;

use crate::settled::TestSession;
use crate::ui::app;

/// What an agent sends first, and the answer it waits for.
const INITIALIZE: &str = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"claude-code","version":"2.1.0"}}}"#;

#[test]
fn an_agent_on_the_socket_joins_the_windows_session() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let mut h = app();
    h.state_mut().app_mut().take_agents(McpSettings::default(), Ok(folder.path().join("scopewright")));
    let [window] = running(&folder.path().join("scopewright"))[..] else {
        panic!("one window listens")
    };
    assert_eq!(Some(window), Window::new(1));
    let mut agent = UnixStream::connect(window.socket(&folder.path().join("scopewright"))).expect("the socket opens");
    writeln!(agent, "{INITIALIZE}").expect("sent");
    let mut answer = String::new();
    BufReader::new(&agent).read_line(&mut answer).expect("an answer");
    assert!(answer.contains("\"result\""), "{answer}");
    let actors = h.state().app().session().commands().actors().list();
    assert!(actors.iter().any(|actor| actor.name.starts_with("claude-code")), "{actors:?}");
}

#[test]
fn a_socket_turned_off_is_not_made() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let mut h = app();
    let off = McpSettings { socket: false, ..McpSettings::default() };
    h.state_mut().app_mut().take_agents(off, Ok(folder.path().join("scopewright")));
    assert!(!folder.path().join("scopewright").exists(), "nothing is touched");
}

#[test]
fn the_agents_switch_closes_the_socket_and_opens_it_again() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let dir = folder.path().join("scopewright");
    let files = vc_settings::Files {
        user: Some(folder.path().join("scopewright.toml")),
        ..Default::default()
    };
    let tool = sw_settings::tool("0.0.0");
    let sources =
        scopewright::Sources::new(&tool, files, |_| None, vec![(crate::ui::NO_DEMO.0.to_owned(), crate::ui::NO_DEMO.1.to_owned())]);
    let mut h = crate::ui::app_started(TestSession::new("roman", [1; 16]), scopewright::Layered::load(tool, sources));
    h.state_mut().app_mut().take_agents(McpSettings::default(), Ok(dir.clone()));
    assert_eq!(running(&dir).len(), 1, "the window listens");
    // A page without a panel: the only checkbox outside the bottom bar is the setting's.
    h.state_mut().app_mut().show_page(scopewright::pages::Page::Captures);
    h.state_mut().app_mut().open_settings("mcp");
    h.run_steps(4);
    crate::ui::setting_switch(&h).click();
    h.run_steps(4);
    assert!(running(&dir).is_empty(), "the switch closed the socket");
    crate::ui::setting_switch(&h).click();
    h.run_steps(4);
    assert_eq!(running(&dir).len(), 1, "and opened it again");
}

#[test]
fn the_greeting_is_turned_off_without_closing_the_socket() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let dir = folder.path().join("scopewright");
    let files = vc_settings::Files {
        user: Some(folder.path().join("scopewright.toml")),
        ..Default::default()
    };
    let tool = sw_settings::tool("0.0.0");
    let sources =
        scopewright::Sources::new(&tool, files, |_| None, vec![(crate::ui::NO_DEMO.0.to_owned(), crate::ui::NO_DEMO.1.to_owned())]);
    let mut h = crate::ui::app_started(TestSession::new("roman", [1; 16]), scopewright::Layered::load(tool, sources));
    h.state_mut().app_mut().take_agents(McpSettings::default(), Ok(dir.clone()));
    assert!(h.state().app().session().commands().agents().host().greets, "on at first");
    let [window] = running(&dir)[..] else {
        panic!("one window listens")
    };
    let mut agent = UnixStream::connect(window.socket(&dir)).expect("the socket opens");
    writeln!(agent, "{INITIALIZE}").expect("sent");
    let mut answers = BufReader::new(agent.try_clone().expect("a second handle"));
    answers.read_line(&mut String::new()).expect("an answer");

    h.state_mut().app_mut().show_page(scopewright::pages::Page::Captures);
    h.state_mut().app_mut().open_settings("mcp");
    h.run_steps(4);
    crate::ui::setting_switches(&h).last().expect("the greeting's").click();
    h.run_steps(4);
    assert!(!h.state().app().settings().settings().mcp.greet);
    assert!(!h.state().app().session().commands().agents().host().greets, "the next start asks for none");
    writeln!(agent, r#"{{"jsonrpc":"2.0","id":2,"method":"ping"}}"#).expect("the connection is open");
    let mut answer = String::new();
    answers.read_line(&mut answer).expect("an answer");
    assert!(answer.contains(r#""id":2"#), "the agent stays connected: {answer}");
}

#[test]
fn a_socket_that_cannot_be_made_is_a_warning() {
    let folder = tempfile::tempdir().expect("a scratch folder");
    let file = folder.path().join("scopewright");
    std::fs::write(&file, "not a folder").expect("written");
    let mut h = app();
    h.state_mut().app_mut().take_agents(McpSettings::default(), Ok(file));
    h.run_steps(4);
    h.get_by_label_contains("Messages: 0 errors, 1 warnings, Agents cannot connect");

    h.state_mut().app_mut().take_agents(McpSettings::default(), Ok(folder.path().join("agents")));
    h.run_steps(4);
    h.get_by_label_contains("Messages: 0 errors, 0 warnings, Agents can connect again");
}

#[test]
fn scopewright_mcp_carries_an_agents_stdio_to_the_window() {
    let runtime = tempfile::tempdir().expect("a scratch folder");
    let mut h = app();
    let dir = runtime.path().join("ww").join("scopewright");
    std::fs::create_dir(runtime.path().join("ww")).expect("a folder");
    h.state_mut().app_mut().take_agents(McpSettings::default(), Ok(dir));
    let mut bridge = Command::new(env!("CARGO_BIN_EXE_scopewright"))
        .args(["mcp", "--window", "1"])
        .env("WW_RUNTIME_DIR", runtime.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("the program starts");
    let mut stdin = bridge.stdin.take().expect("its stdin");
    writeln!(stdin, "{INITIALIZE}").expect("sent");
    let mut answer = String::new();
    BufReader::new(bridge.stdout.take().expect("its stdout")).read_line(&mut answer).expect("an answer");
    assert!(answer.starts_with('{') && answer.contains("\"result\""), "only the protocol on stdout: {answer}");
    drop(stdin);
    assert!(bridge.wait().expect("it ends").success(), "the agent closed stdin: a good end");
}

/// `scopewright mcp` to the window whose sockets lie under `runtime`.
fn mcp(runtime: &std::path::Path) -> Command {
    let mut bridge = Command::new(env!("CARGO_BIN_EXE_scopewright"));
    bridge.arg("mcp").env("WW_RUNTIME_DIR", runtime).stderr(Stdio::piped());
    bridge
}

/// How `scopewright mcp` ends where nobody is at one of its ends: never with 0 and no word (AI-12).
#[test]
fn scopewright_mcp_with_a_closed_end_says_so() {
    let runtime = tempfile::tempdir().expect("a scratch folder");
    let mut h = app();
    std::fs::create_dir(runtime.path().join("ww")).expect("a folder");
    let dir = runtime.path().join("ww").join("scopewright");
    h.state_mut().app_mut().take_agents(McpSettings::default(), Ok(dir));

    let ran = mcp(runtime.path()).stdin(Stdio::null()).output().expect("the program starts");
    let error = String::from_utf8_lossy(&ran.stderr);
    assert!(!ran.status.success(), "{error}");
    assert!(error.contains("stdin ended before the agent sent anything"), "{error}");

    let (reader, writer) = std::io::pipe().expect("a pipe");
    drop(reader);
    let mut bridge = mcp(runtime.path()).stdin(Stdio::piped()).stdout(writer).spawn().expect("the program starts");
    let mut stdin = bridge.stdin.take().expect("its stdin");
    writeln!(stdin, "{INITIALIZE}").expect("sent");
    let ran = bridge.wait_with_output().expect("it ends");
    let error = String::from_utf8_lossy(&ran.stderr);
    assert!(!ran.status.success(), "the answer had nowhere to go: {error}");
    assert!(error.contains("the connection to Scopewright was lost"), "{error}");
    drop(stdin);
}

#[test]
fn scopewright_mcp_without_a_running_window_says_so() {
    let runtime = tempfile::tempdir().expect("a scratch folder");
    let ran = Command::new(env!("CARGO_BIN_EXE_scopewright"))
        .arg("mcp")
        .env("WW_RUNTIME_DIR", runtime.path())
        .stdin(Stdio::null())
        .output()
        .expect("the program starts");
    assert!(!ran.status.success());
    assert!(ran.stdout.is_empty(), "stdout is the protocol's alone");
    let error = String::from_utf8_lossy(&ran.stderr);
    assert_eq!(error.trim_end(), "scopewright: no running Scopewright takes agents: start the app first");
}
