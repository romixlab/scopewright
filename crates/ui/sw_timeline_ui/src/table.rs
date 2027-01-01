//! The event table of a track (TL-18): a row per event of an events lane, its fields as its decoder gives them, linked
//! to the timeline through the view context they share. A click on a row selects its event, a double-click zooms the
//! timeline to it, and the row under the pointer and the event hovered on the timeline mark each other.
//!
//! The table is read a share of rows per frame, so a long track never holds a frame up; while the track grows, the
//! table is read again and shown once whole.

use crate::packet_rows::RowMenu;
use crate::table_heads::Heads;
use eventfull_table::EventTableView;
use eventfull_time::Tick;
use eventfull_view::LateLeft;
use eventfull_view::decode::Cells;
use eventfull_view::table::{EventTable, EventTableBuilder, ROWS_MAX, TableError};
use serde::{Deserialize, Serialize};
use sw_api::sw_api_types::WidgetSourceOwned;
use sw_api_types::TrackRef;
use sw_api_types::ww_si::Count;
use sw_api_types::ww_si::units::Item;
use sw_capture::Captures;
use sw_capture::eventfull_store::{JoinedReads, LateSeen, StoreError};
use sw_commands::Commands;
use sw_linked_ui::linked::{self, Bound, Follow, Reading};
use sw_linked_ui::live::{self, Growth};
use sw_linked_ui::missing_ui;
use sw_panels::{Api, Home, WidgetKind};
use ve_theme::{Tip, Tone};
use ve_widget::context::Context;
use ve_widget::ve_frame::Status;
use ve_widget::{FrameSpec, Owner, Widget};

pub use sw_jobs::views::EVENT_TABLE;

/// What the table is called before it reads its track.
const TITLE: &str = "Event table";
/// The most events read in one frame.
const READ_PER_FRAME_MAX: Count<Item, u64> = Count::new(50_000);

inventory::submit!(WidgetKind {
    kind: EVENT_TABLE,
    about: "The events of a track as a table: a row per event with its fields, linked to the timeline",
    traits: &[],
    spawn: |source| Box::new(EventTableWidget { bound: Bound::of(source), ..EventTableWidget::default() }),
});

/// The event table widget: the events of the track it is bound to.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct EventTableWidget {
    /// Settings: the track, as the layout saves it.
    bound: Option<Bound>,
    /// Transient: the session, taken from the context in [Widget::init].
    #[serde(skip)]
    commands: Option<Commands>,
    /// Transient: the window it is in.
    #[serde(skip)]
    home: Home,
    /// Transient: the command API, for the menu of its rows.
    #[serde(skip)]
    api: Option<Api>,
    /// Transient: the table, or why it could not be opened; opened again when its project's store changes.
    #[serde(skip)]
    shown: Option<Result<Shown, TableError>>,
    /// Transient: the project it reads, whichever is in front.
    #[serde(skip)]
    follow: Follow,
}

/// A table on its track.
struct Shown {
    reading: Reading,
    /// Wakes the window as the track grows.
    growth: Growth,
    view: EventTableView,
    /// The menu of a row of a connection (NET-6).
    menu: RowMenu,
    /// The table being read; none while the one shown holds every event.
    building: Option<Building>,
    /// The columns to drag, and the menu of them (TL-383).
    heads: Heads,
    /// The end of the events the table shown read: a place past its last.
    read_to: u64,
    /// The late events read last: where others came, the table is read anew.
    seen: LateSeen,
    /// Why the last read failed, until one goes through.
    failed: Option<StoreError>,
}

/// A table being read, a share of rows per frame.
struct Building {
    builder: EventTableBuilder,
    /// The next event to read.
    next: u64,
    /// The end of the events to read: an ordinal past the last.
    end: u64,
    /// The end of the rows the table holds.
    last: u64,
}

impl EventTableWidget {
    /// A table of the events of `track`.
    pub fn on(track: TrackRef) -> Self {
        Self { bound: Some(Bound::from(track)), ..Self::default() }
    }

    /// The table shown, once one is read.
    pub fn table(&self) -> Option<&EventTable> {
        self.shown.as_ref()?.as_ref().ok()?.view.table()
    }

    /// Why the table could not be read, if it could not.
    pub fn error(&self) -> Option<String> {
        self.follow.error_or(linked::error_of(self.shown.as_ref(), |shown| shown.failed.as_ref()))
    }

    /// Whether the table holds every event its track held at the last look.
    pub fn whole(&self) -> bool {
        self.shown
            .as_ref()
            .is_some_and(|shown| shown.as_ref().is_ok_and(|s| s.building.is_none() && s.view.table().is_some()))
    }
}

impl Building {
    /// The table of the events `reads` holds now, read as `reading` says; it has no row yet.
    fn of(reading: &Reading, reads: &JoinedReads<'_>) -> Self {
        let track = reading.track;
        let mut builder = EventTableBuilder::new(track.run, track.track, &reading.label, reading.clock.clone());
        let end = reads.end();
        let first = reads.first().unwrap_or(end);
        builder.skipped(first);
        builder.late_left(LateLeft::of_reads(reads));
        let last = first.saturating_add(ROWS_MAX as u64).min(end);
        Self { builder, next: first, end, last }
    }

    /// Adds the rows of the events of `reads` up to the place `until`, read as `reading` says.
    fn read_to(&mut self, until: u64, reading: &Reading, reads: &JoinedReads<'_>) -> Result<(), StoreError> {
        let mut cells = Cells::default();
        for item in reads.iter_items(self.next..until)? {
            let item = item?;
            reading.decoder.cells(&item.payload, item.flags, &mut cells);
            let on = |tick: i64| Tick(tick.saturating_add(reading.shift.0));
            let Some(named) = reads.item(item.ordinal)? else { continue };
            self.builder.push_item(named, (on(item.start), on(item.end)), &cells);
        }
        self.next = until;
        Ok(())
    }
}

impl Shown {
    /// The table of `track` in the store of `captures`, its items told by `commands`, linked to the views of `ctx`;
    /// nothing read yet.
    fn open((commands, captures): (&Commands, &Captures), ctx: &egui::Context, track: TrackRef) -> Result<Self, TableError> {
        let reading = Reading::open(commands, captures, track)?;
        let view = EventTableView::new(&reading.context(ctx));
        Ok(Self {
            reading,
            growth: Growth::default(),
            view,
            menu: RowMenu::default(),
            building: None,
            heads: Heads::default(),
            read_to: 0,
            seen: LateSeen::default(),
            failed: None,
        })
    }

    /// Reads a share of rows, or starts again once the track grew; true while rows are left to read, those
    /// that came since it started among them.
    fn read(&mut self) -> Result<bool, StoreError> {
        let held = self.reading.held()?;
        let reads = self.reading.reads(&held)?;
        let held_to = reads.end();
        let is_moved = self.seen.changed_tick(&reads).is_some();
        if is_moved || self.building.is_none() && (held_to != self.read_to || self.view.table().is_none()) {
            self.building = Some(Building::of(&self.reading, &reads));
        }
        let Some(building) = &mut self.building else { return Ok(false) };
        let until = building.next.saturating_add(READ_PER_FRAME_MAX.get()).min(building.last);
        building.read_to(until, &self.reading, &reads)?;
        if until < building.last {
            return Ok(true);
        }
        let Some(Building { mut builder, end, last, .. }) = self.building.take() else {
            return Ok(false);
        };
        builder.skipped(end - last);
        builder.describe(|name| self.reading.decoder.about(name));
        self.view.set_table(Some(builder.finish()));
        self.read_to = end;
        // the frames since it started took the wakes of what came meanwhile
        Ok(held_to != end)
    }

    /// Reads a share and shows the table, its track in the store of `captures`; its rows' menu sends its commands over `api`.
    fn ui(&mut self, ui: &mut egui::Ui, (commands, captures): (&Commands, &Captures), api: Option<&Api>) {
        let drawing = linked::draws(ui.ctx(), self.reading.clock.key());
        self.growth.follow(ui.ctx(), captures, &[self.reading.track.run]);
        match self.read() {
            Ok(more) => {
                self.failed = None;
                if more {
                    ui.ctx().request_repaint();
                }
            }
            Err(error) => {
                self.failed = Some(error);
                live::retry(ui.ctx());
            }
        }
        self.heads.read((commands, captures), (self.reading.track.track, &self.reading.label), self.read_to);
        heading(ui, self, (commands, api));
        let dragging = self.heads.before(ui, self.view.table());
        let drawn = self.view.show(ui);
        self.heads.after(ui, dragging, (self.view.table(), drawn.response.as_ref()));
        if let Some(table) = &drawn.response {
            self.menu.show(ui, (table, drawn.hovered), (captures, self.reading.track, api));
        }
        crate::table_context::tell(ui, &self.view, (self.reading.track, &self.reading.label));
        drawing.end(ui.ctx());
    }
}

/// The line over the table: its track, how many events it holds, and why a read failed.
fn heading(ui: &mut egui::Ui, shown: &mut Shown, (commands, api): (&Commands, Option<&Api>)) {
    ui.horizontal(|ui| {
        let held = shown.view.table().map_or(0, EventTable::len);
        let events = shown.view.table().map_or(0, EventTable::events);
        let what = if events > held as u64 {
            format!("{}: {held} of {events} events", shown.reading.label)
        } else {
            format!("{}: {held} events", shown.reading.label)
        };
        let about = "The track's events, a row each in time order. A click selects the event on the timeline, a double-click \
             zooms to it. A click on a column's head sorts by it, and a drag takes its field to a lane or an axis. A track \
             of more rows than the table holds counts the rest.";
        Tip::new("Events").text(about).show(ui.label(what));
        shown.heads.menu(ui, commands.focused(), api);
        if let Some(building) = &shown.building {
            Tip::new("Reading")
                .text("The table is read a share of rows per frame; the one shown stays until it is whole")
                .show(ui.weak(format!("reading {} of {}", building.next, building.last)));
        }
    });
    if let Some(failed) = &shown.failed {
        ve_theme::props::notice(ui, Tone::Crit, format!("The track could not be read: {failed}"));
    }
}

#[typetag::serde]
impl Widget for EventTableWidget {
    // spirit-level: allow(near-duplicate-fns) each widget fills its own fields; the steps they share are functions already
    fn init(&mut self, cx: &Context) {
        self.commands = sw_panels::commands(cx);
        self.home = Home::of(cx);
        self.api = sw_panels::api(cx, &self.home);
        self.follow.init(cx, &self.home);
        self.logic(cx);
    }

    fn moved(&mut self, ctx: &egui::Context) {
        self.home.moved(ctx);
    }

    fn base_title(&self) -> &'static str {
        TITLE
    }

    fn widget_text(&self) -> egui::WidgetText {
        match &self.shown {
            Some(Ok(shown)) => format!("Table of {}", shown.reading.label).into(),
            _ => TITLE.into(),
        }
    }

    /// Follows its project from the start and before every frame, also in a tab behind: its tile has its owner undrawn.
    fn logic(&mut self, _cx: &Context) {
        self.follow.look(self.commands.as_ref(), self.bound.map(|bound| bound.track().run), &mut self.shown);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _cx: &Context, _id: egui::Id) {
        sw_panels::tile::tell(ui, self, sw_panels::tile::Is::Panel);
        let Some(bound) = self.bound else {
            ve_theme::props::notice(ui, Tone::Crit, "This table names no track: open it from an events lane's menu, Analyse › Table.");
            return;
        };
        let Some(commands) = &self.commands else {
            ve_theme::props::notice(ui, Tone::Crit, "No session: the app gave this table no command API.");
            return;
        };
        let captures = self.follow.captures(commands);
        self.follow.look_for(ui.ctx(), &captures, &[bound.track()]);
        if let Some(missing) = self.follow.missing() {
            self.shown = None;
            missing_ui(ui, self, missing, (EVENT_TABLE, Some(WidgetSourceOwned::Track(bound.track()))));
            return;
        }
        let shown = self.shown.get_or_insert_with(|| Shown::open((commands, &captures), ui.ctx(), bound.track()));
        match shown {
            Ok(shown) => shown.ui(ui, (commands, &captures), self.api.as_ref()),
            Err(error) => {
                ve_theme::props::notice(ui, Tone::Crit, format!("The table could not be read: {error}"));
            }
        }
    }

    fn owner(&self) -> Option<Owner> {
        self.follow.owner(self.commands.as_ref()?)
    }

    fn frame_spec(&self) -> FrameSpec {
        FrameSpec {
            led: self.error().map(|error| (Status::Crit, error)),
            about: "The events of one track as a table, a row each with its fields. It shares the timeline's selection and hover: a click on a row selects its event, a double-click zooms to it.".to_owned(),
            ..FrameSpec::default()
        }
    }
}
