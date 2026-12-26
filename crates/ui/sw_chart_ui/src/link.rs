//! The link of a chart with the timeline: what is selected, pointed at and hovered there shows on the chart, and the
//! other way round.

use eventfull_core::ItemRef;
use eventfull_time::{Clock, FloatSecs};
use eventfull_view::{Highlight, Selection, Shared, ViewLink, Window};
use std::sync::Arc;
use sw_api_types::TrackId;
use sw_capture::{Captures, Tick, TickSpan};
use sw_chart_tracks::{Figure, Marked, Spec, start_of};
use sw_timeline_ui::view_context;
use ve_chart::Hit;
use ve_chart_ui::Card;

/// Most items a click selects one by one; a mark of more has them highlighted.
const SELECTED_MAX: usize = 1_000;
/// Ticks of the session's clock in a second.
const TICKS_A_SECOND: f64 = 1e9;

/// The chart's side of the link; it holds nothing while the tile is not linked.
#[derive(Default)]
pub(crate) struct Link {
    view: Option<ViewLink>,
    /// The span selected at the last look: another one becomes the chart's.
    span: Option<TickSpan>,
    /// The items to ring: those selected, and the one hovered in another view.
    ringed: Vec<ItemRef>,
    /// The time pointed at in another view.
    skim: Option<Tick>,
    /// The item this chart told as hovered.
    told: Option<ItemRef>,
    /// The row of a waterfall pointed at last: its spectrum stays while the pointer reads it.
    row: Option<usize>,
    /// The chart with its rings and the spectrum of a row, of which figure, items and row.
    drawn: Option<(Arc<Figure>, (Vec<ItemRef>, Option<usize>), Arc<Marked>)>,
}

impl Link {
    /// Takes in what the views of `captures`' clock share. A span selected since the last look, for the chart of `spec`
    /// to show; what is selected as the tile opens changes no saved chart.
    pub(crate) fn look(&mut self, ctx: &egui::Context, captures: &Captures, spec: &Spec) -> Option<TickSpan> {
        if !spec.linked {
            let (drawn, row) = (self.drawn.take(), self.row);
            *self = Self { drawn, row, ..Self::default() };
            return None;
        }
        let context = view_context(ctx, captures.clock().key());
        let Some(view) = self.view.as_mut().filter(|view| view.context().same(&context)) else {
            let view = ViewLink::new(&context);
            let shared = context.get().1;
            self.span = shared.selection.range();
            self.take_in(&shared, &view);
            self.view = Some(view);
            return None;
        };
        let shared = view.take()?;
        let view = self.view.take()?;
        self.take_in(&shared, &view);
        self.view = Some(view);
        let span = shared.selection.range().filter(|span| !span.is_instant());
        if span == self.span {
            return None;
        }
        self.span = span;
        span.filter(|_| spec.from.iter().any(|from| shared.selection.covers(from.track.track)))
    }

    fn take_in(&mut self, shared: &Shared, view: &ViewLink) {
        self.ringed = shared.selection.items().to_vec();
        let hovered = shared.hover.filter(|hover| hover.by != Some(view.id())).map(|hover| hover.item);
        self.ringed.extend(hovered.filter(|item| !shared.selection.items().contains(item)));
        self.skim = shared.skim.filter(|skim| skim.by != Some(view.id())).map(|skim| skim.at);
    }

    /// Where the time pointed at in another view lies on the axis of `figure`, in seconds.
    pub(crate) fn moment(&self, figure: &Figure) -> Option<f64> {
        let (at, origin) = (self.skim?, figure.origin?);
        Some(at.0.saturating_sub(origin.0) as f64 / TICKS_A_SECOND)
    }

    /// `figure` with the marks of the items to ring ringed, and the spectrum of the row pointed at here or, by its time,
    /// in another view; made anew only when one of them changed.
    pub(crate) fn marked(&mut self, figure: &Arc<Figure>) -> Arc<Marked> {
        self.row = self.skim.and_then(|at| figure.row_at(at)).or(self.row);
        if let Some((of, (items, row), marked)) = &self.drawn
            && Arc::ptr_eq(of, figure)
            && *items == self.ringed
            && *row == self.row
        {
            return Arc::clone(marked);
        }
        let marked = Arc::new(figure.marked_with(&self.ringed, self.row));
        self.drawn = Some((Arc::clone(figure), (self.ringed.clone(), self.row), Arc::clone(&marked)));
        marked
    }

    /// Tells the other views what is `read` on the chart: the first item of its mark, and its time where time runs
    /// across.
    pub(crate) fn point(&mut self, chart: (&Figure, &Marked), read: Option<&Hit>, is_on_time: bool) {
        let row = read.and_then(|hit| {
            let (at, row) = chart.1.own(hit);
            chart.0.row_of(at, row?)
        });
        self.row = row.or(self.row);
        let Some(view) = &mut self.view else { return };
        let item = read.and_then(|hit| first(chart, hit)).map(|(item, _)| item);
        // a distribution beside the first pane has no time across
        let on_time = read.filter(|hit| is_on_time && hit.pane == 0).and_then(|hit| time_of(chart.0, hit));
        let at = on_time.or_else(|| Some(read.and_then(|hit| moment(chart, hit))?.1.start()));
        if item != self.told {
            view.set_hover(item);
            self.told = item;
        }
        let own = view.id();
        let told = view.context().get().1.skim.filter(|skim| skim.by == Some(own)).map(|skim| skim.at);
        if told != at {
            view.set_skim(at);
        }
    }

    /// Selects the items of the mark at `hit` on the timeline, or the stretch of samples it is of, and moves its window to the first where that does not
    /// show.
    pub(crate) fn select(&mut self, captures: &Captures, (figure, marked): (&Figure, &Marked), hit: &Hit) {
        let Some(view) = &mut self.view else { return };
        let (at, Some(row)) = marked.own(hit) else { return };
        let items = figure.items(at, row);
        let start = match (items.first(), figure.moment(at, row)) {
            (Some(first), _) => start_of(captures, *first),
            (None, Some((_, span))) => Some(span.start()),
            (None, None) => return,
        };
        let clock = captures.clock();
        view.push(|shared| {
            match (items.first(), figure.moment(at, row)) {
                (Some(first), _) if items.len() > SELECTED_MAX => {
                    let ordinals = items.iter().filter(|item| item.track == first.track).map(|item| item.ordinal);
                    shared.highlight = Some(Highlight::new((first.run, first.track), ordinals.collect()));
                }
                (None, Some((track, span))) => shared.selection = Selection::range_on(span, [track]),
                _ => shared.selection = Selection::new(items.iter().copied(), None),
            }
            if let (Some(window), Some(start)) = (shared.window, start) {
                shared.window = Some(showing(window, clock, start));
            }
        });
        // a push of its own is not told back: a stretch selected from the chart is not the chart's next span
        let shared = view.context().get().1;
        self.span = shared.selection.range();
        self.ringed = shared.selection.items().to_vec();
    }
}

/// `window`, moved to have `at` in its middle where it does not show it.
fn showing(window: Window, clock: &Clock, at: Tick) -> Window {
    let Ok(offset) = window.offset_of(clock, at) else { return window };
    let (from, to) = (window.start().get(), window.end().get());
    if (from..to).contains(&offset.get()) {
        return window;
    }
    let start = FloatSecs::of(offset.get() - window.span().get() / 2.0);
    Window::new(window.anchor(), start, window.span()).unwrap_or(window)
}

/// The first item of the mark at `hit`, and how many it leads to.
fn first((figure, marked): (&Figure, &Marked), hit: &Hit) -> Option<(ItemRef, usize)> {
    let (at, row) = marked.own(hit);
    figure.first(at, row?)
}

/// The track and the stretch of samples of the mark at `hit`.
fn moment((figure, marked): (&Figure, &Marked), hit: &Hit) -> Option<(TrackId, TickSpan)> {
    let (at, row) = marked.own(hit);
    figure.moment(at, row?)
}

/// The session time under `hit` on a chart with time across.
fn time_of(figure: &Figure, hit: &Hit) -> Option<Tick> {
    #[expect(clippy::cast_possible_truncation, reason = "a time on the axis lies within the recording")]
    let ticks = (hit.values[0] * TICKS_A_SECOND).round() as i64;
    Some(Tick(figure.origin?.0.saturating_add(ticks)))
}

/// Says on `card` what a click on the mark at `hit` does; a ring is called as the mark it rings.
pub(crate) fn card(chart: (&Figure, &Marked), hit: &Hit, (card, is_linked): (&mut Card, bool)) {
    let ([pane, layer], _) = chart.1.own(hit);
    if let Some(layer) = chart.0.chart.panes.get(pane).and_then(|pane| pane.layers.get(layer)) {
        card.title.clone_from(&layer.name);
    }
    let items = first(chart, hit).map(|(_, items)| items);
    let samples = moment(chart, hit).map(|_| 0);
    card.click = items.or(samples).filter(|_| is_linked).map(|items| match items {
        0 => "Select its samples on the timeline".to_owned(),
        1 => "Select its item on the timeline".to_owned(),
        2..=SELECTED_MAX => format!("Select its {items} items on the timeline"),
        _ => format!("Highlight its {items} items on the timeline"),
    });
}
