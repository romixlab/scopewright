//! The list "At the playhead": every track of the project with its value there, its filter, its copies and its clicks
//! (TL-382). What it shows is read off the frame, for the rows in sight.

use crate::AT_THE_PLAYHEAD;
use crate::copying::{self, Form};
use crate::fields::{self, RowFields};
use crate::look::{Look, fold_button, row_height};
use crate::reads::{self, Asked, Tracks, Values};
use crate::rows::{self, Filter, Group, Row};
use crate::words::{self, DASH, Difference, Digits, Note, When};
use egui::{Context, Role, ScrollArea, Ui, WidgetInfo};
use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;
use sw_api::Caller;
use sw_api::sw_api_types::{RunId, SelectionOwned, SessionId, SessionTime, TrackId, TrackRef, ViewStateOwned};
use sw_api::sw_capture_api::ValueAtOwned;
use sw_api::sw_session_api::ChangeKind;
use sw_commands::Commands;
use sw_fields_ui::{DraggedField, Put};
use sw_panels::{Api, Changes, Failed, Started, clock, notice};
use sw_timeline_ui::{LanePointer, ListedLane};
use ve_basics::calls::Feed;
use ve_basics::calls::im_promise::Spec;
use ve_theme::props::{ToggleChip, filter_field};
use ve_theme::{ActionButton, Tip, Tone, UiExt as _};
use ww_api::prelude::MaxLen;
use ww_si::{Millis, Nanos};

/// What the filter is called.
const FILTER: &str = "Filter the tracks";
/// How long until a failed read of the tracks or the view is tried again.
const RETRY: Millis<u32> = Millis::new(1_000);
/// How often the list is drawn while the playhead moves in a window that draws nothing else.
const FRAME: Millis<u32> = Millis::new(100);
/// Rows read above and below those in sight, so a short scroll finds them read.
const MARGIN_ROWS: usize = 16;
/// How close to now the playhead is while it goes with what is recorded.
const LIVE_WITHIN: Nanos<u64> = Nanos::new(1_000_000_000);

/// A line of the list, by its place in the groups.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Line {
    Group(usize),
    Row(usize, usize),
    /// A field of the row before it, by its place among the fields of the track.
    Field(usize, usize, usize),
}

/// What the person did with the rows in one frame.
#[derive(Default)]
struct Did {
    hovered: Option<TrackId>,
    clicked: Option<TrackRef>,
    /// The track whose fields fold out or in.
    turned: Option<TrackId>,
    put: Option<(DraggedField, Put)>,
}

/// The list and what it follows.
pub(crate) struct List {
    api: Api,
    commands: Commands,
    /// The project it is of; another one starts anew.
    project: SessionId,
    tracks: Feed<Tracks, Failed, Changes>,
    view: Feed<ViewStateOwned, Failed, Changes>,
    /// The tracks of the project; `None` before they were read.
    known: Option<Tracks>,
    lanes: Option<Arc<[ListedLane]>>,
    selection: Option<SelectionOwned>,
    filter: Filter,
    /// All rows, and those the filter lets through with their lines.
    all: Vec<Group>,
    groups: Vec<Group>,
    lines: Vec<Line>,
    /// The lines in sight in the last frame.
    seen: Range<usize>,
    fields: RowFields,
    values: Values,
    digits: Digits,
    copies: Started<(String, Form)>,
    /// What the last copy came to.
    copied: Option<Result<String, String>>,
    picks: Started<()>,
    /// Where the playhead stood in the last frame.
    stood: Option<SessionTime>,
    pointer: LanePointer,
}

/// Where the values are read in this frame.
struct Now {
    when: When,
    /// Something is still recorded.
    grows: bool,
    /// The start of the selection, elsewhere than the playhead.
    mark: Option<SessionTime>,
}

impl List {
    pub(crate) fn new(api: Api, commands: Commands) -> Self {
        let tracks = |kind: &ChangeKind| matches!(kind, ChangeKind::Tapes | ChangeKind::Capture | ChangeKind::Jobs | ChangeKind::Gap);
        Self {
            project: commands.focused(),
            tracks: sw_panels::following(api.clone(), tracks),
            view: sw_panels::following(api.clone(), |kind| matches!(kind, ChangeKind::View)),
            api,
            commands,
            known: None,
            lanes: None,
            selection: None,
            filter: Filter::default(),
            all: Vec::new(),
            groups: Vec::new(),
            lines: Vec::new(),
            seen: 0..0,
            fields: RowFields::default(),
            values: Values::default(),
            digits: Digits::default(),
            copies: Started::with_max(1),
            copied: None,
            picks: Started::with_max(1),
            stood: None,
            pointer: LanePointer::default(),
        }
    }

    /// Draws the list into the room `ui` has.
    pub(crate) fn ui(&mut self, ui: &mut Ui) {
        if self.commands.focused() != self.project {
            *self = Self::new(self.api.clone(), self.commands.clone());
        }
        let failed = self.follow(ui.ctx());
        let now = self.now(ui.ctx());
        self.head(ui, now.as_ref());
        for why in failed.into_iter().chain(self.values.failed.clone()) {
            ve_theme::props::notice(ui, Tone::Crit, why);
        }
        if self.known.as_ref().is_some_and(|known| known.is_cut) {
            ve_theme::props::notice(ui, Tone::Warn, "The project has more tracks than this list reads: the last ones are left out.");
        }
        if self.lines.is_empty() {
            ui.muted_label(self.why_empty());
            return;
        }
        self.rows(ui, now.as_ref());
        if let Some(now) = &now {
            let asked = self.asked(now, &self.rows_near());
            self.values.ask(ui.ctx(), &self.api, (asked, now.grows));
        }
    }

    /// Takes what was read, and what ended; why the tracks or the view do not read.
    fn follow(&mut self, ctx: &Context) -> Option<String> {
        let api = &self.api;
        let read = self.tracks.poll(ctx, || sw_panels::run(api, Spec::read("inspector.tracks"), reads::tracks));
        let mut is_new = false;
        if let Some(tracks) = read.into_iter().filter_map(Result::ok).last() {
            (self.known, is_new) = (Some(tracks), true);
        }
        let read = self.view.poll(ctx, || sw_panels::run(api, Spec::read("inspector.view"), view));
        if let Some(view) = read.into_iter().filter_map(Result::ok).last() {
            self.selection = Some(view.selection);
        }
        let lanes = sw_timeline_ui::lanes_of(ctx, self.project);
        if lanes != self.lanes {
            (self.lanes, is_new) = (lanes, true);
        }
        if is_new {
            let tracks = self.known.as_ref().map(|known| known.list.as_slice()).unwrap_or_default();
            self.all = rows::grouped(tracks, self.lanes.as_deref());
            self.fields.look_again();
            self.apply_filter();
        }
        self.values.poll();
        self.settle(ctx);
        let tracks = sw_panels::failed_read(&mut self.tracks, ctx, RETRY).map(|why| format!("The tracks do not read: {why}"));
        let view = sw_panels::failed_read(&mut self.view, ctx, RETRY).map(|why| format!("The selection does not read: {why}"));
        tracks.or(view)
    }

    /// Takes the copies and the clicks that ended.
    fn settle(&mut self, ctx: &Context) {
        for done in self.copies.poll() {
            self.copied = Some(match done {
                Ok((text, form)) => {
                    ctx.copy_text(text);
                    let what = if form == Form::Table { "a table" } else { "text" };
                    Ok(format!("Copied as {what}"))
                }
                Err(failure) => Err(format!("Nothing was copied: {failure}")),
            });
        }
        for failure in self.picks.poll().into_iter().filter_map(Result::err) {
            notice::raise(ctx, "The track was not selected", failure.to_string());
        }
    }

    fn apply_filter(&mut self) {
        self.groups = self.filter.of(&self.all);
        self.lay_lines();
    }

    /// The lines of the rows the filter lets through, with the fields folded out under them.
    fn lay_lines(&mut self) {
        self.lines.clear();
        for (group, held) in self.groups.iter().enumerate() {
            self.lines.push(Line::Group(group));
            for (row, own) in held.rows.iter().enumerate() {
                self.lines.push(Line::Row(group, row));
                let fields = 0..self.fields.lines(own.track);
                self.lines.extend(fields.map(|field| Line::Field(group, row, field)));
            }
        }
    }

    /// Where the values are read; `None` while the playhead is nowhere and nothing is recorded.
    fn now(&mut self, ctx: &Context) -> Option<Now> {
        let grows = self.known.as_ref().is_some_and(|known| known.list.iter().any(|info| info.open));
        let playing = sw_timeline_ui::playing_now(ctx, self.project).and_then(|playing| playing.at);
        let clock = self.commands.now();
        let head = playing.or_else(|| self.commands.playhead());
        let at = head.or(grows.then_some(clock))?;
        let is_live = grows && clock.raw().abs_diff(at.raw()) <= LIVE_WITHIN.get();
        if self.stood.replace(at) != Some(at) || is_live {
            // it moves: a window that draws nothing else still follows
            ctx.request_repaint_after(FRAME.into());
        }
        let mark = self.selection.as_ref().and_then(|selection| selection.range).map(|range| range.start);
        Some(Now {
            when: When { at, is_live },
            grows,
            mark: mark.filter(|mark| *mark != at),
        })
    }

    /// The rows in sight and a few around them.
    fn rows_near(&self) -> Vec<&Row> {
        let near = self.seen.start.saturating_sub(MARGIN_ROWS)..self.seen.end.saturating_add(MARGIN_ROWS).min(self.lines.len());
        let lines = self.lines.get(near).unwrap_or_default();
        lines.iter().filter_map(|line| self.row(*line)).collect()
    }

    fn row(&self, line: Line) -> Option<&Row> {
        match line {
            Line::Group(_) | Line::Field(..) => None,
            Line::Row(group, row) => self.groups.get(group)?.rows.get(row),
        }
    }

    /// What to read for `rows` at `now`.
    fn asked(&self, now: &Now, rows: &[&Row]) -> Asked {
        let mut starts: HashMap<RunId, Option<SessionTime>> = HashMap::new();
        let mut at = |at: SessionTime| {
            let mut start = |run| *starts.entry(run).or_insert_with(|| self.commands.run_start(run));
            let tracks = rows.iter().flat_map(|row| rows::runs_at(row, at, &mut start)).collect();
            (at, tracks)
        };
        Asked { now: at(now.when.at), mark: now.mark.map(&mut at) }
    }

    fn why_empty(&self) -> &'static str {
        if self.known.is_none() {
            "Reading the tracks…"
        } else if self.all.is_empty() {
            "The project has no tracks yet."
        } else {
            "No track matches the filter."
        }
    }

    /// Draws the time, the filter and the copies.
    fn head(&mut self, ui: &mut Ui, now: Option<&Now>) {
        ui.section_header(AT_THE_PLAYHEAD, "What every track of the project says at the playhead, also those not on screen");
        let Some(now) = now else {
            ui.muted_label("The playhead is nowhere: click the ruler of the timeline to put it there.");
            self.filters(ui);
            return;
        };
        ui.horizontal_wrapped(|ui| {
            let live = if now.when.is_live { ", live" } else { "" };
            let at = ui.monospace(format!("{}{live}", clock::text(now.when.at)));
            Tip::new("Playhead").text("The time the values are of").show(at);
            if let Some(mark) = now.mark {
                let from = ui.muted_label(format!("Δ since {}", clock::text(mark)));
                Tip::new("Difference")
                    .text("The start of the selection is the second mark: under each value is how much it changed since then")
                    .show(from);
            }
        });
        self.filters(ui);
        self.copy_buttons(ui, now);
    }

    fn filters(&mut self, ui: &mut Ui) {
        let before = self.filter.clone();
        let field = filter_field(ui, &mut self.filter.text, "Filter by name or group");
        field.widget_info(|| WidgetInfo::labeled(Role::TextInput, true, FILTER));
        Tip::new(FILTER).text("Shows the tracks whose name and group hold all these words").show(field);
        let why = self.lanes.is_none().then_some("No timeline of the project is on screen");
        let chip = ToggleChip::new(&mut self.filter.only_shown, "Only shown lanes")
            .tooltip("Leaves out the tracks whose lane is hidden, in a fold or not on the timeline")
            .disabled_because(why);
        ui.add(chip);
        if self.filter != before {
            self.apply_filter();
        }
    }

    fn copy_buttons(&mut self, ui: &mut Ui, now: &Now) {
        let why = if !self.copies.is_empty() {
            Some("The last copy is still being read")
        } else if self.lines.is_empty() {
            Some("The list has no track")
        } else {
            None
        };
        let form = ui.horizontal_wrapped(|ui| {
            let text = ActionButton::new("Copy text", "Copies all tracks of the list, a line each").disabled_because(why);
            let text = ui.add(text).clicked().then_some(Form::Text);
            let table = ActionButton::new("Copy table", "Copies all tracks of the list as cells for a spreadsheet").disabled_because(why);
            ui.add(table).clicked().then_some(Form::Table).or(text)
        });
        if let Some(form) = form.inner {
            self.copy(now, form);
        }
        sw_panels::outcome(ui, self.copied.as_ref());
    }

    /// Reads all rows of the list, also those out of sight, and copies them.
    fn copy(&mut self, now: &Now, form: Form) {
        let rows: Vec<&Row> = self.groups.iter().flat_map(|group| &group.rows).collect();
        let (asked, groups, is_live) = (self.asked(now, &rows), self.groups.clone(), now.when.is_live);
        let call = move |caller: Caller| async move {
            let text = copying::copy(caller, (groups, asked), (form, is_live)).await?;
            Ok((text, form))
        };
        self.copied = match self.copies.start(|| sw_panels::spawn(&self.api, "inspector.copy", call)) {
            Ok(()) => None,
            Err(full) => Some(Err(full.to_string())),
        };
    }

    /// Reads the fields of the rows about to be drawn.
    fn read_fields(&mut self) {
        let near = self.seen.start.saturating_sub(MARGIN_ROWS)..self.seen.end.saturating_add(MARGIN_ROWS).min(self.lines.len());
        let rows = self.lines.get(near).unwrap_or_default().iter().filter_map(|line| match line {
            Line::Row(group, row) => self.groups.get(*group)?.rows.get(*row),
            Line::Group(_) | Line::Field(..) => None,
        });
        self.fields.read(&self.commands, rows.map(|row| (row.track, row.name.as_str())));
    }

    /// Draws the lines in sight and takes what the person does with one.
    fn rows(&mut self, ui: &mut Ui, now: Option<&Now>) {
        self.read_fields();
        self.lay_lines();
        let height = row_height(ui);
        let lit = sw_timeline_ui::pointed_lane(ui.ctx(), self.project);
        let area = ScrollArea::vertical().id_salt("inspector.playhead").auto_shrink([false, false]);
        let mut did = Did::default();
        let total = self.lines.len();
        let seen = area.show_rows(ui, height, total, |ui, seen| {
            for line in self.lines.get(seen.clone()).unwrap_or_default().to_vec() {
                self.line_ui(ui, line, (now, lit, height), &mut did);
            }
            seen
        });
        self.seen = seen.inner;
        self.pointer.point(ui.ctx(), self.project, did.hovered);
        if let Some(track) = did.clicked {
            self.pick(ui.ctx(), track);
        }
        if let Some(track) = did.turned {
            self.fields.turn(track);
            ui.ctx().request_repaint();
        }
        self.fields.frame(ui.ctx(), &self.api, did.put);
    }

    /// Draws `line`, `height` high; the lane under the pointer in the timeline is that of `lit`.
    fn line_ui(&mut self, ui: &mut Ui, line: Line, (now, lit, height): (Option<&Now>, Option<TrackId>, f32), did: &mut Did) {
        let (group, row, field) = match line {
            Line::Group(group) => (group, None, None),
            Line::Row(group, row) => (group, Some(row), None),
            Line::Field(group, row, field) => (group, Some(row), Some(field)),
        };
        let Some(group) = self.groups.get(group) else { return };
        let Some(row) = row.and_then(|row| group.rows.get(row)) else {
            group_line(ui, &group.name, height);
            return;
        };
        let own = self.fields.of(row.track);
        if let Some(field) = field {
            let put = own.get(field).and_then(|field| fields::line(ui, self.project, field, height));
            did.put = did.put.take().or(put);
            return;
        }
        let selected = self.selection.as_ref();
        let is_selected = selected.is_some_and(|selection| row.runs.iter().any(|run| selection.tracks.contains(run)));
        let (marks, fold) = ((is_selected, lit == Some(row.track)), self.fields.fold(row.track));
        let response = row_ui(ui, (row, &group.name, fold), (&self.values, now), (&mut self.digits, marks, height));
        if fold.is_some_and(|are_open| fold_button(ui, response.rect, (&row.name, are_open))) {
            did.turned = Some(row.track);
        }
        did.put = did.put.take().or(fields::on_row(&response, self.project, own));
        if response.hovered() {
            did.hovered = Some(row.track);
        }
        if response.clicked() {
            let said = self.values.answer.as_ref().and_then(|answer| reads::of_row(row, &answer.now));
            did.clicked = said.map(|(run, _)| run).or(row.runs.last().copied());
        }
    }

    /// Selects `track`, the marked range kept, and brings its lane in sight.
    fn pick(&mut self, ctx: &Context, track: TrackRef) {
        let range = self.selection.as_ref().and_then(|selection| selection.range);
        let call = move |caller: Caller| async move {
            let tracks = MaxLen::new(vec![track]).map_err(|error| Failed::new(error.to_string()))?;
            let selection = SelectionOwned { items: MaxLen::default(), range, tracks };
            caller.view().select(&caller.cx(), selection).await.map_err(Failed::from)
        };
        if let Err(full) = self.picks.start(|| sw_panels::spawn(&self.api, "inspector.select", call)) {
            notice::raise(ctx, "The track was not selected", full.to_string());
        }
        sw_timeline_ui::bring_lane(ctx, self.project, track);
    }
}

/// The session's shared view.
async fn view(api: Caller) -> Result<ViewStateOwned, Failed> {
    Ok(api.view().get(&api.cx()).await?)
}

/// Draws the name of a group at the bottom of a line `height` high.
fn group_line(ui: &mut Ui, name: &str, height: f32) {
    let size = egui::vec2(ui.available_width(), height);
    let layout = egui::Layout::left_to_right(egui::Align::Max);
    ui.allocate_ui_with_layout(size, layout, |ui| {
        ui.set_min_height(height);
        let label = ui.add(egui::Label::new(egui::RichText::new(name).strong()).truncate());
        Tip::new(name).text("A group of tracks, as the timeline groups their lanes").show(label);
    });
}

/// Draws `row` of the group named with what `values` hold for it.
fn row_ui(
    ui: &mut Ui,
    (row, group, fold): (&Row, &str, Option<bool>),
    (values, now): (&Values, Option<&Now>),
    (digits, (is_selected, is_lit), height): (&mut Digits, (bool, bool), f32),
) -> egui::Response {
    // without a playhead the values of the last one are of no time shown
    let answer = values.answer.as_ref().filter(|_| now.is_some());
    let said = answer.and_then(|answer| reads::of_row(row, &answer.now)).map(|(_, value)| value);
    let then = answer.and_then(|answer| answer.mark.as_ref());
    let (value, note) = match (said, answer) {
        (Some(value), Some(answer)) => {
            let when = When { at: answer.at, is_live: now.is_some_and(|now| now.when.is_live) };
            (Some(value_text(value, digits, row.first)), words::note(value, when))
        }
        _ => (now.is_none().then(|| DASH.to_owned()), Note { text: String::new(), is_late: false }),
    };
    let apart = then.zip(said).map(|((_, then), now)| {
        let then = reads::of_row(row, then).map(|(_, value)| value);
        format!("Δ {}", Difference::between(now, then).text(digits, row.first))
    });
    let look = Look { name: &row.name, value, note, apart, is_selected, is_lit, fold };
    let response = look.ui(ui, height);
    if !response.hovered() {
        return response;
    }
    let exact = match said {
        Some(ValueAtOwned::Held(held)) => {
            let uncertainty = held.number.as_ref().map(words::uncertainty).unwrap_or_default();
            format!("{} since {}{uncertainty}", held.line.as_str(), clock::text(held.since))
        }
        _ => look.note.text.clone(),
    };
    let late = if look.note.is_late {
        "\nLate: older than the pace of its track, so its next sample is overdue."
    } else {
        ""
    };
    let drag = if fold.is_some() {
        "The arrow lists its fields, each to drag into a view."
    } else {
        "Drag it onto a lane, past the last lane, or onto an axis of an XY view. Its menu offers the same."
    };
    let text = format!("{group}\n{exact}{late}\nA click selects the track and brings its lane in sight.\n{drag}");
    Tip::new(row.name.as_str()).text(text).show(response)
}

/// The value as its row writes it: a number with its digits in place, one with an uncertainty as `1.204 ± 0.003 V`, a state by its name, a dash without one.
fn value_text(value: &ValueAtOwned, digits: &mut Digits, key: TrackRef) -> String {
    match value {
        ValueAtOwned::Held(held) => match &held.number {
            // its line has the digits that the uncertainty reaches
            Some(number) if number.uncertainty.is_none() => digits.value(key, number),
            _ => held.line.as_str().to_owned(),
        },
        _ => DASH.to_owned(),
    }
}
