//! A program in a pseudo terminal and its screen: what `sw_agent`'s table holds of a tile, and what a tile draws.

use crate::area::{Area, Outcome};
use egui::{Context, Ui};
use std::any::Any;
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use sw_agent::{Command, Program, TellError};
use ve_basics::Repainter;
use ve_pty::{End, Pty, PtySize, SendError, Sink, Start, StartError};
use ve_terminal::{Access, AppLinks, LinkUse, Links, Report, SharedTerminal, Size, TerminalView, paste_bytes};

/// Most reports that wait for a tile to take them: a tile on a hidden page takes them late. The oldest go past it.
const REPORTS_MAX: usize = 64;

/// What the program's thread leaves for the tile.
struct Said {
    reports: VecDeque<Report>,
    outcome: Option<Outcome>,
    /// Wakes the window that shows the tile now.
    repainter: Repainter,
}

/// The program of a tile: [sw_agent::Agents] keeps it while its tile is rebuilt in another window.
pub(crate) struct Running {
    terminal: SharedTerminal,
    pty: Pty,
    said: Arc<Mutex<Said>>,
}

/// The end of the pseudo terminal that reads.
struct Feed {
    terminal: SharedTerminal,
    said: Arc<Mutex<Said>>,
}

fn locked(said: &Mutex<Said>) -> MutexGuard<'_, Said> {
    said.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Sink for Feed {
    fn output(&mut self, bytes: &[u8]) -> Vec<u8> {
        let mut answers = Vec::new();
        let mut said = Vec::new();
        for report in self.terminal.feed(bytes) {
            match report {
                Report::Answer(bytes) => answers.extend(bytes),
                other => said.push(other),
            }
        }
        let mut kept = locked(&self.said);
        kept.reports.extend(said);
        let over = kept.reports.len().saturating_sub(REPORTS_MAX);
        kept.reports.drain(..over);
        kept.repainter.repaint();
        answers
    }

    fn ended(&mut self, end: End) {
        let mut said = locked(&self.said);
        said.outcome = Some(outcome(&end));
        said.repainter.repaint();
    }
}

/// `end` in words.
fn outcome(end: &End) -> Outcome {
    let text = match end {
        End::Code(code) => format!("ended with exit code {code}"),
        End::Signal(signal) => format!("was ended by signal {signal}"),
        End::Unknown => "ended".to_owned(),
        End::Lost(why) => format!("was lost: {why}"),
    };
    Outcome { is_good: *end == End::Code(0), text }
}

impl Running {
    /// Starts `command` in `folder` with the variables `env` and its own; `ctx` is woken by what it prints.
    ///
    /// # Errors
    ///
    /// When the folder is gone or the system does not start it.
    pub(crate) fn start(
        command: Command,
        (mut env, folder): (HashMap<String, String>, Option<PathBuf>),
        ctx: &Context,
    ) -> Result<Arc<Self>, StartError> {
        let links = AppLinks { short: "sw", scheme: "scopewright" };
        let terminal = SharedTerminal::new(Size::CONSOLE, Access { app_links: Some(links), ..Access::PROGRAM });
        let said = Arc::new(Mutex::new(Said {
            reports: VecDeque::new(),
            outcome: None,
            repainter: Repainter::new(ctx.clone()),
        }));
        env.extend(command.env);
        let size = PtySize { columns: Size::CONSOLE.columns, rows: Size::CONSOLE.rows };
        let start = Start {
            args: command.args,
            env,
            folder,
            ..Start::new(command.program.display().to_string(), size)
        };
        let feed = Feed { terminal: terminal.clone(), said: Arc::clone(&said) };
        let pty = ve_pty::start(start, feed)?;
        Ok(Arc::new(Self { terminal, pty, said }))
    }

    /// `program` as one started here; `None` for another kind.
    pub(crate) fn of(program: Arc<dyn Program>) -> Option<Arc<Self>> {
        let program: Arc<dyn Any + Send + Sync> = program;
        program.downcast().ok()
    }
}

impl Program for Running {
    fn end(&self) {
        // One that ended already takes nothing more.
        let _ended = self.pty.end();
    }

    fn paste(&self, text: &str) -> Result<(), TellError> {
        let modes = self.terminal.with(|terminal| terminal.snapshot().modes);
        self.pty.send(&paste_bytes(text, modes)).map_err(|error| match error {
            SendError::Ended => TellError::Ended,
            SendError::Full | SendError::TooLong => TellError::Busy,
        })
    }
}

/// The terminal of a running program.
pub(crate) struct TerminalArea {
    running: Arc<Running>,
    view: TerminalView,
}

impl TerminalArea {
    /// The view of `running` in the window of `ctx`; `tile` tells it from the other tiles'.
    pub(crate) fn new(running: Arc<Running>, tile: sw_agent::TileId, ctx: &Context) -> Self {
        locked(&running.said).repainter = Repainter::new(ctx.clone());
        Self { running, view: TerminalView::new(("sw_agent_ui", tile.0)) }
    }
}

impl Area for TerminalArea {
    fn ui(&mut self, ui: &mut Ui, links: &dyn Links) -> Option<LinkUse> {
        let answer = self.view.show(ui, &self.running.terminal, links);
        // A program that ended takes neither; its outcome says so. One that does not read loses what is typed past the
        // queue, as a terminal does.
        if !answer.bytes.is_empty() {
            let _taken = self.running.pty.send(&answer.bytes);
        }
        if let Some(size) = answer.resized {
            let _taken = self.running.pty.resize(PtySize { columns: size.columns, rows: size.rows });
        }
        answer.link
    }

    fn focus(&self, ctx: &Context) {
        self.view.focus(ctx);
    }

    fn take_reports(&mut self) -> Vec<Report> {
        locked(&self.running.said).reports.drain(..).collect()
    }

    fn outcome(&self) -> Option<Outcome> {
        locked(&self.running.said).outcome.clone()
    }
}
