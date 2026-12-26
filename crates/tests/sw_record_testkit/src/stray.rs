//! A recording a killed app left on no tape (REC-24).

use crate::{Bench, SOUND, source};
use eventfull_audio_in::FakeEndpoint;
use futures_lite::future::block_on;
use sw_api::sw_session_api::ProjectPathOwned;
use ww_api::prelude::MaxLen;
use ww_si::Count;
use ww_si::units::Byte;

/// What is free on the disk of the project: far more than a take needs.
const FREE: Count<Byte, u64> = Count::new(120_000_000_000);

impl Bench {
    /// A session with files whose open project a kill of the app left: a take of the sound card is in its file, on no
    /// tape, as no save stored the tapes since.
    ///
    /// # Panics
    ///
    /// When the session refuses, or no block of the card comes.
    pub fn left_by_a_kill() -> Self {
        let bench = Self::on_disk_with(FakeEndpoint::umc202hd(), FREE);
        let [saved, left] = ["saved.wwt", "left.wwt"].map(|name| bench.root.path().join(name));
        let path = |file: &std::path::Path| {
            let text = file.to_str().expect("a scratch path is text").to_owned();
            ProjectPathOwned(MaxLen::new(text).expect("a short path"))
        };
        let cx = bench.api.cx();
        block_on(bench.api.session().project().save_as(&cx, path(&saved))).expect("saved");
        bench.record(vec![source(SOUND, "samples")]);
        bench.until("a block of the take", |bench| {
            bench.release(2);
            bench.take().is_some_and(|take| take.length.get() > 0)
        });
        bench.stop();
        std::fs::copy(&saved, &left).expect("copied");
        block_on(bench.api.session().project().discard_and_close(&cx)).expect("closed");
        block_on(bench.api.session().open(&cx, path(&left))).expect("opened");
        bench
    }
}
