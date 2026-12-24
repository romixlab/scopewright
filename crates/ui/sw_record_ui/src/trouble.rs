//! The lines about what is wrong with an input, each with the button that helps; none while all is well.
//!
//! The common lines come from what the session tells of every input: a gap, a program that uses it, a device that is
//! away. What only one kind of input knows, its part adds under them.
//!
//! A device on another port is a new input. While a recording waits, each one that may be the missing device is offered
//! in its place (REC-19).

mod split;

use crate::drawn::Drawn;
use crate::model::{Ask, Key};
use crate::offer::{Offer, offers};
use crate::parts::{Input, Trouble};
use crate::verdict::Heard;
use egui::{Id, Ui};
use sw_api::sw_api_types::{SessionSpan, SessionTime, SourceRefOwned, TimeRange};
use sw_api::sw_session_api::{InputInfoOwned, InputRecording, InputState, SourceInfoOwned, WhenBack};
use ve_theme::{ActionButton, Tip, Tone, UiExt as _};
use ww_si::exact_units::Rounding;
use ww_si::prefix::{Centi, Milli, One};
use ww_si::{Nanos, Secs};

/// What a recording without a loss says.
const NO_GAPS: &str = "no gaps";
/// What it means.
const NO_GAPS_TIP: &str = "No samples were lost since the start";
/// The button that goes to a gap.
const SHOW: &str = "Show";
/// The button that ends the wait for a device.
const STOP_WAITING: &str = "Stop waiting";
/// What it does.
const STOP_WAITING_TIP: &str = "Does not record again by itself when the device returns";
/// The button that takes an input from the program that uses it.
const SHOW_LEVEL: &str = "Show level";
/// A program whose name the system does not tell.
const ANOTHER: &str = "Another program";

/// How much of the timeline Show leaves around a gap, on each side.
const AROUND: SessionSpan = Nanos::new(1_000_000_000);

/// What the session tells of an input, as far as a trouble shows in it.
#[derive(Debug, Clone)]
struct Told {
    source: SourceRefOwned,
    state: InputState,
    /// The programs that use it.
    users: Vec<String>,
    when_back: WhenBack,
    /// The recording that runs or waits, else the last one.
    recording: Option<InputRecording>,
    /// Whether [Self::recording] has not ended.
    runs: bool,
    taking: Taking,
    /// What the panel calls its device.
    name: String,
    /// The devices that may be the missing one, while it waits.
    offers: Vec<Offer>,
}

/// Where taking an input from the program that uses it stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Taking {
    /// The person did not ask for it.
    No,
    /// Asked for; no reading came since, so the program may still let go.
    Asked,
    /// Tried: what the last reading says is the answer.
    Tried,
}

/// A common line.
#[derive(Debug, Clone, PartialEq)]
struct Line {
    tone: Tone,
    text: String,
    help: Option<Button>,
}

/// The button of a [Line].
#[derive(Debug, Clone, PartialEq)]
struct Button {
    label: String,
    tip: String,
    does: Does,
}

/// What a [Button] does.
#[derive(Debug, Clone, PartialEq)]
enum Does {
    /// Asks the session.
    Ask(Ask),
    /// Takes the input from the program that uses it, as long as the panel is open.
    TakeOver,
}

/// Draws the trouble of `source`: the common lines, then those its part adds.
pub(crate) fn trouble(ui: &mut Ui, drawn: &mut Drawn<'_>, source: &SourceInfoOwned) -> Option<Ask> {
    let mut ask = None;
    if let Some(told) = told(ui, drawn, source) {
        if is_whole(&told) {
            Tip::new(NO_GAPS).text(NO_GAPS_TIP).show(ui.muted_label(NO_GAPS));
        }
        for line in common(&told) {
            match draw(ui, line) {
                Some(Does::Ask(asked)) => ask = Some(asked),
                Some(Does::TakeOver) => {
                    let key = Key::of(&source.source);
                    let last = last_reading(drawn, &key);
                    ui.data_mut(|data| data.insert_temp(asked_at(&key), last));
                    drawn.view.take_over.insert(key);
                }
                None => {}
            }
        }
    }
    let input = Input {
        source,
        info: drawn.shown.input(&source.source),
        off: drawn.off(source),
    };
    if let Some(part) = drawn.parts.of(source) {
        let clicked: Vec<&'static str> = part.trouble(input).iter().filter_map(|trouble| added(ui, trouble)).collect();
        for action in clicked {
            part.act(input, action);
        }
    }
    ask
}

/// A common line and its button; what a click asks for.
fn draw(ui: &mut Ui, line: Line) -> Option<Does> {
    ve_theme::props::notice(ui, line.tone, line.text);
    let help = line.help?;
    ui.add(ActionButton::new(help.label.as_str(), help.tip)).clicked().then_some(help.does)
}

/// A line a part adds and its button, which says why when it is off; the action when it was clicked.
fn added(ui: &mut Ui, trouble: &Trouble) -> Option<&'static str> {
    ve_theme::props::notice(ui, trouble.tone, trouble.text.as_str());
    let help = trouble.help.as_ref()?;
    let button = ActionButton::new(help.label.as_str(), help.tip.as_str()).disabled_because(help.off.as_deref());
    ui.add(button).clicked().then_some(help.action)
}

/// What the session tells of `source`: its last reading, and what the panel read where none came yet. `None` for a
/// source that is no input.
fn told(ui: &Ui, drawn: &Drawn<'_>, source: &SourceInfoOwned) -> Option<Told> {
    let key = Key::of(&source.source);
    let info = drawn.shown.input(&source.source)?;
    let reading = drawn.view.heard.get(&key).and_then(Heard::last);
    let runs = drawn.shown.records(&source.source);
    let recording = reading.and_then(|reading| reading.recording).or(info.recording);
    let state = reading.map_or(info.state, |reading| reading.state);
    Some(Told {
        source: source.source.clone(),
        state,
        users: users(info),
        when_back: info.when_back,
        recording,
        // the session may not list one that waits among those it records
        runs: runs || state == InputState::Waiting,
        taking: taking(ui, drawn, &key),
        name: drawn.shown.called(&key.role).to_owned(),
        offers: offers(drawn.shown, &key.role),
    })
}

/// Where taking the input `key` over stands: the stream that takes it answers with the first reading after the click.
fn taking(ui: &Ui, drawn: &Drawn<'_>, key: &Key) -> Taking {
    if !drawn.view.take_over.contains(key) {
        return Taking::No;
    }
    let asked: Option<Option<SessionTime>> = ui.data(|data| data.get_temp(asked_at(key)));
    if asked == Some(last_reading(drawn, key)) {
        Taking::Asked
    } else {
        Taking::Tried
    }
}

/// The time of the last reading of the input `key`; `None` before the first.
fn last_reading(drawn: &Drawn<'_>, key: &Key) -> Option<SessionTime> {
    drawn.view.heard.get(key).and_then(Heard::last).map(|reading| reading.at)
}

/// Where the time of the last reading before the click that takes the input `key` over is kept.
fn asked_at(key: &Key) -> Id {
    Id::new(("record.take_over", key.role.as_str(), key.path.as_str()))
}

/// The names of the programs that use the input, each once.
fn users(info: &InputInfoOwned) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for user in info.users.iter() {
        let name = user.name.as_ref().map_or(ANOTHER, |name| name.as_str());
        if !names.iter().any(|known| known == name) {
            names.push(name.to_owned());
        }
    }
    names
}

/// Whether it records and lost nothing.
fn is_whole(told: &Told) -> bool {
    told.state == InputState::Recording && told.recording.is_some_and(|recording| recording.gaps.get() == 0)
}

/// The common lines of an input, the worst first.
fn common(told: &Told) -> Vec<Line> {
    let state = match told.state {
        InputState::Waiting => Some(away(told, told.when_back)),
        // away in the middle of a recording that does not go on by itself
        InputState::Absent if told.runs => Some(away(told, WhenBack::Wait)),
        InputState::Held => Some(held(told)),
        InputState::Absent | InputState::Closed | InputState::Listening | InputState::Recording | InputState::Unknown(_) => None,
    };
    let waits = told.state == InputState::Waiting;
    let offers = told.offers.iter().filter(|_| waits).map(|offer| offered(told, offer));
    let recording = told.recording.as_ref();
    let split = recording.and_then(split::line);
    state.into_iter().chain(offers).chain(recording.and_then(gap)).chain(split).collect()
}

/// A device that may be the missing one: a click records on from it.
fn offered(told: &Told, offer: &Offer) -> Line {
    Line {
        tone: Tone::Neutral,
        text: format!("Plugged in on another port: {}.", offer.what),
        help: Some(Button {
            label: format!("Use as {}", told.name),
            tip: format!("Goes on recording {} from this device, onto the same tracks", told.name),
            does: Does::Ask(Ask::UseAs {
                role: told.source.role.0.as_str().to_owned(),
                device: offer.device.clone(),
            }),
        }),
    }
}

/// The device of a recording is away; `then` is what happens when it is back.
fn away(told: &Told, then: WhenBack) -> Line {
    let at = told.recording.map(|recording| format!(" at {}", minutes(recording.length))).unwrap_or_default();
    let saved = format!("Unplugged{at}. Everything up to there is saved.");
    if then != WhenBack::Resume {
        return Line {
            tone: Tone::Crit,
            text: format!("{saved} Plug it in again."),
            help: None,
        };
    }
    Line {
        tone: Tone::Crit,
        text: format!("{saved} Recording goes on by itself when it is back."),
        help: Some(Button {
            label: STOP_WAITING.to_owned(),
            tip: STOP_WAITING_TIP.to_owned(),
            does: Does::Ask(Ask::WhenBack(told.source.clone(), WhenBack::Wait)),
        }),
    }
}

/// Another program uses the input: it is taken over on a click, unless that was tried and the program does not let go.
fn held(told: &Told) -> Line {
    let (who, one) = match told.users.as_slice() {
        [] => (ANOTHER.to_owned(), true),
        [one] => (one.clone(), true),
        [first @ .., last] => (format!("{} and {last}", first.join(", ")), false),
    };
    if told.taking == Taking::Tried {
        let (does, there) = if one { ("does", "there") } else { ("do", "in each") };
        let text = format!("Held by {who}, which {does} not share it. Close the input {there}; this clears by itself.");
        return Line { tone: Tone::Warn, text, help: None };
    }
    let (uses, hears) = if one { ("uses", "hears") } else { ("use", "hear") };
    let gets = if one { "gets" } else { "get" };
    Line {
        tone: Tone::Neutral,
        text: format!("{who} {uses} this input. Measuring or recording takes it over; {who} {hears} silence meanwhile."),
        // asked for already: the next reading tells how it went
        help: (told.taking == Taking::No).then(|| Button {
            label: SHOW_LEVEL.to_owned(),
            tip: format!("Takes the input from {who} and shows the level. {who} {gets} it back when this panel closes."),
            does: Does::TakeOver,
        }),
    }
}

/// What a recording lost; `None` when it lost nothing. The session counts a gap of unknown length as none lost.
fn gap(recording: &InputRecording) -> Option<Line> {
    let gaps = recording.gaps.get();
    if gaps == 0 {
        return None;
    }
    let lost = (positive(recording.lost).get() > 0).then(|| amount(recording.lost));
    let since_start = recording.last_gap.and_then(|at| at.checked_diff(recording.since)).map(place);
    let what = match (gaps, &lost, &since_start) {
        (1, Some(lost), Some(at)) => format!("Gap: {lost} lost at {at}."),
        (1, Some(lost), None) => format!("Gap: {lost} lost."),
        (1, None, Some(at)) => format!("Gap at {at}, its length is not known."),
        (1, None, None) => "Gap, its length is not known.".to_owned(),
        (_, Some(lost), Some(at)) => format!("{gaps} gaps: {lost} lost, the last at {at}."),
        (_, Some(lost), None) => format!("{gaps} gaps: {lost} lost."),
        (_, None, Some(at)) => format!("{gaps} gaps, their length is not known, the last at {at}."),
        (_, None, None) => format!("{gaps} gaps, their length is not known."),
    };
    // the session tells the length of all gaps together, which is this one's when there is no other
    let length = if gaps == 1 { recording.lost } else { Nanos::new(0) };
    let range = recording.last_gap.and_then(|at| around(at, length));
    let help = since_start.zip(range).map(|(at, range)| Button {
        label: SHOW.to_owned(),
        tip: format!("Moves the timeline to {at}"),
        does: Does::Ask(Ask::Show(range)),
    });
    Some(Line {
        tone: Tone::Warn,
        text: format!("{what} Marked on the track; later times stay right."),
        help,
    })
}

/// The span the timeline shows for a gap of `length` at `at`; `None` past the ends of session time.
fn around(at: SessionTime, length: SessionSpan) -> Option<TimeRange> {
    let start = at.checked_sub(AROUND)?;
    let end = at.checked_add(length)?.checked_add(AROUND)?;
    TimeRange::new(start, end).ok()
}

/// `span` without its sign; none for one before the start.
fn positive(span: SessionSpan) -> Nanos<u64> {
    Nanos::new(u64::try_from(span.get()).unwrap_or(0))
}

/// The whole seconds of `span` as minutes and seconds: "3:07".
fn minutes(span: SessionSpan) -> String {
    let whole: Secs<u64> = positive(span).to_saturating::<One, u64>(Rounding::Truncate);
    ve_basics::countdown(0, i64::try_from(whole.get()).unwrap_or(i64::MAX))
}

/// A place in a recording, `span` after its start, to the hundredth of a second: "4:00.00".
fn place(span: SessionSpan) -> String {
    let since = positive(span);
    let whole: Secs<u64> = since.to_saturating::<One, u64>(Rounding::Truncate);
    let rest = since.saturating_sub(whole.to_saturating(Rounding::Truncate));
    format!("{}.{:02}", minutes(span), rest.to_saturating::<Centi, u64>(Rounding::Truncate).get())
}

/// How much was lost: "10 ms", "1.50 s", "2:05 min".
fn amount(lost: SessionSpan) -> String {
    const SECOND: Nanos<u64> = Nanos::new(1_000_000_000);
    const MINUTE: Nanos<u64> = Nanos::new(60_000_000_000);
    let lost_abs = positive(lost);
    if lost_abs >= MINUTE {
        return format!("{} min", minutes(lost));
    }
    if lost_abs >= SECOND {
        let hundredths = lost_abs.to_saturating::<Centi, u64>(Rounding::Truncate).get();
        return format!("{}.{:02} s", hundredths / 100, hundredths % 100);
    }
    match lost_abs.to_saturating::<Milli, u64>(Rounding::Truncate).get() {
        0 => "less than 1 ms".to_owned(),
        millis => format!("{millis} ms"),
    }
}

#[cfg(test)]
mod tests {
    use super::{Does, Offer, SHOW, SHOW_LEVEL, STOP_WAITING, Taking, Told, amount, common, is_whole};
    use crate::model::Ask;
    use crate::offer::tests::device;
    use sw_api::sw_api_types::{RoleOwned, SessionTime, SourceRefOwned, TimeRange};
    use sw_api::sw_session_api::{InputRecording, InputState, WhenBack};
    use ve_theme::Tone;
    use ww_api::prelude::MaxLen;
    use ww_si::{Count, Nanos};

    const MILLI: i64 = 1_000_000;
    const SECOND: i64 = 1_000 * MILLI;

    fn at(nanos: i64) -> SessionTime {
        SessionTime::new(Nanos::new(nanos))
    }

    fn source() -> SourceRefOwned {
        SourceRefOwned {
            role: RoleOwned(MaxLen::new("audio0".to_owned()).expect("a short role")),
            path: MaxLen::new("samples".to_owned()).expect("a short path"),
        }
    }

    /// An input in `state` with nothing wrong.
    fn told(state: InputState) -> Told {
        Told {
            source: source(),
            state,
            users: Vec::new(),
            when_back: WhenBack::Resume,
            recording: None,
            runs: matches!(state, InputState::Recording | InputState::Waiting),
            taking: Taking::No,
            name: "Ice mic".to_owned(),
            offers: Vec::new(),
        }
    }

    /// A recording started at 10 s that is `length` seconds long and has `gaps`, the last 240 s after its start.
    pub(super) fn recording(length: i64, gaps: u32, lost: i64) -> InputRecording {
        InputRecording {
            number: Count::new(1),
            since: at(10 * SECOND),
            length: Nanos::new(length * SECOND),
            stored: Count::new(0),
            gaps: Count::new(gaps),
            lost: Nanos::new(lost),
            last_gap: (gaps > 0).then_some(at(250 * SECOND)),
            is_split: false,
        }
    }

    #[test]
    fn an_input_without_trouble_has_no_line() {
        for state in [InputState::Absent, InputState::Closed, InputState::Listening, InputState::Recording] {
            assert_eq!(common(&told(state)), [], "{state:?} alone is no trouble");
        }
        let whole = Told {
            recording: Some(recording(75, 0, 0)),
            ..told(InputState::Recording)
        };
        assert_eq!(common(&whole), [], "a recording without a loss is no trouble");
        assert!(is_whole(&whole), "and says it has no gaps");
    }

    #[test]
    fn a_gap_says_its_place_in_the_recording_and_shows_it() {
        let gap = Told {
            recording: Some(recording(300, 1, 10 * MILLI)),
            ..told(InputState::Recording)
        };
        assert!(!is_whole(&gap), "it lost samples");
        let lines = common(&gap);
        let [line] = lines.as_slice() else { panic!("one line: {lines:?}") };
        assert_eq!(line.text, "Gap: 10 ms lost at 4:00.00. Marked on the track; later times stay right.");
        assert_eq!(line.tone, Tone::Warn, "a gap is a warning");
        let help = line.help.as_ref().expect("a button");
        assert_eq!((help.label.as_str(), help.tip.as_str()), (SHOW, "Moves the timeline to 4:00.00"));
        let range = TimeRange::new(at(249 * SECOND), at(251 * SECOND + 10 * MILLI)).expect("in order");
        assert_eq!(help.does, Does::Ask(Ask::Show(range)), "a second around the gap");
    }

    #[test]
    fn several_gaps_are_one_line_with_what_they_lost_together() {
        let gaps = Told {
            recording: Some(recording(300, 3, 1_500 * MILLI)),
            ..told(InputState::Recording)
        };
        let lines = common(&gaps);
        let [line] = lines.as_slice() else { panic!("one line: {lines:?}") };
        assert!(line.text.starts_with("3 gaps: 1.50 s lost, the last at 4:00.00."), "{}", line.text);
    }

    #[test]
    fn a_gap_of_unknown_length_does_not_say_how_much_was_lost() {
        let text = |gaps| {
            let lines = common(&Told {
                recording: Some(recording(300, gaps, 0)),
                ..told(InputState::Recording)
            });
            let [line] = lines.as_slice() else { panic!("one line: {lines:?}") };
            line.text.clone()
        };
        assert!(text(1).starts_with("Gap at 4:00.00, its length is not known."), "{}", text(1));
        assert!(text(2).starts_with("2 gaps, their length is not known, the last at 4:00.00."), "{}", text(2));
    }

    #[test]
    fn a_gap_stays_in_view_after_the_recording_ended() {
        let ended = Told {
            recording: Some(recording(300, 1, 10 * MILLI)),
            ..told(InputState::Listening)
        };
        assert_eq!(common(&ended).len(), 1, "the gap of the last recording");
        let away = Told { state: InputState::Absent, ..ended };
        let lines = common(&away);
        let [line] = lines.as_slice() else { panic!("one line: {lines:?}") };
        assert!(
            line.text.starts_with("Gap:"),
            "a device that left after the recording cut nothing off: {}",
            line.text
        );
    }

    #[test]
    fn an_unplugged_recording_waits_until_the_person_stops_it() {
        let away = Told {
            recording: Some(recording(187, 0, 0)),
            ..told(InputState::Waiting)
        };
        let lines = common(&away);
        let [line] = lines.as_slice() else { panic!("one line: {lines:?}") };
        assert_eq!(
            line.text,
            "Unplugged at 3:07. Everything up to there is saved. Recording goes on by itself when it is back."
        );
        let help = line.help.as_ref().expect("a button");
        assert_eq!(help.label, STOP_WAITING);
        assert_eq!(help.does, Does::Ask(Ask::WhenBack(source(), WhenBack::Wait)), "it ends the wait");
    }

    #[test]
    fn an_unplugged_recording_that_does_not_resume_asks_for_the_device() {
        let away = Told {
            recording: Some(recording(187, 0, 0)),
            runs: true,
            ..told(InputState::Absent)
        };
        let lines = common(&away);
        let [line] = lines.as_slice() else { panic!("one line: {lines:?}") };
        assert!(line.text.ends_with("Plug it in again."), "{}", line.text);
        assert_eq!(line.help, None, "nothing waits, so nothing stops waiting");
    }

    #[test]
    fn a_card_on_another_port_is_offered_while_the_recording_waits() {
        let card = device("sound:two", "audio1");
        let waits = Told { offers: vec![Offer::of(&card)], ..told(InputState::Waiting) };
        let lines = common(&waits);
        let [_, offer] = lines.as_slice() else {
            panic!("the wait and the offer: {lines:?}")
        };
        assert_eq!(offer.text, "Plugged in on another port: UMC202HD 192k, audio1 (usb 3-2).");
        let help = offer.help.as_ref().expect("a button");
        assert_eq!(help.label, "Use as Ice mic");
        let ask = Ask::UseAs { role: "audio0".to_owned(), device: card.key };
        assert_eq!(help.does, Does::Ask(ask), "it takes the role that waits");

        let runs = Told { state: InputState::Recording, ..waits };
        assert_eq!(common(&runs), [], "nothing is missing");
    }

    #[test]
    fn a_program_that_uses_the_input_is_named_and_gives_it_up_on_a_click() {
        let used = Told { users: vec!["Discord".to_owned()], ..told(InputState::Held) };
        let lines = common(&used);
        let [line] = lines.as_slice() else { panic!("one line: {lines:?}") };
        assert_eq!(
            line.text,
            "Discord uses this input. Measuring or recording takes it over; Discord hears silence meanwhile."
        );
        assert_eq!(line.tone, Tone::Neutral, "it is no fault");
        let help = line.help.as_ref().expect("a button");
        assert_eq!((help.label.as_str(), &help.does), (SHOW_LEVEL, &Does::TakeOver));
    }

    #[test]
    fn a_program_that_does_not_let_go_is_to_be_closed_by_hand() {
        let held = Told {
            users: vec!["Reaper".to_owned()],
            taking: Taking::Tried,
            ..told(InputState::Held)
        };
        let lines = common(&held);
        let [line] = lines.as_slice() else { panic!("one line: {lines:?}") };
        assert_eq!(line.text, "Held by Reaper, which does not share it. Close the input there; this clears by itself.");
        assert_eq!(line.help, None, "taking it over was tried");
    }

    #[test]
    fn a_program_is_not_called_unwilling_before_it_was_tried() {
        let asked = Told {
            users: vec!["Discord".to_owned()],
            taking: Taking::Asked,
            ..told(InputState::Held)
        };
        let lines = common(&asked);
        let [line] = lines.as_slice() else { panic!("one line: {lines:?}") };
        assert!(line.text.starts_with("Discord uses this input."), "{}", line.text);
        assert_eq!(line.help, None, "it was clicked already");
    }

    #[test]
    fn a_program_without_a_name_is_another_program() {
        let lines = common(&told(InputState::Held));
        let [line] = lines.as_slice() else { panic!("one line: {lines:?}") };
        assert!(line.text.starts_with("Another program uses this input."), "{}", line.text);
    }

    #[test]
    fn a_loss_reads_in_the_unit_that_fits_it() {
        let read = [MILLI / 2, 10 * MILLI, 1_500 * MILLI, 125 * SECOND].map(|lost| amount(Nanos::new(lost)));
        assert_eq!(read, ["less than 1 ms", "10 ms", "1.50 s", "2:05 min"]);
    }
}
