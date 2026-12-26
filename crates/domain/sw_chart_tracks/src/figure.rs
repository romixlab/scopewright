//! A computed chart, and the items its marks lead to.

use eventfull_chart_inputs::ItemAt;
use eventfull_core::ItemRef;
use std::collections::{BTreeSet, HashMap};
use sw_api_types::{RunId, TrackId};
use sw_capture::{Tick, TickSpan};
use ve_chart::{Chart, Hit, Layer, Look, Mark, Role, Series, Symbol};

/// Most marks of selected items ringed in one layer: past them the chart is all rings.
const RINGED_MAX: usize = 1_000;

/// A chart of tracks, computed.
///
/// Whatever makes marks on scales can make one: a kind of this crate, or a module that sends its marks.
#[derive(Clone, Debug)]
pub struct Figure {
    /// The chart. Its notes say what it assumes and what it leaves out.
    pub chart: Chart,
    /// The run its items are of.
    pub run: RunId,
    /// Where its time 0 lies on the session's; `None` for a chart without a time.
    pub origin: Option<Tick>,
    /// What was read of it, as JSON: the values an agent takes in place of the picture.
    pub read: serde_json::Value,
    /// The items its rows lead to, per pane and layer.
    pub leads: HashMap<[usize; 2], Lead>,
    /// The stretches of samples its rows lead to, per pane and layer: samples are no items.
    pub moments: HashMap<[usize; 2], Moments>,
    /// Whether samples were read, not items.
    pub is_of_samples: bool,
}

/// The stretches of a track that the rows of a layer lead to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Moments {
    /// The track.
    pub track: TrackId,
    /// The stretch of each row, on the session's time.
    pub spans: Vec<TickSpan>,
}

/// The items the rows of a layer lead to.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Lead {
    /// Where the items of each row end in [Self::items].
    ends: Vec<usize>,
    items: Vec<ItemAt>,
    /// The places of [Self::items] in the order of their track and number: a selected item is found without a walk
    /// through a million.
    order: Vec<usize>,
}

impl Lead {
    /// The items of each of `rows`.
    pub fn new(rows: impl IntoIterator<Item = Vec<ItemAt>>) -> Self {
        let mut lead = Self::default();
        for row in rows {
            lead.items.extend(row);
            lead.ends.push(lead.items.len());
        }
        lead.order = (0..lead.items.len()).collect();
        lead.order.sort_by_key(|at| key(lead.items[*at]));
        lead
    }

    /// The items of `row`; none for one it lacks.
    fn row(&self, row: usize) -> &[ItemAt] {
        let from = row.checked_sub(1).and_then(|before| self.ends.get(before)).copied().unwrap_or(0);
        self.ends.get(row).and_then(|end| self.items.get(from..*end)).unwrap_or_default()
    }

    /// The rows that lead to one of `items`, [RINGED_MAX] at most.
    fn rows_of(&self, items: &BTreeSet<(TrackId, u64)>) -> Vec<usize> {
        let mut rows = BTreeSet::new();
        for item in items {
            let from = self.order.partition_point(|at| key(self.items[*at]) < *item);
            let same = self.order.iter().skip(from).take_while(|at| key(self.items[**at]) == *item);
            for at in same {
                rows.insert(self.ends.partition_point(|end| end <= at));
                if rows.len() >= RINGED_MAX {
                    return rows.into_iter().collect();
                }
            }
        }
        rows.into_iter().collect()
    }
}

/// What names an item in a run.
fn key(item: ItemAt) -> (TrackId, u64) {
    (item.track, item.ordinal)
}

/// A chart with the marks of the selected items ringed.
#[derive(Clone, Debug)]
pub struct Marked {
    /// The chart with the rings, each a layer after the figure's own.
    pub chart: Chart,
    /// Of each added layer, by pane and layer, the layer and the rows it rings.
    rings: HashMap<[usize; 2], (usize, Vec<usize>)>,
}

impl Marked {
    /// The pane, layer and row of the figure that `hit` on this chart means.
    pub fn own(&self, hit: &Hit) -> ([usize; 2], Option<usize>) {
        match self.rings.get(&[hit.pane, hit.layer]) {
            Some((layer, rows)) => ([hit.pane, *layer], hit.row.and_then(|row| rows.get(row)).copied()),
            None => ([hit.pane, hit.layer], hit.row),
        }
    }
}

impl Figure {
    /// The items the mark at `row` of layer `at` (pane, layer) leads to; none for one that stands for no item.
    pub fn items(&self, at: [usize; 2], row: usize) -> Vec<ItemRef> {
        let items = self.leads.get(&at).map(|lead| lead.row(row)).unwrap_or_default();
        items
            .iter()
            .map(|item| ItemRef { run: self.run, track: item.track, ordinal: item.ordinal })
            .collect()
    }

    /// The first item the mark at `row` of layer `at` leads to, and how many it leads to.
    pub fn first(&self, at: [usize; 2], row: usize) -> Option<(ItemRef, usize)> {
        let items = self.leads.get(&at)?.row(row);
        let item = items.first()?;
        Some((ItemRef { run: self.run, track: item.track, ordinal: item.ordinal }, items.len()))
    }

    /// The track and the stretch of it that the mark at `row` of layer `at` leads to; `None` for one that leads to items or
    /// to nothing.
    pub fn moment(&self, at: [usize; 2], row: usize) -> Option<(TrackId, TickSpan)> {
        let moments = self.moments.get(&at)?;
        Some((moments.track, *moments.spans.get(row)?))
    }

    /// The chart with the marks that lead to one of `selected` ringed.
    pub fn marked(&self, selected: &[ItemRef]) -> Marked {
        let own = selected.iter().filter(|item| item.run == self.run);
        let items: BTreeSet<(TrackId, u64)> = own.map(|item| (item.track, item.ordinal)).collect();
        let mut marked = Marked { chart: self.chart.clone(), rings: HashMap::new() };
        if items.is_empty() {
            return marked;
        }
        for (at, pane) in marked.chart.panes.iter_mut().enumerate() {
            for layer in 0..pane.layers.len() {
                let Some(lead) = self.leads.get(&[at, layer]) else { continue };
                let rows = lead.rows_of(&items);
                if let Some(ring) = ring(&pane.layers[layer], &rows) {
                    marked.rings.insert([at, pane.layers.len()], (layer, rows));
                    pane.layers.push(ring);
                }
            }
        }
        marked
    }
}

/// A layer that shows `rows` of `layer` as selected; `None` for no rows, or marks that others stand for.
fn ring(layer: &Layer, rows: &[usize]) -> Option<Layer> {
    if rows.is_empty() {
        return None;
    }
    let look = Look::role(Role::Busy).width(3.0).size(11.0).symbol(Symbol::Ring).unnamed();
    let mark = match &layer.mark {
        Mark::Arrows(arrows) => Mark::Arrows(rows.iter().filter_map(|row| arrows.get(*row).copied()).collect()),
        // of a line the points are ringed
        Mark::Points(points) | Mark::Line(points) => {
            let (x, y): (Vec<f64>, Vec<f64>) = rows.iter().map(|row| points.point(*row)).map(|[x, y]| (x, y)).unzip();
            Mark::Points(Series::new(x, y).ok()?)
        }
        Mark::Bars { bins, .. } => {
            let corners = rows.iter().filter_map(|row| {
                let ([from, to], height) = bins.bin(*row)?;
                let base = bins.base(*row);
                Some([[from, base], [to, base + height]])
            });
            Mark::Boxes(corners.collect::<Vec<_>>().into())
        }
        // names and waits stand at marks that are ringed themselves
        _ => return None,
    };
    Some(Layer::new("selected", mark, look).over())
}
