//! What the app's own analyses write for an agent counts among what scripts and agents add to a session (SCR-1).

use crate::Bench;
use crate::memory::{MIB, limits, storage};
use crate::spectrogram::SMALL;
use crate::split::converter;
use sw_analyses_api::{Analyses as _, SpectrogramSettings};
use sw_api::Scopewright as _;
use sw_capture_api::Capture as _;
use sw_session_api::{JobStateOwned, Session as _};
use ww_si::Count;

/// Samples of the recording.
const SAMPLES: u16 = 30_000;

#[tokio::test(start_paused = true)]
async fn an_agents_analyses_end_at_the_limit_and_a_persons_go_on() {
    let bounds = sw_commands::Limits {
        memory_full: sw_settings::MemoryFull::DropOldest,
        ..limits(8 * MIB)
    };
    let bench = Bench::in_memory_within(bounds);
    let (capture, mut writer, input) = converter(&bench, 1);
    writer.push_samples(&(0..SAMPLES).map(|n| (n % 100) as i16).collect::<Vec<i16>>()).expect("written");
    drop(writer);
    capture.close().expect("closed");
    let session = bench.served.session();
    let (agent, person) = (Bench::agent(), Bench::person());
    let start = async |cx, overlap| {
        let settings = SpectrogramSettings { overlap: Count::new(overlap), ..SMALL };
        session.analyses().start(cx, input, None, settings.into()).await
    };
    let mut told = None;
    for round in 0..12 {
        // a lane of its own each time
        let job = match start(&agent, 1_000 + round).await {
            Ok(job) => job,
            Err(refused) => {
                told = Some(format!("{refused:?}"));
                break;
            }
        };
        if let JobStateOwned::Failed { error } = bench.ended(job).await {
            told = Some(error.as_str().to_owned());
            break;
        }
    }
    let told = told.expect("the analyses end at the limit");
    assert!(told.contains("session.memory_max"), "in words: {told}");
    let whole = bench.served.capture().summary(&Bench::person(), input, None).await.expect("the recording reads");
    assert_eq!(whole.items.get(), u64::from(SAMPLES), "the recording is whole");
    assert_eq!(storage(&bench).await.dropped.get(), 0, "nothing was dropped");
    let job = start(&person, 512).await.expect("a person's begins");
    assert_eq!(bench.ended(job).await, JobStateOwned::Done, "and is computed whole");
}
