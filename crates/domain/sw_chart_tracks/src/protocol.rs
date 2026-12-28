//! The charts of messages and of a bus.

use crate::figure::{Figure, Lead};
use crate::place::{origin_note, placed};
use crate::preset::Preset;
use crate::{NoChart, Settings};
use eventfull_chart_inputs::{AnswerTime, Bus, Exchange, ItemAt, Message};
use serde_json::{Value, json};
use std::collections::HashMap;
use sw_api_types::{RunId, TrackId};
use sw_capture::{Tick, Ticks};
use ve_chart::{Chart, Layer, Mark};
use ve_chart_kinds::protocol::{self as kinds, AnswerTimes, BusLoad, Ladder, Pauses, To};

/// Columns of a ladder of frames at most: past them their names have no room.
const SENDERS_MAX: usize = 16;
/// Rows of a table in the values read at most.
const ROWS_MAX: usize = 50;

/// The run of the items, and the ticks from their clock to the session's.
pub(crate) type Place = (RunId, Ticks);

/// What the lanes say of the items.
pub(crate) trait Words {
    /// What `item` is called; `None` where the reader has its name.
    fn name(&mut self, item: ItemAt) -> Result<Option<String>, NoChart>;
    /// The partner `said` as its lane writes it.
    fn partner(&self, said: String) -> String;
    /// What the chart assumes of such items.
    fn notes(&self) -> Vec<String>;
}

/// Messages read, and what is left out of them.
pub(crate) struct Said {
    pub(crate) exchange: Exchange,
    notes: Vec<String>,
}

impl Said {
    pub(crate) fn of(exchange: Exchange) -> Self {
        Self { exchange, notes: Vec::new() }
    }

    /// The frames of a bus as messages to all, from the senders that send most.
    pub(crate) fn to_all(bus: Bus, track: TrackId) -> Self {
        let mut counts = vec![0_usize; bus.owners.len()];
        for frame in &bus.frames {
            counts[frame.owner] += 1;
        }
        let mut busiest: Vec<usize> = (0..bus.owners.len()).collect();
        busiest.sort_by_key(|owner| (core::cmp::Reverse(counts[*owner]), *owner));
        let rest = busiest.split_off(busiest.len().min(SENDERS_MAX));
        busiest.sort_by(|a, b| bus.owners[*a].len().cmp(&bus.owners[*b].len()).then_with(|| bus.owners[*a].cmp(&bus.owners[*b])));
        let column: HashMap<usize, usize> = busiest.iter().enumerate().map(|(column, owner)| (*owner, column)).collect();
        let kept = bus.frames.iter().filter_map(|frame| {
            Some(Message {
                from: *column.get(&frame.owner)?,
                to: None,
                span: frame.span,
                name: String::new(),
                asks: false,
                answers: None,
                repeats: None,
                fault: None,
                item: ItemAt { track, ordinal: frame.ordinal },
            })
        });
        let mut messages: Vec<Message> = kept.collect();
        let left = messages.len().saturating_sub(kinds::MESSAGES_MAX);
        messages.truncate(kinds::MESSAGES_MAX);
        let mut notes = Vec::new();
        if !rest.is_empty() {
            let frames: usize = rest.iter().map(|owner| counts[*owner]).sum();
            let (senders, others) = (busiest.len(), rest.len());
            notes.push(format!(
                "The {senders} senders with the most frames are drawn: {others} others with {frames} frames are left out."
            ));
        }
        Self {
            exchange: Exchange {
                origin: bus.origin,
                partners: busiest.iter().map(|owner| bus.owners[*owner].clone()).collect(),
                messages,
                left: bus.left + left as u64,
                unread: bus.unread,
            },
            notes,
        }
    }

    /// What the chart says of its time and of what is left out.
    fn told(&self, origin: Tick) -> Vec<String> {
        let mut notes = vec![origin_note(origin)];
        notes.extend(self.notes.iter().cloned());
        notes.extend(left_out(self.exchange.messages.len(), (self.exchange.left, self.exchange.unread)));
        notes
    }
}

/// The notes of items past the limit and of items that hold no partner.
fn left_out(drawn: usize, (left, unread): (u64, u64)) -> Vec<String> {
    let mut notes = Vec::new();
    if left > 0 {
        notes.push(format!(
            "The first {drawn} are drawn, and {left} more start later: select a shorter span to see them."
        ));
    }
    if unread > 0 {
        notes.push(format!("{unread} items that name no sender, or the same sender and receiver, are left out."));
    }
    notes
}

/// The ladder of `said`.
pub(crate) fn ladder(mut said: Said, settings: &Settings, ((run, shift), words): (Place, &mut dyn Words)) -> Result<Figure, NoChart> {
    let origin = placed(said.exchange.origin, shift);
    let notes = [said.told(origin), words.notes()].concat();
    let exchange = &mut said.exchange;
    if exchange.messages.is_empty() {
        return Err(NoChart::Empty);
    }
    for message in &mut exchange.messages {
        let Some(name) = words.name(message.item)? else { continue };
        // the line of a lane ends with what went wrong, in better words than the item's own field
        match name.split_once(": ").filter(|_| message.fault.is_some()) {
            Some((name, fault)) => (message.name, message.fault) = (name.to_owned(), Some(fault.to_owned())),
            None => message.name = name,
        }
    }
    let mut partners: Vec<String> = exchange.partners.iter().map(|partner| words.partner(partner.clone())).collect();
    if partners.len() == 1 {
        partners.push("others".to_owned());
    }
    let messages: Vec<kinds::Message> = exchange.messages.iter().map(drawn).collect();
    let mut ladder = Ladder::new(partners.clone(), messages);
    ladder.limit = settings.limit;
    ladder.pauses = match settings.pause {
        Some(length) => Pauses::Longer(length),
        None if settings.keep_pauses => Pauses::Kept,
        None => Pauses::Usual,
    };
    let (chart, got) = ladder.draw()?;
    let item = |row: usize| exchange.messages.get(row).map(|message| message.item);
    let layers = got.rows.iter().enumerate();
    let leads = layers.map(|(layer, rows)| ([0, layer], Lead::new(rows.iter().map(|row| item(*row).into_iter().collect()))));
    let list = |rows: &[usize]| -> Vec<Value> { rows.iter().take(ROWS_MAX).filter_map(|row| message_json(exchange, *row)).collect() };
    let answers = got.answers.iter().take(ROWS_MAX).map(|answer| {
        json!({ "asked": message_json(exchange, answer.asked), "answered": message_json(exchange, answer.answered), "wait_s": answer.wait.ok() })
    });
    let read = json!({
        "partners": partners,
        "messages": exchange.messages.len(),
        "answers": got.answers.len(),
        "answers_over_limit": got.late.len(),
        "without_answer": got.unanswered.len(),
        "tries": got.tries.len(),
        "went_wrong": got.faults.len(),
        "silences_folded": got.pauses.len(),
        "first_answers": answers.collect::<Vec<_>>(),
        "first_without_answer": list(&got.unanswered),
        "first_went_wrong": list(&got.faults),
    });
    Ok(Figure {
        chart: noted(chart, notes),
        run: Some(run),
        origin: Some(origin),
        read,
        leads: leads.collect(),
        moments: HashMap::new(),
        rows: None,
        sweep: None,
        is_of_samples: false,
    })
}

/// `message` as the kind takes it.
fn drawn(message: &Message) -> kinds::Message {
    let to = message.to.map_or(To::All, To::One);
    let mut drawn = kinds::Message::new(message.from, to, message.span, message.name.as_str());
    drawn.asks = message.asks;
    drawn.answers = message.answers;
    drawn.repeats = message.repeats;
    drawn.fault = message.fault.clone();
    drawn
}

/// Message `row` in the values read.
fn message_json(exchange: &Exchange, row: usize) -> Option<Value> {
    let message = exchange.messages.get(row)?;
    Some(json!({
        "name": message.name,
        "at_s": message.span[0],
        "fault": message.fault,
        "track": message.item.track.0,
        "ordinal": message.item.ordinal,
    }))
}

/// `chart` with `notes` after its own.
pub(crate) fn noted(mut chart: Chart, notes: Vec<String>) -> Chart {
    chart.notes.extend(notes);
    chart
}

/// The times the answers of `said` took.
pub(crate) fn answer_times(said: Said, settings: &Settings, ((run, shift), words): (Place, &mut dyn Words)) -> Result<Figure, NoChart> {
    let origin = placed(said.exchange.origin, shift);
    let notes = [said.told(origin), words.notes()].concat();
    let exchange = &said.exchange;
    let answers: Vec<AnswerTime<'_>> = exchange.answer_times().collect();
    if answers.is_empty() {
        return Err(NoChart::Empty);
    }
    let mut taken: Vec<kinds::AnswerTime> = answers.iter().map(|a| kinds::AnswerTime::new(a.at, a.wait, a.name)).collect();
    // the slowest alone are named, so the words of no other item are read
    let mut slowest: Vec<usize> = (0..answers.len()).collect();
    slowest.sort_by(|a, b| answers[*b].wait.total_cmp(&answers[*a].wait));
    for row in slowest.into_iter().take(settings.named) {
        if let Some(name) = words.name(exchange.messages[answers[row].asked].item)? {
            taken[row].name = name;
        }
    }
    let mut times = AnswerTimes::new(taken)
        .unanswered(exchange.unanswered())
        .percentiles(settings.percentiles.clone())
        .named(settings.named);
    times.limit = settings.limit;
    let (chart, got) = times.draw()?;
    let items = |row: usize| [answers[row].asked, answers[row].answered].map(|message| exchange.messages[message].item).to_vec();
    let leads = answer_leads(&chart, (&answers, &got.slowest), items);
    let percentiles = got.percentiles.iter().map(|p| match &p.wait {
        Ok(wait) => json!({ "percent": p.percent, "wait_s": wait }),
        Err(why) => json!({ "percent": p.percent, "none": why.to_string() }),
    });
    let named = got.slowest.iter().take(ROWS_MAX).map(|row| {
        let asked = message_json(exchange, answers[*row].asked);
        json!({ "name": times.answers[*row].name, "at_s": answers[*row].at, "wait_s": answers[*row].wait, "asked": asked })
    });
    let read = json!({
        "answers": got.count,
        "without_answer": exchange.unanswered(),
        "shortest_s": got.range[0],
        "longest_s": got.range[1],
        "answers_over_limit": got.late,
        "percentiles": percentiles.collect::<Vec<_>>(),
        "slowest": named.collect::<Vec<_>>(),
    });
    Ok(Figure {
        chart: noted(chart, notes),
        run: Some(run),
        origin: Some(origin),
        read,
        leads,
        moments: HashMap::new(),
        rows: None,
        sweep: None,
        is_of_samples: false,
    })
}

/// What the marks of a chart of `answers` lead to: a bar to the answers it counts, a point to its question and answer.
fn answer_leads(
    chart: &Chart,
    (answers, slowest): (&[AnswerTime<'_>], &[usize]),
    items: impl Fn(usize) -> Vec<ItemAt>,
) -> HashMap<[usize; 2], Lead> {
    let mut leads = HashMap::new();
    for (pane, layer, one) in layers(chart) {
        let lead = match (&one.mark, one.name.as_str()) {
            (Mark::Bars { bins, .. }, _) => {
                let ends: Vec<f64> = (0..bins.len()).filter_map(|row| bins.bin(row)).map(|([_, to], _)| to).collect();
                let mut rows = vec![Vec::new(); ends.len()];
                for (at, answer) in answers.iter().enumerate() {
                    let bin = ends.partition_point(|end| *end <= answer.wait).min(ends.len().saturating_sub(1));
                    if let Some(row) = rows.get_mut(bin) {
                        row.extend(items(at));
                    }
                }
                Lead::new(rows)
            }
            (Mark::Points(_), "answers") => Lead::new((0..answers.len()).map(&items)),
            (Mark::Points(_), "slowest") => Lead::new(slowest.iter().map(|row| items(*row))),
            _ => continue,
        };
        leads.insert([pane, layer], lead);
    }
    leads
}

/// Each layer of `chart` with its pane and its place there.
fn layers(chart: &Chart) -> impl Iterator<Item = (usize, usize, &Layer)> {
    let panes = chart.panes.iter().enumerate();
    panes.flat_map(|(pane, one)| one.layers.iter().enumerate().map(move |(layer, one)| (pane, layer, one)))
}

/// The load that `bus` carries.
pub(crate) fn bus_load(
    (bus, track): (Bus, TrackId),
    (settings, preset): (&Settings, Option<Preset>),
    (run, shift): Place,
) -> Result<Figure, NoChart> {
    if bus.frames.is_empty() || bus.span[1] <= bus.span[0] {
        return Err(NoChart::Empty);
    }
    let origin = placed(bus.origin, shift);
    let owners: Vec<String> = bus
        .owners
        .iter()
        .cloned()
        .map(|owner| preset.map_or(owner.clone(), |preset| preset.partner(owner)))
        .collect();
    let frames = bus.frames.iter().map(|frame| kinds::Frame { span: frame.span, owner: frame.owner });
    let mut load = BusLoad::new(owners, frames.collect(), bus.span);
    load.window = settings.window;
    let (chart, got) = load.draw()?;
    let mut notes = vec![origin_note(origin)];
    notes.push("Stretches without a recording are not known here: they count as free time.".to_owned());
    notes.extend(left_out(bus.frames.len(), (bus.left, bus.unread)));
    let rank: HashMap<usize, usize> = got.owners.iter().enumerate().map(|(rank, owner)| (owner.owner, rank)).collect();
    let leads = load_leads(&chart, (&bus, track), &rank);
    let owned = got
        .owners
        .iter()
        .take(ROWS_MAX)
        .map(|owner| json!({ "name": load.owners.get(owner.owner), "frames": owner.frames, "share": owner.share }));
    let read = json!({
        "frames": bus.frames.len(),
        "watched_s": bus.span[1] - bus.span[0],
        "taken": got.mean,
        "free": got.free,
        "window_s": got.window,
        "peak": got.peak.map(|peak| json!({ "share": peak.share, "from_s": peak.span[0], "to_s": peak.span[1] })),
        "two_at_once_s": got.overlap,
        "owners": owned.collect::<Vec<_>>(),
    });
    Ok(Figure {
        chart: noted(chart, notes),
        run: Some(run),
        origin: Some(origin),
        read,
        leads,
        moments: HashMap::new(),
        rows: None,
        sweep: None,
        is_of_samples: false,
    })
}

/// What the bars of a load lead to: the frames of their owner in their window. The owners past the named ones share the
/// last bar.
fn load_leads(chart: &Chart, (bus, track): (&Bus, TrackId), rank: &HashMap<usize, usize>) -> HashMap<[usize; 2], Lead> {
    let bars = layers(chart).filter_map(|(pane, layer, one)| match &one.mark {
        Mark::Bars { bins, .. } => Some(([pane, layer], bins)),
        _ => None,
    });
    let bars: Vec<_> = bars.collect();
    let Some((_, first)) = bars.first() else { return HashMap::new() };
    let ends: Vec<f64> = (0..first.len()).filter_map(|row| first.bin(row)).map(|([_, to], _)| to).collect();
    let mut rows = vec![vec![Vec::new(); ends.len()]; bars.len()];
    for frame in &bus.frames {
        let bar = rank.get(&frame.owner).copied().unwrap_or(0).min(bars.len() - 1);
        let from = ends.partition_point(|end| *end <= frame.span[0]);
        let to = ends.partition_point(|end| *end < frame.span[1]).min(ends.len().saturating_sub(1));
        for window in from..=to {
            if let Some(row) = rows[bar].get_mut(window) {
                row.push(ItemAt { track, ordinal: frame.ordinal });
            }
        }
    }
    bars.iter().zip(rows).map(|((at, _), rows)| (*at, Lead::new(rows))).collect()
}
