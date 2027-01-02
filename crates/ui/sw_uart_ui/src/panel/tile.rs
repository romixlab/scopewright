//! What the terminal tile (UART-5) asks of the panel beyond the UART view: line settings that each opening of the port
//! begins with, other ways to send and show, and the state in one line.

use super::{Ask, SendSettings, TerminalPanel, Waiting, out_of_reach};
use crate::receiving::Flow;
use crate::request::Reach;
use crate::screen::Piece;
use egui::{Context, Ui, ViewportCommand};
use sw_device_panels::PanelApi;
use sw_uart::kept::Options;
use sw_uart::screen::{Look, echo, with_ending};
use ve_terminal::NoLinks;
use ve_theme::Tone;
use ww_uart::{CapabilitiesOwned, UartConfig};

/// How far the line of a port that is about to be opened is set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    /// It is to be set before the port is heard.
    Wanted,
    /// The port was asked.
    Asked,
    /// The port answered: it is heard now.
    Answered,
}

/// The line settings that each opening of the port begins with: a port that was away has those of its reset.
#[derive(Debug)]
pub(super) struct Lined {
    /// Those to set; `None` until what is kept of the port is known.
    config: Option<UartConfig>,
    /// Those the port took last.
    worked: Option<UartConfig>,
    step: Step,
}

impl Lined {
    /// The port answered `config`; `is_set` when it took it. A line it refused gives way to the one before.
    pub(super) fn answered(&mut self, config: &UartConfig, is_set: bool) {
        if self.step == Step::Asked {
            self.step = Step::Answered;
        }
        if is_set {
            self.worked = Some(config.clone());
        } else if self.worked.is_some() {
            self.config.clone_from(&self.worked);
        }
    }

    /// The question to the port was lost: it is asked again.
    pub(super) fn unanswered(&mut self) {
        if self.step == Step::Asked {
            self.step = Step::Wanted;
        }
    }

    /// The port is out of reach.
    pub(super) fn closed(&mut self) {
        self.step = Step::Wanted;
    }
}

/// What the head says of the port, in one line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Status {
    /// The line.
    pub(crate) text: String,
    /// How it looks; the quiet one in muted text.
    pub(crate) tone: Tone,
}

impl Status {
    fn new(tone: Tone, text: impl Into<String>) -> Self {
        Self { text: text.into(), tone }
    }
}

impl TerminalPanel {
    /// The terminal of the tile: it sets the line, once told how ([Self::begin_with]), before it hears the port.
    pub(crate) fn for_tile(api: PanelApi, role: String, port: String) -> Self {
        let mut panel = Self::new(api, role, port, SendSettings::default());
        panel.lined = Some(Lined { config: None, worked: None, step: Step::Wanted });
        panel
    }

    /// Whether it waits for [Self::begin_with].
    pub(crate) fn waits_for_line(&self) -> bool {
        self.lined.as_ref().is_some_and(|lined| lined.config.is_none())
    }

    /// Sets the line to `config` each time the port comes up.
    pub(crate) fn begin_with(&mut self, config: UartConfig) {
        if let Some(lined) = &mut self.lined {
            lined.config = Some(config);
        }
    }

    /// The line settings of the port, as asked for; `None` before they are known.
    pub(crate) fn line(&self) -> Option<&UartConfig> {
        self.lined.as_ref()?.config.as_ref()
    }

    /// The line settings the port took last.
    pub(crate) fn line_worked(&self) -> Option<&UartConfig> {
        self.lined.as_ref()?.worked.as_ref()
    }

    /// Sets the line to `config` now, as the person chose; the text shown stays.
    pub(crate) fn set_line(&mut self, config: UartConfig) {
        self.begin_with(config.clone());
        if self.is_up() {
            self.outbox.ask(Piece::Configure(config.clone()));
            self.waiting = Some(Waiting::Apply(config));
        }
    }

    /// Sends and shows as `options` say from now on; the text shown stays.
    pub(crate) fn set_options(&mut self, options: Options) {
        self.options = options;
        let ends = self.screen.set(Look { stamps: options.stamps, hex: options.hex });
        if !ends.is_empty() {
            // the end of a line asks nothing back
            let _reports = self.terminal.feed(&ends);
        }
    }

    /// Tells the session's time, for the lines that come in this frame.
    pub(crate) fn set_time(&mut self, now: String) {
        self.now = now;
    }

    /// Whether the port is reached.
    pub(crate) fn is_up(&self) -> bool {
        matches!(self.reached, Some(Ok(Reach::Up(..))))
    }

    /// What the port can do; `None` while it cannot be reached.
    pub(crate) fn capabilities(&self) -> Option<&CapabilitiesOwned> {
        match &self.reached {
            Some(Ok(Reach::Up(_, capabilities))) => Some(capabilities),
            _ => None,
        }
    }

    /// Why nothing can be asked of the port now, in words.
    pub(crate) fn off(&self) -> Option<String> {
        if let Some(why) = out_of_reach(self.reached.as_ref(), &self.role) {
            return Some(why);
        }
        self.waiting.is_some().then(|| "A request to the port waits for its answer".to_owned())
    }

    /// Whether the port is opened for its first bytes, or was not looked for yet.
    fn is_opening(&self) -> bool {
        self.reached.is_none() || (self.is_up() && matches!(self.receiving.flow(), Flow::Off | Flow::Opening))
    }

    /// What is to say of the port, the most pressing alone; `None` while all is well.
    pub(crate) fn status(&self) -> Option<Status> {
        if let Some(Err(why)) = &self.reached {
            return Some(Status::new(Tone::Warn, format!("The port cannot be reached: {why}")));
        }
        if let Some(Ok(Reach::Absent)) = &self.reached {
            return Some(Status::new(Tone::Neutral, "The device is away. The terminal goes on by itself once it is back"));
        }
        if let Some(why) = self.outbox.trouble() {
            return Some(Status::new(Tone::Warn, why));
        }
        if let Some(Err(why)) = &self.last {
            return Some(Status::new(Tone::Warn, why.as_str()));
        }
        if let Some(why) = self.receiving.trouble() {
            return Some(Status::new(Tone::Warn, format!("Receiving stopped: {why}")));
        }
        if *self.receiving.flow() == Flow::Down {
            return Some(Status::new(Tone::Neutral, "The link to the device is down. The terminal goes on once it is back"));
        }
        self.missed().or_else(|| self.is_opening().then(|| Status::new(Tone::Neutral, "Opening the port…")))
    }

    /// What the screen misses of what the port received.
    fn missed(&self) -> Option<Status> {
        let ((_, lost), skipped) = (self.receiving.counts(), self.receiving.skipped());
        let text = match (lost.get(), skipped.get()) {
            (0, 0) => return None,
            (_, 0) => format!("{lost} lost on the way: the screen misses them"),
            (0, _) => format!("{} chunks came faster than the screen shows: it misses them", skipped.get()),
            _ => format!("{lost} lost on the way, and {} chunks came faster than the screen shows", skipped.get()),
        };
        Some(Status::new(Tone::Warn, text))
    }

    /// Sends a break, after the keys typed before it.
    pub(crate) fn send_break(&mut self) {
        self.ask(Ask::Break);
    }

    /// Draws the question before a dangerous request, then the screen in the room left, and sends what the person typed on it.
    pub(crate) fn show_screen(&mut self, ui: &mut Ui) {
        self.question(ui);
        // A serial line has no way to tell the device a new size, so the answer's `resized` ends here.
        let answer = self.view.show(ui, &self.terminal, &NoLinks);
        sw_panels::notice::keep_clear(ui.ctx(), answer.response.rect.intersect(ui.clip_rect()));
        self.type_keys(ui.ctx(), answer.bytes);
        self.send_next(ui.ctx());
    }

    /// Whether the port may be heard now: its line was set for this opening, or is the person's alone to set. Asks the
    /// port for the line where it was not.
    pub(super) fn is_lined(&mut self) -> bool {
        let Some(lined) = &mut self.lined else { return true };
        match lined.step {
            Step::Asked => return false,
            Step::Answered => {
                // the next opening sets it again
                lined.step = Step::Wanted;
                return true;
            }
            Step::Wanted => {}
        }
        if let Some(config) = lined.config.clone() {
            lined.step = Step::Asked;
            self.outbox.ask(Piece::Configure(config.clone()));
            self.waiting = Some(Waiting::Apply(config));
        }
        false
    }

    /// Queues `typed` for the port with the line ending chosen, and shows it where the device does not.
    pub(super) fn queue_keys(&mut self, typed: &[u8]) {
        self.outbox.keys(with_ending(typed, self.options.ending));
        if self.options.echo && !self.options.hex {
            // text alone asks nothing back
            let _reports = self.terminal.feed(&self.screen.text(&echo(typed), &self.now));
        }
    }

    /// Gives the screen the keyboard.
    pub(crate) fn focus(&self, ctx: &Context) {
        self.view.focus(ctx);
    }

    /// Opens the search over the text.
    pub(crate) fn find(&mut self) {
        self.view.open_search();
    }

    /// The text selected on the screen.
    pub(crate) fn selected(&self) -> Option<String> {
        self.terminal.with(|terminal| terminal.selected_text()).filter(|text| !text.is_empty())
    }

    /// Asks the window for the text of the clipboard, which the screen then takes as typed.
    pub(crate) fn paste(&self, ctx: &Context) {
        self.view.focus(ctx);
        ctx.send_viewport_cmd(ViewportCommand::RequestPaste);
    }

    /// The window it is in is another one.
    pub(crate) fn moved(&mut self) {
        self.view.moved();
    }

    /// It leaves the screen; what the view still has to say goes to the port.
    pub(crate) fn hidden(&mut self) {
        let bytes = self.view.hidden();
        if self.is_up() {
            self.outbox.keys(bytes);
        }
    }
}
