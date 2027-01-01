//! The headings of the details and what stands under them.

use crate::reads::Detail;
use egui::Ui;
use sw_api::sw_api_types::{EntryRef, SessionTime, TimeRange};
use sw_api::sw_data_api::{
    AxisInfoOwned, CellKindOwned, ColumnInfoOwned, ColumnRoleOwned, ConditionSaysOwned, EntryDetailOwned, EntryInfoOwned, EntryKindOwned,
    LimitOwned, OriginOwned, VersionInfoOwned, VersionWhatOwned, WallTime,
};
use sw_panels::{shown, shown_name};
use sw_plot_ui::number_text;
use ve_basics::trim::bytes_text;
use ve_theme::props::Facts;
use ve_theme::{ActionButton, Tip, Tone, UiExt as _};
use ww_si::Nanos;

/// What is known of the entry picked.
pub(super) enum Known<'a> {
    NothingPicked,
    /// Of an entry of this kind no more is told than the list says.
    Kind(&'a EntryInfoOwned),
    Reading,
    Detail(&'a Detail, Ways),
}

/// What can be done with where an entry came from.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Ways {
    /// Nothing: it is of another place than the project.
    None,
    /// Its span is shown on the timeline, and a stale table is made once more.
    All,
    /// Its span is shown; the table is being made once more.
    Making,
}

/// What was clicked.
pub(super) enum Did {
    MoreColumns,
    MoreVersions,
    GoBack(EntryRef),
    /// Show this span on the timeline.
    Show(TimeRange),
    /// Make the table once more.
    MakeAgain,
    /// Open the recipe that made it.
    OpenRecipe,
}

/// A heading with what stands under it.
#[derive(Clone, Copy)]
enum Heading {
    Conditions,
    Columns,
    Origin,
    Versions,
    Notes,
}

impl Heading {
    const ALL: [Self; 5] = [Self::Conditions, Self::Columns, Self::Origin, Self::Versions, Self::Notes];

    const fn title(self) -> &'static str {
        match self {
            Self::Conditions => "Conditions",
            Self::Columns => "Columns",
            Self::Origin => "Where it came from",
            Self::Versions => "Versions",
            Self::Notes => "Notes",
        }
    }

    const fn about(self) -> &'static str {
        match self {
            Self::Conditions => "What held while it was measured: a supply, a temperature, a board",
            Self::Columns => "Each column with its unit and its range",
            Self::Origin => "The file, the script or the span of a recording it was made from",
            Self::Versions => "Each change with its time and who made it, to go back to",
            Self::Notes => "What a person or an agent wrote about it",
        }
    }
}

/// Draws every heading, always in the same order; what was clicked.
pub(super) fn ui(ui: &mut Ui, known: &Known<'_>) -> Option<Did> {
    let mut did = None;
    for heading in Heading::ALL {
        ui.section_header(heading.title(), heading.about());
        match known {
            Known::NothingPicked => drop(ui.muted_label(heading.about())),
            Known::Kind(entry) => drop(ui.muted_label(untold(entry, heading))),
            Known::Reading => drop(ui.muted_label("Reading…")),
            Known::Detail(detail, ways) => did = did.or(under(ui, heading, (detail, *ways))),
        }
    }
    did
}

/// Why nothing is told under `heading` of `entry`.
fn untold(entry: &EntryInfoOwned, heading: Heading) -> &'static str {
    match (&entry.kind, heading) {
        (_, Heading::Conditions | Heading::Columns) => "Only tables and grids have them",
        (EntryKindOwned::Script { .. }, Heading::Versions) => "The script's own tile has them",
        (EntryKindOwned::Script { .. }, _) => "A script says it in its own text",
        (EntryKindOwned::File { .. }, Heading::Notes) => "Only tables and grids have one",
        _ => "Not read yet in this version",
    }
}

fn under(ui: &mut Ui, heading: Heading, (detail, ways): (&Detail, Ways)) -> Option<Did> {
    let entry = &detail.entry;
    let is_file = matches!(entry.info.kind, EntryKindOwned::File { .. });
    match heading {
        Heading::Conditions | Heading::Columns | Heading::Notes if is_file => drop(ui.muted_label(untold(&entry.info, heading))),
        Heading::Conditions => conditions(ui, entry),
        Heading::Columns => return columns(ui, detail),
        Heading::Origin => return origin(ui, entry, ways),
        Heading::Versions => return versions(ui, detail),
        Heading::Notes if entry.note.is_empty() => drop(ui.muted_label("No note")),
        Heading::Notes => drop(ui.label(shown(&entry.note))),
    }
    None
}

fn conditions(ui: &mut Ui, entry: &EntryDetailOwned) {
    if entry.conditions.is_empty() {
        ui.muted_label("None were given");
        return;
    }
    Facts::new("data.conditions").show(ui, |facts| {
        for condition in entry.conditions.iter() {
            let says = match &condition.says {
                ConditionSaysOwned::Number { value, unit } => with_unit(&number_text(*value), unit),
                ConditionSaysOwned::Text(text) => shown(text),
                ConditionSaysOwned::Unknown(_) => "written by a later version".to_owned(),
            };
            facts.fact(shown_name(&condition.name), says, "It holds for the whole of the entry");
        }
    });
}

fn columns(ui: &mut Ui, detail: &Detail) -> Option<Did> {
    let entry = &detail.entry;
    Facts::new("data.columns").show(ui, |facts| {
        for column in &detail.columns {
            let limit = entry.limits.iter().find(|limit| limit.column == column.column.name);
            facts.fact(shown_name(&column.column.name.0), range(column), about(column, limit));
        }
        for axis in entry.axes.iter() {
            facts.fact(shown_name(&axis.name), along(axis), "An axis of the grid: where it begins and ends, and its places");
        }
    });
    if entry.outside.get() > 0 {
        let rows = entry.outside.get();
        let says = if rows == 1 {
            "1 row lies outside a limit".to_owned()
        } else {
            format!("{rows} rows lie outside a limit")
        };
        ve_theme::props::notice(ui, Tone::Warn, says);
    }
    let left = entry.left_out.get();
    // spirit-level: allow(ui-more-count) a button that reads and shows the next of them
    (left > 0 && more(ui, &format!("Show {left} more columns"), "Reads the next columns, with what they hold")).then_some(Did::MoreColumns)
}

/// What a column holds: `0.5 to 12 mA`.
fn range(column: &ColumnInfoOwned) -> String {
    let unit = &column.column.unit;
    match (column.least, column.most) {
        (Some(least), Some(most)) if least == most => with_unit(&number_text(least), unit),
        (Some(least), Some(most)) => with_unit(&format!("{} to {}", number_text(least), number_text(most)), unit),
        _ => match &column.column.kind {
            CellKindOwned::Number => with_unit("no number", unit),
            CellKindOwned::Date => "dates".to_owned(),
            CellKindOwned::Time => "times of the recording".to_owned(),
            CellKindOwned::Text => "text".to_owned(),
            CellKindOwned::Choice(choices) => format!("one of {}", choices.len()),
            CellKindOwned::Unknown(_) => "written by a later version".to_owned(),
        },
    }
}

/// What the tooltip of a column says: what it is to the others, its missing cells and its limit.
fn about(column: &ColumnInfoOwned, limit: Option<&LimitOwned>) -> String {
    let mut says = match &column.column.role {
        ColumnRoleOwned::Independent => "It was set, and the others follow it".to_owned(),
        ColumnRoleOwned::Measured => "It was measured or worked out".to_owned(),
        ColumnRoleOwned::ErrorOf(of) => format!("It says how far {} may be off", shown_name(&of.0)),
        ColumnRoleOwned::Label => "It names the row".to_owned(),
        ColumnRoleOwned::Unknown(_) => "A later version says what it is".to_owned(),
    };
    if column.missing.get() > 0 {
        says.push_str(&format!(". Missing cells: {}", column.missing.get()));
    }
    if let CellKindOwned::Choice(choices) = &column.column.kind {
        let choices: Vec<String> = choices.iter().map(|choice| shown_name(choice)).collect();
        says.push_str(&format!(". Choices: {}", choices.join(", ")));
    }
    let unit = &column.column.unit;
    match limit.map(|limit| (limit.lower, limit.upper)) {
        Some((Some(lower), Some(upper))) => says.push_str(&format!(
            ". Allowed: {}",
            with_unit(&format!("{} to {}", number_text(lower), number_text(upper)), unit)
        )),
        Some((Some(lower), None)) => says.push_str(&format!(". Allowed: {} or more", with_unit(&number_text(lower), unit))),
        Some((None, Some(upper))) => says.push_str(&format!(". Allowed: {} or less", with_unit(&number_text(upper), unit))),
        Some((None, None)) | None => {}
    }
    says
}

fn along(axis: &AxisInfoOwned) -> String {
    let ends = with_unit(&format!("{} to {}", number_text(axis.first), number_text(axis.last)), &axis.unit);
    let steps = if axis.is_regular { "" } else { ", uneven" };
    format!("{ends}, {} places{steps}", axis.count.get())
}

fn origin(ui: &mut Ui, entry: &EntryDetailOwned, ways: Ways) -> Option<Did> {
    let mut did = None;
    let says = match &entry.origin {
        OriginOwned::Written => "Written row by row, or cell by cell".to_owned(),
        OriginOwned::Imported { file } => format!("Imported from {}", shown_name(file)),
        OriginOwned::Derived { .. } => "Made from recorded tracks".to_owned(),
        OriginOwned::Scripted { script, revision } => format!("Made by script {}, revision {}", script.0, revision.0),
        OriginOwned::Recipe => "Made from other tables by the steps of a recipe".to_owned(),
        OriginOwned::Unknown(_) => "A later version made it".to_owned(),
    };
    ui.label(says);
    if let OriginOwned::Derived { range } = &entry.origin {
        did = span(ui, *range, ways);
    }
    match entry.sources.len() {
        0 => {}
        1 => drop(ui.muted_label("It was made from 1 other entry or recording")),
        many => drop(ui.muted_label(format!("It was made from {many} other entries or recordings"))),
    }
    let again = stale(ui, entry, ways);
    did.or(again).or_else(|| open_recipe(ui, entry))
}

/// What changed since a stale entry was made, and the way to make it once more where it is a table made from a track.
fn stale(ui: &mut Ui, entry: &EntryDetailOwned, ways: Ways) -> Option<Did> {
    let why = entry.stale.as_ref()?;
    ve_theme::props::notice(ui, Tone::Warn, shown(why));
    let is_derived = matches!(entry.origin, OriginOwned::Derived { .. });
    is_derived.then(|| make_again(ui, ways)).flatten()
}

/// The span a table was made from, small, and the way to it on the timeline.
fn span(ui: &mut Ui, range: TimeRange, ways: Ways) -> Option<Did> {
    let says = format!("{} to {}", sw_panels::clock::text(range.start), sw_panels::clock::text(range.end));
    let row = ui.horizontal_wrapped(|ui| {
        ui.muted_label(says);
        let button = ActionButton::new("Show the span", "Selects it on the timeline and brings that to the front");
        ways != Ways::None && ui.add(button).clicked()
    });
    row.inner.then_some(Did::Show(range))
}

/// The way to make a stale table once more.
fn make_again(ui: &mut Ui, ways: Ways) -> Option<Did> {
    if ways == Ways::None {
        return None;
    }
    let making = (ways == Ways::Making).then_some("It was asked for: the list of jobs says how far it is");
    let help = "Makes it from what its track shows now, with the same settings; the old one stays as a version";
    ui.add(ActionButton::new("Make it again", help).disabled_because(making))
        .clicked()
        .then_some(Did::MakeAgain)
}

/// The way to the recipe that made the entry; none for one made otherwise.
fn open_recipe(ui: &mut Ui, entry: &EntryDetailOwned) -> Option<Did> {
    if entry.origin != OriginOwned::Recipe {
        return None;
    }
    let open = ActionButton::new("Open its recipe", "Shows the steps that made it, their settings and what each found.");
    ui.add(open).clicked().then_some(Did::OpenRecipe)
}

fn versions(ui: &mut Ui, detail: &Detail) -> Option<Did> {
    let mut did = None;
    for (at, version) in detail.versions.iter().enumerate() {
        ui.push_id(("data.version", at), |ui| {
            ui.horizontal_wrapped(|ui| {
                let label = ui.label(changed(version));
                let who = version
                    .by_name
                    .as_ref()
                    .map_or_else(|| "someone this project does not know".to_owned(), |name| shown_name(name));
                Tip::new(changed(version))
                    .text(format!("By {who}. It takes {}", bytes_text(version.size.get())))
                    .show(label);
                ui.muted_label(when(version.at));
                if at == 0 {
                    ui.muted_label("now");
                } else {
                    let help = "Makes this version the current one again, as a new change that undo takes back";
                    if ui.add(ActionButton::new("Go back", help)).clicked() {
                        did = Some(Did::GoBack(version.version));
                    }
                }
            });
        });
    }
    let left = detail.versions_left.get();
    if left > 0 && more(ui, &format!("Show {left} older versions"), "Reads the versions before these") {
        did = Some(Did::MoreVersions);
    }
    did
}

/// What an edit did, in words.
fn changed(version: &VersionInfoOwned) -> String {
    match &version.what {
        VersionWhatOwned::Put => "New content".to_owned(),
        VersionWhatOwned::Moved { from } => format!("Moved from {}", shown(&from.0)),
        VersionWhatOwned::Described => "Note, conditions or limits".to_owned(),
        VersionWhatOwned::Removed => "Removed".to_owned(),
        VersionWhatOwned::Unknown(_) => "Changed by a later version".to_owned(),
    }
}

/// `at` as a date and a time to the second, in UTC.
pub(crate) fn when(at: WallTime) -> String {
    let text = sw_panels::clock::date_text(SessionTime::new(Nanos::new(0)), Nanos::new(at.get().get()));
    let whole = text.split_once('.').map_or(text.as_str(), |(whole, _)| whole);
    format!("{whole} UTC")
}

fn more(ui: &mut Ui, label: &str, help: &str) -> bool {
    ui.add(ActionButton::new(label, help)).clicked()
}

fn with_unit(text: &str, unit: &str) -> String {
    if unit.is_empty() {
        text.to_owned()
    } else {
        format!("{text} {}", shown_name(unit))
    }
}
