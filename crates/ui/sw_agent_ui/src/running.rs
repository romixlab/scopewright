//! A program in a pseudo terminal and its screen: what `sw_agent`'s table holds of a tile, and what a tile draws.

use crate::area::{Area, Outcome};
use core::fmt::Debug;
use core::hash::Hash;
use egui::{Context, Ui};
use std::any::Any;
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use sw_agent::{Command, Handover, Opened, Program, TellError};
use ve_basics::Repainter;
use ve_pty::{End, Pty, PtySize, SEND_MAX, SendError, Sink, Start, StartError};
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

impl Said {
    /// Keeps `reports` for the tile, the newest [REPORTS_MAX].
    fn add(&mut self, reports: Vec<Report>) {
        self.reports.extend(reports);
        let over = self.reports.len().saturating_sub(REPORTS_MAX);
        self.reports.drain(..over);
    }
}

/// The program of a tile: [sw_agent::Agents] keeps it while its tile is rebuilt in another window.
pub(crate) struct Running {
    terminal: SharedTerminal,
    pty: Pty,
    said: Arc<Mutex<Said>>,
}

/// What a program that runs on another PC needs of this one, for as long as it runs (AI-32).
pub(crate) struct Far {
    /// Tells its start the tile's token.
    pub(crate) handover: Handover,
    /// Its way back into the app.
    pub(crate) _door: Opened,
}

/// The exit code of `ssh` itself, for a PC it did not reach or lost.
const SSH_FAILED: i32 = 255;

/// The end of the pseudo terminal that reads.
struct Feed {
    terminal: SharedTerminal,
    said: Arc<Mutex<Said>>,
    /// What the table of programs does once this one is over. It drops with the feed, once nothing of the program runs
    /// any more: a quit waits for that.
    on_end: OnEnd,
    far: Option<Far>,
}

/// Called once, on the program's thread, when the program is over, and dropped with that thread's [Feed].
pub(crate) type OnEnd = Box<dyn FnMut() + Send>;

fn locked(said: &Mutex<Said>) -> MutexGuard<'_, Said> {
    said.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Sink for Feed {
    fn output(&mut self, bytes: &[u8]) -> Vec<u8> {
        let mut answers = self.far.as_mut().and_then(|far| far.handover.answer(bytes)).unwrap_or_default();
        let mut said = Vec::new();
        for report in self.terminal.feed(bytes) {
            match report {
                Report::Answer(bytes) => answers.extend(bytes),
                other => said.push(other),
            }
        }
        let mut kept = locked(&self.said);
        kept.add(said);
        kept.repainter.repaint();
        answers
    }

    fn ended(&mut self, end: End) {
        // first: once the table says it is over, a tile may be asked to go on, and one that does not know yet would refuse
        locked(&self.said).outcome = Some(outcome(&end, self.far.is_some()));
        (self.on_end)();
        locked(&self.said).repainter.repaint();
    }
}

/// `end` in words, of a program that `is_far`.
fn outcome(end: &End, is_far: bool) -> Outcome {
    let text = match end {
        End::Code(SSH_FAILED) if is_far => {
            "was cut off: ssh did not reach the other PC, or lost it. What still runs there ends at the next start".to_owned()
        }
        End::Code(code) => format!("ended with exit code {code}"),
        End::Signal(signal) => format!("was ended by signal {signal}"),
        End::Unknown => "ended".to_owned(),
        End::Lost(why) => format!("was lost: {why}"),
    };
    Outcome { is_good: *end == End::Code(0), text }
}

/// What the person hears of input the program did not get because of `error`; `None` once it ended, which the tile shows.
fn lost(error: SendError) -> Option<String> {
    match error {
        SendError::Ended => None,
        SendError::Full => Some("The program does not read its input now. Send it again once it does".to_owned()),
        SendError::TooLong => Some(format!("A terminal takes at most {} KiB at once: paste it in parts", SEND_MAX / 1024)),
    }
}

/// `error` with what the system said, which its own text leaves out.
fn in_words(error: &StartError) -> String {
    match error {
        StartError::System(cause) => format!("{error}: {cause}"),
        _ => error.to_string(),
    }
}

impl Running {
    /// Starts `command` in `folder` with the variables `env` and its own; `ctx` is woken by what it prints, and `on_end`
    /// called once it is over. `far` is given for one on another PC. It may block on the disk.
    ///
    /// # Errors
    ///
    /// Why not, in words: the folder is gone, or the system does not start it.
    pub(crate) fn start(
        command: Command,
        (mut env, folder): (HashMap<String, String>, Option<PathBuf>),
        (ctx, on_end): (&Context, OnEnd),
        far: Option<Far>,
    ) -> Result<Arc<Self>, String> {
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
        let feed = Feed { terminal: terminal.clone(), said: Arc::clone(&said), on_end, far };
        let pty = ve_pty::start(start, feed).map_err(|error| in_words(&error))?;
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

    /// A program that did not ask for pastes in brackets would read the text as keys: a menu or a question of an agent
    /// takes them for the person's answer. It gets nothing.
    fn paste(&self, text: &str) -> Result<(), TellError> {
        if locked(&self.said).outcome.is_some() {
            return Err(TellError::Ended);
        }
        let modes = self.terminal.with(|terminal| terminal.snapshot().modes);
        if !modes.has_bracketed_paste() {
            return Err(TellError::Busy);
        }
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
    /// The view of `running` in the window of `ctx`; `id` tells it from every other one, which would share its keyboard.
    pub(crate) fn new(running: Arc<Running>, id: impl Hash + Debug, ctx: &Context) -> Self {
        locked(&running.said).repainter = Repainter::new(ctx.clone());
        Self { running, view: TerminalView::new(("sw_agent_ui", id)) }
    }
}

impl Area for TerminalArea {
    fn ui(&mut self, ui: &mut Ui, links: &dyn Links) -> Option<LinkUse> {
        let answer = self.view.show(ui, &self.running.terminal, links);
        sw_panels::notice::keep_clear(ui.ctx(), answer.response.rect.intersect(ui.clip_rect()));
        // A program that ended takes neither; its outcome says so.
        if !answer.bytes.is_empty()
            && let Err(error) = self.running.pty.send(&answer.bytes)
            && let Some(why) = lost(error)
        {
            sw_panels::notice::raise(ui.ctx(), "Your input was not sent", why);
        }
        if let Some(size) = answer.resized {
            let _taken = self.running.pty.resize(PtySize { columns: size.columns, rows: size.rows });
        }
        if !answer.reports.is_empty() {
            locked(&self.running.said).add(answer.reports);
            ui.ctx().request_repaint();
        }
        answer.link
    }

    fn moved(&mut self, ctx: &Context) {
        locked(&self.running.said).repainter = Repainter::new(ctx.clone());
        self.view.moved();
    }

    fn hidden(&mut self) {
        let bytes = self.view.hidden();
        if !bytes.is_empty() {
            let _taken = self.running.pty.send(&bytes);
        }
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

#[cfg(test)]
mod tests {
    use super::{Access, Feed, Repainter, Said, SharedTerminal, Size, in_words, locked, outcome};
    use std::collections::VecDeque;
    use std::sync::{Arc, Mutex};
    use ve_pty::{End, Sink as _, StartError};

    #[cfg(unix)]
    use {
        super::Running,
        std::time::{Duration, Instant},
        sw_agent::{Agents, Command, Preset, Seat, TileId, Token},
        sw_api::sw_api_types::SessionId,
    };

    #[test]
    fn an_end_is_good_with_exit_code_0_alone() {
        assert!(outcome(&End::Code(0), true).is_good);
        assert!(outcome(&End::Code(255), true).text.contains("ssh") && !outcome(&End::Code(255), false).text.contains("ssh"));
        for (end, text) in [(End::Code(3), "ended with exit code 3"), (End::Unknown, "ended")] {
            let outcome = outcome(&end, false);
            assert_eq!((outcome.is_good, outcome.text.as_str()), (false, text));
        }
    }

    #[test]
    fn a_tile_knows_the_end_before_the_table_offers_to_go_on() {
        let said = Arc::new(Mutex::new(Said {
            reports: VecDeque::new(),
            outcome: None,
            repainter: Repainter::new(egui::Context::default()),
        }));
        let (seen, sees) = std::sync::mpsc::channel();
        let there = Arc::clone(&said);
        let mut feed = Feed {
            terminal: SharedTerminal::new(Size::CONSOLE, Access::PROGRAM),
            said,
            on_end: Box::new(move || seen.send(locked(&there).outcome.is_some()).expect("the test listens")),
            far: None,
        };
        feed.ended(End::Code(0));
        assert_eq!(sees.try_iter().collect::<Vec<_>>(), [true]);
    }

    #[test]
    fn a_program_the_system_refuses_says_why() {
        let refused = StartError::System(std::io::Error::other("exec format error"));
        assert!(in_words(&refused).ends_with(": exec format error"));
    }

    /// A program ends at the hang-up, and its child ignores it: a quit waits until the child is killed.
    #[cfg(unix)]
    #[test]
    fn a_quit_waits_for_the_children_of_a_program() {
        let folder = tempfile::tempdir().expect("a scratch folder");
        let agents = Agents::default();
        let (tile, token) = (TileId(1), Token::new([1; 16]));
        let seat = Seat {
            tile,
            session: SessionId(1),
            name: "Command".to_owned(),
            preset: Preset::Other,
            host: None,
        };
        let _shown = agents.sit(seat, token.clone()).expect("room");
        let script = "sh -c 'trap \"\" HUP; echo $$ > new; mv new child; exec sleep 60' & wait";
        let command = Command {
            program: "/bin/sh".into(),
            args: vec!["-c".to_owned(), script.to_owned()],
            env: Vec::new(),
        };
        let place = (std::env::vars().collect(), Some(folder.path().to_owned()));
        let on_end = Box::new(agents.on_end(&token));
        let running = Running::start(command, place, (&egui::Context::default(), on_end), None).expect("a shell starts");
        agents.started(tile, running);

        let deadline = Instant::now() + Duration::from_secs(20);
        let child = loop {
            if let Ok(child) = std::fs::read_to_string(folder.path().join("child")) {
                break child.trim().to_owned();
            }
            assert!(Instant::now() < deadline, "the child runs");
            std::thread::sleep(Duration::from_millis(10));
        };
        assert!(agents.end_all().wait(Duration::from_secs(20)), "all are over");
        let ps = std::process::Command::new("ps").args(["-o", "stat=", "-p", &child]).output().expect("ps runs");
        let state = String::from_utf8_lossy(&ps.stdout).trim().to_owned();
        // one that ended may wait for the system to take it away
        assert!(state.is_empty() || state.starts_with('Z'), "the child still runs: {state}");
    }
}
