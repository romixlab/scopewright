//! The tile's title: the program's name and what it does now (AI-25).
//!
//! A program that tells its status (OSC 7501) is believed. Of one that does not, its notices (OSC 9), its bell and its
//! calls to the app tell it.

use crate::area::Outcome;
use crate::linked::Line;
use core::time::Duration;
use sw_agent::{Calls, Phase};
use sw_api::sw_api_types::{SessionSpan, SessionTime};
use ve_terminal::Report;
use ve_widget::ve_frame::Status as Led;
use ww_si::Nanos;

/// How long after its last call to the app a program still shows as working: most calls end within a frame, and more
/// follow in the same turn.
const CALLED_FOR: SessionSpan = Nanos::new(5_000_000_000);

/// What a program does, as its title says it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Doing {
    /// Nothing the person must know.
    Idle,
    /// It works.
    Working,
    /// It waits for the person.
    Waiting,
    /// It did what it was asked.
    Done,
    /// It met an error, or ended with one.
    Failed,
}

impl Doing {
    /// In words; `None` for a title of the name alone.
    const fn words(self) -> Option<&'static str> {
        match self {
            Self::Idle => None,
            Self::Working => Some("working"),
            Self::Waiting => Some("waiting for you"),
            Self::Done => Some("done"),
            Self::Failed => Some("failed"),
        }
    }

    /// The colour of the light beside the words.
    const fn led(self) -> Led {
        match self {
            Self::Idle => Led::Off,
            Self::Working => Led::Info,
            Self::Waiting => Led::Warn,
            Self::Done => Led::Good,
            Self::Failed => Led::Crit,
        }
    }

    /// For the table of running programs, which asks about those that work or wait before they are closed.
    const fn phase(self) -> Phase {
        match self {
            Self::Idle => Phase::Idle,
            Self::Working => Phase::Working,
            Self::Waiting => Phase::Waiting,
            Self::Done | Self::Failed => Phase::Done,
        }
    }
}

/// Words of a notice that asks the person for something, in lower case; any other notice says that a turn is over.
const ASKS: [&str; 8] = [
    "waiting",
    "permission",
    "approv",
    "needs your",
    "needs input",
    "your input",
    "confirm",
    "question",
];

/// What the title shows of a program.
#[derive(Debug, Default)]
pub(crate) struct Title {
    /// What the program said of itself.
    said: Option<Doing>,
    /// What its notices, its bell and its calls tell.
    seen: Option<Doing>,
    /// One of its calls waits for the person's answer.
    is_held: bool,
    /// How many calls to the app it had begun when last asked.
    calls_begun: u64,
    /// When it last called the app; `None` once it said something since, or [CALLED_FOR] passed.
    called: Option<SessionTime>,
    /// How it ended.
    ended: Option<Doing>,
}

/// What the tile does with a report beside its title.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Told {
    /// Nothing.
    Nothing,
    /// The program put this text on the clipboard: the tile does, and says who did.
    Clipboard(String),
}

/// Most characters of a copied text that its notice shows.
const COPIED_SHOWN_MAX: usize = 80;

/// What the person reads of `text` that a program put on the clipboard, one on the PC `host` when it is not this one: the
/// start of the text, with what cannot be seen in it, as a line break, written out.
pub(crate) fn copied(text: &str, host: Option<&str>) -> String {
    let plain = |c: char| matches!(c, '"' | '\'' | '\\');
    let mut start = String::new();
    for c in text.chars().take(COPIED_SHOWN_MAX) {
        if plain(c) {
            start.push(c);
        } else {
            start.extend(c.escape_debug());
        }
    }
    let count = text.chars().count();
    let from = host.map(|host| format!(" from the PC {host}")).unwrap_or_default();
    let more = if count > COPIED_SHOWN_MAX { "…" } else { "" };
    format!("{count} characters{from} are on your clipboard now: {start}{more}")
}

impl Title {
    /// The title of a program another tile showed before, which was in `phase` then and had made `calls`.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn resumed(phase: Phase, calls: Calls) -> Self {
        let seen = match phase {
            Phase::Idle => None,
            Phase::Working => Some(Doing::Working),
            Phase::Waiting => Some(Doing::Waiting),
            Phase::Done => Some(Doing::Done),
        };
        Self { seen, calls_begun: calls.begun, ..Self::default() }
    }

    /// Takes in what the program said of itself.
    pub(crate) fn take(&mut self, report: Report) -> Told {
        if matches!(report, Report::Notice(_) | Report::Bell) {
            self.called = None; // newer than its last call
        }
        match report {
            // One without a phase takes the program's status back.
            Report::Status(status) => self.said = status.phase.map(doing),
            Report::Clipboard(text) => return Told::Clipboard(text),
            Report::Notice(text) => self.seen = Some(told_by(&text)),
            // A program that says it is done rings as well.
            Report::Bell if self.seen != Some(Doing::Done) => self.seen = Some(Doing::Waiting),
            Report::Bell | Report::Answer(_) | Report::Title(_) => {}
        }
        Told::Nothing
    }

    /// Takes in whether one of the program's calls waits for the person at `now`. Once it is answered, the program works on
    /// for as long as after any call: nothing else may come from it to end that.
    pub(crate) fn hold(&mut self, is_held: bool, now: SessionTime) {
        if is_held {
            self.seen = Some(Doing::Waiting);
        } else if self.is_held {
            self.seen = None;
            self.called = Some(now);
        }
        self.is_held = is_held;
    }

    /// Takes in the calls the program made to the app until `now`: a new one says that what it waited for or was done with
    /// is over. The time after which to ask again, while they show as working.
    pub(crate) fn calls(&mut self, calls: Calls, now: SessionTime) -> Option<Duration> {
        let is_new = core::mem::replace(&mut self.calls_begun, calls.begun) != calls.begun;
        if is_new && !self.is_held {
            self.seen = None;
        }
        if is_new || (calls.open > 0 && self.called.is_some()) {
            self.called = Some(now);
        }
        let until = self.called?.checked_add(CALLED_FOR)?;
        if until > now {
            let left = until.raw().saturating_sub(now.raw());
            return Some(Duration::from_nanos(left.unsigned_abs()));
        }
        self.called = None;
        None
    }

    /// Whether one of the program's calls waits for the person.
    pub(crate) const fn is_held(&self) -> bool {
        self.is_held
    }

    /// The person typed into the program: what it waited for and what it was done with is over.
    pub(crate) fn typed(&mut self) {
        let is_over = |doing: &Doing| matches!(doing, Doing::Waiting | Doing::Done);
        if self.said.as_ref().is_some_and(is_over) {
            // Still a program that tells its status, so its bell is not asked.
            self.said = Some(Doing::Idle);
        }
        if self.seen.as_ref().is_some_and(is_over) && !self.is_held {
            self.seen = None;
        }
    }

    /// The program ended as `outcome` says.
    pub(crate) fn end(&mut self, outcome: &Outcome) {
        self.ended = Some(if outcome.is_good { Doing::Done } else { Doing::Failed });
    }

    /// What the program does.
    fn doing(&self) -> Doing {
        let calls = (self.called.is_some() && !self.is_held).then_some(Doing::Working);
        self.ended.or(self.said).or(calls).or(self.seen).unwrap_or(Doing::Idle)
    }

    /// What the program does, for the table of running programs.
    pub(crate) fn phase(&self) -> Phase {
        self.doing().phase()
    }

    /// The light of the tile's frame, with what it means in words: how the program is connected (`line`), what it does, and
    /// the projects it worked in.
    /// `None` while there is nothing to say, as for a shell at rest.
    pub(crate) fn led(&self, line: Option<&Line>) -> Option<(Led, String)> {
        let doing = self.doing();
        let Some(line) = line else {
            return doing.words().map(|words| (doing.led(), words.to_owned()));
        };
        let led = match doing {
            Doing::Working | Doing::Waiting | Doing::Failed => doing.led(),
            Doing::Idle | Doing::Done if line.is_joined() => Led::Good,
            Doing::Idle | Doing::Done => Led::Off,
        };
        let does = doing.words().or_else(|| line.is_joined().then_some("at rest"));
        let mut text = line.about().to_owned();
        text.extend(does.into_iter().flat_map(|does| [", ", does]));
        text.extend(line.why().into_iter().flat_map(|why| [". ", why]));
        text.extend(line.worked_in().iter().flat_map(|worked| ["\n", worked]));
        Some((led, text))
    }

    /// The title of the tile called `name`, whose program is connected as `line` says: "Claude 2, working, not connected".
    pub(crate) fn text(&self, name: &str, line: Option<&Line>) -> String {
        let said = [self.doing().words(), line.and_then(Line::words)];
        said.into_iter().flatten().fold(name.to_owned(), |text, words| format!("{text}, {words}"))
    }
}

/// What a status of the program says.
const fn doing(phase: ve_terminal::Phase) -> Doing {
    use ve_terminal::Phase as Said;
    match phase {
        Said::Idle => Doing::Idle,
        Said::Working => Doing::Working,
        Said::Blocked => Doing::Waiting,
        Said::Done => Doing::Done,
        Said::Error => Doing::Failed,
    }
}

/// What a notice of the program says: it asks the person for something, or its turn is over.
fn told_by(notice: &str) -> Doing {
    let notice = notice.to_lowercase();
    if ASKS.iter().any(|asks| notice.contains(asks)) {
        Doing::Waiting
    } else {
        Doing::Done
    }
}

#[cfg(test)]
mod tests {
    use super::{Calls, Duration, Nanos, SessionTime, Title, Told, copied};
    use crate::area::Outcome;
    use crate::linked::{Line, State};
    use sw_agent::Phase as Known;
    use ve_terminal::{Phase, Report, Status};
    use ve_widget::ve_frame::Status as Led;

    fn status(phase: Option<Phase>) -> Report {
        Report::Status(Status { phase, text: String::new() })
    }

    fn after(reports: impl IntoIterator<Item = Report>) -> Title {
        let mut title = Title::default();
        for report in reports {
            assert_eq!(title.take(report), Told::Nothing, "nothing for the clipboard");
        }
        title
    }

    #[test]
    fn the_title_says_what_the_program_does() {
        assert_eq!(Title::default().text("Claude 2", None), "Claude 2");
        for (phase, text) in [
            (Phase::Idle, "Claude 2"),
            (Phase::Working, "Claude 2, working"),
            (Phase::Blocked, "Claude 2, waiting for you"),
            (Phase::Done, "Claude 2, done"),
            (Phase::Error, "Claude 2, failed"),
        ] {
            assert_eq!(after([status(Some(phase))]).text("Claude 2", None), text);
        }
    }

    #[test]
    fn the_light_always_has_its_state_in_words() {
        let working = after([status(Some(Phase::Working))]);
        assert_eq!(working.led(None), Some((Led::Info, "working".to_owned())));
        assert_eq!(Title::default().led(None), None);
    }

    #[test]
    fn the_light_tells_the_connection_and_what_the_program_does() {
        let [joined, never] = [State::Joined, State::Never].map(|state| Line::of(state, &["bench", "demo"]));
        let light = |phase, line| after([status(Some(phase))]).led(Some(line)).expect("an agent has a light");
        let said = |led, text: &str| (led, format!("{text}\nWorked in: bench, demo"));
        assert_eq!(light(Phase::Idle, &joined), said(Led::Good, "Connected to Scopewright, at rest"));
        assert_eq!(light(Phase::Working, &joined), said(Led::Info, "Connected to Scopewright, working"));
        assert_eq!(light(Phase::Blocked, &joined), said(Led::Warn, "Connected to Scopewright, waiting for you"));
        assert_eq!(light(Phase::Error, &joined), said(Led::Crit, "Connected to Scopewright, failed"));
        assert_eq!(light(Phase::Idle, &never), said(Led::Off, "Not connected to Scopewright"));
        assert_eq!(light(Phase::Working, &never), said(Led::Info, "Not connected to Scopewright, working"));
        let working = after([status(Some(Phase::Working))]);
        assert_eq!(working.text("Claude", Some(&never)), "Claude, working, not connected");
        assert_eq!(working.text("Claude", Some(&joined)), "Claude, working");
    }

    #[test]
    fn an_agent_that_did_nothing_yet_names_no_project() {
        let new = Line::of(State::Joined, &[]);
        let light = after([status(Some(Phase::Idle))]).led(Some(&new));
        assert_eq!(light, Some((Led::Good, "Connected to Scopewright, at rest".to_owned())));
    }

    #[test]
    fn a_bell_alone_means_waiting_and_beside_a_status_nothing() {
        assert_eq!(after([Report::Bell]).phase(), Known::Waiting);
        assert_eq!(after([status(Some(Phase::Working)), Report::Bell]).phase(), Known::Working);
        let taken_back = after([status(Some(Phase::Working)), status(None), Report::Bell]);
        assert_eq!(taken_back.phase(), Known::Waiting, "the program tells its status no more");
    }

    #[test]
    fn a_notice_tells_waiting_from_done_with_a_bell_after_it() {
        let notice = |text: &str| after([Report::Notice(text.to_owned()), Report::Bell]).phase();
        assert_eq!(notice("Claude needs your permission to use Bash"), Known::Waiting);
        assert_eq!(notice("Approval requested: cargo test"), Known::Waiting);
        assert_eq!(notice("Agent turn complete"), Known::Done);
    }

    #[test]
    fn typing_clears_waiting_and_done_and_leaves_working() {
        for (phase, text) in [
            (Phase::Blocked, "Codex"),
            (Phase::Done, "Codex"),
            (Phase::Working, "Codex, working"),
        ] {
            let mut title = after([status(Some(phase))]);
            title.typed();
            assert_eq!(title.text("Codex", None), text);
        }
        let mut rang = after([Report::Bell]);
        rang.typed();
        assert_eq!(rang.phase(), Known::Idle);
    }

    #[test]
    fn a_call_that_waits_shows_until_it_is_answered() {
        let mut title = Title::default();
        title.hold(false, at(0));
        assert_eq!(title.phase(), Known::Idle, "no call was made yet");
        title.calls(Calls { begun: 1, open: 1 }, at(0));
        title.hold(true, at(1));
        title.typed();
        assert_eq!(title.phase(), Known::Waiting, "typing answers no call");
        title.hold(false, at(60));
        assert!(title.calls(Calls { begun: 1, open: 0 }, at(60)).is_some(), "it asks to be looked at again");
        assert_eq!(title.phase(), Known::Working);
        title.calls(Calls { begun: 1, open: 0 }, at(66));
        assert_eq!(title.phase(), Known::Idle, "nothing came after it: a close asks nothing");
    }

    #[test]
    fn a_tile_built_again_goes_on_from_the_calls_made_before() {
        let calls = Calls { begun: 3, open: 0 };
        let mut title = Title::resumed(Known::Waiting, calls);
        assert_eq!(title.calls(calls, at(0)), None);
        assert_eq!(title.phase(), Known::Waiting, "no call is new");
        title.calls(Calls { begun: 4, open: 0 }, at(1));
        assert_eq!(title.phase(), Known::Working, "the next one is");
    }

    fn at(seconds: i64) -> SessionTime {
        SessionTime::new(Nanos::new(seconds * 1_000_000_000))
    }

    #[test]
    fn a_call_shows_as_working_for_a_while_after_it() {
        let mut title = after([Report::Bell]);
        let calls = |begun, open| Calls { begun, open };
        assert_eq!(title.calls(calls(1, 0), at(0)), Some(Duration::from_secs(5)));
        assert_eq!(title.phase(), Known::Working, "what it waited for is over");
        assert!(title.calls(calls(1, 0), at(4)).is_some());
        assert_eq!(title.phase(), Known::Working);
        assert_eq!(title.calls(calls(1, 0), at(5)), None, "nothing to look at again");
        assert_eq!(title.phase(), Known::Idle);

        title.calls(calls(2, 1), at(10));
        title.calls(calls(2, 1), at(60));
        assert_eq!(title.phase(), Known::Working, "a long call still runs");
        title.hold(true, at(61));
        assert_eq!(title.phase(), Known::Waiting, "it waits for the person");
    }

    #[test]
    fn what_a_program_says_goes_before_its_calls() {
        let calls = Calls { begun: 1, open: 0 };
        let mut title = Title::default();
        title.calls(calls, at(0));
        assert_eq!(title.take(Report::Notice("Agent turn complete".to_owned())), Told::Nothing);
        title.calls(calls, at(1));
        assert_eq!(title.phase(), Known::Done);

        let mut title = after([status(Some(Phase::Done))]);
        title.calls(calls, at(0));
        assert_eq!(title.phase(), Known::Done, "a program that tells its status is believed");
    }

    #[test]
    fn the_end_goes_before_what_the_program_said() {
        let mut title = after([status(Some(Phase::Working))]);
        title.end(&Outcome { is_good: false, text: "ended with exit code 3".to_owned() });
        assert_eq!(title.text("Command", None), "Command, failed");
        assert_eq!(title.phase(), Known::Done, "closing it asks nothing");
    }

    #[test]
    fn the_notice_of_a_copied_text_shows_its_start_and_the_pc() {
        let text = copied("rm it\u{202e}\nsay \"so\"", Some("build"));
        assert_eq!(text, "15 characters from the PC build are on your clipboard now: rm it\\u{202e}\\nsay \"so\"");
        let long = copied(&"é".repeat(200), None);
        assert_eq!(long, format!("200 characters are on your clipboard now: {}…", "é".repeat(80)));
    }

    #[test]
    fn a_text_for_the_clipboard_goes_to_the_tile() {
        let told = Title::default().take(Report::Clipboard("a line".to_owned()));
        assert_eq!(told, Told::Clipboard("a line".to_owned()));
    }
}
