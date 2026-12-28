//! What a script over a span is in the menus: the entries of a selected span's menu that put one, and why one cannot be run
//! by hand. `lane` draws its bar.

use crate::calls::{Call, SpanCall};
use crate::flags;
use crate::left::Ask;
use crate::menu::{Offer, chosen_of, listed};
use crate::needs::Missing;
use crate::play::when;
use eventfull_timeline::widget::LaneAction;
use sw_api_types::{Effects, TimeRange};
use sw_capture::Tick;
use sw_commands::Commands;
use sw_script_api::{EntriesReportOwned, EntryCallOwned, ScriptEntryInfoOwned};

/// The submenu that puts a script over the selected span.
pub(crate) const PUT_OVER_MENU: &str = "Run a script over this";
/// The ids of its entries: a new script, and what the others begin with.
const IDS: (&str, &str) = ("script.over_new", "script.over:");
/// Why nothing is put without a span.
const NO_SPAN: &str = "Drag over a stretch of time first: the script goes over it";
/// Why a script over a span is not run by hand.
const NEEDS_PLAY: &str = "It drives a device, and only play that leaves the span ends it. Play into the span to run it";
/// What the paths of the commands of devices begin with.
const DEVICES: &str = "devices.";

/// The entries that put a script over the selected `span`, off with the reason where none can be put, and for a script
/// with what is `missing`.
pub(crate) fn offered(commands: &Commands, span: Option<TimeRange>, missing: &Missing) -> Vec<LaneAction> {
    let span = span.filter(|span| span.start < span.end);
    let over = span.map(from_to).unwrap_or_default();
    let offer = Offer {
        menu: PUT_OVER_MENU,
        ids: IDS,
        off: commands.no_scripts().or_else(|| span.is_none().then_some(NO_SPAN)),
        does: format!("Starts it whenever play enters {over} and ends it as play leaves. Playing asks first and lists what it does"),
        new: format!("Makes an empty script, puts it over {over} and opens it"),
    };
    listed(commands, &offer, missing)
}

/// What `id` of the menu of the selected `span` chose, if it is of [offered].
pub(crate) fn chosen(id: &str, span: TimeRange) -> Option<Ask> {
    chosen_of(id, IDS).map(|put| Ask::Send(Call::Span(SpanCall::PutOver(span, put))))
}

/// `span` in session time, for a sentence.
pub(crate) fn from_to(span: TimeRange) -> String {
    let [start, end] = [span.start, span.end].map(|at| when(Tick(at.raw())));
    format!("{start} to {end}")
}

/// Why `entry` is not run by hand though its script is there: it is over a span and drives a device, as `report` says.
pub(crate) fn no_run(entry: &ScriptEntryInfoOwned, report: Option<&EntriesReportOwned>) -> Option<&'static str> {
    let drives = |call: &EntryCallOwned| {
        let is_devices = call.path.as_ref().is_none_or(|path| path.as_str().starts_with(DEVICES));
        call.script == entry.script && (is_devices || call.effects.contains(Effects::ACTUATE))
    };
    let is_driving = || report.is_some_and(|report| report.calls.iter().any(drives));
    (flags::stretch(entry).is_some() && is_driving()).then_some(NEEDS_PLAY)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::calls::Put;
    use sw_api_types::SessionTime;
    use sw_script_api::ScriptId;
    use ww_si::Nanos;

    #[test]
    fn an_entry_of_the_menu_puts_its_script_over_the_span() {
        let at = |ms: i64| SessionTime::new(Nanos::new(ms * 1_000_000));
        let span = TimeRange { start: at(100), end: at(200) };
        let puts = |put| Some(Ask::Send(Call::Span(SpanCall::PutOver(span, put))));
        assert_eq!(chosen("script.over:12", span), puts(Put::Script(ScriptId(12))));
        assert_eq!(chosen("script.over_new", span), puts(Put::New));
        assert_eq!(chosen("script.put:12", span), None);
    }
}
