//! Why a result's lane is empty where its job ended without it: the job failed, or was cancelled (TL-315).

use crate::jobs::FAILING;
use crate::offers::Known;
use sw_api_types::TrackId;
use sw_session_api::{JobId, JobInfoOwned, JobStateOwned};

/// Why a job left no result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoResult {
    /// It failed with this error, or its last try did and it tries again.
    Failed(String),
    /// Somebody cancelled it: no trouble.
    Cancelled,
}

impl core::fmt::Display for NoResult {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Failed(error) => write!(f, "Its computing failed: {error}"),
            Self::Cancelled => f.write_str("Its computing was cancelled."),
        }
    }
}

/// The output tracks of the results of `known` whose job, of `jobs`, ended without one or tries again after an error, that
/// job, and why.
pub fn without_result(known: &Known, jobs: &[JobInfoOwned]) -> Vec<(TrackId, JobId, NoResult)> {
    let results = known.spectrograms.iter().map(|s| (s.job, s.output));
    let results = results.chain(known.bursts.iter().map(|b| (b.job, b.output)));
    let results = results.chain(known.rates.iter().map(|r| (r.job, r.output)));
    let results = results.chain(known.filters.iter().map(|f| (f.job, f.output)));
    let results = results.chain(known.heat_maps.iter().map(|h| (h.job, h.output)));
    let results = results.chain(known.packets.iter().map(|p| (p.job, p.output)));
    let results = results.chain(known.burst_groups.iter().map(|b| (b.job, b.output)));
    let results = results.chain(known.operators.iter().map(|o| (o.job, o.output)));
    // each track of a script's result is a lane of its own
    let tracks = known
        .scripted
        .iter()
        .flat_map(|s| core::iter::once(&s.output).chain(s.more.iter()).map(move |output| (s, *output)));
    let scripted = tracks.map(|(s, output)| (s.job, output));
    let results = results.chain(scripted);
    // and each of a program's
    let tracks = known
        .programmed
        .iter()
        .flat_map(|p| core::iter::once(&p.output).chain(p.more.iter()).map(move |output| (p.job, *output)));
    let results = results.chain(tracks);
    let told = results.filter_map(|(job, output)| {
        let job = jobs.iter().find(|j| Some(j.id) == job)?;
        let why = match &job.state {
            JobStateOwned::Failed { error } => NoResult::Failed(error.as_str().to_owned()),
            JobStateOwned::Cancelled => NoResult::Cancelled,
            JobStateOwned::Running => NoResult::Failed(job.phase.as_str().strip_prefix(FAILING)?.to_owned()),
            JobStateOwned::Done | JobStateOwned::Unknown(_) => return None,
        };
        Some((output.track, job.id, why))
    });
    told.collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_analyses_api::{ResultLane, ScriptedInfoOwned, ScriptedSettingsOwned, SpectrogramInfo, SpectrogramSettings};
    use sw_api_types::ww_si::{Count, Permille};
    use sw_api_types::{ActorId, RunId, TrackRef};
    use sw_script_api::{ScriptId, ScriptRevision};
    use ww_api::prelude::MaxLen;

    fn job(id: u32, state: JobStateOwned) -> JobInfoOwned {
        JobInfoOwned {
            id: JobId(id),
            path: MaxLen::new("session.analyses.start".to_owned()).expect("short"),
            actor: ActorId(0),
            done: Permille::new(0),
            phase: MaxLen::new(String::new()).expect("empty"),
            state,
        }
    }

    fn result(track: u64, job: u32) -> SpectrogramInfo {
        let of = |nonce, track| TrackRef { run: RunId { record: [1; 16], nonce }, track: TrackId(track) };
        SpectrogramInfo {
            input: of(1, 1),
            lane: ResultLane(0),
            settings: SpectrogramSettings::DEFAULT,
            job: Some(JobId(job)),
            steps: Count::new(0),
            span: None,
            output: of(2, track),
        }
    }

    #[test]
    fn a_result_says_whether_its_job_failed_or_was_cancelled() {
        let error = MaxLen::new("the disk is full".to_owned()).expect("short");
        let jobs = [
            job(1, JobStateOwned::Failed { error }),
            job(2, JobStateOwned::Cancelled),
            job(3, JobStateOwned::Running),
        ];
        let spectrograms = vec![result(5, 1), result(6, 2), result(7, 3), result(8, 9)];
        let known = Known { spectrograms, ..Known::default() };
        let why: Vec<_> = without_result(&known, &jobs)
            .iter()
            .map(|(track, job, why)| (*track, *job, why.to_string()))
            .collect();
        let expected = [
            (TrackId(5), JobId(1), "Its computing failed: the disk is full"),
            (TrackId(6), JobId(2), "Its computing was cancelled."),
        ];
        assert_eq!(why, expected.map(|(track, job, why)| (track, job, why.to_owned())));
    }

    #[test]
    fn each_track_of_a_script_says_why_its_job_failed() {
        let of = |nonce, track| TrackRef { run: RunId { record: [1; 16], nonce }, track: TrackId(track) };
        let scripted = ScriptedInfoOwned {
            input: of(1, 1),
            lane: ResultLane(0),
            settings: ScriptedSettingsOwned {
                script: ScriptId(1),
                settings: MaxLen::new(String::new()).expect("empty"),
            },
            revision: ScriptRevision(1),
            job: Some(JobId(4)),
            written: Count::new(0),
            span: None,
            output: of(2, 5),
            more: MaxLen::new(vec![of(2, 6), of(2, 7)]).expect("short"),
        };
        let error = MaxLen::new("line 3: no sample".to_owned()).expect("short");
        let known = Known { scripted: vec![scripted], ..Known::default() };
        let why = without_result(&known, &[job(4, JobStateOwned::Failed { error })]);
        let failed = |track| (TrackId(track), JobId(4), NoResult::Failed("line 3: no sample".to_owned()));
        assert_eq!(why, [failed(5), failed(6), failed(7)]);
    }
}
