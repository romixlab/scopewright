//! The terminal's panel: reaches its port as the session's devices and roles change, keeps the line settings and the
//! text the person edits, sets the line, sends and sends a break; never blocks.

use crate::receiving::Receiving;
use crate::request::{self, Done, Reach};
use crate::{bars, screen};
use egui::Ui;
use serde::{Deserialize, Serialize};
use std::future::Future;
use sw_api::Caller;
use sw_api::sw_session_api::ChangeKind;
use sw_panels::{Api, Changes, Failed};
use sw_uart::send::{Encoding, LineEnding};
use sw_uart::terminal::Terminal;
use ve_basics::calls::Feed;
use ve_basics::calls::im_promise::{Failure, Follow, Spec};
use ve_theme::{Tone, UiExt as _};
use ww_uart::{CapabilitiesOwned, Second, UartConfig};

/// How long a break holds TX low: longer than a character at every rate down to 300 Bd.
pub(crate) fn break_length() -> Second {
    Second::milli(250u16)
}

/// How the terminal sends what is typed; saved with its view.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SendSettings {
    /// Text or hex.
    pub encoding: Encoding,
    /// What ends typed text.
    pub ending: LineEnding,
}

/// What the person asked for in a frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Ask {
    Apply,
    Send,
    Break,
}

/// The request that waits for its answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Waiting {
    Apply,
    Send,
    Break,
}

/// The terminal of one port of the device of one role.
pub struct TerminalPanel {
    api: Api,
    role: String,
    port: String,
    feed: Feed<Done, Failed, Changes>,
    reached: Option<Result<Reach, String>>,
    terminal: Terminal,
    receiving: Receiving,
    /// The line settings in the form.
    line: UartConfig,
    /// The line settings the port took last in this session.
    set: Option<UartConfig>,
    /// The text to send.
    draft: String,
    send: SendSettings,
    waiting: Option<Waiting>,
    /// What the last request came to: done, or why it failed.
    last: Option<Result<String, String>>,
}

impl TerminalPanel {
    /// The terminal of the port at the path `port` ("uart\[0\]") of the device of `role`, over `api`, the command API
    /// behind its gate, sending as `send` says.
    pub fn new(api: Api, role: String, port: String, send: SendSettings) -> Self {
        let feed = sw_panels::following(api.clone(), |kind| matches!(kind, ChangeKind::Devices | ChangeKind::Roles));
        Self {
            api,
            role,
            port,
            feed,
            reached: None,
            terminal: Terminal::default(),
            receiving: Receiving::default(),
            line: sw_uart::line::default_config(),
            set: None,
            draft: String::new(),
            send,
            waiting: None,
            last: None,
        }
    }

    /// How it sends what is typed.
    pub fn send_settings(&self) -> SendSettings {
        self.send
    }

    /// The line settings the port took last in this session.
    pub fn line_set(&self) -> Option<&UartConfig> {
        self.set.as_ref()
    }

    /// A frame: takes the answers that came, draws the line settings, the screen and the send bar, and sends what the
    /// person asked for.
    pub fn ui(&mut self, ui: &mut Ui) {
        let (api, role, port) = (&self.api, self.role.clone(), self.port.clone());
        let load = move |api| sw_panels::answered(request::load(api, role.clone(), port.clone()));
        for done in self.feed.poll(ui.ctx(), || sw_panels::run(api, Spec::read("uart.load"), load)) {
            self.finish(done);
        }
        if self.feed.commands_waiting() == 0 {
            // a request lost on its way says nothing: none waits, so nothing waits for its answer
            self.waiting = None;
        }
        self.receive(ui.ctx());
        let capabilities = port_state(ui, self.reached.as_ref(), (&self.role, &self.port));
        let mut asks = Vec::new();
        let up = capabilities.is_some();
        let line = bars::Line { capabilities, set: self.set.as_ref(), waiting: self.waiting };
        bars::line(ui, &mut self.line, &line, &mut asks);
        self.outcome(ui);
        let send = bars::Send { up, waiting: self.waiting };
        bars::send(ui, (&mut self.draft, &mut self.send), &send, &mut asks);
        screen::show(ui, &self.terminal, &self.receiving);
        for ask in asks {
            self.ask(ask);
        }
    }

    /// The line under the settings: what the last request came to.
    fn outcome(&self, ui: &mut Ui) {
        match &self.last {
            Some(Ok(done)) => {
                ui.muted_label(done.as_str()).on_hover_text("What the last request came to");
            }
            Some(Err(why)) => {
                ve_theme::props::notice(ui, Tone::Crit, why.as_str());
            }
            None => {}
        }
    }

    fn ask(&mut self, ask: Ask) {
        let Some(Ok(Reach::Up(port, _))) = &self.reached else { return };
        let (role, port) = (self.role.clone(), port.clone());
        let (sent, waiting) = match ask {
            Ask::Apply => {
                let line = self.line.clone();
                (self.request("uart.configure", |api| request::configure(api, role, port, line)), Waiting::Apply)
            }
            Ask::Send => match sw_uart::send::encode(&self.draft, self.send.encoding, self.send.ending) {
                Ok(bytes) => (self.request("uart.send", |api| request::send(api, role, port, bytes)), Waiting::Send),
                Err(why) => {
                    self.last = Some(Err(format!("Not sent: {why}")));
                    return;
                }
            },
            Ask::Break => (self.request("uart.break", |api| request::send_break(api, role, port)), Waiting::Break),
        };
        match sent {
            Ok(()) => self.waiting = Some(waiting),
            Err(_full) => self.last = Some(Err("Not sent: too many requests wait".to_owned())),
        }
    }

    /// Opens the port's `rx` once it is reached, feeds the terminal what came on it and sends the terminal's answers
    /// to the device's queries.
    fn receive(&mut self, ctx: &egui::Context) {
        let Some(Ok(Reach::Up(port, _))) = &self.reached else { return };
        let (role, port) = (self.role.clone(), port.clone());
        if self.receiving.wants_open() {
            let (caller, role, port) = (sw_panels::caller(&self.api), role.clone(), port.clone());
            let open = move || request::rx(caller.clone(), role.clone(), &port);
            self.receiving.open(Follow::spawn(self.api.runtime(), "uart.rx", open));
        }
        self.receiving.poll(ctx, &mut self.terminal);
        let mut answer = Vec::new();
        while let Some(bytes) = self.terminal.next_answer() {
            answer.extend_from_slice(bytes.as_bytes());
        }
        if !answer.is_empty() && self.request("uart.answer", |api| request::answer(api, role, port, answer)).is_err() {
            self.last = Some(Err("The answer to the device's query was not sent: too many requests wait".to_owned()));
        }
    }

    /// Sends the request `make` makes, `name`, once.
    fn request<F>(&mut self, name: &'static str, make: impl FnOnce(Caller) -> F) -> Result<(), ve_basics::calls::Full>
    where
        F: Future<Output = Done> + Send + 'static,
    {
        let api = &self.api;
        self.feed.send(|| sw_panels::spawn(api, name, |caller| sw_panels::answered(make(caller))))
    }

    fn finish(&mut self, done: Result<Done, Failure<Failed>>) {
        let done = match done {
            Ok(done) => done,
            Err(failure) => {
                self.last = Some(Err(format!("A request failed: {failure}")));
                return;
            }
        };
        match done {
            Done::Loaded(reached) => {
                if !matches!(reached, Ok(Reach::Up(..))) {
                    self.receiving.close();
                }
                self.reached = Some(reached);
            }
            Done::Answered(sent) => {
                if let Err(why) = sent {
                    self.last = Some(Err(format!("The answer to the device's query was not sent: {why}")));
                }
            }
            Done::Configured(set) => {
                self.waiting = None;
                self.last = Some(
                    set.as_ref()
                        .map(sw_uart::line::short)
                        .map(|short| format!("Line set: {short}"))
                        .map_err(|why| format!("The port refused the settings: {why}")),
                );
                if let Ok(set) = set {
                    self.line = set.clone();
                    self.set = Some(set);
                }
            }
            Done::Sent(sent) => {
                self.waiting = None;
                if sent.is_ok() {
                    self.draft.clear();
                }
                self.last = Some(sent.map(|count| format!("Sent {count}")).map_err(|why| format!("Not sent: {why}")));
            }
            Done::Broke(sent) => {
                self.waiting = None;
                let length = break_length();
                self.last = Some(sent.map(|()| format!("Sent a break of {length}")).map_err(|why| format!("No break: {why}")));
            }
        }
    }
}

/// Draws where the port at `port` of `role` stands when it can't be used; what it can do when it can.
fn port_state<'a>(ui: &mut Ui, reached: Option<&'a Result<Reach, String>>, (role, port): (&str, &str)) -> Option<&'a CapabilitiesOwned> {
    match reached {
        None => {
            ui.muted_label(format!("Reaching {role} {port}…"));
        }
        Some(Err(why)) => {
            ve_theme::props::notice(ui, Tone::Crit, format!("{role} {port} cannot be reached: {why}"));
        }
        Some(Ok(Reach::Absent)) => {
            ui.label("No device connected.").on_hover_text(format!("No device is connected as {role}"));
        }
        Some(Ok(Reach::Up(_, capabilities))) => return Some(capabilities),
    }
    None
}
