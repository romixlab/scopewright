//! The terminal's panel: reaches its port as the session's devices and roles change, keeps the line settings and the
//! text the person edits, sets the line, sends the text and the keys typed on the screen, and sends a break; never
//! blocks.

use crate::receiving::Receiving;
use crate::request::{self, Done, Reach, Refusal};
use crate::screen::{Outbox, Pace, Piece};
use crate::{bars, screen};
use egui::{Context, Ui};
use serde::{Deserialize, Serialize};
use std::future::Future;
use std::time::Duration;
use sw_api::Caller;
use sw_api::sw_session_api::ChangeKind;
use sw_device_panels::{About, OwnQuestions, PanelApi};
use sw_panels::{Changes, Failed};
use sw_uart::kept::Options;
use sw_uart::screen::Screen;
use sw_uart::send::{Encoding, LineEnding};
use ve_basics::calls::Feed;
use ve_basics::calls::im_promise::{Failure, Follow, Spec};
use ve_terminal::{Access, SharedTerminal, Size, TerminalView};
use ve_theme::{Tip, Tone, UiExt as _};
use ww_uart::{CapabilitiesOwned, Second, UartConfig};

mod tile;

use tile::Lined;
pub(crate) use tile::Status;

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

/// The request that waits for its turn or its answer, with what the person had put in the form for it: what they changed
/// since stays.
#[derive(Debug, Clone, PartialEq)]
enum Waiting {
    Apply(UartConfig),
    Send(String),
    Break,
}

/// The terminal of one port of the device of one role.
pub struct TerminalPanel {
    /// The caller of its requests, and the questions before a dangerous one: a device may declare that a write resets it or
    /// loses data (DEV-27).
    asks: OwnQuestions,
    role: String,
    port: String,
    feed: Feed<Done, Failed, Changes>,
    reached: Option<Result<Reach, String>>,
    terminal: SharedTerminal,
    view: TerminalView,
    receiving: Receiving,
    /// What goes to the port, in order.
    outbox: Outbox,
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
    /// The device has another API than the one the port was found in: it is reached anew in this frame.
    is_changed: bool,
    /// How the screen sends and shows; the default but in the terminal tile.
    options: Options,
    /// How what comes is written on the screen.
    screen: Screen,
    /// The session's time, for the lines that come in this frame.
    now: String,
    /// The line settings each opening of the port begins with; `None` where the person alone sets the line.
    lined: Option<Lined>,
}

impl TerminalPanel {
    /// The terminal of the port at the path `port` ("uart\[0\]") of the device of `role`, over `api`, the command API
    /// behind its gate on a caller that asks, sending as `send` says.
    pub fn new(api: PanelApi, role: String, port: String, send: SendSettings) -> Self {
        let asks = OwnQuestions::new(api);
        let feed = sw_panels::following(asks.api().clone(), |kind| matches!(kind, ChangeKind::Devices | ChangeKind::Roles));
        let view = TerminalView::new(("sw_uart_ui", &role, &port));
        Self {
            asks,
            role,
            port,
            feed,
            reached: None,
            terminal: SharedTerminal::new(Size::CONSOLE, Access::DEVICE),
            view,
            receiving: Receiving::default(),
            outbox: Outbox::default(),
            line: sw_uart::line::default_config(),
            set: None,
            draft: String::new(),
            send,
            waiting: None,
            last: None,
            is_changed: false,
            options: Options::default(),
            screen: Screen::default(),
            now: String::new(),
            lined: None,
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

    /// Takes the answers and the chunks that came and sends what waits for the port. Call it before each [Self::ui], and
    /// also while the terminal is hidden: the port goes on sending then, and the device's queries want their answers.
    pub fn logic(&mut self, ctx: &Context) {
        let waits = self.feed.commands_waiting() > 0;
        self.asks.poll(ctx, waits);
        let (api, role, port) = (self.asks.api(), self.role.clone(), self.port.clone());
        let load = move |api| sw_panels::answered(request::load(api, role.clone(), port.clone()));
        for done in self.feed.poll(ctx, || sw_panels::run(api, Spec::read("uart.load"), load)) {
            self.finish(done);
        }
        if self.feed.commands_waiting() == 0 {
            // a request lost on its way says nothing: none waits, so only a request still in the outbox waits
            self.outbox.settle();
            if !self.outbox.has_request() {
                self.waiting = None;
                self.lined.iter_mut().for_each(Lined::unanswered);
            }
        }
        self.receive(ctx);
        if std::mem::take(&mut self.is_changed) {
            self.feed.read_within(ctx, Duration::ZERO);
        }
        self.send_next(ctx);
    }

    /// Draws the line settings, the screen and the send bar as [Self::logic] left them, and sends what the person asked
    /// for.
    pub fn ui(&mut self, ui: &mut Ui) {
        let capabilities = port_state(ui, self.reached.as_ref(), (&self.role, &self.port));
        let mut asks = Vec::new();
        let up = capabilities.is_some();
        let line = bars::Line {
            capabilities,
            set: self.set.as_ref(),
            waiting: self.waiting.is_some(),
        };
        bars::line(ui, &mut self.line, &line, &mut asks);
        sw_panels::outcome(ui, self.last.as_ref());
        let send = bars::Send { up, waiting: self.waiting.is_some() };
        self.question(ui);
        bars::send(ui, (&mut self.draft, &mut self.send), &send, &mut asks);
        let typed = screen::show(ui, (&mut self.view, &self.terminal), &self.receiving, &self.outbox);
        self.type_keys(ui.ctx(), typed);
        for ask in asks {
            self.ask(ask);
        }
        self.send_next(ui.ctx());
    }

    /// Draws the question of the request on its way where it waits for the person's answer: what comes after it waits too.
    fn question(&mut self, ui: &mut Ui) {
        let waits = self.feed.commands_waiting() > 0;
        self.asks.ui(ui, About::role(&self.role), waits);
    }

    /// Queues `typed`, what the person typed on the screen, for the port; one that can't be reached says why.
    fn type_keys(&mut self, ctx: &Context, typed: Vec<u8>) {
        if typed.is_empty() {
            return;
        }
        match out_of_reach(self.reached.as_ref(), &self.role) {
            None => self.queue_keys(&typed),
            Some(why) => self.outbox.refuse(&typed, &why),
        }
        // why keys were refused is drawn above the screen, which this frame has passed
        ctx.request_repaint();
    }

    /// Sends the next piece of the outbox once the one before it was answered; with too many requests waiting it stays
    /// there for a later frame. A line that has to wait asks `ctx` for the frame it goes in.
    fn send_next(&mut self, ctx: &Context) {
        if self.feed.is_full() {
            return;
        }
        let Some(Ok(Reach::Up(at, _))) = &self.reached else { return };
        let at = at.clone();
        let now = sw_panels::window_time(ctx);
        let pace = Pace {
            ending: self.options.ending.bytes(),
            rest: self.options.line_delay,
            now,
        };
        let Some(piece) = self.outbox.take_paced(pace) else {
            if let Some(left) = self.outbox.rests(now) {
                ctx.request_repaint_after(left.into());
            }
            return;
        };
        let sent = match piece {
            Piece::Keys(bytes) => self.request("uart.type", |api| request::answer(api, at, bytes)),
            Piece::Line(bytes) => self.request("uart.send", |api| request::send(api, at, bytes)),
            Piece::Configure(line) => self.request("uart.configure", |api| request::configure(api, at, line)),
            Piece::Break => self.request("uart.break", |api| request::send_break(api, at)),
        };
        if let Err(full) = sent {
            self.outbox.failed(&full.to_string());
            self.last = Some(Err(format!("Not sent: {full}")));
        }
    }

    /// Queues what the person asked for behind the keys typed before it: a break or a new baud rate reaches the port
    /// after them.
    fn ask(&mut self, ask: Ask) {
        if out_of_reach(self.reached.as_ref(), &self.role).is_some() {
            return;
        }
        let (piece, waiting) = match ask {
            Ask::Apply => (Piece::Configure(self.line.clone()), Waiting::Apply(self.line.clone())),
            Ask::Send => match sw_uart::send::encode(&self.draft, self.send.encoding, self.send.ending) {
                Ok(bytes) => (Piece::Line(bytes), Waiting::Send(self.draft.clone())),
                Err(why) => {
                    self.last = Some(Err(format!("Not sent: {why}")));
                    return;
                }
            },
            Ask::Break => (Piece::Break, Waiting::Break),
        };
        self.outbox.ask(piece);
        self.waiting = Some(waiting);
    }

    /// Opens the port's `rx` once it is reached, feeds the terminal what came on it and queues the terminal's answers
    /// to the device's queries for the port.
    fn receive(&mut self, ctx: &Context) {
        if !self.is_up() {
            return;
        }
        if self.receiving.wants_open(ctx)
            && self.is_lined()
            && let Some(Ok(Reach::Up(at, _))) = &self.reached
        {
            let (caller, at) = (sw_panels::caller(self.asks.api()), at.clone());
            let open = move || request::rx(caller.clone(), at.clone());
            self.receiving.open(Follow::spawn(self.asks.api().runtime(), "uart.rx", open));
        }
        let answer = self.receiving.poll(ctx, &self.terminal, (&mut self.screen, &self.now));
        self.outbox.keys(answer);
        if self.receiving.take_changed() {
            self.changed();
        }
    }

    /// Sends the request `make` makes, `name`, once.
    fn request<F>(&mut self, name: &'static str, make: impl FnOnce(Caller) -> F) -> Result<(), ve_basics::calls::Full>
    where
        F: Future<Output = Done> + Send + 'static,
    {
        let api = self.asks.api();
        self.feed.send(|| sw_panels::spawn(api, name, |caller| sw_panels::answered(make(caller))))
    }

    /// Takes where the port stands now; one out of reach stops receiving and drops what waited for it.
    fn loaded(&mut self, reached: Result<Reach, String>) {
        if let Some(why) = out_of_reach(Some(&reached), &self.role) {
            self.receiving.close();
            self.lined.iter_mut().for_each(Lined::closed);
            if self.outbox.close(&why) {
                self.waiting = None;
                self.last = Some(Err(format!("Not sent: {why}")));
            }
        }
        self.reached = Some(reached);
    }

    /// The device has another API now, as a request found out: the port is reached anew, and what waited for the old one is
    /// dropped. Nothing is sent again.
    fn changed(&mut self) {
        self.loaded(Err("the device or its firmware changed, and it is read again".to_owned()));
        self.is_changed = true;
    }

    /// Takes in the port's answer to new settings of the line.
    fn configured(&mut self, set: Result<UartConfig, Refusal>) {
        self.outbox.sent();
        let asked = self.waiting.take();
        if let (Some(lined), Some(Waiting::Apply(config))) = (&mut self.lined, &asked) {
            lined.answered(config, set.is_ok());
        }
        self.last = Some(
            set.as_ref()
                .map(sw_uart::line::short)
                .map(|short| format!("Line set: {short}"))
                .map_err(|why| format!("The port refused the settings: {why}")),
        );
        let Ok(set) = set else { return };
        if asked == Some(Waiting::Apply(self.line.clone())) {
            self.line = set.clone();
        }
        self.set = Some(set);
    }

    fn finish(&mut self, done: Result<Done, Failure<Failed>>) {
        let done = match done {
            Ok(done) => done,
            Err(failure) => {
                self.last = Some(Err(format!("A request failed: {failure}")));
                return;
            }
        };
        let is_changed = done.is_changed();
        match done {
            Done::Loaded(reached) => self.loaded(reached),
            Done::Answered(Ok(())) => self.outbox.sent(),
            Done::Answered(Err(why)) => self.outbox.failed(&why.to_string()),
            Done::Configured(set) => self.configured(set),
            Done::Sent(sent) => {
                self.outbox.sent();
                let asked = self.waiting.take();
                if sent.is_ok() && matches!(asked, Some(Waiting::Send(text)) if text == self.draft) {
                    self.draft.clear();
                }
                self.last = Some(sent.map(|count| format!("Sent {count}")).map_err(|why| format!("Not sent: {why}")));
            }
            Done::Broke(sent) => {
                self.outbox.sent();
                self.waiting = None;
                let length = break_length();
                self.last = Some(sent.map(|()| format!("Sent a break of {length}")).map_err(|why| format!("No break: {why}")));
            }
        }
        if is_changed {
            self.changed();
        }
    }
}

/// Why nothing can go to the port of the device of `role` that stands as `reached`; none when it is reached.
fn out_of_reach(reached: Option<&Result<Reach, String>>, role: &str) -> Option<String> {
    match reached {
        None => Some("the port is not reached yet".to_owned()),
        Some(Err(why)) => Some(format!("the port cannot be reached: {why}")),
        Some(Ok(Reach::Absent)) => Some(format!("no device is connected as {role}")),
        Some(Ok(Reach::Up(..))) => None,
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
            let about = format!("No device is connected as {role}");
            Tip::new("No device").text(about).show(ui.label("No device connected."));
        }
        Some(Ok(Reach::Up(_, capabilities))) => return Some(capabilities),
    }
    None
}
