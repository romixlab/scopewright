//! Keeps what a keep rule would let go of (REC-27): what just happened, with Shift+K, and the stretch selected on the timeline. Both
//! are commands of the session, sent as the person, so Ctrl+Z takes them back.
//!
//! The shell takes the key before the timeline does, and leaves it to a text field or a terminal that has the keyboard.

use std::time::Duration;
use sw_api::Caller;
use sw_api::sw_api_types::{SessionId, TimeRange, TrackId};
use sw_api::sw_session_api::{KeepRules as _, KeepWorks};
use sw_commands::Commands;
use sw_panels::{Api, Failed, Started};
use ve_app::Shell;
use ve_basics::actions::{Action, Fired};

use crate::undo::SCOPE;

const JUST_HAPPENED: &str = "keep.just_happened";
const SELECTION: &str = "keep.selection";

/// How often the rules are read again while there are any: a rule starts to work with a recording.
const READ_EVERY: Duration = Duration::from_millis(500);

const NO_RULE: &str = "No track is being recorded under a keep rule, so nothing would go: \"Keep rule...\" in a lane's menu sets one";
const NO_RANGE: &str = "No time is selected on the timeline: drag over it first";

/// The two actions, which the palette and the list of shortcuts show.
pub(crate) fn actions() -> [Action; 2] {
    [
        Action::new(JUST_HAPPENED, "Keep what just happened")
            .keys(&["Shift+K"])
            .scope(SCOPE)
            .help("Keeps all that the newest part of each track under a keep rule holds now, so none of it goes"),
        Action::new(SELECTION, "Keep the selection")
            .scope(SCOPE)
            .help("Keeps the time selected on the timeline, of each selected track that is recorded under a keep rule"),
    ]
}

/// The rules as last read.
struct Read {
    session: SessionId,
    /// The version of the project then, and when that was, on egui's clock.
    version: u64,
    at: Duration,
    /// Whether there is a rule at all: without one nothing is read again.
    is_any: bool,
    /// Whether one is at work in a recording.
    is_at_work: bool,
}

/// What keeps by hand in one window.
pub(crate) struct KeepNow {
    api: Api,
    commands: Commands,
    read: Option<Read>,
    sent: Started<Option<String>>,
    /// Why a press was not sent.
    refused: Option<String>,
}

impl KeepNow {
    pub(crate) fn new(commands: &Commands, api: Api) -> Self {
        Self {
            api,
            commands: commands.clone(),
            read: None,
            sent: Started::new(),
            refused: None,
        }
    }

    /// What a person has to hear of those sent: why one kept nothing, or what of it had gone.
    pub(crate) fn poll(&mut self, ctx: &egui::Context) -> Vec<String> {
        let answers = self.sent.poll().into_iter().filter_map(|answer| match answer {
            Ok(said) => said,
            Err(why) => Some(format!("It was not kept: {why}")),
        });
        let said: Vec<String> = self.refused.take().into_iter().chain(answers).collect();
        if !said.is_empty() {
            ctx.request_repaint();
        }
        said
    }

    /// Says on the actions of `shell` whether they can keep anything now.
    pub(crate) fn check(&mut self, ctx: &egui::Context, shell: &mut Shell) {
        let rule = if self.is_at_work(ctx) { Ok(()) } else { Err(NO_RULE) };
        let selection = rule.and_then(|()| self.commands.marked().map(|_| ()).ok_or(NO_RANGE));
        let actions = shell.actions_mut();
        for (id, may) in [(JUST_HAPPENED, rule), (SELECTION, selection)] {
            // spirit-level: allow(ui-disabled-without-reason) set_enabled's Err is the reason the palette shows
            actions.set_enabled(id, may.map_err(Into::into));
        }
    }

    /// Whether a rule of the project in front is at work, read again when the project changed or, while it has rules, now and then.
    fn is_at_work(&mut self, ctx: &egui::Context) -> bool {
        let at = Duration::from_secs_f64(ctx.input(|input| input.time).max(0.0));
        let session = self.commands.focused();
        let version = self.commands.captures().store().project().version();
        let is_read = |read: &&Read| {
            let is_same = read.session == session && read.version == version;
            is_same && !(read.is_any && at.saturating_sub(read.at) >= READ_EVERY)
        };
        if let Some(read) = self.read.as_ref().filter(is_read) {
            return read.is_at_work;
        }
        let rules = self.commands.keep_rules();
        let is_at_work = rules.iter().any(|rule| rule.works == KeepWorks::Now);
        self.read = Some(Read {
            session,
            version,
            at,
            is_any: !rules.is_empty(),
            is_at_work,
        });
        is_at_work
    }

    /// Follows `fired` by the key or in the palette; whether it was one of these.
    pub(crate) fn fire(&mut self, ctx: &egui::Context, fired: &Fired) -> bool {
        let started = match fired.id {
            JUST_HAPPENED => self.sent.start(|| sw_panels::spawn(&self.api, JUST_HAPPENED, keep_recent)),
            SELECTION => self.sent.start(|| sw_panels::spawn(&self.api, SELECTION, keep_selection)),
            _ => return false,
        };
        self.refused = started.err().map(|full| format!("It was not kept: {full}"));
        ctx.request_repaint();
        true
    }
}

async fn keep_recent(api: Caller) -> Result<Option<String>, Failed> {
    api.session().keep_rules().keep_recent(&api.cx()).await?;
    Ok(None)
}

/// Keeps the range selected, of each track it covers that a rule works on. What is to be said of it, if anything is.
async fn keep_selection(api: Caller) -> Result<Option<String>, Failed> {
    let (cx, session) = (api.cx(), api.session());
    let selection = api.view().get(&cx).await?.selection;
    let range = selection.range.ok_or_else(|| Failed::new(NO_RANGE))?;
    // a range with no tracks named is over all of them
    let covers = |track: TrackId| selection.tracks.is_empty() || selection.tracks.iter().any(|of| of.track == track);
    let rules = session.keep_rules().list(&cx).await?;
    let ruled = rules.iter().filter(|rule| rule.works == KeepWorks::Now).map(|rule| rule.track);
    let (mut is_any, mut is_kept, mut is_gone) = (false, false, false);
    for track in ruled.filter(|track| covers(*track)) {
        let kept = session.keep_rules().keep(&cx, track, range, None).await?;
        is_any = true;
        is_kept |= kept.is_kept;
        is_gone |= kept.gone.get() > 0;
    }
    told(range, (is_any, is_kept, is_gone)).map_err(Failed::new)
}

/// What is said once `range` was to be kept: whether any track took it, whether anything of it is kept and whether some had gone.
fn told(range: TimeRange, (is_any, is_kept, is_gone): (bool, bool, bool)) -> Result<Option<String>, &'static str> {
    if !is_any {
        return Err("none of the selected tracks is being recorded under a keep rule");
    }
    if !is_kept {
        return Err("the rule let go of all of it already");
    }
    let seconds = Duration::from_nanos(range.end.raw().saturating_sub(range.start.raw()).unsigned_abs()).as_secs_f64();
    Ok(is_gone.then(|| format!("The selected {seconds:.3} s are kept, but for what the rule had let go of already")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_api::sw_api_types::SessionTime;
    use sw_api::sw_api_types::ww_si::Nanos;

    #[test]
    fn a_selection_says_what_of_it_was_not_kept() {
        let at = |time: i64| SessionTime::new(Nanos::new(time));
        let range = TimeRange::new(at(1_000_000_000), at(3_500_000_000)).expect("in order");
        assert_eq!(told(range, (true, true, false)), Ok(None), "the bars on the lanes show it");
        assert!(told(range, (false, false, false)).is_err_and(|why| why.contains("none of the selected tracks")));
        assert!(told(range, (true, false, true)).is_err_and(|why| why.contains("already")));
        let said = told(range, (true, true, true)).expect("kept in part").expect("some had gone");
        assert!(said.contains("2.500 s"), "{said}");
    }
}
