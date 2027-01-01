//! The command API's socket (SCR-3): who gets in, as whom, what a program sees and may do, and how a connection ends.

use crate::acts::records;
use crate::{Bench, WAIT_MAX, connect as connect_agent, until, window};
use core::time::Duration;
use futures_util::StreamExt as _;
use std::io::{BufRead as _, BufReader};
use std::process::{Command, Stdio};
use std::sync::Arc;
use sw_actors::Connection;
use sw_agent::{Preset, Program, Seat, Shown, TILE_SESSIONS_MAX, TellError, TileId, Token};
use sw_api::sw_actors_api::ApprovalFilter;
use sw_api::sw_api_types::{ActorInfoOwned, ActorKind, AnswerOwned, DeviceMatchOwned, Effects, Face, GrantEnd, GrantSpecOwned};
use sw_api::sw_capture_api::TrackFilterOwned;
use sw_client::hello::{Answer, Hello, Refusal};
use sw_client::{Client, ConnectError, Options, TileToken, connect};
use sw_fake_device::{FakePortwright, Hashed, vbus_cycle_args, vbus_cycle_path};
use sw_serve::PROGRAMS_MAX;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use wire_weaver::by_path::PathOp;
use wire_weaver::call::ErrorKind;
use wire_weaver::slot::MountChanged;
use wire_weaver::ww_api::mount::MountNameOwned;
use wire_weaver::ww_version::WireVersion;
use ww_api::prelude::MaxLen;
use ww_si::Millis;

/// The folder a program of another process looks for its window in, set by the test that starts it.
const DIR_VARIABLE: &str = "SW_SERVE_TEST_DIR";

/// What a program of another process prints before its actor's name.
const JOINED: &str = "joined as ";

/// How `name` connects to the windows of `bench`, outside any tile.
fn options(bench: &Bench, name: &str) -> Options {
    Options::new(name).version("1.2").in_dir(bench.dir()).in_tile(None, None)
}

/// A program called "bench test" connected to `bench`.
async fn program(bench: &Bench) -> Client {
    connect(&options(bench, "bench test")).await.expect("it connects")
}

/// Who `app` is in the session.
async fn me(app: &Client) -> ActorInfoOwned {
    app.actors().me(&app.cx()).await.expect("it is an actor")
}

/// Cycles VBUS of `pw0` through `app`, which asks the person.
async fn cycle(app: &Client) -> Result<Vec<u8>, wire_weaver::call::Error> {
    let name = MountNameOwned(MaxLen::new("pw0".to_owned()).expect("short"));
    let index = app.devices_index_of(&app.cx(), name).await?.expect("pw0 is there");
    let args = vbus_cycle_args(Millis::new(500)).expect("they serialize");
    let slot = app.devices(&app.cx(), index).await?;
    slot.request(&app.cx(), &vbus_cycle_path(), PathOp::Call(args)).await?.into_bytes()
}

/// Answers the one question that waits.
async fn answered(bench: &Bench, answer: AnswerOwned) {
    until("the call waits", || bench.waiting() == 1).await;
    let (actors, now) = (bench.commands.actors(), bench.commands.now());
    let asked = actors.approvals(ApprovalFilter { actor: None, pending: true }, now).remove(0);
    actors.answer(Connection::LOCAL, asked.id, answer, now).expect("answered");
}

/// AI-49.
#[tokio::test]
async fn a_program_that_only_looks_sees_every_window_and_is_no_actor() {
    let (first, second) = (Bench::new(), Bench::new());
    assert!(sw_serve::seen(&first.dir(), "looker").await.expect("a name").is_empty(), "no window runs");
    let _one = first.host();
    let face = sw_mcp::McpFace::new(&second.commands, sw_settings::McpSettings::default());
    let _two = sw_serve::McpHost::start(face, &first.dir(), crate::OUTSIDE).expect("the second window");
    let seen = sw_serve::seen(&first.dir(), "looker").await.expect("a name");
    assert_eq!(seen.iter().map(|one| one.window).collect::<Vec<_>>(), [window(1), window(2)]);
    if cfg!(any(target_os = "linux", windows)) {
        assert!(seen.iter().all(|one| one.pid == Some(std::process::id())), "{seen:?}");
    }
    assert_eq!((first.actors(), second.actors()), (1, 1), "the person alone");
}

/// A program that takes everything.
struct Quiet;

impl Program for Quiet {
    fn end(&self) {}

    fn paste(&self, _line: &str) -> Result<(), TellError> {
        Ok(())
    }
}

/// The token of the tile with `number`, as the window makes it and as a program brings it.
fn token(number: u8) -> (Token, TileToken) {
    let text = format!("{number:02x}").repeat(16);
    (Token::parse(&text).expect("a token"), TileToken::parse(&text).expect("a token"))
}

/// Runs an agent called "Claude" and `number` in the tile `number` of `bench`.
fn seated(bench: &Bench, number: u8) -> Shown {
    let agents = bench.commands.agents();
    let seat = Seat {
        tile: TileId(number.into()),
        session: bench.commands.focused(),
        name: format!("Claude {number}"),
        preset: Preset::Claude,
        host: None,
    };
    let shown = agents.sit(seat, token(number).0).expect("room");
    agents.started(TileId(number.into()), Arc::new(Quiet));
    shown
}

/// How a program in the tile `number` connects.
fn in_tile(bench: &Bench, number: u8) -> Options {
    options(bench, "script").in_tile(Some(window(1)), Some(token(number).1))
}

/// The refusal that `connected` is.
fn refusal(connected: Result<Client, ConnectError>) -> Refusal {
    match connected.expect_err("refused") {
        ConnectError::Refused(_, why) => why,
        other => panic!("no refusal: {other}"),
    }
}

/// The program that [a_program_of_another_process_is_an_actor_until_it_dies] starts: it says who it is and stays.
#[tokio::test]
#[ignore = "another test runs it as a process of its own"]
async fn as_another_process() {
    let dir = std::env::var_os(DIR_VARIABLE).expect("set by the test that starts it");
    let options = Options::new("bench test").version("1.2").in_dir(dir.into()).in_tile(None, None);
    let app = connect(&options).await.expect("it connects");
    println!("{JOINED}{}", me(&app).await.name.as_str());
    app.disconnected().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_program_of_another_process_is_an_actor_until_it_dies() {
    let bench = Bench::new();
    let _host = bench.host();
    let mut child = Command::new(std::env::current_exe().expect("this test"))
        .args(["--exact", "programs::as_another_process", "--ignored", "--nocapture"])
        .env(DIR_VARIABLE, bench.dir())
        .stdout(Stdio::piped())
        .spawn()
        .expect("it starts");
    let out = BufReader::new(child.stdout.take().expect("its stdout"));
    let told = tokio::task::spawn_blocking(move || {
        // the test harness writes its own words before it, maybe on the same line
        out.lines().map_while(Result::ok).find_map(|line| Some(line.split_once(JOINED)?.1.to_owned()))
    });
    let name = told.await.expect("no panic").expect("it says who it is");
    let actors = bench.commands.actors().list();
    let it = actors.iter().find(|actor| actor.name.as_str() == name).expect("the app lists it");
    assert!(name.starts_with("bench test"), "named by the program: {name}");
    assert_eq!((it.kind, it.face), (ActorKind::Agent, Face::Program), "never the person");
    assert_eq!(it.client.as_ref().map(|client| client.as_str()), Some("bench test 1.2"));
    child.kill().expect("killed");
    child.wait().expect("it is gone");
    until("its actor leaves", || bench.actors() == 1).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_program_asks_the_person_as_an_agent_does() {
    let bench = Bench::new();
    let _host = bench.host();
    let app = program(&bench).await;
    let no = AnswerOwned::Refuse { why: MaxLen::new("not now".to_owned()).expect("short") };
    let (refused, ()) = tokio::join!(cycle(&app), answered(&bench, no));
    assert_eq!(refused.expect_err("the person said no").kind(), ErrorKind::Denied);
    assert!(bench.device.cycles().is_empty(), "nothing ran");
    let id = me(&app).await.id;
    bench.commands.actors().resume(Connection::LOCAL, id).expect("it may ask again");
    let (done, ()) = tokio::join!(cycle(&app), answered(&bench, AnswerOwned::Once));
    done.expect("the device answers");
    assert_eq!(bench.device.cycles().len(), 1, "it ran once");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_program_reaches_only_the_firmware_its_request_was_built_for() {
    let bench = Bench::new();
    let inner = Arc::new(FakePortwright::new());
    let device = Arc::new(Hashed::new(inner.clone(), 1));
    let index = bench.commands.mount("pw1", device.clone()).expect("pw1 is a role");
    let _host = bench.host();
    let app = program(&bench).await;
    let slot = app.devices(&app.cx(), index).await.expect("pw1 is there");
    // bank[0].threshold
    let path = [1, 0, 1];
    let unnamed = slot.request(&app.cx(), &path, PathOp::Read).await;
    assert!(unnamed.is_err(), "it does not say which API it was built for");
    assert!(!device.asked().contains(&path.to_vec()), "the device saw nothing");

    let old = device.tag().expect("its hash is known");
    slot.for_tag(old).read(&app.cx(), &path).await.expect("the device answers");
    let reached = device.asked().len();
    device.becomes(2);
    let slot = app.devices(&app.cx(), index).await.expect("pw1 is there").for_tag(old);
    let refused = slot.read(&app.cx(), &path).await.expect_err("built for the old firmware");
    assert!(MountChanged::of(&refused).is_some(), "{refused}");
    assert_eq!(device.asked().len(), reached, "the device saw nothing");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_program_answers_no_question_and_grants_nothing() {
    let bench = Bench::new();
    let _host = bench.host();
    let (app, other) = (program(&bench).await, program(&bench).await);
    let asking = tokio::spawn(async move { cycle(&app).await });
    until("the call waits", || bench.waiting() == 1).await;
    let now = bench.commands.now();
    let filter = ApprovalFilter { actor: None, pending: true };
    let asked = bench.commands.actors().approvals(filter, now).remove(0);
    let answer = other.actors().answer(&other.cx(), asked.id, AnswerOwned::Once).await;
    assert!(answer.is_err(), "only the person answers");
    let spec = GrantSpecOwned {
        actor: me(&other).await.id,
        device: DeviceMatchOwned::Any,
        effects: Effects::EDIT,
        ends: GrantEnd::SessionEnd,
    };
    assert!(other.actors().grant(&other.cx(), spec).await.is_err(), "only the person grants");
    assert_eq!(bench.waiting(), 1, "the question still waits");
    asking.abort();
    assert!(bench.device.cycles().is_empty(), "nothing ran");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_program_sees_of_others_what_an_agent_over_mcp_sees() {
    let bench = Bench::new();
    let host = bench.host();
    let (asker, app, agent) = (program(&bench).await, program(&bench).await, connect_agent(&host).await);
    let asking = tokio::spawn(async move { cycle(&asker).await });
    until("the call waits", || bench.waiting() == 1).await;
    let filter = ApprovalFilter { actor: None, pending: true };
    let here = app.actors().approvals(&app.cx(), filter).await.expect("answered");
    let there = crate::reach::ask(
        &agent,
        "query",
        "actors.approvals",
        serde_json::json!({ "filter": { "actor": null, "pending": true } }),
    )
    .await;
    let there: serde_json::Value = serde_json::from_str(&there.1).expect("JSON");
    assert_eq!(Some(here.len()), there.as_array().map(Vec::len), "{there}");
    let here = app.actors().grants(&app.cx()).await.expect("answered");
    let there = crate::reach::ask(&agent, "query", "actors.grants", serde_json::json!({})).await;
    let there: serde_json::Value = serde_json::from_str(&there.1).expect("JSON");
    assert_eq!(Some(here.len()), there.as_array().map(Vec::len), "{there}");
    asking.abort();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_program_with_a_tiles_token_is_that_tiles_agent_until_it_ends() {
    let bench = Bench::new();
    let _host = bench.host();
    let shown = seated(&bench, 3);
    let app = connect(&in_tile(&bench, 3)).await.expect("it connects");
    assert_eq!(me(&app).await.name.as_str(), "Claude 3", "not the name it says");
    let second = connect(&in_tile(&bench, 3)).await.expect("it connects");
    assert_eq!(me(&second).await.id, me(&app).await.id, "the same agent");
    assert_eq!(bench.actors(), 2, "the person and the agent");
    drop(shown);
    tokio::time::timeout(WAIT_MAX, app.disconnected()).await.expect("the app ends its connection");
    until("the agent leaves", || bench.actors() == 1).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_token_of_no_running_tile_is_refused() {
    let bench = Bench::new();
    let _host = bench.host();
    let _shown = seated(&bench, 3);
    assert_eq!(refusal(connect(&in_tile(&bench, 4)).await), Refusal::Tile);
    assert_eq!(bench.actors(), 1, "it never joined under a name of its own");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_project_that_is_not_open_is_refused() {
    let bench = Bench::new();
    let _host = bench.host();
    let options = options(&bench, "bench test").project("no such project");
    assert_eq!(refusal(connect(&options).await), Refusal::Project);
    assert_eq!(bench.actors(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_program_works_in_the_project_it_names() {
    use sw_api::Scopewright as _;
    use sw_api::sw_session_api::Session as _;
    let bench = Bench::new();
    let _host = bench.host();
    let name = MaxLen::new("motor bench".to_owned()).expect("short");
    let person = wire_weaver::CallContext::local();
    let made = bench.commands.clone().served().session().new(&person, name).await.expect("made");
    let app = connect(&options(&bench, "bench test").project("motor bench")).await.expect("it connects");
    let current = app.session().current(&app.cx()).await.expect("it has one");
    assert_eq!((current.id, current.name.as_str()), (made, "motor bench"));
    let by_number = connect(&options(&bench, "bench test").project(&made.0.to_string())).await.expect("it connects");
    assert_eq!(by_number.session().current(&by_number.cx()).await.expect("it has one").id, made);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_program_over_the_limit_is_told_so() {
    let bench = Bench::new();
    let _host = bench.host();
    let tiles = PROGRAMS_MAX.div_ceil(TILE_SESSIONS_MAX);
    let (mut open, mut seats) = (Vec::new(), Vec::new());
    // the connections of a tile are one actor, so the places run out before the actors do
    for number in 1..=u8::try_from(tiles).expect("few") {
        seats.push(seated(&bench, number));
        for _ in 0..TILE_SESSIONS_MAX {
            open.push(connect(&in_tile(&bench, number)).await.expect("there is a place"));
        }
    }
    assert_eq!(open.len(), PROGRAMS_MAX);
    assert_eq!(refusal(connect(&options(&bench, "one more")).await), Refusal::Full);
    let last = open.pop().expect("one");
    last.close().await.expect("it closes");
    let freed = async {
        while connect(&options(&bench, "one more")).await.is_err() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    tokio::time::timeout(WAIT_MAX, freed).await.expect("its place is free again");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_live_track_and_the_calls_end_when_the_window_closes() {
    let bench = Bench::new();
    let host = bench.host();
    let app = program(&bench).await;
    records(&bench, "pw0").await;
    let filter = || TrackFilterOwned { tape: None, source: None, name: None };
    let found = async {
        loop {
            let page = app.capture().tracks(&app.cx(), filter(), None, 1).await.expect("listed");
            if let Some(track) = page.tracks.first() {
                return track.track;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    let track = tokio::time::timeout(WAIT_MAX, found).await.expect("it records a track");
    let tracks = MaxLen::new(vec![track]).expect("one");
    let ((), mut ticks) = app.capture().live(&app.cx(), tracks, Millis::new(10)).await.expect("served").expect("followed");
    let first = tokio::time::timeout(WAIT_MAX, ticks.next()).await.expect("it is told at once");
    assert_eq!(first.expect("a tick").expect("no error").track, track);

    assert!(app.is_connected());
    // it waits for its tasks, as the window's own thread does
    tokio::task::spawn_blocking(move || host.close()).await.expect("it closes");
    tokio::time::timeout(WAIT_MAX, app.disconnected()).await.expect("the client hears of it");
    assert!(!app.is_connected());
    let rest = async { while let Some(Ok(_)) = ticks.next().await {} };
    tokio::time::timeout(WAIT_MAX, rest).await.expect("the stream ends");
    let error = app.session().list(&app.cx()).await.expect_err("nobody answers");
    assert_eq!(error.kind(), ErrorKind::Unavailable);
    assert_eq!(bench.actors(), 1, "and its actor left");
    assert!(matches!(connect(&options(&bench, "bench test")).await, Err(ConnectError::NoWindow(None))));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_program_gets_the_window_that_had_the_focus_last() {
    let bench = Bench::new();
    let (one, two) = (bench.host(), bench.host());
    let next = |since: std::time::SystemTime| async move {
        // the focus is told in milliseconds
        while since.elapsed().unwrap_or_default() < Duration::from_millis(2) {
            tokio::task::yield_now().await;
        }
    };
    next(std::time::SystemTime::now()).await;
    one.note_focus();
    assert_eq!(program(&bench).await.window(), one.window());
    next(std::time::SystemTime::now()).await;
    two.note_focus();
    assert_eq!(program(&bench).await.window(), two.window());
    let named = connect(&options(&bench, "bench test").window(one.window())).await.expect("it connects");
    assert_eq!(named.window(), one.window(), "the one it names");
}

/// Listens as window 1 and answers one hello with `answer`.
async fn answers_once(bench: &Bench, answer: Answer) -> tokio::task::JoinHandle<()> {
    std::fs::create_dir_all(bench.dir()).expect("made");
    ww_local_socket::dir_with(&bench.dir(), &ww_local_socket::PeerPolicy::SameUser).expect("this user's alone");
    let listener = ww_local_socket::listen(&window(1).api_socket(&bench.dir()), true).expect("it listens");
    tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.expect("one comes");
        Hello::read(&mut stream).await.expect("a hello");
        let mut stream = stream.into_inner();
        stream.write_all(answer.to_text().as_bytes()).await.expect("told");
        // until the program leaves
        let _gone = stream.read(&mut [0; 1]).await;
    })
}

#[tokio::test(flavor = "multi_thread")]
async fn an_app_of_another_wire_version_is_refused_with_both_named() {
    let bench = Bench::new();
    let own = sw_api::SCOPEWRIGHT_API_WIRE_VERSION;
    let wire = WireVersion::new(own.line.0 + 1, 0);
    let answer = Answer {
        app_version: "9.1.0".to_owned(),
        wire,
        outcome: Ok(Millis::new(1)),
    };
    let app = answers_once(&bench, answer).await;
    let error = connect(&options(&bench, "bench test")).await.expect_err("it does not fit");
    let ConnectError::Versions { program, app: other } = &error else {
        panic!("no refusal by version: {error}")
    };
    assert_eq!((program.version.as_str(), program.wire), ("1.2", own));
    assert_eq!((other.version.as_str(), other.wire), ("9.1.0", wire));
    let text = error.to_string();
    assert!(text.contains("1.2") && text.contains("9.1.0"), "{text}");
    app.await.expect("no panic");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stream_that_says_no_hello_is_turned_away() {
    let bench = Bench::new();
    let _host = bench.host();
    for said in ["GET / HTTP/1.1\r\n\r\n".to_owned(), "x".repeat(4096)] {
        let (stream, _) = ww_local_socket::connect(&window(1).api_socket(&bench.dir())).await.expect("it opens");
        let mut stream = stream.into_inner();
        // it may close before all of it is written
        let _written = stream.write_all(said.as_bytes()).await;
        let mut answer = Vec::new();
        let read = tokio::time::timeout(WAIT_MAX, stream.read_to_end(&mut answer)).await.expect("it closes");
        assert!(read.is_err() || String::from_utf8_lossy(&answer).contains(" no "), "{answer:?}");
    }
    assert_eq!(bench.actors(), 1, "nobody joined");
}

#[cfg(unix)]
#[tokio::test]
async fn only_this_user_can_open_the_socket() {
    use std::os::unix::fs::PermissionsExt as _;
    let bench = Bench::new();
    let host = bench.host();
    let mode = |path: &std::path::Path| std::fs::metadata(path).expect("it is there").permissions().mode() & 0o777;
    assert_eq!((mode(&bench.dir()), mode(host.api_socket())), (0o700, 0o600));
    let socket = host.api_socket().to_owned();
    // it waits for its tasks, as the window's own thread does
    tokio::task::spawn_blocking(move || host.close()).await.expect("it closes");
    assert!(!socket.exists(), "a closed window leaves no socket");
}

#[test]
fn the_client_reads_the_variables_the_app_gives_a_tile() {
    assert_eq!(sw_client::WINDOW_VARIABLE, sw_agent::WINDOW_VARIABLE);
    assert_eq!(sw_client::TILE_VARIABLE, sw_agent::TILE_VARIABLE);
}
