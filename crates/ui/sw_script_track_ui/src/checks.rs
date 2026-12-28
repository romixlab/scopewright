//! The checks of a span: the entries of its menu that put one, what each found, in the lane, and their report as a file.

use crate::calls::{Call, SpanCall};
use crate::flags::Look;
use crate::menu::when;
use crate::track::{Ask, Stage};
use eventfull_timeline::widget::LaneAction;
use eventfull_view::ViewState;
use sw_api::Caller;
use sw_api_types::eventfull_core::{ItemsOwned, TrackKindOwned};
use sw_api_types::{EntryRef, RunId, SessionTime, TimeRange, TrackId, TrackRef};
use sw_capture::{Tick, TickSpan};
use sw_commands::Commands;
use sw_panels::{Failed, Started};
use sw_script_api::{
    CheckFoundOwned, CheckLaneStateOwned, CheckResultOwned, ChecksOwned, EntryRuns, ScriptEntryInfoOwned, ScriptId, ScriptInfoOwned,
    ScriptUse, Scripts as _,
};
use sw_script_track::report;

/// The submenu that checks the selected span.
pub const CHECK_MENU: &str = "Check this";
/// The submenu of it with the project's own scripts.
const SCRIPT_MENU: &str = "Script...";
/// The entries of the lane's menu.
pub(crate) const CHECK_ALL: &str = "Check all";
pub(crate) const EXPORT_REPORT: &str = "Export report";
/// The ids of them.
const ALL_ID: &str = "checks.all";
const REPORT_ID: &str = "checks.report";
/// What the ids of [CHECK_MENU] begin with; the check and the track follow.
const PUT: &str = "check";
/// The id of the entry that stands for no script.
const NO_SCRIPT_ID: &str = "check-none";
/// What the report is called at first, before the project's name.
const REPORT_NAME: &str = "Checks of";
/// What did not happen when the report is not written.
const NO_REPORT: &str = "The report was not written";

/// What a check asks of its stretch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CheckKind {
    /// It stays between two limits.
    Limits,
    /// It reaches a level within a time.
    Rise,
    /// Its spread stays below a value.
    Quiet,
    /// It has so many edges.
    Count,
    /// What an analysis script of the project asks.
    Script(ScriptId),
}

/// A check that comes with the app.
struct Shipped {
    kind: CheckKind,
    /// How an id names it.
    id: &'static str,
    /// Its entry, and the script it makes.
    name: &'static str,
    does: &'static str,
    text: &'static str,
}

const SHIPPED: [Shipped; 4] = [
    Shipped {
        kind: CheckKind::Limits,
        id: "limits",
        name: "Stays between two limits",
        does: "Fails where the signal is under the low limit or over the high one",
        text: include_str!("../../../domain/sw_script/examples/check_limits.rhai"),
    },
    Shipped {
        kind: CheckKind::Rise,
        id: "rise",
        name: "Reaches a level within a time",
        does: "Fails when the signal is not at the level soon enough after the start of the span",
        text: include_str!("../../../domain/sw_script/examples/check_rise.rhai"),
    },
    Shipped {
        kind: CheckKind::Quiet,
        id: "quiet",
        name: "Its spread stays below a value",
        does: "Fails when the highest and the lowest value of the span are too far apart",
        text: include_str!("../../../domain/sw_script/examples/check_quiet.rhai"),
    },
    Shipped {
        kind: CheckKind::Count,
        id: "count",
        name: "Has so many edges",
        does: "Fails when the signal crosses the level more often or less often than asked",
        text: include_str!("../../../domain/sw_script/examples/check_count.rhai"),
    },
];

/// Why a check cannot go on the selected `span` of `tracks`; the track it goes on where it can.
fn place(commands: &Commands, span: Option<TimeRange>, tracks: &[TrackRef]) -> Result<TrackRef, &'static str> {
    if let Some(why) = commands.no_scripts() {
        return Err(why);
    }
    if span.is_none_or(|span| span.start >= span.end) {
        return Err("Drag over a stretch of a track first: the check goes on it");
    }
    let track = match tracks {
        [] => return Err("Drag over the lane of a track: a check reads one"),
        [track] => *track,
        _ => return Err("A check reads one track: select the span on one lane only"),
    };
    if !commands.is_on_tape(track.run) && !commands.is_computed(track) {
        return Err("This project does not hold what this lane was made from: select the span on another lane");
    }
    let described = commands.captures().store().described(track.run).ok();
    let def = described.as_ref().and_then(|described| described.track_by_id(track.track));
    let Some((TrackKindOwned::Series(series), ItemsOwned::Numbers { element, .. })) = def.map(|def| (&def.kind, &def.items)) else {
        return Err("A check reads a series of numbers: select the span on a lane that draws samples as a line");
    };
    if series.channels.0 != 1 {
        return Err("A check reads one channel: split this lane's channels first, under Operators");
    }
    if element.parts.0 != 1 {
        return Err("A check reads real numbers, and this lane's samples are complex");
    }
    Ok(track)
}

/// The entries that check the selected `span` of `tracks`, off with the reason where none can go there.
pub(crate) fn offered(commands: &Commands, span: Option<TimeRange>, tracks: &[TrackRef]) -> Vec<LaneAction> {
    let place = place(commands, span, tracks);
    let entry = |kind: &str, (label, hover): (String, String)| LaneAction {
        // an entry that is off is never chosen, so it needs no track
        id: place.map_or_else(|_| format!("{PUT}.{kind}"), |track| id(kind, track)),
        label,
        hover,
        off: place.err().map(str::to_owned),
        menu: vec![CHECK_MENU.to_owned()],
        ..LaneAction::default()
    };
    let mut entries: Vec<LaneAction> = SHIPPED
        .iter()
        .map(|check| {
            let hover = format!("{}. Its limits stand at the top of its script. Nothing plays for it", check.does);
            entry(check.id, (check.name.to_owned(), hover))
        })
        .collect();
    let in_scripts = |entry| LaneAction {
        menu: vec![CHECK_MENU.to_owned(), SCRIPT_MENU.to_owned()],
        ..entry
    };
    let known = commands.known_analyses().analysis_scripts;
    let own = known.iter().filter(|script| !script.is_old).map(|script| {
        let waits = if script.waits {
            ". It came with the project and waits for a first Run: read it and press Run in its tile"
        } else {
            ""
        };
        let hover = format!("Runs this analysis over the span; each item it marks as bad fails the check{waits}");
        in_scripts(entry(&script.script.0.to_string(), (script.name.to_string(), hover)))
    });
    entries.extend(own);
    if entries.len() == SHIPPED.len() {
        let hover = "An analysis script that marks items as bad is a check too";
        entries.push(LaneAction {
            id: NO_SCRIPT_ID.to_owned(),
            off: Some("This project has no analysis script: make one, and it is listed here".to_owned()),
            ..in_scripts(entry("none", ("No analysis script".to_owned(), hover.to_owned())))
        });
    }
    entries
}

/// The id of the entry that puts the check `kind` on `track`.
fn id(kind: &str, track: TrackRef) -> String {
    let TrackRef { run, track } = track;
    format!("{PUT}.{kind}.{:032x}.{}.{}", u128::from_be_bytes(run.record), run.nonce, track.0)
}

/// What `id` of the menu of the selected `span` chose, if it is of [offered].
pub(crate) fn chosen(id: &str, span: TimeRange) -> Option<Ask> {
    let mut parts = id.strip_prefix(PUT)?.strip_prefix('.')?.split('.');
    let kind = kind_of(parts.next()?)?;
    let track = track_of(&mut parts)?;
    parts.next().is_none().then_some(Ask::Send(Call::Span(SpanCall::PutCheck(track, span, kind))))
}

/// The check that the part `text` of an [id] names: one that comes with the app, or a script of the project.
fn kind_of(text: &str) -> Option<CheckKind> {
    match SHIPPED.iter().find(|check| check.id == text) {
        Some(check) => Some(check.kind),
        None => Some(CheckKind::Script(ScriptId(text.parse().ok()?))),
    }
}

/// The track that the next three of the `parts` of an [id] name.
fn track_of<'a>(parts: &mut impl Iterator<Item = &'a str>) -> Option<TrackRef> {
    let record = u128::from_str_radix(parts.next()?, 16).ok()?.to_be_bytes();
    let run = RunId { record, nonce: parts.next()?.parse().ok()? };
    Some(TrackRef { run, track: TrackId(parts.next()?.parse().ok()?) })
}

/// The script of a check of `kind`, made in the project where it is not there yet.
///
/// # Errors
///
/// Why there is none, for the person.
pub(crate) async fn script_of(api: &Caller, kind: CheckKind) -> Result<ScriptId, String> {
    let shipped = match kind {
        CheckKind::Script(script) => return Ok(script),
        _ => SHIPPED.iter().find(|check| check.kind == kind),
    };
    let Some(Shipped { name, text, .. }) = shipped else {
        return Err("this version has no script for this check".to_owned());
    };
    let cx = api.cx();
    let all = api.scripts().list(&cx).await.map_err(|error| error.to_string())?;
    for info in all.iter().filter(|script| is_of(script, name)) {
        let kept = api.scripts().get(&cx, info.script).await.map_err(|error| error.to_string())?;
        // one that was changed since is another check
        if kept.text.as_str() == *text {
            return Ok(info.script);
        }
    }
    sw_script_ui::create_as(api, (name, ScriptUse::Analysis), text).await
}

/// Whether `script` may be the one made for the check called `name`.
fn is_of(script: &ScriptInfoOwned, name: &str) -> bool {
    // one that came with a foreign project waits for its first Run: a check made here does not
    script.used_as == ScriptUse::Analysis && !script.is_old && !script.waits && script.name.as_str().starts_with(name)
}

/// What the check `entry` found last.
fn result<'a>(entry: &ScriptEntryInfoOwned, checks: Option<&'a ChecksOwned>) -> Option<&'a CheckResultOwned> {
    result_of(entry.entry, checks?)
}

fn result_of(entry: EntryRef, checks: &ChecksOwned) -> Option<&CheckResultOwned> {
    checks.checks.iter().find(|check| check.entry == entry)
}

/// What the bar of the check `entry` says and how it looks; `None` for an entry that is no check.
pub(crate) fn word(entry: &ScriptEntryInfoOwned, checks: Option<&ChecksOwned>) -> Option<(String, Look)> {
    if entry.when.runs != EntryRuns::AsCheck {
        return None;
    }
    Some(match result(entry, checks) {
        Some(check) => word_of(check),
        None if entry.place.is_none() => ("its track is gone".to_owned(), Look::Warns),
        None => ("not checked".to_owned(), Look::Quiet),
    })
}

fn word_of(check: &CheckResultOwned) -> (String, Look) {
    let (word, look) = match &check.found {
        CheckFoundOwned::NotRun => return ("not checked".to_owned(), Look::Quiet),
        CheckFoundOwned::Running => return ("checking".to_owned(), Look::Runs),
        CheckFoundOwned::Unknown(_) => return ("in a state this version does not know".to_owned(), Look::Quiet),
        CheckFoundOwned::Ok => ("ok".to_owned(), Look::Passed { is_old: check.is_stale }),
        CheckFoundOwned::Bad { value, limit, .. } => {
            let broke = match (value.as_str(), limit.as_str()) {
                ("", _) => String::new(),
                (value, "") => format!(": {value}"),
                (value, limit) => format!(": {value}, limit {limit}"),
            };
            (format!("failed{broke}"), Look::Broke { is_old: check.is_stale })
        }
        CheckFoundOwned::Nothing => ("no data".to_owned(), Look::Warns),
        CheckFoundOwned::Error(_) => ("did not run".to_owned(), Look::Fails),
    };
    if check.is_stale {
        (format!("{word}, of older data"), look)
    } else {
        (word, look)
    }
}

/// Why the check `entry` stands as it does, a sentence for its card; `None` where the word says it all.
pub(crate) fn why(entry: &ScriptEntryInfoOwned, checks: Option<&ChecksOwned>) -> Option<String> {
    let check = result(entry, checks)?;
    let found = match &check.found {
        CheckFoundOwned::Bad { count, first, .. } => {
            let places = if count.get() == 1 {
                "1 place".to_owned()
            } else {
                format!("{} places", count.get())
            };
            Some(format!("{places}, the first at {}. A click goes there", when(Tick(first.raw()))))
        }
        CheckFoundOwned::Nothing => Some("The stretch holds no data, so it did not pass".to_owned()),
        CheckFoundOwned::Error(error) => Some(match error.at {
            Some(at) => format!("Line {}: {}", at.line, error.message.as_str()),
            None => error.message.to_string(),
        }),
        _ => None,
    };
    let old = check
        .is_stale
        .then(|| "The data, the script or its settings changed since: check it again".to_owned());
    let all: Vec<_> = [found, old, lane_of(check)].into_iter().flatten().collect();
    (!all.is_empty()).then(|| all.join(". "))
}

/// Which lane of an analysis `check` reads, and what changed about it; `None` for one that reads a recording, and for a
/// lane that is gone, which the check says itself.
fn lane_of(check: &CheckResultOwned) -> Option<String> {
    let lane = check.lane.as_ref()?;
    let name = lane.name.as_str();
    match &lane.state {
        CheckLaneStateOwned::Changed { was } => Some(format!(
            "It reads the lane {name}, which was {} when the check was put. New settings or a new place of the check take the \
             lane as it is",
            was.as_str()
        )),
        CheckLaneStateOwned::Gone => None,
        _ => Some(format!("It reads the lane {name}")),
    }
}

/// Where a click on the check `entry` goes: the first place that failed.
pub(crate) fn first(entry: &ScriptEntryInfoOwned, checks: Option<&ChecksOwned>) -> Option<SessionTime> {
    match result(entry, checks)?.found {
        CheckFoundOwned::Bad { first, .. } => Some(first),
        _ => None,
    }
}

/// Brings `at` into `view` with the cursor on it.
///
/// # Errors
///
/// The view could not move.
pub(crate) fn go_to(view: &mut ViewState, at: SessionTime) -> Result<(), String> {
    view.reveal(TickSpan::instant(Tick(at.raw()))).map_err(|error| error.to_string())
}

/// The entries of the lane's menu for `checks`, none on a timeline without one; `no_scripts` says why this app runs none.
pub(crate) fn of_lane(checks: Option<&ChecksOwned>, no_scripts: Option<&'static str>) -> Vec<LaneAction> {
    let Some(checks) = checks else { return Vec::new() };
    let entry = |id: &str, (label, hover): (&str, &str), off: Option<&'static str>| LaneAction {
        id: id.to_owned(),
        label: label.to_owned(),
        hover: hover.to_owned(),
        off: off.map(str::to_owned),
        ..LaneAction::default()
    };
    let runs = (checks.running.get() > 0).then_some("The checks run: wait for their end");
    let all = "Runs every check of this project that is on, without playing";
    let report = "Writes what each check found as one page for a browser, the failed ones first";
    vec![
        entry(ALL_ID, (CHECK_ALL, all), no_scripts.or(runs)),
        entry(REPORT_ID, (EXPORT_REPORT, report), runs),
    ]
}

/// What `id` of the lane's menu chose of [of_lane].
pub(crate) fn act(id: &str) -> Option<Ask> {
    match id {
        ALL_ID => Some(Ask::Send(Call::Span(SpanCall::Verify(None)))),
        REPORT_ID => Some(Ask::Report),
        _ => None,
    }
}

/// The reports being written.
#[derive(Default)]
pub(crate) struct Reports(Started<()>);

impl Reports {
    /// Asks the person for a file and writes the page of `checks` there.
    pub(crate) fn ask(&mut self, stage: Stage<'_>, checks: &ChecksOwned) {
        let refuse = |why: String| sw_panels::notice::raise(stage.ctx, NO_REPORT, why);
        let Some(api) = stage.api else {
            return refuse("No session answers here".to_owned());
        };
        let Some(picker) = sw_export_ui::picker(stage.ctx) else {
            return refuse("The browser gives a page no path of a file. The app on this computer writes one".to_owned());
        };
        let project = stage.commands.session_name();
        let zero = stage.commands.captures().session().wall_zero();
        let made = sw_panels::clock::date_text(stage.commands.now(), ww_si::Nanos::new(zero.0));
        let page = report::page(&project, &format!("{made} UTC"), checks);
        let name = sw_export_ui::file_name(&format!("{REPORT_NAME} {project}"));
        let start = self.0.start(|| {
            let asked = picker.save(format!("{name}.html").into(), "Web page".to_owned(), "html".to_owned());
            sw_panels::spawn(api, "checks.report", |_caller| async move {
                let Some(to) = asked.await else { return Ok(()) };
                std::fs::write(&to, page).map_err(|error| Failed::new(format!("{}: {error}", to.display())))
            })
        });
        if let Err(full) = start {
            refuse(full.to_string());
        }
    }

    /// Says what came of them.
    pub(crate) fn poll(&mut self, ctx: &egui::Context) {
        for done in self.0.poll() {
            if let Err(why) = done {
                sw_panels::notice::raise(ctx, NO_REPORT, why.to_string());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_api_types::eventfull_core::ProjectRef;
    use ww_api::prelude::MaxLen;
    use ww_si::{Count, Nanos};

    fn at(ms: i64) -> SessionTime {
        SessionTime::new(Nanos::new(ms * 1_000_000))
    }

    fn span() -> TimeRange {
        TimeRange { start: at(100), end: at(200) }
    }

    fn track() -> TrackRef {
        let run = RunId { record: [0xa5; 16], nonce: u64::MAX };
        TrackRef { run, track: TrackId(u64::MAX - 1) }
    }

    fn check(found: CheckFoundOwned, is_stale: bool) -> CheckResultOwned {
        CheckResultOwned {
            entry: EntryRef::Project(ProjectRef { project: sw_api_types::ProjectId([1; 16]), ordinal: 7 }),
            name: MaxLen::new("Stays between two limits".to_owned()).expect("short"),
            track: track(),
            range: span(),
            found,
            is_stale,
            lane: None,
        }
    }

    fn bad() -> CheckFoundOwned {
        let text = |text: &str| MaxLen::new(text.to_owned()).expect("short");
        CheckFoundOwned::Bad {
            count: Count::new(2),
            first: at(130),
            value: text("5.4 V"),
            limit: text("5.25 V"),
        }
    }

    #[test]
    fn an_entry_of_the_menu_names_its_check_and_track() {
        let puts = |kind| Some(Ask::Send(Call::Span(SpanCall::PutCheck(track(), span(), kind))));
        for shipped in &SHIPPED {
            assert_eq!(chosen(&id(shipped.id, track()), span()), puts(shipped.kind), "{}", shipped.name);
        }
        assert_eq!(chosen(&id("12", track()), span()), puts(CheckKind::Script(ScriptId(12))));
    }

    #[test]
    fn another_id_chooses_no_check() {
        let whole = id("limits", track());
        for id in [
            "check.limits",
            NO_SCRIPT_ID,
            "script.put:12",
            "",
            &format!("{whole}.1"),
            &whole.replace("limits", "x"),
        ] {
            assert_eq!(chosen(id, span()), None, "{id}");
        }
    }

    #[test]
    fn a_result_says_its_word_and_never_looks_passed_when_it_is_old() {
        assert_eq!(word_of(&check(CheckFoundOwned::Ok, false)), ("ok".to_owned(), Look::Passed { is_old: false }));
        let old = word_of(&check(CheckFoundOwned::Ok, true));
        assert_eq!(old, ("ok, of older data".to_owned(), Look::Passed { is_old: true }));
        let failed = word_of(&check(bad(), false));
        assert_eq!(failed, ("failed: 5.4 V, limit 5.25 V".to_owned(), Look::Broke { is_old: false }));
        assert_eq!(word_of(&check(CheckFoundOwned::Nothing, false)).1, Look::Warns, "no data is no pass");
    }

    #[test]
    fn a_check_names_the_lane_it_reads_and_what_that_was() {
        let short = |name: &str| MaxLen::new(name.to_owned()).expect("short");
        let on = |state| CheckResultOwned {
            lane: Some(sw_script_api::CheckLaneOwned { name: short("Rate, per 2 s"), state }),
            ..check(CheckFoundOwned::Ok, false)
        };
        assert_eq!(lane_of(&check(CheckFoundOwned::Ok, false)), None, "a recording");
        assert_eq!(lane_of(&on(CheckLaneStateOwned::AsPut)).as_deref(), Some("It reads the lane Rate, per 2 s"));
        let changed = lane_of(&on(CheckLaneStateOwned::Changed { was: short("Rate, per 1 s") })).expect("a sentence");
        assert!(changed.contains("Rate, per 2 s, which was Rate, per 1 s when"), "{changed}");
        assert_eq!(lane_of(&on(CheckLaneStateOwned::Gone)), None, "the check says that itself");
    }

    #[test]
    fn the_lane_offers_the_report_only_once_the_checks_ended() {
        let checks = |running| ChecksOwned {
            checks: MaxLen::new(vec![check(bad(), false)]).expect("one"),
            running: Count::new(running),
        };
        assert!(of_lane(None, None).is_empty(), "a timeline without a check");
        assert!(of_lane(Some(&checks(0)), None).iter().all(|entry| entry.off.is_none()));
        assert!(of_lane(Some(&checks(1)), None).iter().all(|entry| entry.off.is_some()));
        assert_eq!(act(REPORT_ID), Some(Ask::Report));
        assert_eq!(act("scripts.stop"), None);
    }
}
