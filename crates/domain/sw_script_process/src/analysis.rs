//! An analysis: the app reads the series for its process, and takes the tracks it makes within their limits.

use crate::child::{Child, Ends, TICK, garbled, hangs};
use crate::convert::{flat, value};
use crate::words::{cut, nanos, read_fault, read_within, within};
use core::cell::Cell;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};
use sw_api_types::SessionTime;
use sw_items::script::{FieldValueOwned, ScriptFieldOwned, ScriptItemOwned};
use sw_link::script::{AnswerOwned, AskOwned, Crossing, EDGES_MAX, FromScriptOwned, HoldsOwned, PurposeOwned, Summary, ToScriptOwned};
use sw_script::analysis::{MADE_MAX, TRACKS_MAX};
use sw_script::{Fault, FaultKind, Go, Limits, MadeData, MadeTrack, Samples, Spread, Steps, Value};
use ww_api::prelude::MaxLen;
use ww_si::Millis;

/// Longest the settings of an analysis may take: a command waits for them, and nobody can stop it.
const SETTINGS_MAX: Millis<u32> = Millis::new(10_000);

type GoOn = Arc<dyn Fn() -> Go + Send + Sync>;

fn limit(message: String) -> Fault {
    Fault { kind: FaultKind::Limit, at: None, message }
}

/// Runs the analysis `text` over `input` in a process of `program`.
pub(crate) fn analyse(
    program: Option<&Path>,
    text: &str,
    (input, settings): (&dyn Samples, &Value),
    limits: &Limits,
    go: &GoOn,
) -> Result<Vec<MadeTrack>, Fault> {
    let settings = flat(settings).map_err(|error| limit(error.to_string()))?;
    let purpose = PurposeOwned::Analysis { settings, unit: cut(input.unit()) };
    let mut child = Child::start(program, (text, limits, purpose), || {})?;
    let mut ends = Ends::default();
    let mut made = Made::new(limits.memory_max.get());
    let reads = Reads {
        input,
        go,
        steps: Cell::new(0),
        steps_max: limits.of_an_analysis().steps_max.get(),
    };
    loop {
        match child.hear(TICK)? {
            Some(FromScriptOwned::Ended { fault }) => return fault.map_or_else(|| Ok(made.end()), |fault| Err(read_fault(fault))),
            Some(said) => heard(said, &mut child, &reads, &mut made)?,
            None => {}
        }
        end_when_told(&mut child, &mut ends, go)?;
    }
}

/// Answers what the process asks of the series, and takes what it `made`.
fn heard(said: FromScriptOwned, child: &mut Child, reads: &Reads<'_>, made: &mut Made) -> Result<(), Fault> {
    match said {
        FromScriptOwned::Ready => Ok(()),
        FromScriptOwned::Ask { ask, .. } => {
            let answer = reads.answer(&ask).ok_or_else(|| garbled("an analysis does not ask that"))?;
            child.say(&ToScriptOwned::Answer { answer })
        }
        said => made.take(said),
    }
}

/// Tells the script to end once `go` says so, and ends its process when it does not.
fn end_when_told(child: &mut Child, ends: &mut Ends, go: &GoOn) -> Result<(), Fault> {
    if go() == Go::End {
        ends.tell(child, false)?;
    }
    // it was stopped, however it took that
    if ends.is_late() {
        Err(Fault { kind: FaultKind::Stopped, ..hangs() })
    } else {
        Ok(())
    }
}

/// The settings the analysis `text` names.
pub(crate) fn settings(program: Option<&Path>, text: &str, limits: &Limits, go: &GoOn) -> Result<Value, Fault> {
    let mut child = Child::start(program, (text, limits, PurposeOwned::Settings), || {})?;
    let mut ends = Ends::default();
    let mut named = Value::Unit;
    let until = Instant::now() + Duration::from(SETTINGS_MAX);
    loop {
        match child.hear(TICK)? {
            Some(FromScriptOwned::Ended { fault }) => return fault.map_or(Ok(named), |fault| Err(read_fault(fault))),
            Some(FromScriptOwned::Settings { settings }) => named = value(settings).map_err(garbled)?,
            Some(FromScriptOwned::Ready) | None => {}
            Some(_) => return Err(garbled("the settings of an analysis do not say that")),
        }
        end_when_told(&mut child, &mut ends, go)?;
        if Instant::now() > until {
            return Err(limit(format!("the settings took longer than {:?}", Duration::from(SETTINGS_MAX))));
        }
    }
}

/// Reads the series, and counts that as steps of the script.
struct Reads<'r> {
    input: &'r dyn Samples,
    go: &'r GoOn,
    steps: Cell<u64>,
    steps_max: u64,
}

impl Reads<'_> {
    fn spend(&self, steps: Steps) -> bool {
        self.steps.set(self.steps.get().saturating_add(steps.get()));
        self.steps.get() <= self.steps_max && (self.go)() == Go::On
    }

    /// The answer to `ask`; `None` for one no analysis asks. Once the script read too much it is stopped here, and the
    /// process says so at the place in the text.
    fn answer(&self, ask: &AskOwned) -> Option<AnswerOwned> {
        let spend = |steps: Steps| self.spend(steps);
        let answer = match ask {
            AskOwned::Span => AnswerOwned::Span { span: self.input.span().map(within) },
            AskOwned::Summary { within } => {
                let (from, to) = read_within(*within);
                let stats = self.input.stats(from, to, &spend);
                AnswerOwned::Summary {
                    summary: stats.map(|stats| Summary {
                        min: stats.min,
                        max: stats.max,
                        mean: stats.mean,
                        count: stats.count,
                        deviation: stats.deviation,
                    }),
                }
            }
            AskOwned::Crossings { within, level, most } => {
                let most = usize::try_from(most.get()).unwrap_or(usize::MAX).min(EDGES_MAX);
                let mut edges = self.input.edges(read_within(*within), *level, most, &spend);
                edges.truncate(EDGES_MAX);
                let crossings = edges.iter().map(|edge| Crossing { at: nanos(edge.at), is_rising: edge.rising }).collect();
                AnswerOwned::Crossings {
                    crossings: MaxLen::new(crossings).unwrap_or_else(|_| unreachable!("it was cut to that")),
                }
            }
            _ => return None,
        };
        Some(if spend(Steps::new(0)) { answer } else { AnswerOwned::Stopped })
    }
}

/// The tracks made so far.
pub(crate) struct Made {
    tracks: Vec<MadeTrack>,
    /// What they take, and at most may.
    bytes: u64,
    bytes_max: u64,
}

impl Made {
    pub(crate) fn new(bytes_max: u64) -> Self {
        Self { tracks: Vec::new(), bytes: 0, bytes_max }
    }

    /// Takes a track, or what is on the last one.
    ///
    /// # Errors
    ///
    /// The fault of a script that makes too much, or of a process that says something else.
    pub(crate) fn take(&mut self, said: FromScriptOwned) -> Result<(), Fault> {
        match said {
            FromScriptOwned::Track { name, holds } => self.begin(name.into_inner(), holds),
            FromScriptOwned::Points { points } => {
                self.pay(points.len().saturating_mul(size_of::<(SessionTime, f64)>()))?;
                let Some(MadeTrack { data: MadeData::Series { points: held, .. }, .. }) = self.tracks.last_mut() else {
                    return Err(garbled("values come without a series"));
                };
                held.extend(points.iter().map(|point| (SessionTime::new(point.at), point.value)));
                full(held.len())
            }
            FromScriptOwned::Spreads { spreads } => {
                self.pay(spreads.len().saturating_mul(size_of::<Spread>()))?;
                let Some(MadeTrack { data: MadeData::Series { spread: held, .. }, .. }) = self.tracks.last_mut() else {
                    return Err(garbled("spreads come without a series"));
                };
                held.extend(spreads.iter().map(|spread| Spread {
                    at: SessionTime::new(spread.at),
                    mean: spread.mean,
                    deviation: spread.deviation,
                }));
                full(held.len())
            }
            FromScriptOwned::Items { items } => {
                self.pay(items.iter().map(|made| weight(&made.item)).sum())?;
                let Some(MadeTrack { data: MadeData::Items(held), .. }) = self.tracks.last_mut() else {
                    return Err(garbled("items come without a track of items"));
                };
                if items.iter().any(|made| made.within.to.get() < made.within.from.get()) {
                    return Err(garbled("an item ends before it starts"));
                }
                held.extend(items.into_inner().into_iter().map(|made| (read_within(made.within), made.item)));
                full(held.len())
            }
            _ => Err(garbled("an analysis does not say that")),
        }
    }

    fn begin(&mut self, name: String, holds: HoldsOwned) -> Result<(), Fault> {
        if self.tracks.len() >= TRACKS_MAX {
            return Err(limit(format!("an analysis makes at most {TRACKS_MAX} tracks")));
        }
        if self.tracks.iter().any(|track| track.name == name) {
            return Err(garbled("a track is made twice"));
        }
        let data = match holds {
            HoldsOwned::Series { unit } => MadeData::Series {
                unit: unit.into_inner(),
                points: Vec::new(),
                spread: Vec::new(),
            },
            HoldsOwned::Items => MadeData::Items(Vec::new()),
            HoldsOwned::Unknown(_) => return Err(garbled("a track holds something unknown")),
        };
        self.tracks.push(MadeTrack { name, data });
        Ok(())
    }

    /// Counts `bytes` more before they are kept.
    fn pay(&mut self, bytes: usize) -> Result<(), Fault> {
        self.bytes = self.bytes.saturating_add(u64::try_from(bytes).unwrap_or(u64::MAX));
        if self.bytes > self.bytes_max {
            return Err(limit(format!("the tracks of an analysis take at most {} bytes", self.bytes_max)));
        }
        Ok(())
    }

    /// The tracks, each in time order: the process says they are, which is not taken on trust.
    fn end(mut self) -> Vec<MadeTrack> {
        for track in &mut self.tracks {
            match &mut track.data {
                MadeData::Series { points, spread, .. } => {
                    points.sort_by_key(|(at, _)| at.raw());
                    spread.sort_by_key(|spread| spread.at.raw());
                }
                MadeData::Items(items) => items.sort_by_key(|((from, _), _)| from.raw()),
            }
        }
        self.tracks
    }
}

/// An error for a track with more than [MADE_MAX] on it.
fn full(held: usize) -> Result<(), Fault> {
    if held > MADE_MAX {
        return Err(limit(format!("a track holds at most {MADE_MAX} values")));
    }
    Ok(())
}

/// What an item takes, about.
fn weight(item: &ScriptItemOwned) -> usize {
    let field = |field: &ScriptFieldOwned| {
        let text = match &field.value {
            FieldValueOwned::Text(text) => text.len(),
            _ => 0,
        };
        size_of::<ScriptFieldOwned>() + field.name.len() + text
    };
    let fields: usize = item.values.iter().map(field).sum();
    size_of::<((SessionTime, SessionTime), ScriptItemOwned)>() + item.title.len() + item.bytes.len() + fields
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_link::script::{Point, SpreadPoint};
    use ww_si::Nanos;

    fn track(name: &str) -> FromScriptOwned {
        FromScriptOwned::Track { name: cut(name), holds: HoldsOwned::Series { unit: cut("V") } }
    }

    fn points(times: &[i64]) -> FromScriptOwned {
        let points = times.iter().map(|at| Point { at: Nanos::new(*at), value: 1.0 }).collect();
        FromScriptOwned::Points { points: MaxLen::new(points).expect("they are few") }
    }

    fn spreads(times: &[i64]) -> FromScriptOwned {
        let of = |at: &i64| SpreadPoint { at: Nanos::new(*at), mean: 1.0, deviation: 0.5 };
        FromScriptOwned::Spreads {
            spreads: MaxLen::new(times.iter().map(of).collect()).expect("they are few"),
        }
    }

    #[test]
    fn what_a_process_makes_is_sorted_again() {
        let mut made = Made::new(1_000);
        for said in [track("a"), points(&[5, 1]), points(&[3]), spreads(&[5, 3])] {
            made.take(said).expect("it fits");
        }
        let MadeData::Series { points, spread, .. } = &made.end()[0].data else {
            panic!("a series")
        };
        assert_eq!(points.iter().map(|(at, _)| at.raw()).collect::<Vec<_>>(), [1, 3, 5]);
        assert_eq!(spread.iter().map(|spread| spread.at.raw()).collect::<Vec<_>>(), [3, 5]);
    }

    #[test]
    fn a_process_that_makes_too_much_or_nonsense_is_refused() {
        let kind = |said: Vec<FromScriptOwned>| {
            let mut made = Made::new(100);
            said.into_iter().find_map(|said| made.take(said).err()).map(|fault| fault.kind)
        };
        assert_eq!(kind(vec![track("a"), points(&[0; 6])]), None, "96 bytes");
        assert_eq!(kind(vec![track("a"), points(&[0; 6]), points(&[0])]), Some(FaultKind::Limit), "112 bytes");
        assert_eq!(kind((0..=TRACKS_MAX).map(|nth| track(&nth.to_string())).collect()), Some(FaultKind::Limit));
        assert_eq!(kind(vec![points(&[0])]), Some(FaultKind::Died), "no track");
        assert_eq!(kind(vec![spreads(&[0])]), Some(FaultKind::Died), "nor for these");
        assert_eq!(kind(vec![track("a"), track("a")]), Some(FaultKind::Died), "one track twice");
        assert_eq!(kind(vec![FromScriptOwned::Ready]), Some(FaultKind::Died));
    }
}
