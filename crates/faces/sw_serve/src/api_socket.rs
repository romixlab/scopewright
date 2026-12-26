//! The socket of the command API beside the one of MCP (SCR-3): a program of this PC says hello, becomes an actor, and calls the
//! same commands as the app's panels until it leaves.
//!
//! What a program can do is decided by its actor, as over MCP. Nothing it sends says who calls: the hello may bring a tile's token,
//! and from then on [Caller] writes the actor, the project and the trace into every call.

use crate::api_server::{Caller, Program, link_config};
use crate::host::Door;
use crate::marks;
use core::future::pending;
use core::sync::atomic::{AtomicU64, Ordering};
use core::time::Duration;
use std::sync::Arc;
use sw_agent::{Agents, Held, Token};
use sw_api::SCOPEWRIGHT_API_WIRE_VERSION;
use sw_api::sw_api_types::Face;
use sw_client::hello::{Answer, Hello, MESSAGE_LEN_MAX, Refusal, read_go};
use sw_commands::{CallProject, Newcomer, ProgramError, Programs, Served};
use tokio::io::AsyncWriteExt as _;
use tokio::time::timeout;
use wire_weaver_client::in_process::TokioClock;
use wire_weaver_server::byte_stream::{PreambleFraming, handed_in, listen};
use wire_weaver_server::local_socket::peer_of;
use wire_weaver_server::{Connection, Limits, Server};
use ww_local_socket::{Peer, Stream};
use ww_si::Millis;

/// Most programs connected to the command API at once, beside the MCP sessions.
pub const PROGRAMS_MAX: usize = 32;

/// How long a program may take to say hello.
const HELLO_WAIT_MAX: Millis<u32> = Millis::new(2_000);

/// How long a program may take to choose this window: it hears every window first, each for up to 5 s.
const GO_WAIT_MAX: Millis<u32> = Millis::new(10_000);

/// How long the window's answer may take to go out. It is one short line, so only a program that never reads makes it wait.
const ANSWER_WAIT_MAX: Millis<u32> = Millis::new(500);

/// The name of a program whose own holds nothing to show.
const NAME_UNNAMED: &str = "program";

/// Ends the trace ids of these programs' calls.
const TRACE_TAG: [u8; 4] = *b"api1";

/// What one program may have open. A call that waits for the person counts as running.
const LIMITS: Limits = Limits {
    connections_max: 1,
    requests_max: 32,
    calls_max: 16,
    pending_max: 8,
    events_max: 64,
    shutdown_grace: Duration::from_secs(1),
    disconnect_linger: Duration::from_millis(200),
};

/// Lets programs in to the command API.
#[derive(Clone)]
pub(crate) struct ApiDoor {
    programs: Programs,
    served: Arc<Served>,
    /// When the window last had the focus, since 1 January 1970 UTC, in milliseconds.
    focused: Arc<AtomicU64>,
}

/// What a program's hello gives it.
struct Admitted {
    hello: Hello,
    /// The tile it runs in, by its token.
    held: Option<Held>,
    /// The project it named.
    project: Option<CallProject>,
}

impl ApiDoor {
    pub(crate) fn new(programs: &Programs, focused: Arc<AtomicU64>) -> Self {
        Self {
            programs: programs.clone(),
            served: Arc::new(programs.commands().clone().served()),
            focused,
        }
    }

    fn agents(&self) -> &Agents {
        self.programs.commands().agents()
    }

    /// Tells the program at `stream` that it is taken, or why not; `false` when it does not hear it.
    async fn answer(&self, stream: &mut Stream, refused: Result<(), Refusal>) -> bool {
        let focused = Millis::new(self.focused.load(Ordering::Relaxed));
        let answer = Answer {
            app_version: env!("CARGO_PKG_VERSION").to_owned(),
            wire: SCOPEWRIGHT_API_WIRE_VERSION,
            outcome: refused.map(|()| focused),
        };
        let line = answer.to_text();
        let stream = stream.get_mut();
        let write = async {
            stream.write_all(line.as_bytes()).await?;
            stream.flush().await
        };
        matches!(timeout(ANSWER_WAIT_MAX.into(), write).await, Ok(Ok(())))
    }

    /// Reads the hello of `stream` and looks up what it names.
    async fn admitted(&self, stream: &mut Stream) -> Result<Admitted, (Refusal, &'static str)> {
        let hello = match timeout(HELLO_WAIT_MAX.into(), Hello::read(stream)).await {
            Ok(Ok(hello)) => hello,
            Ok(Err(_)) => return Err((Refusal::Hello, "it said no hello of the command API")),
            Err(_) => return Err((Refusal::Hello, "it said no whole hello in time")),
        };
        let held = match &hello.tile {
            Some(tile) => {
                let token = Token::parse(tile.as_text()).ok_or((Refusal::Tile, "its token is none"))?;
                Some(self.agents().hold(&token).map_err(|why| (Refusal::Tile, why.text()))?)
            }
            None => None,
        };
        let project = match &hello.project {
            Some(named) => {
                let project = self.programs.commands().project_named(named);
                Some(project.ok_or((Refusal::Project, "the project it names is not open"))?)
            }
            None => None,
        };
        Ok(Admitted { hello, held, project })
    }

    /// Joins the program of `admitted` to the actors.
    fn join(&self, admitted: &Admitted) -> Result<Caller, (Refusal, &'static str)> {
        let Hello { name, version, .. } = &admitted.hello;
        let client = format!("{name} {version}");
        let newcomer = Newcomer {
            name,
            unnamed: NAME_UNNAMED,
            client: client.trim_end(),
            face: Face::Program,
            trace_tag: TRACE_TAG,
        };
        let joined = self.programs.join(&newcomer, admitted.held.as_ref().map(|held| &held.seat));
        let joined = joined.map_err(|error| match error {
            ProgramError::Join(_) => (Refusal::Actors, "the actors did not take it"),
            ProgramError::Seat(_) => (Refusal::Tile, "its tile ended"),
        })?;
        Ok(Caller::new(self.programs.commands().clone(), joined, admitted.project.clone()))
    }

    /// Runs the command API on `stream` for `caller` until one of them is gone.
    async fn run(&self, stream: Stream, peer: Peer, caller: Arc<Caller>) {
        let clock = TokioClock::new();
        let (mut sender, streams) = handed_in(1);
        let framing = PreambleFraming::new(env!("CARGO_PKG_VERSION"), MESSAGE_LEN_MAX);
        let listener = listen(streams, framing, clock);
        if sender.serve_stream(stream, peer_of(peer)).await.is_err() {
            return;
        }
        // The listener ends after this one stream, and the server with it.
        drop(sender);
        let served = self.served.clone();
        let make = move |connection: &Connection| Program::new(served.clone(), caller.clone(), connection);
        // It fails only where its source of streams does, and that one was handed its stream.
        let _ended = Server::new(clock).limits(LIMITS).serve(link_config(), listener, make, pending::<()>()).await;
    }
}

impl Door for ApiDoor {
    async fn serve(&self, mut stream: Stream, peer: Peer) {
        let admitted = match self.admitted(&mut stream).await {
            Ok(admitted) => admitted,
            Err((refusal, why)) => {
                marks::program_refused(&peer, why);
                self.answer(&mut stream, Err(refusal)).await;
                return;
            }
        };
        // A program looks at every window and takes one. One that only looked was never an actor.
        if !self.answer(&mut stream, Ok(())).await {
            return;
        }
        if !matches!(timeout(GO_WAIT_MAX.into(), read_go(&mut stream)).await, Ok(true)) {
            return;
        }
        let caller = match self.join(&admitted) {
            Ok(caller) => Arc::new(caller),
            Err((refusal, why)) => {
                marks::program_refused(&peer, why);
                self.answer(&mut stream, Err(refusal)).await;
                return;
            }
        };
        if !self.answer(&mut stream, Ok(())).await {
            return;
        }
        marks::program_connected(&peer);
        let ended = async {
            match admitted.held {
                Some(held) => held.ended().await,
                None => pending().await,
            }
        };
        // The end comes first: a tile's program that ended meanwhile makes no call more.
        tokio::select! {
            biased;
            () = ended => {}
            () = self.run(stream, peer.clone(), caller.clone()) => {}
        }
        caller.leave();
        marks::program_ended(&peer);
    }

    async fn full(&self, mut stream: Stream, peer: Peer) {
        marks::programs_full(&peer);
        self.answer(&mut stream, Err(Refusal::Full)).await;
    }
}
