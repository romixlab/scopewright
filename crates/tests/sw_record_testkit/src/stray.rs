//! A recording a killed app left on no tape (REC-24).

use crate::{Bench, SOUND, source};
use futures_lite::future::block_on;
use sw_api::sw_session_api::ProjectPathOwned;
use ww_api::prelude::MaxLen;

impl Bench {
    /// Opens the project as a kill of the app leaves it: a take of the sound card in its file, on no tape, as no save
    /// stored the tapes since.
    ///
    /// # Panics
    ///
    /// When the session refuses, or no block of the card comes.
    pub fn open_left_by_a_kill(&self) {
        let [saved, left] = ["saved.wwt", "left.wwt"].map(|name| self.root.path().join(name));
        let path = |file: &std::path::Path| {
            let text = file.to_str().expect("a scratch path is text").to_owned();
            ProjectPathOwned(MaxLen::new(text).expect("a short path"))
        };
        let (session, cx) = (self.api.session(), self.api.cx());
        block_on(session.project().save_as(&cx, path(&saved))).expect("saved");
        self.record(vec![source(SOUND, "samples")]);
        self.until("a block of the take", |bench| {
            bench.release(2);
            bench.take().is_some_and(|take| take.length.get() > 0)
        });
        self.stop();
        std::fs::copy(&saved, &left).expect("copied");
        block_on(session.project().discard_and_close(&cx)).expect("closed");
        block_on(session.open(&cx, path(&left))).expect("opened");
    }
}
