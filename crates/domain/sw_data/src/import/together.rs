//! Several modules asked at the same time, so that a silent one keeps no other waiting (DATA-15).

use super::wait::{Go, Whole};

/// What came of asking.
pub(crate) struct Answers<T> {
    /// The answer of each; `None` where none came.
    pub(crate) all: Vec<Option<T>>,
    /// Whether the time was over before all had answered.
    pub(crate) is_over: bool,
}

/// Asks those at 0 to `count` with `ask`, a few at once and the first ones first. No answer is waited for once `whole` is
/// over. `None` where `go` stopped it.
///
/// `go` is asked many times a second. What it is given tells `ask` to give up: once it was stopped, or the time is over.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn together<T: Send>(count: usize, ask: &(dyn Fn(usize, Go<'_>) -> T + Sync), go: Go<'_>, whole: &Whole) -> Option<Answers<T>> {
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
    let mut answers = Answers { all: (0..count).map(|_| None).collect(), is_over: false };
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
                answers.is_over = true;
                break false;
            }
            match from.recv_timeout(Duration::from(TICK)) {
                Ok((at, answer)) => {
                    if let Some(place) = answers.all.get_mut(at) {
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
    (!is_stopped).then_some(answers)
}

/// The same, one after the other: nothing waits on the web.
#[cfg(target_arch = "wasm32")]
pub(crate) fn together<T: Send>(count: usize, ask: &(dyn Fn(usize, Go<'_>) -> T + Sync), go: Go<'_>, _: &Whole) -> Option<Answers<T>> {
    let mut all = Vec::new();
    for at in 0..count {
        if go().is_break() {
            return None;
        }
        all.push(Some(ask(at, go)));
    }
    Some(Answers { all, is_over: false })
}
