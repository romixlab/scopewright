//! Several modules asked at the same time, so that a silent one keeps no other waiting (DATA-15).

use super::wait::{Go, Whole};
#[cfg(not(target_arch = "wasm32"))]
use {
    super::lane::TICK,
    core::ops::ControlFlow,
    core::sync::atomic::{AtomicBool, AtomicUsize, Ordering},
    std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, sync_channel},
    std::time::Duration,
};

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

/// Why no more answers are waited for.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum End {
    /// It was stopped.
    Stopped,
    /// The time is over.
    Over,
    /// Nothing can come any more.
    Done,
}

#[cfg(not(target_arch = "wasm32"))]
impl<T> Came<T> {
    /// What came of one that `was_asked` or not, and gave this `answer` until the `end`.
    fn of(answer: Option<T>, was_asked: bool, end: End) -> Self {
        match answer {
            Some(answer) => Self::Answer(answer),
            None if end != End::Over => Self::Lost,
            None if was_asked => Self::Late,
            None => Self::NotAsked,
        }
    }
}

/// Asks each of `all` with `ask`, a few at once and the first ones first. No answer is waited for once `whole` is over. What
/// came of each, in their order; `None` where `go` stopped it.
///
/// `go` is asked many times a second. What it is given tells `ask` to give up: once it was stopped, or the time is over.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn together<A: Sync, T: Send>(
    all: &[A],
    ask: &(dyn Fn(&A, Go<'_>) -> T + Sync),
    go: Go<'_>,
    whole: &Whole,
) -> Option<Vec<Came<T>>> {
    /// The most asked at once. As many programs as this may run at once though nobody started them by hand.
    const AT_ONCE_MAX: usize = 4;

    let (is_ended, next) = (AtomicBool::new(false), AtomicUsize::new(0));
    let (give, from) = sync_channel(all.len());
    let goes = || {
        if is_ended.load(Ordering::Relaxed) {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    };
    let asks = |give: SyncSender<(usize, T)>| {
        while goes().is_continue() {
            let at = next.fetch_add(1, Ordering::Relaxed);
            let Some(one) = all.get(at) else { return };
            if give.send((at, ask(one, &goes))).is_err() {
                return;
            }
        }
    };
    let asks = &asks;
    let mut answers: Vec<Option<T>> = all.iter().map(|_| None).collect();
    let end = std::thread::scope(|scope| {
        let start = |_| {
            let give = give.clone();
            // where the system gives no thread, the others do its part, or no answer comes
            std::thread::Builder::new()
                .name("reader-offer".to_owned())
                .spawn_scoped(scope, move || asks(give))
                .ok()
        };
        let threads: Vec<_> = (0..all.len().min(AT_ONCE_MAX)).filter_map(start).collect();
        // once every thread is done, nothing can come any more
        drop(give);
        let end = gather(&from, &mut answers, go, whole);
        is_ended.store(true, Ordering::Relaxed);
        for thread in threads {
            // one that panicked gave no answer, which is told
            drop(thread.join());
        }
        end
    });
    // no thread runs any more, so this is how many were asked
    let asked = next.load(Ordering::Relaxed);
    let came = |(at, answer): (usize, Option<T>)| Came::of(answer, at < asked, end);
    (end != End::Stopped).then(|| answers.into_iter().enumerate().map(came).collect())
}

/// Puts what comes from `from` in its place of `answers`, until the end.
#[cfg(not(target_arch = "wasm32"))]
fn gather<T>(from: &Receiver<(usize, T)>, answers: &mut [Option<T>], go: Go<'_>, whole: &Whole) -> End {
    loop {
        if go().is_break() {
            return End::Stopped;
        }
        if whole.is_over() {
            return End::Over;
        }
        match from.recv_timeout(Duration::from(TICK)) {
            Ok((at, answer)) => {
                if let Some(place) = answers.get_mut(at) {
                    *place = Some(answer);
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return End::Done,
        }
    }
}

/// The same, one after the other: nothing waits on the web.
#[cfg(target_arch = "wasm32")]
pub(crate) fn together<A: Sync, T: Send>(all: &[A], ask: &(dyn Fn(&A, Go<'_>) -> T + Sync), go: Go<'_>, _: &Whole) -> Option<Vec<Came<T>>> {
    let mut answers = Vec::new();
    for one in all {
        if go().is_break() {
            return None;
        }
        answers.push(Came::Answer(ask(one, go)));
    }
    Some(answers)
}
