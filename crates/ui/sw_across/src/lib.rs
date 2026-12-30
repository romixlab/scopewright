//! What all OS windows of the app share: each window has a thread and an egui context of its own (vhrd_egui PLT-25),
//! so what they show alike cannot sit in egui's data. [Across] holds it, a value per type, and knows which windows are
//! open; a change wakes the windows that show the value, no other.
//!
//! A window finds the object by its context ([Across::of]): the app gives it to each window it opens ([Across::join]),
//! and each widget to the window it arrives in (`sw_panels::Home`).
//!
//! egui counts each window's time from that window's start. [time] is one clock for all, so a time a widget keeps is
//! still right after it moved.

use egui::ViewportId;
use std::any::{Any, TypeId};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use web_time::Instant;

/// How many frames a window may be past the one it last showed a value in and still count as showing it: the frame
/// being drawn, and one for a frame egui draws in two passes.
const SHOWN_WITHIN: u64 = 2;

/// An OS window: its egui context, and its viewport there, for windows that share one context (X11, Windows, macOS).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct WindowId {
    context: u64,
    viewport: ViewportId,
}

impl WindowId {
    /// The window `ctx` draws.
    pub fn of(ctx: &egui::Context) -> Self {
        Self::at(ctx, ctx.viewport_id())
    }

    /// The window of the context `ctx` whose viewport is `viewport`.
    pub fn at(ctx: &egui::Context, viewport: ViewportId) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let key = egui::Id::unique("sw_across::window");
        let context = ctx.data_mut(|d| *d.get_temp_mut_or_insert_with(key, || NEXT.fetch_add(1, Ordering::Relaxed)));
        Self { context, viewport }
    }
}

/// The context of a window that is open, or of all windows where they share one, and how many hold it so.
struct Open {
    context: u64,
    ctx: egui::Context,
    joined: usize,
}

/// A value of its type, its lock and all.
type Part = Arc<dyn Any + Send + Sync>;

#[derive(Default)]
struct Inner {
    parts: Mutex<HashMap<TypeId, Part>>,
    windows: Mutex<Vec<Open>>,
    /// When the first window joined, and egui's time there: the clock of all windows is that window's.
    clock: Mutex<Option<(Instant, f64)>>,
}

/// What all windows of the app share; a clone is the same.
#[derive(Clone, Default)]
pub struct Across(Arc<Inner>);

impl std::fmt::Debug for Across {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Across").finish_non_exhaustive()
    }
}

/// A value the windows share, with the windows that show it.
struct Common<T>(Mutex<(T, Viewers)>);

/// The last value of its type that a window left for another part of the app, with the session it was left in.
struct Left<K, T>(Option<(K, T)>);

impl<K, T> Default for Left<K, T> {
    fn default() -> Self {
        Self(None)
    }
}

impl Across {
    /// What the window of `ctx` shares with the others; one of its own until it was given another.
    pub fn of(ctx: &egui::Context) -> Self {
        ctx.data_mut(|d| d.get_temp_mut_or_default::<Self>(Self::key()).clone())
    }

    fn key() -> egui::Id {
        egui::Id::unique("sw_across::across")
    }

    /// Makes the window of `ctx` one of those that share this: [Across::of] finds it there from now on, and changes
    /// wake the window until the [Joined] is dropped.
    #[must_use = "the window leaves when it is dropped"]
    pub fn join(&self, ctx: &egui::Context) -> Joined {
        ctx.data_mut(|d| d.insert_temp(Self::key(), self.clone()));
        let WindowId { context, .. } = WindowId::of(ctx);
        if self.is_new(context) {
            self.set_clock(ctx);
        }
        let mut windows = locked(&self.0.windows);
        match windows.iter_mut().find(|open| open.context == context) {
            Some(open) => open.joined += 1,
            None => windows.push(Open { context, ctx: ctx.clone(), joined: 1 }),
        }
        drop(windows);
        Joined { across: self.clone(), context }
    }

    fn is_new(&self, context: u64) -> bool {
        locked(&self.0.windows).iter().all(|open| open.context != context)
    }

    /// Sets the time of the window of `ctx`, which joins, by the clock of all.
    fn set_clock(&self, ctx: &egui::Context) {
        let (joins, here) = (Instant::now(), ctx.input(|input| input.time));
        let mut clock = locked(&self.0.clock);
        let (began, first) = *clock.get_or_insert((joins, here));
        drop(clock);
        let ahead = first + joins.saturating_duration_since(began).as_secs_f64() - here;
        ctx.data_mut(|d| d.insert_temp(ahead_id(), ahead));
    }

    /// Reads and changes the value of type `T` without waking a window.
    pub fn with<T: Default + Send + 'static, R>(&self, f: impl FnOnce(&mut T) -> R) -> R {
        f(&mut locked(&self.part::<T>().0).0)
    }

    /// As [Self::with], for a window that shows the value: a [Self::change] from another window wakes it.
    pub fn show<T: Default + Send + 'static, R>(&self, ctx: &egui::Context, f: impl FnOnce(&mut T) -> R) -> R {
        let seen = Seen::of(ctx);
        let common = self.part::<T>();
        let mut held = locked(&common.0);
        held.1.mark(seen);
        f(&mut held.0)
    }

    /// Leaves `what` in the session `of` until [Self::take] takes it, over an earlier one of its type that nobody took.
    pub fn hand<K: Send + 'static, T: Send + 'static>(&self, of: K, what: T) {
        self.change(|Left(held)| *held = Some((of, what)));
    }

    /// Takes what [Self::hand] left, once, where `is_own` says that its session is the one of the window of `ctx`.
    pub fn take<K: Copy + Send + 'static, T: Send + 'static>(&self, ctx: &egui::Context, is_own: impl Fn(K) -> bool) -> Option<T> {
        self.show(ctx, |Left(held)| held.take_if(|(of, _)| is_own(*of)).map(|(_, what)| what))
    }

    /// Changes the value of type `T` and wakes the windows that show it.
    pub fn change<T: Default + Send + 'static, R>(&self, f: impl FnOnce(&mut T) -> R) -> R {
        let common = self.part::<T>();
        let mut held = locked(&common.0);
        let answer = f(&mut held.0);
        let viewers = held.1.clone();
        drop(held);
        self.wake(&viewers, None);
        answer
    }

    /// Makes the value of type `T` `value`, as [Self::change] when it is another one. For what a window gives each frame.
    pub fn give<T: Default + PartialEq + Send + 'static>(&self, value: T) {
        if self.with(|held: &mut T| *held != value) {
            self.change(|held| *held = value);
        }
    }

    /// Of `windows`, those that are open, each with the number of its last pass; `ctx` is the window that asks.
    pub fn passes(&self, ctx: &egui::Context, windows: &[WindowId]) -> Vec<(WindowId, u64)> {
        let own = WindowId::of(ctx).context;
        let open: Vec<_> = locked(&self.0.windows).iter().map(|open| (open.context, open.ctx.clone())).collect();
        let context_of = |id: &WindowId| {
            if id.context == own {
                return Some(ctx.clone());
            }
            open.iter().find(|(context, _)| *context == id.context).map(|(_, ctx)| ctx.clone())
        };
        let pass_of = |id: &WindowId| {
            let ctx = context_of(id)?;
            let is_open = ctx.input(|input| input.raw.viewports.contains_key(&id.viewport));
            is_open.then(|| (*id, ctx.cumulative_pass_nr_for(id.viewport)))
        };
        windows.iter().filter_map(pass_of).collect()
    }

    /// Wakes the windows of `viewers` that still show it, without `except`, the one that draws now.
    pub fn wake(&self, viewers: &Viewers, except: Option<WindowId>) {
        let woken: Vec<(egui::Context, Seen)> = {
            let windows = locked(&self.0.windows);
            let shown = viewers.0.iter().filter(|seen| Some(seen.by) != except);
            shown
                .filter_map(|seen| windows.iter().find(|open| open.context == seen.by.context).map(|open| (open.ctx.clone(), *seen)))
                .collect()
        };
        for (ctx, seen) in woken {
            if ctx.cumulative_frame_nr_for(seen.by.viewport) <= seen.frame.saturating_add(SHOWN_WITHIN) {
                ctx.request_repaint_of(seen.by.viewport);
            }
        }
    }

    /// Wakes the window `id`, if it is open.
    pub fn wake_window(&self, id: WindowId) {
        let ctx = locked(&self.0.windows).iter().find(|open| open.context == id.context).map(|open| open.ctx.clone());
        if let Some(ctx) = ctx {
            ctx.request_repaint_of(id.viewport);
        }
    }

    /// Wakes every window that joined.
    pub fn wake_all(&self) {
        let all: Vec<_> = locked(&self.0.windows).iter().map(|open| open.ctx.clone()).collect();
        for ctx in all {
            ctx.request_repaint_of(ViewportId::ROOT);
        }
    }

    fn part<T: Default + Send + 'static>(&self) -> Arc<Common<T>> {
        let mut parts = locked(&self.0.parts);
        let made = || -> Part { Arc::new(Common(Mutex::new((T::default(), Viewers::default())))) };
        let part = Arc::clone(parts.entry(TypeId::of::<T>()).or_insert_with(made));
        drop(parts);
        // the map holds each type's own part, so the other arm is never taken
        part.downcast::<Common<T>>().unwrap_or_else(|_| Arc::new(Common(Mutex::default())))
    }

    /// One of those who hold the window of the context `context` open let go.
    fn leave(&self, context: u64) {
        let mut windows = locked(&self.0.windows);
        let Some(at) = windows.iter().position(|open| open.context == context) else {
            return;
        };
        let gone = windows.get_mut(at).is_some_and(|open| {
            open.joined = open.joined.saturating_sub(1);
            open.joined == 0
        });
        // the context may be the last of its window: it goes without the lock
        let last = gone.then(|| windows.swap_remove(at));
        drop(windows);
        drop(last);
    }
}

/// A window's place among those that share an [Across], until dropped.
#[derive(Debug)]
pub struct Joined {
    across: Across,
    context: u64,
}

impl Joined {
    /// What the window shares.
    pub fn across(&self) -> &Across {
        &self.across
    }
}

impl Drop for Joined {
    fn drop(&mut self) {
        self.across.leave(self.context);
    }
}

/// A window at the frame it last showed something.
#[derive(Debug, Clone, Copy)]
struct Seen {
    by: WindowId,
    frame: u64,
}

impl Seen {
    fn of(ctx: &egui::Context) -> Self {
        Self { by: WindowId::of(ctx), frame: ctx.cumulative_frame_nr() }
    }
}

/// The windows that show something: a change of it wakes these ([Across::wake]).
#[derive(Debug, Clone, Default)]
pub struct Viewers(Vec<Seen>);

impl Viewers {
    /// Most windows remembered; past it the one marked longest ago goes.
    const WINDOWS_MAX: usize = 64;

    /// Says that the window of `ctx` shows it in this frame.
    pub fn show(&mut self, ctx: &egui::Context) {
        self.mark(Seen::of(ctx));
    }

    fn mark(&mut self, seen: Seen) {
        self.0.retain(|other| other.by != seen.by);
        if self.0.len() >= Self::WINDOWS_MAX {
            self.0.remove(0);
        }
        self.0.push(seen);
    }
}

/// A window, the version it shows and the last one it was woken for.
#[derive(Debug, Clone, Copy)]
struct AtVersion {
    seen: Seen,
    shows: u64,
    woken_for: u64,
}

/// Which version of something each window shows, where drawing it may change it: windows draw at the same time, so one may
/// start from a version that another raises before it is done.
#[derive(Debug, Clone, Default)]
pub struct Versions(Vec<AtVersion>);

impl Versions {
    /// Says that the window of `ctx` drew it in this frame from version `from`, and that it is at `now`: the windows to
    /// wake ([Across::wake]), which show an older one and were not woken for `now`. The window of `ctx` is among them when
    /// part of its frame shows an older one.
    #[must_use = "the windows behind stay as they are until woken"]
    pub fn drew(&mut self, ctx: &egui::Context, from: u64, now: u64) -> Viewers {
        let seen = Seen::of(ctx);
        let was = self.0.iter().position(|at| at.seen.by == seen.by).map(|at| self.0.remove(at));
        // a frame shows what its oldest part does
        let shows = was.filter(|was| was.seen.frame == seen.frame).map_or(from, |was| was.shows.min(from));
        if self.0.len() >= Viewers::WINDOWS_MAX {
            self.0.remove(0);
        }
        self.0.push(AtVersion { seen, shows, woken_for: shows });
        self.behind(now)
    }

    /// Says that it is at `now` by a change that no window drew: the windows to wake ([Across::wake]), which show an
    /// older one and were not woken for `now`.
    #[must_use = "the windows behind stay as they are until woken"]
    pub fn behind(&mut self, now: u64) -> Viewers {
        let behind = self.0.iter_mut().filter(|at| at.shows != now && at.woken_for != now);
        Viewers(
            behind
                .map(|at| {
                    at.woken_for = now;
                    at.seen
                })
                .collect(),
        )
    }
}

/// Where a window keeps how far its egui time is behind the clock of all windows, seconds.
fn ahead_id() -> egui::Id {
    egui::Id::unique("sw_across::clock")
}

/// The time in the frame of `ctx` on the clock of all windows, seconds: egui's input time of the first window.
pub fn time(ctx: &egui::Context) -> f64 {
    let ahead = ctx.data(|d| d.get_temp::<f64>(ahead_id())).unwrap_or_default();
    ctx.input(|input| input.time) + ahead
}

/// `mutex` locked, also after a panic of another holder: each change leaves the value whole.
fn locked<T: ?Sized>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A window, drawn once, that counts how often it is woken.
    fn window(across: &Across) -> (egui::Context, Joined, Arc<AtomicU64>) {
        let ctx = egui::Context::default();
        let joined = across.join(&ctx);
        let woken = Arc::new(AtomicU64::new(0));
        let count = Arc::clone(&woken);
        ctx.set_request_repaint_callback(move |_| {
            count.fetch_add(1, Ordering::Relaxed);
        });
        (ctx, joined, woken)
    }

    fn draw(ctx: &egui::Context, mut f: impl FnMut(&egui::Context)) {
        draw_with(ctx, egui::RawInput::default(), |ctx| f(ctx));
    }

    /// Draws a frame with `input`; there is no renderer to take its textures.
    fn draw_with(ctx: &egui::Context, input: egui::RawInput, mut f: impl FnMut(&egui::Context)) {
        ctx.run_ui(input, |ui| f(ui.ctx())).textures_delta.clear();
    }

    #[test]
    fn a_change_wakes_the_windows_that_show_it_alone() {
        let across = Across::default();
        let (shows, _a, woken) = window(&across);
        let (other, _b, asleep) = window(&across);
        // egui asks for some frames itself at a window's start, and tells of no second wish for the same frame
        for _ in 0..4 {
            draw(&shows, |ctx| Across::of(ctx).show::<u32, _>(ctx, |_| ()));
            draw(&other, |_| ());
        }
        let (before, slept) = (woken.load(Ordering::Relaxed), asleep.load(Ordering::Relaxed));
        across.change::<u32, _>(|n| *n = 7);
        assert!(woken.load(Ordering::Relaxed) > before, "the window that shows it draws again");
        assert_eq!(asleep.load(Ordering::Relaxed), slept, "the other sleeps on");
        assert_eq!(Across::of(&other).with::<u32, _>(|n| *n), 7, "one value for both");
    }

    #[test]
    fn a_window_that_started_from_an_older_version_is_woken_by_whoever_ends_last() {
        let across = Across::default();
        let ((one, _a, _), (two, _b, _)) = (window(&across), window(&across));
        let mut versions = Versions::default();
        let mut drew =
            |ctx: &egui::Context, from, now| -> Vec<WindowId> { versions.drew(ctx, from, now).0.iter().map(|seen| seen.by).collect() };
        draw(&one, |_| ());
        draw(&two, |_| ());
        let (first, second) = (WindowId::of(&one), WindowId::of(&two));
        assert!(drew(&one, 1, 1).is_empty(), "nothing changed");
        // the first window raises it to 2 while the second, which started from 1, still draws and ends first
        assert_eq!(drew(&two, 1, 2), [first, second], "both show the older one");
        assert_eq!(drew(&one, 1, 2), [first], "the second was woken for it");
        draw(&one, |_| ());
        draw(&two, |_| ());
        assert!(drew(&one, 2, 2).is_empty(), "each draws it once more");
        assert!(drew(&two, 2, 2).is_empty(), "and rests");
        assert_eq!(drew(&two, 2, 3), [first, second], "and is woken by the next change");
    }

    #[test]
    fn a_change_no_window_drew_wakes_each_that_shows_an_older_version_once() {
        let across = Across::default();
        let ((one, _a, _), (two, _b, _)) = (window(&across), window(&across));
        let mut versions = Versions::default();
        draw(&one, |_| ());
        draw(&two, |_| ());
        assert!(versions.drew(&one, 1, 1).0.is_empty(), "nothing changed");
        assert!(versions.drew(&two, 1, 1).0.is_empty(), "nothing changed");
        assert!(versions.behind(1).0.is_empty(), "each shows it");
        let behind: Vec<WindowId> = versions.behind(2).0.iter().map(|seen| seen.by).collect();
        assert_eq!(behind, [WindowId::of(&one), WindowId::of(&two)]);
        assert!(versions.behind(2).0.is_empty(), "woken for it already");
    }

    #[test]
    fn a_window_is_open_until_the_last_holder_leaves() {
        let across = Across::default();
        let ctx = egui::Context::default();
        let (first, second) = (across.join(&ctx), across.join(&ctx));
        let is_open = || !locked(&across.0.windows).is_empty();
        drop(first);
        assert!(is_open(), "a widget is still there");
        drop(second);
        assert!(!is_open(), "the last one left");
    }

    #[test]
    fn a_window_opened_later_goes_by_the_same_clock() {
        let across = Across::default();
        let at = |time| egui::RawInput { time: Some(time), ..egui::RawInput::default() };
        let (first, second) = (egui::Context::default(), egui::Context::default());
        draw_with(&first, at(500.0), |_| ());
        let (_a, _b) = (across.join(&first), across.join(&second));
        assert_eq!(time(&first), 500.0, "the first window's time is egui's");
        let late = time(&second) - 500.0;
        assert!((0.0..60.0).contains(&late), "the second window's does not start at 0, it is {late} s on");
    }

    #[test]
    fn windows_that_were_given_nothing_share_nothing() {
        let (a, b) = (egui::Context::default(), egui::Context::default());
        Across::of(&a).change::<u32, _>(|n| *n = 1);
        assert_eq!(Across::of(&a).with::<u32, _>(|n| *n), 1, "kept for the window");
        assert_eq!(Across::of(&b).with::<u32, _>(|n| *n), 0);
        assert_ne!(WindowId::of(&a), WindowId::of(&b));
    }
}
