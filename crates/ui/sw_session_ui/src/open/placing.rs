//! What File, Import reads of the session before it asks where files go (FILE-13): whether a run of it is dated,
//! which runs are not, where its last run ends, where the timeline's cursor rests and where its time 0 stands in UTC.
//! A file without a date asked into a session of dated runs gets no default place. The first dated file into a session
//! of undated runs offers to anchor those runs to a date as one group, or to keep them apart.

use egui::{RadioButton, TextEdit, Ui};
use sw_api::Caller;
use sw_api::sw_api_types::ww_si::Nanos;
use sw_api::sw_api_types::{RunId, SessionTime};
use sw_api::sw_session_api::MOVE_RUNS_MAX;
use sw_panels::clock::{date_text, parse_at};
use ve_theme::{Tip, Tokens};

/// The heading of the question of the session's undated runs.
pub const UNDATED: &str = "Undated runs";
/// The choice that anchors the undated runs at the date typed beside it.
pub const ANCHOR_THEM: &str = "Anchor them at";
/// The choice that leaves the undated runs where they are.
pub const KEEP_APART: &str = "Keep them apart";
/// The field of the date the undated runs are anchored at: its name for a screen reader and a test.
pub const ANCHOR_FIELD: &str = "Anchor time";

/// How wide the field of a date is, in points.
pub(super) const DATE_WIDTH: f32 = 170.0;

/// The session as File, Import places files in it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Placing {
    /// Whether a run of the session is dated (FILE-13).
    pub(crate) dated: bool,
    /// The runs that are not, oldest first.
    pub(crate) undated: Vec<RunId>,
    /// Where the session's last run ends; `None` in a session without a run.
    pub(crate) end: Option<SessionTime>,
    /// Where the timeline's cursor rests, the shared view's playhead (AI-5).
    pub(crate) cursor: Option<SessionTime>,
    /// Where the session's time 0 stands in UTC, after the Unix epoch.
    pub(crate) zero: Nanos<i64>,
}

impl Placing {
    /// Reads the session of `api`: its runs, its time 0 and its view.
    pub(crate) async fn read(api: &Caller) -> Result<Self, String> {
        let cx = api.cx();
        let tapes = api.session().tapes().list(&cx).await.map_err(|e| format!("its runs were not listed: {e}"))?;
        let info = api.session().current(&cx).await.map_err(|e| format!("its time 0 was not read: {e}"))?;
        let view = api.view().get(&cx).await.map_err(|e| format!("its cursor was not read: {e}"))?;
        let runs: Vec<_> = tapes.into_inner().into_iter().flat_map(|tape| tape.runs.into_inner()).collect();
        Ok(Self {
            dated: runs.iter().any(|run| run.dated.is_some()),
            undated: runs.iter().filter(|run| run.dated.is_none()).map(|run| run.run).collect(),
            // a run still written ends, so far, where it starts
            end: runs.iter().map(|run| run.end.unwrap_or(run.start)).max(),
            cursor: view.cursors.playhead,
            zero: info.zero,
        })
    }

    /// `at` as a field shows it: a date in UTC in a dated session, else as the ruler reads session time.
    pub(super) fn text(&self, at: SessionTime) -> String {
        if self.dated {
            date_text(at, self.zero)
        } else {
            sw_panels::clock::text(at)
        }
    }

    /// The session time `typed` names, a date in UTC or a session time, or why it names none.
    pub(super) fn parse(&self, typed: &str) -> Result<SessionTime, String> {
        parse_at(typed, self.zero)
            .ok_or_else(|| format!("\"{}\" is no time: type a date as 2026-12-17 13:25:00, or hh:mm:ss.mmm", typed.trim()))
    }
}

/// Where on its track a file starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Start {
    /// Right after the track's end; on a new track, after the session's last run.
    Append,
    /// Where the timeline's cursor rests.
    Cursor,
    /// At the time the file says it was made; on a new track, the time its header says, else now.
    FileTime,
    /// At the time typed in.
    At,
}

impl Start {
    /// Every start, in the order the choice shows them.
    pub(super) const ALL: [Self; 4] = [Self::Append, Self::Cursor, Self::FileTime, Self::At];

    /// Its words in the choice and what it does, on a track of the session or on a new one.
    pub(super) const fn words(self, new: bool) -> (&'static str, &'static str) {
        match (self, new) {
            (Self::Append, false) => ("Append", "The file starts right after the last file on the track"),
            (Self::Append, true) => ("After the last run", "The new track starts where the session's last run ends"),
            (Self::Cursor, _) => ("At cursor", "The file starts where the timeline's cursor rests"),
            (Self::FileTime, false) => (
                "At file time",
                "The file starts at the time it says it was made: its header, else its modified time, which may be wrong",
            ),
            (Self::FileTime, true) => (
                "At header time",
                "The new track starts at the time the file's header says (a Broadcast WAV's bext), else now, undated",
            ),
            (Self::At, _) => (
                "At time",
                "The file starts at the time typed in the field beside: a date and time in UTC, or a session time",
            ),
        }
    }
}

/// Whether the undated runs are anchored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Choice {
    /// To the date typed, as one group.
    Anchor,
    /// Not: they stay where they are.
    Apart,
}

/// The undated runs to move, as `session.tapes.move_runs` takes them: the earliest to `to`, the rest keeping their
/// distance to it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Moved {
    /// The runs.
    pub(super) runs: Vec<RunId>,
    /// Where the earliest starts.
    pub(super) to: SessionTime,
}

/// The question of the session's undated runs when the first dated file comes in.
pub(super) struct Anchor {
    /// The runs.
    runs: Vec<RunId>,
    /// What the person chose; none yet at first.
    choice: Option<Choice>,
    /// The date typed, in UTC.
    typed: String,
}

impl Anchor {
    /// The question when files of which one says it was made at `dated` come into the session `placing` describes:
    /// asked when the session holds runs and none of them is dated. The field offers that date.
    pub(super) fn offered(placing: &Placing, dated: Option<SessionTime>) -> Option<Self> {
        let at = dated.filter(|_| !placing.dated && !placing.undated.is_empty())?;
        Some(Self {
            runs: placing.undated.clone(),
            choice: None,
            typed: date_text(at, placing.zero),
        })
    }

    /// Why the runs cannot be anchored: more than one move takes.
    fn refused(&self) -> Option<String> {
        (self.runs.len() > MOVE_RUNS_MAX)
            .then(|| format!("{} runs are more than one move takes, {MOVE_RUNS_MAX}: move them on the timeline", self.runs.len()))
    }

    /// The runs to move as the person answered, `None` to keep them apart; or why there is no answer yet.
    pub(super) fn answer(&self, placing: &Placing) -> Result<Option<Moved>, String> {
        match self.choice {
            None => Err(format!("Say whether the session's {} undated runs are anchored or kept apart", self.runs.len())),
            Some(Choice::Apart) => Ok(None),
            Some(Choice::Anchor) => match self.refused() {
                Some(why) => Err(why),
                None => Ok(Some(Moved { runs: self.runs.clone(), to: placing.parse(&self.typed)? })),
            },
        }
    }

    /// Anchors the runs at `typed`, as the person picking that choice and typing it.
    #[cfg(test)]
    pub(super) fn choose_anchor(&mut self, typed: &str) {
        (self.choice, self.typed) = (Some(Choice::Anchor), typed.to_owned());
    }

    /// The question: the two choices, the first with the field of the date.
    pub(super) fn ui(&mut self, ui: &mut Ui, named: &str) {
        let space = Tokens::of_ui(ui).space;
        let count = self.runs.len();
        Tip::new(UNDATED)
            .text("Runs that carry no date: files without one, or runs placed by hand")
            .show(ui.strong(UNDATED));
        ui.label(format!(
            "{named} is dated, and the session's {count} runs are not. Anchor them to a date as one group, or keep them where \
             they are."
        ));
        ui.add_space(space.s);
        ui.horizontal(|ui| {
            let refused = self.refused();
            let radio = ui.add_enabled(refused.is_none(), RadioButton::new(self.choice == Some(Choice::Anchor), ANCHOR_THEM));
            let radio = Tip::new(ANCHOR_THEM)
                .text("The earliest undated run starts at the date beside, in UTC; the others keep their distance to it")
                .off_because(refused)
                .show(radio);
            if radio.clicked() {
                self.choice = Some(Choice::Anchor);
            }
            let field = TextEdit::singleline(&mut self.typed).hint_text("YYYY-MM-DD hh:mm:ss").desired_width(DATE_WIDTH);
            let response = Tip::new(ANCHOR_FIELD)
                .text("The date and time in UTC the earliest undated run starts at. Typing here picks Anchor them at")
                .show(ui.add(field));
            response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, ANCHOR_FIELD));
            if response.changed() {
                self.choice = Some(Choice::Anchor);
            }
        });
        let apart = ui.radio(self.choice == Some(Choice::Apart), KEEP_APART);
        let apart = Tip::new(KEEP_APART)
            .text("The undated runs stay where they are; the dated file goes where its date says")
            .show(apart);
        if apart.clicked() {
            self.choice = Some(Choice::Apart);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Anchor, Choice, Moved, Placing};
    use sw_api::sw_api_types::ww_si::Nanos;
    use sw_api::sw_api_types::{RunId, SessionTime};

    /// 2026-12-17 00:00:00 UTC after the Unix epoch.
    const ZERO: Nanos<i64> = Nanos::new(1_797_465_600_000_000_000);

    fn run(nonce: u64) -> RunId {
        RunId { record: [1; 16], nonce }
    }

    fn at(nanos: i64) -> SessionTime {
        SessionTime::new(Nanos::new(nanos))
    }

    #[test]
    fn the_runs_of_an_undated_session_anchor_as_one_group_or_stay_apart() {
        let undated = Placing { undated: vec![run(1), run(2)], zero: ZERO, ..Placing::default() };
        assert!(Anchor::offered(&undated, None).is_none(), "an undated file asks nothing of them");
        let dated = Placing { dated: true, ..undated.clone() };
        assert!(Anchor::offered(&dated, Some(at(0))).is_none(), "a dated session has anchored them before");
        let mut anchor = Anchor::offered(&undated, Some(at(3_600_000_000_000))).expect("asked");
        assert_eq!(anchor.typed, "2026-12-17 01:00:00.000", "the field offers the file's date");
        assert!(anchor.answer(&undated).is_err_and(|why| why.contains("anchored or kept apart")), "no default");
        anchor.choice = Some(Choice::Apart);
        assert_eq!(anchor.answer(&undated), Ok(None));
        anchor.choice = Some(Choice::Anchor);
        anchor.typed = "2026-12-18 12:00".to_owned();
        let to = at(36 * 3_600_000_000_000);
        assert_eq!(anchor.answer(&undated), Ok(Some(Moved { runs: vec![run(1), run(2)], to })));
        anchor.typed = "tomorrow".to_owned();
        assert!(anchor.answer(&undated).is_err_and(|why| why.contains("no time")));
    }

    #[test]
    fn a_field_shows_a_date_in_a_dated_session_and_reads_either() {
        let undated = Placing { zero: ZERO, ..Placing::default() };
        let dated = Placing { dated: true, ..undated.clone() };
        assert_eq!(undated.text(at(90_000_000_000)), "00:01:30.000");
        assert_eq!(dated.text(at(90_000_000_000)), "2026-12-17 00:01:30.000");
        assert_eq!(undated.parse("2026-12-17 00:01:30"), Ok(at(90_000_000_000)));
        assert_eq!(dated.parse("0:01:30"), Ok(at(90_000_000_000)));
    }
}
