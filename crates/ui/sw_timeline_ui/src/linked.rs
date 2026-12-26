//! What the timeline and the views of a track's events share (TL-18, TL-19): one view context on the session's clock,
//! so a row selected in a table, a range of bins in a histogram or an event hovered anywhere shows in every view.
//! A view of a track keeps the track it is bound to as a layout saves it, and reads its events through the decoders
//! the timeline draws them with, in the store of its own project ([Follow]): another project brought to the front
//! leaves it as it was.

use crate::kept::{Kept, REMOVED};
use eventfull_time::Clock;
use eventfull_timeline::theme::Theme;
use eventfull_view::ViewContext;
use eventfull_view::decode::{RunAt, TrackDecoder};
use eventfull_view::table::TableError;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;
use sw_across::{Across, Versions};
use sw_api::sw_api_types::WidgetSourceOwned;
use sw_api_types::{RunId, SessionId, TrackId, TrackRef};
use sw_capture::eventfull_store::{EventReads, HeldRun, Store, StoreError};
use sw_capture::{Captures, ClockKey, Ticks};
use sw_commands::{Commands, Holding};
use sw_panels::Home;
use ve_theme::Tokens;
use ve_widget::Owner;
use ve_widget::context::Context;

/// What a view says when no open project holds its run.
const MISSING: &str = "What this view shows is in no open project: its project is not open, or its tape was removed.";

/// The view contexts the views of all windows share, one per clock.
#[derive(Default)]
struct Linked(HashMap<u64, OnClock>);

/// The view context of one clock.
struct OnClock {
    context: ViewContext,
    /// The version of it that each window with a view shows.
    shown: Versions,
}

/// The view context on `clock` that the views of every window share: made at the first call for that clock. Views of
/// two projects on two clocks each keep their own.
pub fn view_context(ctx: &egui::Context, clock: ClockKey) -> ViewContext {
    Across::of(ctx).with(|linked: &mut Linked| linked.on(clock).context.clone())
}

impl Linked {
    fn on(&mut self, clock: ClockKey) -> &mut OnClock {
        self.0
            .entry(clock.0)
            .or_insert_with(|| OnClock { context: ViewContext::new(clock), shown: Versions::default() })
    }
}

/// A view on `clock` that the window of `ctx` starts to draw, from what the views share now. Call it before the view
/// takes anything from the context, and [Drawing::end] after it has drawn.
#[must_use = "the windows are woken at its end"]
pub(crate) fn draws(ctx: &egui::Context, clock: ClockKey) -> Drawing {
    let from = Across::of(ctx).with(|linked: &mut Linked| linked.on(clock).context.version());
    Drawing { clock, from }
}

/// A view being drawn ([draws]).
pub(crate) struct Drawing {
    clock: ClockKey,
    /// The version of the context as it started.
    from: u64,
}

impl Drawing {
    /// The window of `ctx` drew the view. Every window whose views show less than what is shared now is woken, whoever
    /// changed it, each at its own rate.
    pub(crate) fn end(self, ctx: &egui::Context) {
        let across = Across::of(ctx);
        let behind = across.with(|linked: &mut Linked| {
            let on = linked.on(self.clock);
            let now = on.context.version();
            on.shown.drew(ctx, self.from, now)
        });
        across.wake(&behind, None);
    }
}

/// Wakes every window whose views show less than what is shared on `clock`: for a change by a view that is not drawn.
pub(crate) fn wake_behind(ctx: &egui::Context, clock: ClockKey) {
    let across = Across::of(ctx);
    let behind = across.with(|linked: &mut Linked| {
        let on = linked.on(clock);
        on.shown.behind(on.context.version())
    });
    across.wake(&behind, None);
}

/// The project a view of a run reads, followed as the stores move (PLAT-8): its own session while that holds the run,
/// whichever project is in front. Its tile's owner is that project, so the tile head carries its band while tiles of
/// more than one project are open (CHR-64 of vhrd_egui). Transient: found again at start.
#[derive(Default)]
pub(crate) struct Follow {
    /// The count of the stores ([Commands::stores]) when it last looked.
    stores: Option<u64>,
    /// The project found then; `None` when no open session held the run.
    held: Option<Holding>,
    /// Whether the project it followed closed; it stays so, as the tile closes.
    closed: bool,
    /// Whether the view's tracks are still in the project.
    kept: Kept,
    /// The project as its tile's owner.
    owned: Owned,
}

impl Follow {
    /// Follows the project of `run`, once the view has both it and `commands`: what it has `shown` goes when the project
    /// or its store is another one, as a save under a new name or a close makes it. Call it in the widget's logic.
    pub(crate) fn look<T>(&mut self, commands: Option<&Commands>, run: Option<RunId>, shown: &mut Option<T>) {
        if let (Some(commands), Some(run)) = (commands, run)
            && self.moved(commands, run)
        {
            *shown = None;
        }
    }

    /// Looks for the project of `run` again when the stores moved since the last look. Whether the view opens again:
    /// at the first look, and when its project or that project's store is another one.
    fn moved(&mut self, commands: &Commands, run: RunId) -> bool {
        let count = commands.stores();
        let first = self.stores.is_none();
        if self.stores == Some(count) {
            return false;
        }
        self.stores = Some(count);
        let found = commands.holding(run, self.held.as_ref().map(|held| held.session));
        let same = match (&self.held, &found) {
            (Some(was), Some(now)) => was.session == now.session && Arc::ptr_eq(was.captures.store(), now.captures.store()),
            (None, None) => true,
            _ => false,
        };
        let left = self.held.as_ref().filter(|was| found.as_ref().is_none_or(|now| now.session != was.session));
        self.closed |= left.is_some_and(|was| was.has_closed(commands));
        self.held = found;
        first || !same
    }

    /// The store the view reads: its project's; the front session's when no open session holds the run, which
    /// [Self::missing] says.
    pub(crate) fn captures(&self, commands: &Commands) -> Captures {
        self.held.as_ref().map_or_else(|| commands.captures(), |held| held.captures.clone())
    }

    /// Whether the project it reads is the demo's (PLAT-60).
    pub(crate) fn is_demo(&self, commands: &Commands) -> bool {
        self.held.as_ref().is_some_and(|held| commands.is_demo(held.session))
    }

    /// Looks whether `tracks`, which the view shows, are still in the store of `captures`; [Self::missing] says it when
    /// they are not. Call it in each frame before the view draws: the store wakes the window of `ctx` for the next look.
    pub(crate) fn look_for(&mut self, ctx: &egui::Context, captures: &Captures, tracks: &[TrackRef]) {
        self.kept.look(ctx, captures, tracks);
    }

    /// What the view says in place of its content when it looked and no open project holds its run, or its tracks were
    /// removed from the project.
    pub(crate) fn missing(&self) -> Option<&'static str> {
        if self.stores.is_some() && self.held.is_none() {
            Some(MISSING)
        } else {
            self.kept.is_gone().then_some(REMOVED)
        }
    }

    /// Why the view shows nothing: [Self::missing], else its `failed` read.
    pub(crate) fn error_or(&self, failed: Option<String>) -> Option<String> {
        self.missing().map(str::to_owned).or(failed)
    }

    /// Takes what it needs from `cx`, the widget's context, and `home`, the window of the widget.
    pub(crate) fn init(&mut self, cx: &Context, home: &Home) {
        self.kept = Kept::of(cx, home);
        self.owned.init(home);
    }

    /// The tile's owner: the view's project, read through `commands`; `None` before it looked, or while no open project
    /// holds its run. Once its project closed, an owner [sw_panels::outlived_project] tells.
    pub(crate) fn owner(&self, commands: &Commands) -> Option<Owner> {
        if self.closed {
            return Some(sw_panels::closed_project());
        }
        self.owned.owner(commands, self.held.as_ref()?.session)
    }
}

/// A project as the owner of a tile (CHR-64 of vhrd_egui), named and coloured as its tab. Read at each ask, so a
/// project renamed, recoloured or closed shows at once, also on a tile in a tab behind.
#[derive(Default)]
pub(crate) struct Owned {
    /// The widget's window, whose theme has the categorical colours that a project's colour indexes.
    home: Home,
}

impl Owned {
    /// Takes `home`, the window of the widget.
    pub(crate) fn init(&mut self, home: &Home) {
        self.home = home.clone();
    }

    /// Session `id` as the owner, read through `commands`; `None` once it closed.
    pub(crate) fn owner(&self, commands: &Commands, id: SessionId) -> Option<Owner> {
        let info = commands.session_info(id)?;
        let owner = Owner::new(id.to_string(), info.name.into_inner());
        let colour = info.colour.zip(self.home.ctx()).and_then(|(index, ctx)| {
            let palette = Tokens::of(&ctx, ctx.theme()).colors.cat;
            palette.get(usize::from(index.get())).copied()
        });
        Some(match colour {
            Some(colour) => owner.color(colour),
            None => owner,
        })
    }
}

/// The track a view of events is bound to, as a layout saves it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Bound {
    record: [u8; 16],
    nonce: u64,
    track: u64,
}

impl Bound {
    /// The track `source` names; `None` for a device or no source.
    pub(crate) fn of(source: Option<&WidgetSourceOwned>) -> Option<Self> {
        match source? {
            WidgetSourceOwned::Track(track) => Some(Self::from(*track)),
            WidgetSourceOwned::Device(_) | WidgetSourceOwned::Pair(_) | WidgetSourceOwned::Data(_) | WidgetSourceOwned::Unknown(_) => None,
        }
    }

    /// The track.
    pub(crate) const fn track(self) -> TrackRef {
        TrackRef {
            run: RunId { record: self.record, nonce: self.nonce },
            track: TrackId(self.track),
        }
    }
}

impl From<TrackRef> for Bound {
    fn from(track: TrackRef) -> Self {
        Self {
            record: track.run.record,
            nonce: track.run.nonce,
            track: track.track.0,
        }
    }
}

/// An events track of the session's store, as a view reads it: its decoder, its label, the session's clock and
/// where the track's own clock stands on it.
pub(crate) struct Reading {
    pub(crate) store: Arc<Store>,
    pub(crate) track: TrackRef,
    pub(crate) decoder: TrackDecoder,
    pub(crate) label: String,
    pub(crate) clock: Clock,
    /// The ticks to add to a tick of the track to place it on the session's clock: none on the session's own, a
    /// file's start on a file's (FILE-13).
    pub(crate) shift: Ticks,
}

impl Reading {
    /// Events track `track` of the store of `captures`, its items told by the describers of `commands`.
    ///
    /// # Errors
    ///
    /// The store fails a read, or `track` is no events track of single events or counts another clock than the
    /// session's or a file's.
    pub(crate) fn open(commands: &Commands, captures: &Captures, track: TrackRef) -> Result<Self, TableError> {
        let store = Arc::clone(captures.store());
        let clock = captures.clock().clone();
        let described = store.described(track.run)?;
        let def = described.track_by_id(track.track).ok_or(TableError::NotEvents(track.track))?;
        if !sw_jobs::follows(&store, (track.run, track.track)) {
            return Err(TableError::NotEvents(track.track));
        }
        let counts = described.clocks.get(&def.clock.get()).map(|clock| store.clock_names().name(track.run, clock.key()));
        let shift = shift_of(captures, counts)?.ok_or(TableError::OtherClock { track: track.track, clock: counts })?;
        let held = store.read_run(track.run)?;
        let decoder = commands.item_decoders().for_run_track(&def.items, RunAt::new(track.run, &held));
        let label = crate::names::lane_name(captures, track.track);
        Ok(Self { store, track, decoder, label, clock, shift })
    }

    /// The run of the track, held for reading.
    pub(crate) fn held(&self) -> Result<HeldRun, StoreError> {
        self.store.read_run(self.track.run)
    }

    /// The reads of the track's events in `held`, its run.
    pub(crate) fn reads<'a>(&self, held: &'a HeldRun) -> Result<EventReads<'a>, StoreError> {
        held.chain_of(self.track.track).event_reads(self.track.track)
    }

    /// The seconds from tick `from` of the track to `to`; `None` for a clock that counts no time.
    pub(crate) fn seconds_between(&self, from: i64, to: i64) -> Option<f64> {
        let (ticks, seconds) = self.clock.ticks_per_second()?.parts();
        #[expect(clippy::cast_precision_loss, reason = "a time for drawing, to an f64's digits")]
        let apart = to.checked_sub(from)? as f64 * seconds as f64 / ticks as f64;
        Some(apart)
    }

    /// The context the views of `ctx` share, on the session's clock.
    pub(crate) fn context(&self, ctx: &egui::Context) -> ViewContext {
        view_context(ctx, self.clock.key())
    }
}

/// The ticks to add to a tick of clock `counts` to place it on the session's clock of `captures`: none on the session's
/// own, a file's start on a file's (FILE-13); `None` for another clock or none.
///
/// # Errors
///
/// [StoreError] when the project's clocks cannot be read.
pub(crate) fn shift_of(captures: &Captures, counts: Option<ClockKey>) -> Result<Option<Ticks>, StoreError> {
    Ok(match counts {
        Some(key) if key == captures.clock().key() || captures.is_file_clock(key)? => captures.placement().shift(key),
        _ => None,
    })
}

/// Why a table or histogram could not be read: the error of its build, or the one `failed` finds in what it shows.
pub(crate) fn error_of<S>(shown: Option<&Result<S, TableError>>, failed: impl Fn(&S) -> Option<&StoreError>) -> Option<String> {
    match shown? {
        Ok(shown) => failed(shown).map(ToString::to_string),
        Err(error) => Some(error.to_string()),
    }
}

/// The timeline's theme for `ui`: what a view beside it takes its background from, to look like the lanes.
pub(crate) fn lane_theme(ui: &egui::Ui) -> Theme {
    if ui.visuals().dark_mode { Theme::DARK } else { Theme::LIGHT }
}
