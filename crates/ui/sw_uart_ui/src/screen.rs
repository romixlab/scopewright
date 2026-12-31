//! The screen: whether bytes arrive, then what the port received as a terminal shows it, and the queue of what goes
//! from the panel to the port, in order: the keys typed on the screen, the terminal's answers, and what Send, Apply and
//! Break ask for.

use crate::receiving::{Flow, Receiving};
use egui::{Label, RichText, Role, Ui, WidgetInfo};
use std::collections::VecDeque;
use ve_terminal::{NoLinks, SharedTerminal, TerminalView};
use ve_theme::UiExt as _;
use ve_theme::{Tip, Tone};
use ww_si::units::Item;
use ww_si::{Bytes, Count, Millis};
use ww_uart::UartConfig;

/// Most bytes of keys and answers that wait for the port; what comes past it is refused, and the screen says so.
const WAITING_MAX: Bytes<u64> = Bytes::new(64 * 1_024);

/// What goes to the port in one request.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Piece {
    /// Keys typed on the screen and the terminal's answers to the device's queries.
    Keys(Vec<u8>),
    /// What Send sends.
    Line(Vec<u8>),
    /// The line settings Apply sets.
    Configure(UartConfig),
    Break,
}

/// The piece the port has not answered yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sending {
    /// That many bytes of keys and answers.
    Keys(Bytes<u64>),
    /// What a button asked for.
    Request,
}

/// What waits for the port, in the order it was typed. One piece is on its way at a time: two requests at once could
/// reach the port in either order.
#[derive(Debug, Default)]
pub(crate) struct Outbox {
    pieces: VecDeque<Piece>,
    sending: Option<Sending>,
    /// Why keys did not reach the port; none once keys typed after them did.
    trouble: Option<String>,
    /// The pieces of keys that were ahead when the trouble came: the port taking them says nothing of what was lost.
    ahead: Count<Item, u32>,
    /// The keys on their way end a line, after which the port rests ([Pace]).
    ends_line: bool,
    /// The port rests until this time of the window's clock.
    rests_until: Option<Millis<u64>>,
}

/// How fast lines of keys follow each other.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Pace {
    /// What ends a line.
    pub(crate) ending: &'static [u8],
    /// How long the port rests once it took a line; none for no rest.
    pub(crate) rest: Millis<u32>,
    /// The time of the window's clock.
    pub(crate) now: Millis<u64>,
}

impl Outbox {
    /// Queues `bytes`, typed on the screen or answered by the terminal. More than [WAITING_MAX] is refused whole.
    pub(crate) fn keys(&mut self, bytes: Vec<u8>) {
        if bytes.is_empty() {
            return;
        }
        if self.waiting().get().saturating_add(size(&bytes).get()) > WAITING_MAX.get() {
            self.refuse(&bytes, &format!("the port is behind, and at most {WAITING_MAX} may wait for it"));
            return;
        }
        match self.pieces.back_mut() {
            Some(Piece::Keys(last)) => last.extend(bytes),
            _ => self.pieces.push_back(Piece::Keys(bytes)),
        }
    }

    /// Queues `request`, what a button asked for, after the keys typed before it.
    pub(crate) fn ask(&mut self, request: Piece) {
        self.pieces.push_back(request);
    }

    /// The next piece to send, from now on its way; none while the last one is.
    pub(crate) fn take_next(&mut self) -> Option<Piece> {
        if self.sending.is_some() {
            return None;
        }
        let piece = self.pieces.pop_front()?;
        self.sending = Some(match &piece {
            Piece::Keys(bytes) => Sending::Keys(size(bytes)),
            Piece::Line(_) | Piece::Configure(_) | Piece::Break => Sending::Request,
        });
        Some(piece)
    }

    /// As [Self::take_next], with the keys one line at a time and the rest of `pace` after each.
    pub(crate) fn take_paced(&mut self, pace: Pace) -> Option<Piece> {
        if pace.rest == Millis::new(0) || pace.ending.is_empty() {
            (self.ends_line, self.rests_until) = (false, None);
            return self.take_next();
        }
        if self.sending.is_some() {
            return None;
        }
        // the port has the line now, so the rest begins
        if std::mem::take(&mut self.ends_line) {
            self.rests_until = Some(pace.now.saturating_add(Millis::new(pace.rest.get().into())));
        }
        if self.rests_until.is_some_and(|until| pace.now < until) {
            return None;
        }
        self.rests_until = None;
        let mut bytes = match self.take_next()? {
            Piece::Keys(bytes) => bytes,
            request => return Some(request),
        };
        let Some(at) = bytes.windows(pace.ending.len()).position(|window| window == pace.ending) else {
            return Some(Piece::Keys(bytes));
        };
        let rest = bytes.split_off(at.saturating_add(pace.ending.len()));
        self.ends_line = true;
        if !rest.is_empty() {
            self.sending = Some(Sending::Keys(size(&bytes)));
            self.pieces.push_front(Piece::Keys(rest));
            if self.ahead.get() > 0 {
                self.ahead = Count::new(self.ahead.get().saturating_add(1));
            }
        }
        Some(Piece::Keys(bytes))
    }

    /// How long the port still rests after a line at the time `now`, while something waits for it.
    pub(crate) fn rests(&self, now: Millis<u64>) -> Option<Millis<u64>> {
        let left = self.rests_until?.saturating_sub(now);
        (!self.pieces.is_empty()).then_some(left)
    }

    /// Why keys did not reach the port; none once keys typed after them did.
    pub(crate) fn trouble(&self) -> Option<&str> {
        self.trouble.as_deref()
    }

    /// The port answered the piece on its way; keys it took.
    pub(crate) fn sent(&mut self) {
        if let Some(Sending::Keys(_)) = self.sending.take() {
            match self.ahead.get().checked_sub(1) {
                Some(ahead) => self.ahead = Count::new(ahead),
                None => self.trouble = None,
            }
        }
    }

    /// The piece on its way failed with `why`. Keys that wait behind lost keys are dropped with them: the device would
    /// read the rest as something else.
    pub(crate) fn failed(&mut self, why: &str) {
        if let Some(Sending::Keys(lost)) = self.sending.take() {
            let lost = Bytes::new(lost.get().saturating_add(self.waiting().get()));
            self.pieces.retain(|piece| !matches!(piece, Piece::Keys(_)));
            self.tell(format!("Up to {lost} from the screen did not reach the port: {why}"));
        }
    }

    /// No request waits for its answer: keys still on their way were lost without one.
    pub(crate) fn settle(&mut self) {
        if self.sending.is_some() {
            self.failed("the request ended without an answer");
        }
    }

    /// The port is gone, for the reason `why`: drops what waits for it. Whether what a button asked for was
    /// among it.
    pub(crate) fn close(&mut self, why: &str) -> bool {
        let (waiting, had_request) = (self.waiting(), self.has_request());
        self.pieces.clear();
        if waiting.get() > 0 {
            self.tell(format!("{waiting} from the screen not sent: {why}"));
        }
        had_request
    }

    /// Refuses `bytes`, typed on the screen, for the reason `why`.
    pub(crate) fn refuse(&mut self, bytes: &[u8], why: &str) {
        if !bytes.is_empty() {
            self.tell(format!("{} from the screen not sent: {why}", size(bytes)));
        }
    }

    /// Keeps `trouble` until keys typed from now on reach the port.
    fn tell(&mut self, trouble: String) {
        let on_the_way = u32::from(matches!(self.sending, Some(Sending::Keys(_))));
        let waiting = self.pieces.iter().filter(|piece| matches!(piece, Piece::Keys(_)));
        self.ahead = Count::new(waiting.fold(on_the_way, |count, _| count.saturating_add(1)));
        self.trouble = Some(trouble);
    }

    /// Whether what a button asked for waits for its turn.
    pub(crate) fn has_request(&self) -> bool {
        self.pieces.iter().any(|piece| !matches!(piece, Piece::Keys(_)))
    }

    /// The bytes of keys and answers that wait for their turn.
    fn waiting(&self) -> Bytes<u64> {
        let keys = self.pieces.iter().filter_map(|piece| match piece {
            Piece::Keys(bytes) => Some(size(bytes).get()),
            Piece::Line(_) | Piece::Configure(_) | Piece::Break => None,
        });
        Bytes::new(keys.sum())
    }
}

/// The length of `bytes`.
fn size(bytes: &[u8]) -> Bytes<u64> {
    Bytes::new(u64::try_from(bytes.len()).expect("a length in memory fits u64"))
}

/// The line over the screen: whether chunks arrive, how many bytes came and how many were lost. It is one line in every
/// state, so the screen under it stays where it is.
fn status(ui: &mut Ui, receiving: &Receiving) {
    let (received, lost) = receiving.counts();
    ui.horizontal(|ui| {
        if let Some(why) = receiving.trouble() {
            stopped(ui, why);
            return;
        }
        match receiving.flow() {
            Flow::Stopped(_) => Tip::new("Not receiving")
                .text("The receive stream stopped; it is opened again soon")
                .show(ui.muted_label("Not receiving")),
            Flow::Off => Tip::new("Not receiving")
                .text("The port is not reached: nothing is opened")
                .show(ui.muted_label("Not receiving")),
            Flow::Opening => Tip::new("Opening").text("Waiting for the port").show(ui.muted_label("Opening the receive stream…")),
            Flow::Live => Tip::new("Received")
                .text("Bytes received since it opened. Click the screen to type to the port")
                .show(ui.muted_label(format!("Receiving: {received}"))),
            Flow::Down => ui.badge("link down", Tone::Warn, "The link to the device went down; receiving resumes by itself"),
        };
        if lost.get() > 0 {
            ui.badge(format!("{lost} lost"), Tone::Warn, "Bytes the device or the link dropped: the screen misses them");
        }
        let skipped = receiving.skipped().get();
        if skipped > 0 {
            let why = "Chunks the screen dropped because it fell behind the port: it misses them";
            ui.badge(format!("{skipped} chunks skipped"), Tone::Warn, why);
        }
    });
}

/// Why nothing is received, cut to the line; the tooltip has it whole.
fn stopped(ui: &mut Ui, why: &str) {
    let text = format!("Receiving stopped: {why}");
    let ink = Tone::Crit.ink(&ui.tokens());
    let label = ui.add(Label::new(RichText::new(text.as_str()).color(ink)).truncate().show_tooltip_when_elided(false));
    label.widget_info(|| WidgetInfo::labeled(Role::Label, true, text.as_str()));
    Tip::new("Receiving stopped")
        .text(why)
        .foot(Some("The receive stream is opened again and again until it stays open".to_owned()))
        .show(label);
}

/// Draws whether `receiving` runs and why keys did not reach the port, then the screen of `terminal` in `view`. Gives
/// back the bytes of what the person typed on it.
pub(crate) fn show(ui: &mut Ui, (view, terminal): (&mut TerminalView, &SharedTerminal), receiving: &Receiving, outbox: &Outbox) -> Vec<u8> {
    status(ui, receiving);
    if let Some(why) = &outbox.trouble {
        ve_theme::props::notice(ui, Tone::Crit, why.as_str());
    }
    // A serial line has no way to tell the device a new size, so the answer's `resized` ends here.
    let answer = view.show(ui, terminal, &NoLinks);
    sw_panels::notice::keep_clear(ui.ctx(), answer.response.rect.intersect(ui.clip_rect()));
    answer.bytes
}

#[cfg(test)]
mod tests {
    use super::{Outbox, Pace, Piece, WAITING_MAX};
    use ww_si::Millis;

    fn keys(bytes: &[u8]) -> Option<Piece> {
        Some(Piece::Keys(bytes.to_vec()))
    }

    /// An outbox with `first` on its way.
    fn sending(first: &[u8]) -> Outbox {
        let mut outbox = Outbox::default();
        outbox.keys(first.to_vec());
        assert_eq!(outbox.take_next(), keys(first));
        outbox
    }

    #[test]
    fn keys_typed_while_others_are_on_their_way_follow_them_in_order() {
        let mut outbox = sending(b"a");
        outbox.keys(b"b".to_vec());
        outbox.keys(b"c".to_vec());
        assert_eq!(outbox.take_next(), None, "one request at a time");
        outbox.sent();
        assert_eq!(outbox.take_next(), keys(b"bc"));
        outbox.sent();
        assert_eq!(outbox.take_next(), None);
        assert_eq!(outbox.trouble, None);
    }

    #[test]
    fn a_line_goes_between_the_keys_typed_before_and_after_it() {
        let mut outbox = sending(b"a");
        outbox.keys(b"b".to_vec());
        outbox.ask(Piece::Line(b"AT\n".to_vec()));
        outbox.keys(b"c".to_vec());
        let mut order = Vec::new();
        outbox.sent();
        while let Some(piece) = outbox.take_next() {
            order.push(piece);
            outbox.sent();
        }
        let expected = [
            Piece::Keys(b"b".to_vec()),
            Piece::Line(b"AT\n".to_vec()),
            Piece::Keys(b"c".to_vec()),
        ];
        assert_eq!(order, expected);
    }

    #[test]
    fn new_settings_and_a_break_wait_for_the_keys_typed_before_them() {
        let line = sw_uart::line::default_config();
        let mut outbox = sending(b"a");
        outbox.keys(b"b".to_vec());
        outbox.ask(Piece::Configure(line.clone()));
        outbox.keys(b"c".to_vec());
        outbox.ask(Piece::Break);
        assert_eq!(outbox.take_next(), None, "one request at a time");
        for expected in [keys(b"b"), Some(Piece::Configure(line)), keys(b"c"), Some(Piece::Break), None] {
            outbox.sent();
            assert_eq!(outbox.take_next(), expected);
        }
    }

    #[test]
    fn keys_past_the_limit_are_refused_and_told_of() {
        let max = usize::try_from(WAITING_MAX.get()).expect("fits");
        let mut outbox = sending(b"a");
        outbox.keys(vec![b'x'; max]);
        assert_eq!(outbox.trouble, None, "the limit itself fits");
        outbox.keys(b"yz".to_vec());
        let trouble = outbox.trouble.clone().expect("told");
        assert!(trouble.starts_with("2 B from the screen not sent"), "{trouble}");
        outbox.sent();
        assert_eq!(outbox.take_next(), keys(&vec![b'x'; max]), "what waited still goes");
        outbox.sent();
        assert!(outbox.trouble.is_some(), "the earlier keys arriving says nothing of the refused ones");
        outbox.keys(b"w".to_vec());
        assert_eq!(outbox.take_next(), keys(b"w"));
        outbox.sent();
        assert_eq!(outbox.trouble, None);
    }

    #[test]
    fn a_failure_drops_the_keys_behind_it_and_keeps_the_line() {
        let mut outbox = sending(b"ab");
        outbox.keys(b"c".to_vec());
        outbox.ask(Piece::Line(b"AT\n".to_vec()));
        outbox.failed("overloaded");
        let trouble = outbox.trouble.clone().expect("told");
        assert_eq!(trouble, "Up to 3 B from the screen did not reach the port: overloaded");
        assert_eq!(outbox.take_next(), Some(Piece::Line(b"AT\n".to_vec())));
        outbox.sent();
        assert!(outbox.trouble.is_some(), "a line that went out says nothing of the keys");
        outbox.keys(b"d".to_vec());
        assert_eq!(outbox.take_next(), keys(b"d"));
        outbox.sent();
        assert_eq!(outbox.trouble, None, "keys reach the port again");
    }

    #[test]
    fn with_a_delay_each_line_of_a_paste_waits_for_the_rest_after_the_one_before() {
        let pace = |now: u64| Pace { ending: b"\r\n", rest: Millis::new(20), now: Millis::new(now) };
        let mut outbox = Outbox::default();
        outbox.keys(b"one\r\ntwo\r\nth".to_vec());
        assert_eq!(outbox.take_paced(pace(0)), keys(b"one\r\n"));
        assert_eq!(outbox.take_paced(pace(100)), None, "the port has not answered");
        outbox.sent();
        assert_eq!(outbox.take_paced(pace(100)), None, "the rest begins with the answer");
        assert_eq!(outbox.rests(Millis::new(105)), Some(Millis::new(15)));
        assert_eq!(outbox.take_paced(pace(120)), keys(b"two\r\n"));
        outbox.sent();
        assert_eq!(outbox.take_paced(pace(121)), None);
        outbox.keys(b"ree".to_vec());
        assert_eq!(outbox.take_paced(pace(141)), keys(b"three"), "no line ended: nothing to rest after");
        outbox.sent();
        outbox.keys(b"x".to_vec());
        assert_eq!(outbox.take_paced(pace(142)), keys(b"x"));
    }

    #[test]
    fn a_request_lost_without_an_answer_is_told_of() {
        let mut outbox = sending(b"a");
        outbox.settle();
        assert!(outbox.trouble.is_some());
        outbox.keys(b"b".to_vec());
        assert_eq!(outbox.take_next(), keys(b"b"), "the next keys are not held up");
    }

    #[test]
    fn a_port_that_goes_away_drops_what_waits_and_says_so() {
        let mut outbox = sending(b"a");
        assert!(!outbox.close("unplugged"), "no line waited");
        assert_eq!(outbox.trouble, None, "the keys on their way get their own answer");
        outbox.keys(b"bc".to_vec());
        outbox.ask(Piece::Line(b"AT\n".to_vec()));
        assert!(outbox.close("unplugged"));
        assert_eq!(outbox.trouble.as_deref(), Some("2 B from the screen not sent: unplugged"));
        outbox.sent();
        assert_eq!(outbox.take_next(), None);
        assert!(outbox.trouble.is_some(), "still told once the earlier key arrived");
    }
}
