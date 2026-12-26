//! Several modules asked at the same time, so that a silent one keeps no other waiting (DATA-15).

use super::wait::{Go, Whole};

/// What came of asking one.
#[cfg_attr(target_arch = "wasm32", expect(dead_code, reason = "each answers at once there"))]
pub(crate) enum Came<T> {
    /// Its answer.
    Answer(T),
    /// It was asked, and the time was over before it answered.
    Late,
    /// The time was over before it was asked.
    NotAsked,
    /// It could not be asked, or failed at it.
    Lost,
}

/// Asks those at 0 to `count` with `ask`, a few at once and the first ones first. No answer is waited for once `whole` is
/// over. What came of each, in their order; `None` where `go` stopped it.
///
/// `go` is asked many times a second. What it is given tells `ask` to give up: once it was stopped, or the time is over.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn together<T: Send>(
    count: usize,
    ask: &(dyn Fn(usize, Go<'_>) -> T + Sync),
    go: Go<'_>,
    whole: &Whole,
) -> Option<Vec<Came<T>>> {
    use super::lane::TICK;
    use core::ops::ControlFlow;
    use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::mpsc::{RecvTimeoutError, sync_channel};
    use std::time::Duration;

    /// The most asked at once. As many programs as this may run at once though nobody started them by hand.
    const AT_ONCE_MAX: usize = 4;

    let (is_ended, next) = (AtomicBool::new(false), AtomicUsize::new(0));
    let (give, from) = sync_channel(count);
    let goes = || {
        if is_ended.load(Ordering::Relaxed) {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    };
    let asks = |give: std::sync::mpsc::SyncSender<(usize, T)>| {
        while goes().is_continue() {
            let at = next.fetch_add(1, Ordering::Relaxed);
            if at >= count || give.send((at, ask(at, &goes))).is_err() {
                return;
            }
        }
    };
    let asks = &asks;
    let mut answers: Vec<Option<T>> = (0..count).map(|_| None).collect();
    let mut is_over = false;
    let is_stopped = std::thread::scope(|scope| {
        let start = |_| {
            let give = give.clone();
            // where the system gives no thread, the others do its part, or no answer comes
            std::thread::Builder::new()
                .name("reader-offer".to_owned())
                .spawn_scoped(scope, move || asks(give))
                .ok()
        };
        let threads: Vec<_> = (0..count.min(AT_ONCE_MAX)).filter_map(start).collect();
        // once every thread is done, nothing can come any more
        drop(give);
        let is_stopped = loop {
            if go().is_break() {
                break true;
            }
            if whole.is_over() {
                is_over = true;
                break false;
            }
            match from.recv_timeout(Duration::from(TICK)) {
                Ok((at, answer)) => {
                    if let Some(place) = answers.get_mut(at) {
                        *place = Some(answer);
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break false,
            }
        };
        is_ended.store(true, Ordering::Relaxed);
        for thread in threads {
            // one that panicked gave no answer, which is told
            drop(thread.join());
        }
        is_stopped
    });
    // no thread runs any more, so this is how many were asked
    let asked = next.load(Ordering::Relaxed);
    let came = |(at, answer): (usize, Option<T>)| match answer {
        Some(answer) => Came::Answer(answer),
        None if !is_over => Came::Lost,
        None if at < asked => Came::Late,
        None => Came::NotAsked,
    };
    (!is_stopped).then(|| answers.into_iter().enumerate().map(came).collect())
}

/// The same, one after the other: nothing waits on the web.
#[cfg(target_arch = "wasm32")]
pub(crate) fn together<T: Send>(count: usize, ask: &(dyn Fn(usize, Go<'_>) -> T + Sync), go: Go<'_>, _: &Whole) -> Option<Vec<Came<T>>> {
    let mut all = Vec::new();
    for at in 0..count {
        if go().is_break() {
            return None;
        }
        all.push(Came::Answer(ask(at, go)));
    }
    Some(all)
}
