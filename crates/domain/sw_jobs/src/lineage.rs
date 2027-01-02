//! What computes a result lane: the steps from a recording to it, as a check on the lane keeps them (SCR-13).
//!
//! The run of a result changes each time it is computed again; its track, which comes of the input's track, the kind and
//! the number of the lane, does not. So a lane is told by its track, and made again by [restore] from its steps.

use crate::heads;
use crate::kinds;
use crate::links::{Link, links};
use crate::offers::Known;
use crate::operator;
use crate::programmed;
use crate::recipes::Recipes;
use crate::scripted;
use crate::work::{Host, Reply};
use std::collections::BTreeMap;
use std::sync::Arc;
use sw_analyses_api::{AnalysisKind, ResultLane};
use sw_api_types::{ActorId, RunId, TrackId, TrackRef};
use sw_items::check_source::{CHECK_LANE_NAME_MAX, CHECK_STEPS_MAX, CheckSourceOwned, CheckStepOwned, made_by};
use sw_items::derived::{DerivedData, DerivedOwned};
use sw_session_api::JobId;
use ww_api::prelude::MaxLen;

/// A part of a result lane with what makes it.
#[derive(Debug, Clone)]
pub struct Made {
    /// The run and the track it shows.
    pub output: TrackRef,
    /// The recording it comes from, and the steps between.
    pub source: CheckSourceOwned,
    /// The jobs of these steps, those that ended included.
    pub jobs: Vec<JobId>,
}

/// A result lane as a command names it: its input, its kind and its number.
pub type Named = (TrackRef, AnalysisKind, ResultLane);

/// Every part of every result lane of `known` that comes from a recording, which `is_recorded` tells. A part whose steps
/// are not all there, or more than a check keeps, is left out.
pub fn made(known: &Known, recipes: &Recipes, is_recorded: impl Fn(RunId) -> bool) -> Vec<Made> {
    let links = links(known);
    let heads = heads::of(known, None).into_iter();
    let names: BTreeMap<TrackId, String> = heads.map(|head| (head.track, format!("{}, {}", head.title, head.text))).collect();
    let made = |link: &Link| {
        let (run, steps, jobs) = steps_to(link, (&links, recipes), &is_recorded)?;
        let name = names.get(&link.output.track).cloned().unwrap_or_else(|| link.kind.replace('_', " "));
        Some(Made {
            output: link.output,
            source: CheckSourceOwned {
                name: named_short(name),
                run,
                steps: MaxLen::new(steps).ok()?,
                removed: None,
            },
            jobs,
        })
    };
    links.iter().filter_map(made).collect()
}

/// The recording the part `last` comes from, the steps from there and their jobs.
fn steps_to(
    last: &Link,
    (links, recipes): (&[Link], &Recipes),
    is_recorded: &impl Fn(RunId) -> bool,
) -> Option<(RunId, Vec<CheckStepOwned>, Vec<JobId>)> {
    let (mut link, mut steps, mut jobs) = (last, Vec::new(), Vec::new());
    loop {
        let recipe = recipes.0.iter().find(|recipe| recipe.run == link.output.run)?;
        steps.push(CheckStepOwned {
            producer: recipe.producer.clone(),
            settings: MaxLen::new(settings_of(recipe)).ok()?,
            track: link.input.track,
        });
        jobs.extend(link.job);
        if is_recorded(link.input.run) {
            break;
        }
        // results that read each other in a ring end here too
        if steps.len() == CHECK_STEPS_MAX {
            return None;
        }
        link = links.iter().find(|other| other.output == link.input)?;
    }
    steps.reverse();
    Some((link.input.run, steps, jobs))
}

/// The settings of `recipe` without what changes while they stay the same: which text of its script or version of its
/// program ran last, which run of a second track was read.
fn settings_of(recipe: &DerivedOwned) -> Vec<u8> {
    let settings = recipe.settings.as_slice();
    let producer = recipe.producer.as_str();
    let without = if producer == scripted::KIND.producer {
        scripted::without_revision(settings)
    } else if producer == programmed::KIND.producer {
        programmed::without_version(settings)
    } else if producer == operator::COMPUTED {
        operator::without_runs(settings)
    } else {
        None
    };
    without.unwrap_or_else(|| settings.to_vec())
}

/// `name`, cut to what a check keeps.
fn named_short(mut name: String) -> MaxLen<String, CHECK_LANE_NAME_MAX> {
    name.truncate(name.floor_char_boundary(CHECK_LANE_NAME_MAX));
    MaxLen::new(name).expect("cut to CHECK_LANE_NAME_MAX")
}

/// Computes the steps of `source` that `known` lacks again, as jobs of `actor`, up to the lane `lane`; each on the lane it
/// had. Those that are there stay as they are.
///
/// # Errors
///
/// What the begin of the first step that did not start answers.
pub fn restore<H: Host>(session: (&Arc<H>, ActorId), known: &Known, (lane, source): (TrackId, &CheckSourceOwned)) -> Reply<()> {
    let lacking = lacking(&links(known), (lane, source));
    if lacking.is_empty() {
        return Ok(());
    }
    let anew = Recipes(lacking).run(session, |_| false);
    kinds::fill(session.0, session.1);
    anew.refused.into_iter().next().map_or(Ok(()), |(_, error)| Err(error))
}

/// The recipes of the steps of `source` from the first that `links` lack on, the runs they write named by their place.
fn lacking(links: &[Link], (lane, source): (TrackId, &CheckSourceOwned)) -> Vec<DerivedOwned> {
    let mut run = source.run;
    let mut there = 0;
    for (at, step) in source.steps.iter().enumerate() {
        let input = TrackRef { run, track: step.track };
        let makes = made_by(source, lane, at);
        let Some(link) = links.iter().find(|link| link.input == input && link.output.track == makes) else {
            break;
        };
        run = link.output.run;
        there = at + 1;
    }
    let mut recipes = Vec::new();
    for (nonce, step) in (1..).zip(source.steps.iter().skip(there)) {
        let written = RunId { record: [0; 16], nonce };
        recipes.push(DerivedOwned {
            producer: step.producer.clone(),
            settings: step.settings.clone(),
            input_run: run,
            input_track: step.track,
            run: written,
            data: DerivedData::NotSaved,
        });
        run = written;
    }
    recipes
}

/// Every track of every result lane of `known`, with the lane.
fn all(known: &Known) -> Vec<(Named, TrackId)> {
    let spectrograms = known.spectrograms.iter().map(|s| ((s.input, AnalysisKind::Spectrogram, s.lane), s.output.track));
    let bursts = known.bursts.iter().map(|b| ((b.input, AnalysisKind::Bursts, b.lane), b.output.track));
    let rates = known.rates.iter().map(|r| ((r.input, AnalysisKind::Rate, r.lane), r.output.track));
    let filters = known.filters.iter().map(|f| ((f.input, AnalysisKind::Filter, f.lane), f.output.track));
    let heat_maps = known.heat_maps.iter().map(|h| ((h.input, AnalysisKind::HeatMap, h.lane), h.output.track));
    let packets = known.packets.iter().map(|p| ((p.input, AnalysisKind::Packets, p.lane), p.output.track));
    let burst_groups = known.burst_groups.iter().map(|b| ((b.input, AnalysisKind::BurstGroups, b.lane), b.output.track));
    let operators = known.operators.iter().map(|o| ((o.input, AnalysisKind::Operator, o.lane), o.output.track));
    let scripted = known.scripted.iter().flat_map(|s| {
        let tracks = core::iter::once(&s.output).chain(s.more.iter());
        tracks.map(|output| ((s.input, AnalysisKind::Script, s.lane), output.track))
    });
    let programmed = known.programmed.iter().flat_map(|p| {
        let tracks = core::iter::once(&p.output).chain(p.more.iter());
        tracks.map(|output| ((p.input, AnalysisKind::Program, p.lane), output.track))
    });
    let events = rates.chain(filters).chain(heat_maps).chain(packets).chain(burst_groups);
    let lanes = spectrograms.chain(bursts).chain(events).chain(operators);
    lanes.chain(scripted).chain(programmed).collect()
}

/// The tracks that the lane `lane` of an analysis of `kind` over `track` shows.
pub fn outputs(known: &Known, (track, kind, lane): (TrackId, AnalysisKind, ResultLane)) -> Vec<TrackId> {
    let of_lane = all(known).into_iter().filter(|((input, of, at), _)| (input.track, *of, *at) == (track, kind, lane));
    of_lane.map(|(_, output)| output).collect()
}

/// The result lane that shows track `output`; `None` for a track no analysis makes.
pub fn named(known: &Known, output: TrackId) -> Option<Named> {
    all(known).into_iter().find(|(_, track)| *track == output).map(|(named, _)| named)
}

/// The tracks job `job` writes.
pub fn of_job(known: &Known, job: JobId) -> Vec<TrackId> {
    let written = links(known).into_iter().filter(|link| link.job == Some(job));
    written.map(|link| link.output.track).collect()
}

/// `track` and the results it reads, however far up.
pub fn up_from(known: &Known, track: TrackId) -> Vec<TrackId> {
    let links = links(known);
    let mut tracks = vec![track];
    let mut at = 0;
    while let Some(track) = tracks.get(at).copied() {
        at += 1;
        for link in links.iter().filter(|link| link.output.track == track) {
            for up in link.reads().map(|read| read.track) {
                if !tracks.contains(&up) && links.iter().any(|other| other.output.track == up) {
                    tracks.push(up);
                }
            }
        }
    }
    tracks
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_analyses_api::{BurstsInfo, BurstsSettings, RateInfoOwned, RateSettingsOwned};
    use ww_si::{Count, Nanos};

    const RECORDED: RunId = RunId { record: [1; 16], nonce: 1 };

    fn on(nonce: u64, track: u64) -> TrackRef {
        TrackRef { run: RunId { record: [1; 16], nonce }, track: TrackId(track) }
    }

    /// Bursts of the recording's track 1 on track 2, and their rate on track 3.
    fn known() -> Known {
        let second = Nanos::new(1_000_000_000);
        Known {
            bursts: vec![BurstsInfo {
                span: None,
                input: on(1, 1),
                lane: ResultLane(0),
                settings: BurstsSettings::DEFAULT,
                job: Some(JobId(4)),
                found: Count::new(0),
                output: on(2, 2),
            }],
            rates: vec![RateInfoOwned {
                span: None,
                input: on(2, 2),
                lane: ResultLane(0),
                settings: RateSettingsOwned::every(second, second),
                job: Some(JobId(5)),
                windows: Count::new(0),
                output: on(3, 3),
            }],
            ..Known::default()
        }
    }

    fn recipe(producer: &str, input: TrackRef, output: u64) -> DerivedOwned {
        DerivedOwned {
            producer: MaxLen::new(producer.to_owned()).expect("short"),
            settings: MaxLen::new(vec![7]).expect("short"),
            input_run: input.run,
            input_track: input.track,
            run: on(output, 0).run,
            data: DerivedData::Whole,
        }
    }

    fn rate() -> Made {
        let recipes = Recipes(vec![recipe("rate", on(2, 2), 3), recipe("bursts", on(1, 1), 2)]);
        let made = made(&known(), &recipes, |run| run == RECORDED);
        made.into_iter().find(|made| made.output == on(3, 3)).expect("the rate comes from the recording")
    }

    #[test]
    fn a_lane_tells_its_steps_from_the_recording_on() {
        let Made { source, jobs, .. } = rate();
        assert_eq!(source.run, RECORDED);
        assert!(source.name.as_str().starts_with("Rate, "), "{}", source.name.as_str());
        let steps: Vec<_> = source.steps.iter().map(|step| (step.producer.as_str(), step.track)).collect();
        assert_eq!(steps, [("bursts", TrackId(1)), ("rate", TrackId(2))]);
        assert_eq!([made_by(&source, TrackId(3), 0), made_by(&source, TrackId(3), 1)], [TrackId(2), TrackId(3)]);
        assert_eq!(jobs, [JobId(5), JobId(4)]);
        let none = made(&known(), &Recipes::default(), |run| run == RECORDED);
        assert!(none.is_empty(), "without a recipe no step is known");
    }

    #[test]
    fn only_the_steps_that_are_gone_are_made_again() {
        let (source, known) = (rate().source, known());
        let gone = |known: &Known| lacking(&links(known), (TrackId(3), &source));
        assert!(gone(&known).is_empty());

        let no_rate = Known { rates: Vec::new(), ..known };
        let [rate] = gone(&no_rate).try_into().expect("the rate alone");
        assert_eq!((rate.producer.as_str(), rate.input_run), ("rate", on(2, 2).run), "over the bursts that are there");

        let [bursts, rate] = gone(&Known::default()).try_into().expect("both");
        assert_eq!((bursts.input_run, rate.input_run), (RECORDED, bursts.run), "the second reads the first");
    }

    #[test]
    fn a_lane_is_found_by_its_name_and_by_its_track() {
        let known = known();
        let rate = (on(2, 2), AnalysisKind::Rate, ResultLane(0));
        assert_eq!(named(&known, TrackId(3)), Some(rate));
        assert_eq!(named(&known, TrackId(1)), None, "a recorded track");
        assert_eq!(outputs(&known, (TrackId(2), AnalysisKind::Rate, ResultLane(0))), [TrackId(3)]);
        assert!(outputs(&known, (TrackId(2), AnalysisKind::Filter, ResultLane(0))).is_empty());
        assert_eq!(of_job(&known, JobId(5)), [TrackId(3)]);
        assert_eq!(up_from(&known, TrackId(3)), [TrackId(3), TrackId(2)]);
    }
}
