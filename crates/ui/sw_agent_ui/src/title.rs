//! The tile's title: the program's name and what it does now (AI-25).
//!
//! A program that tells its status (OSC 7501) is believed. Of one that does not, its notices (OSC 9), its bell and its
//! calls that wait for the person tell it.

use crate::area::Outcome;
use sw_agent::Phase;
use ve_terminal::Report;
use ve_widget::ve_frame::Status as Led;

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

impl Title {
    /// The title of a program another tile showed before, which was in `phase` then.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn resumed(phase: Phase) -> Self {
        let seen = match phase {
            Phase::Idle => None,
            Phase::Working => Some(Doing::Working),
            Phase::Waiting => Some(Doing::Waiting),
            Phase::Done => Some(Doing::Done),
        };
        Self { seen, ..Self::default() }
    }

    /// Takes in what the program said of itself.
    pub(crate) fn take(&mut self, report: Report) -> Told {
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

    /// Takes in whether one of the program's calls waits for the person; once it is answered, the program works on.
    pub(crate) fn hold(&mut self, is_held: bool) {
        if is_held {
            self.seen = Some(Doing::Waiting);
        } else if self.is_held {
            self.seen = Some(Doing::Working);
        }
        self.is_held = is_held;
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
        self.ended.or(self.said).or(self.seen).unwrap_or(Doing::Idle)
    }

    /// What the program does, for the table of running programs.
    pub(crate) fn phase(&self) -> Phase {
        self.doing().phase()
    }

    /// The light of the tile's frame, with the state in words; `None` while there is nothing to say.
    pub(crate) fn led(&self) -> Option<(Led, String)> {
        let doing = self.doing();
        doing.words().map(|words| (doing.led(), words.to_owned()))
    }

    /// The title of the tile called `name`: "Claude 2, working".
    pub(crate) fn text(&self, name: &str) -> String {
        self.doing().words().map_or_else(|| name.to_owned(), |words| format!("{name}, {words}"))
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
    use super::{Title, Told};
    use crate::area::Outcome;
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
        assert_eq!(Title::default().text("Claude 2"), "Claude 2");
        for (phase, text) in [
            (Phase::Idle, "Claude 2"),
            (Phase::Working, "Claude 2, working"),
            (Phase::Blocked, "Claude 2, waiting for you"),
            (Phase::Done, "Claude 2, done"),
            (Phase::Error, "Claude 2, failed"),
        ] {
            assert_eq!(after([status(Some(phase))]).text("Claude 2"), text);
        }
    }

    #[test]
    fn the_light_always_has_its_state_in_words() {
        let working = after([status(Some(Phase::Working))]);
        assert_eq!(working.led(), Some((Led::Info, "working".to_owned())));
        assert_eq!(Title::default().led(), None);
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
            assert_eq!(title.text("Codex"), text);
        }
        let mut rang = after([Report::Bell]);
        rang.typed();
        assert_eq!(rang.phase(), Known::Idle);
    }

    #[test]
    fn a_call_that_waits_shows_until_it_is_answered() {
        let mut title = Title::default();
        title.hold(false);
        assert_eq!(title.phase(), Known::Idle, "no call was made yet");
        title.hold(true);
        title.typed();
        assert_eq!(title.phase(), Known::Waiting, "typing answers no call");
        title.hold(false);
        assert_eq!(title.phase(), Known::Working);
    }

    #[test]
    fn the_end_goes_before_what_the_program_said() {
        let mut title = after([status(Some(Phase::Working))]);
        title.end(&Outcome { is_good: false, text: "ended with exit code 3".to_owned() });
        assert_eq!(title.text("Command"), "Command, failed");
        assert_eq!(title.phase(), Known::Done, "closing it asks nothing");
    }

    #[test]
    fn a_text_for_the_clipboard_goes_to_the_tile() {
        let told = Title::default().take(Report::Clipboard("a line".to_owned()));
        assert_eq!(told, Told::Clipboard("a line".to_owned()));
    }
}
