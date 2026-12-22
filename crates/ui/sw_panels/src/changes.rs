//! When a panel that follows the session reads its area again: once the change feed tells of a change it shows, and
//! at a time the panel names, for what ends without a change.

use crate::Api;
use egui::Context;
use std::time::Duration;
use sw_api::sw_session_api::{Change, ChangeKind, SessionError};
use ve_basics::calls::Trigger;
use ve_basics::calls::im_promise::{Follow, FollowEnd};
use wire_weaver::call::CallError;
use wire_weaver::promise::Streamed;
use wire_weaver::stream::Positioned;
use ww_si::units::Item;
use ww_si::{Count, Millis};

/// How long after the feed ended or was refused it is opened again.
const REOPEN: Millis<u32> = Millis::new(1_000);

/// Most items of the feed taken in one frame; the rest wait for the next one.
const ITEMS_PER_FRAME_MAX: Count<Item, u32> = Count::new(1_024);

/// An item of the feed: its open first, then the changes, or the error that ends it.
pub(crate) type FeedItem = Result<Streamed<(), Positioned<Change>>, CallError<SessionError>>;

/// Opens the feed from now on, followed on the session runtime.
pub(crate) type Open = Box<dyn Fn() -> Follow<FeedItem> + Send>;

/// The `session.history.changes` of `api`, called as the person at the window.
pub(crate) fn opener(api: Api) -> Open {
    Box::new(move || api.session().history().changes(None))
}

/// Where the panel stands with the feed.
enum Link {
    /// Opened again at this time of the window's clock.
    Closed(Millis<u64>),
    /// Followed; `opened` once the session answered the open.
    Following { follow: Follow<FeedItem>, opened: bool },
}

/// The change feed as the trigger of a panel's reads, one read at a time.
///
/// A feed that ended is opened from now on and the area read again, not resumed: the changes carry no data, so one
/// read makes up for any number missed.
pub struct Changes {
    open: Open,
    shows: fn(&ChangeKind) -> bool,
    link: Link,
    refused: Option<String>,
    /// Something changed since the last read started.
    changed: bool,
    /// A read is due then at the latest, on the window's clock.
    due: Option<Millis<u64>>,
    reading: bool,
}

impl Changes {
    /// Follows the feed `open` opens; a change that `shows` is true for makes a read due.
    pub(crate) fn new(open: Open, shows: fn(&ChangeKind) -> bool) -> Self {
        Self {
            open,
            shows,
            link: Link::Closed(Millis::new(0)),
            refused: None,
            changed: false,
            due: None,
            reading: false,
        }
    }

    /// Why the feed was refused; the area is read each second then.
    pub fn refused(&self) -> Option<&str> {
        self.refused.as_deref()
    }

    /// Takes what the feed brought since the last frame, opening it when it is time to. The runtime wakes `ctx`
    /// for each item.
    fn follow(&mut self, ctx: &Context, now: Millis<u64>) {
        let (follow, opened) = match &mut self.link {
            Link::Closed(until) if now < *until => return ctx.request_repaint_after(until.saturating_sub(now).into()),
            Link::Closed(_) => {
                self.link = Link::Following { follow: (self.open)(), opened: false };
                return;
            }
            Link::Following { follow, opened } => (follow, opened),
        };
        let max = usize::try_from(ITEMS_PER_FRAME_MAX.get()).unwrap_or(usize::MAX);
        for item in follow.take(max) {
            match item {
                Ok(Streamed::Opened(())) => {
                    // Read after the feed is open, so no change falls between the two.
                    *opened = true;
                    self.changed = true;
                    self.refused = None;
                }
                Ok(Streamed::Item(item)) => self.changed |= is_shown(&item, self.shows),
                Err(error) => {
                    // Unread without a feed too; a feed that failed once open was taken over or is gone.
                    if !*opened {
                        self.refused = Some(error.to_string());
                    }
                    self.changed = true;
                    self.link = closed(now);
                    return;
                }
            }
        }
        // Changes were dropped for a full queue.
        self.changed |= follow.gap().is_some();
        if follow.has_items() {
            ctx.request_repaint();
        } else if let Some(end) = follow.ended() {
            if let FollowEnd::Full(full) = end {
                self.refused = Some(full.to_string());
            }
            self.changed = true;
            self.link = closed(now);
        }
    }
}

impl Trigger for Changes {
    /// Whether the panel reads now; `ctx` gets a frame for the next change.
    fn start(&mut self, ctx: &Context) -> bool {
        let now = window_time(ctx);
        self.follow(ctx, now);
        if self.due.is_some_and(|due| now >= due) {
            self.changed = true;
        } else if let Some(due) = self.due {
            ctx.request_repaint_after(due.saturating_sub(now).into());
        }
        let start = self.changed && !self.reading;
        if start {
            self.reading = true;
            self.changed = false;
            self.due = None;
        }
        start
    }

    /// The read ended, with its answer or without; one for what changed meanwhile is due in the next frame.
    fn done(&mut self, ctx: &Context) {
        self.reading = false;
        if self.changed {
            ctx.request_repaint();
        }
    }

    /// A command finished: what it changed comes over the change feed.
    fn answered(&mut self, _ctx: &Context) {}

    fn read_within(&mut self, ctx: &Context, after: Duration) {
        let after = Millis::new(u64::try_from(after.as_millis()).unwrap_or(u64::MAX));
        let due = window_time(ctx).saturating_add(after);
        self.due = Some(self.due.map_or(due, |sooner| sooner.min(due)));
        ctx.request_repaint_after(after.into());
    }
}

/// The time on the window's clock: egui's input time since the app started, the start when it is not a time.
pub(crate) fn window_time(ctx: &Context) -> Millis<u64> {
    let time = Duration::try_from_secs_f64(ctx.input(|i| i.time)).unwrap_or_default();
    Millis::new(u64::try_from(time.as_millis()).unwrap_or(u64::MAX))
}

/// The feed closed at `now`.
fn closed(now: Millis<u64>) -> Link {
    Link::Closed(now.saturating_add(Millis::new(REOPEN.get().into())))
}

/// Whether `item` changes what a panel shows that shows the changes `shows` is true for.
fn is_shown(item: &Positioned<Change>, shows: fn(&ChangeKind) -> bool) -> bool {
    match item {
        Positioned::Item { value, .. } => matches!(value.what, ChangeKind::Gap) || shows(&value.what),
        Positioned::BackfillDone | Positioned::Disconnected => false,
        // Changes were missed, or may have been.
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_channel::mpsc::{UnboundedSender, unbounded};
    use futures_lite::{StreamExt as _, stream};
    use std::collections::VecDeque;
    use std::sync::{Arc, Mutex};
    use sw_api::sw_api_types::SessionId;
    use sw_api::sw_session_api::Revision;
    use ve_basics::calls::im_promise::{Manual, Runtime, Settings, Wake};
    use wire_weaver::call::{Error, ErrorKind};
    use wire_weaver::stream::Session;
    use ww_si::Seq;

    /// A change of the actors.
    const ACTORS: ChangeKind = ChangeKind::Actors;

    /// What the next opening of the feed gets.
    enum Answer {
        Refused(&'static str),
        Open(futures_channel::mpsc::UnboundedReceiver<Result<Positioned<Change>, Error>>),
    }

    /// The session side of a test: the feeds it hands out in order, on a runtime the test steps.
    struct Session1 {
        runtime: Runtime,
        manual: Manual,
        answers: Arc<Mutex<VecDeque<Answer>>>,
        ctx: Context,
    }

    impl Session1 {
        fn new() -> Self {
            let (runtime, manual) = Runtime::manual(Wake::None, Settings::default());
            Self {
                runtime,
                manual,
                answers: Arc::default(),
                ctx: Context::default(),
            }
        }

        /// The next opening is refused, saying `why`.
        fn refuse(&self, why: &'static str) {
            self.answers.lock().expect("no test panicked with it").push_back(Answer::Refused(why));
        }

        /// The next opening opens a feed with what the test sends; dropping the sender ends it.
        fn open(&self) -> UnboundedSender<Result<Positioned<Change>, Error>> {
            let (send, items) = unbounded();
            send.unbounded_send(Ok(Positioned::Session(Session::new(1, 0)))).expect("the feed waits");
            self.answers.lock().expect("no test panicked with it").push_back(Answer::Open(items));
            send
        }

        /// Follows the actors over the feeds handed out.
        fn following(&self) -> Changes {
            let (runtime, answers) = (self.runtime.clone(), Arc::clone(&self.answers));
            let open = move || {
                let answer = answers
                    .lock()
                    .expect("no test panicked with it")
                    .pop_front()
                    .expect("the test answers each opening");
                let mut answer = Some(answer);
                Follow::spawn(&runtime, "session.history.changes", move || -> stream::Boxed<FeedItem> {
                    match answer.take() {
                        Some(Answer::Refused(why)) => {
                            let refused = CallError::from(Error::new(ErrorKind::Unimplemented, why));
                            stream::once(Err(refused)).boxed()
                        }
                        Some(Answer::Open(items)) => stream::once(Ok(Streamed::Opened(())))
                            .chain(items.map(|item| item.map(Streamed::Item).map_err(CallError::from)))
                            .boxed(),
                        None => stream::empty().boxed(),
                    }
                })
            };
            Changes::new(Box::new(open), |what| matches!(what, ChangeKind::Actors))
        }

        /// Whether a frame at `at` seconds starts a read; it ends at once. The runtime runs after the frame.
        fn frame(&self, changes: &mut Changes, at: f64) -> bool {
            let start = self.start(changes, at);
            if start {
                changes.done(&self.ctx);
            }
            start
        }

        /// Whether a frame at `at` seconds starts a read, which goes on.
        fn start(&self, changes: &mut Changes, at: f64) -> bool {
            let mut start = false;
            let input = egui::RawInput { time: Some(at), ..egui::RawInput::default() };
            let mut shown = self.ctx.run_ui(input, |ui| start = changes.start(ui.ctx()));
            shown.textures_delta.clear();
            self.manual.settle();
            start
        }
    }

    fn item(what: ChangeKind) -> Result<Positioned<Change>, Error> {
        let rev = Revision { session: SessionId(1), seq: Seq::new(0) };
        Ok(Positioned::item(0, Change { rev, what }))
    }

    fn send(feed: &UnboundedSender<Result<Positioned<Change>, Error>>, kinds: &[ChangeKind]) {
        for what in kinds {
            feed.unbounded_send(item(what.clone())).expect("the feed is followed");
        }
    }

    #[test]
    fn a_read_is_due_once_the_feed_is_open_and_for_each_change_shown_alone() {
        let session = Session1::new();
        let feed = session.open();
        let mut changes = session.following();
        assert!(!session.frame(&mut changes, 0.0), "the feed opens on the runtime, not in the frame");
        assert!(session.frame(&mut changes, 0.1), "read once open");
        assert!(!session.frame(&mut changes, 100.0), "nothing changed, however long ago the read was");
        send(&feed, &[ChangeKind::View, ChangeKind::Tapes]);
        session.manual.settle();
        assert!(!session.frame(&mut changes, 100.1), "nothing the panel shows");
        send(&feed, &[ACTORS, ACTORS]);
        session.manual.settle();
        assert!(session.frame(&mut changes, 100.2), "the actors, one read for both");
        send(&feed, &[ChangeKind::Gap]);
        session.manual.settle();
        assert!(session.frame(&mut changes, 100.3), "changes were missed");
        assert!(!session.frame(&mut changes, 200.0));
    }

    #[test]
    fn a_change_during_a_read_is_read_after_it() {
        let session = Session1::new();
        let feed = session.open();
        let mut changes = session.following();
        assert!(!session.start(&mut changes, 0.0), "opening");
        assert!(session.start(&mut changes, 0.1));
        send(&feed, &[ACTORS]);
        session.manual.settle();
        assert!(!session.start(&mut changes, 0.2), "one read at a time");
        changes.done(&session.ctx);
        assert!(session.start(&mut changes, 0.3), "what the first read may have missed");
    }

    #[test]
    fn a_feed_that_ends_is_opened_again_and_the_area_read() {
        let session = Session1::new();
        let feed = session.open();
        let _next = session.open();
        let mut changes = session.following();
        assert!(!session.frame(&mut changes, 0.0), "opening");
        assert!(session.frame(&mut changes, 0.1));
        drop(feed);
        session.manual.settle();
        assert!(session.frame(&mut changes, 0.2), "it ended: what it would have told is read");
        assert!(!session.frame(&mut changes, 1.0), "no hurry: readers that replace each other must not spin");
        assert!(!session.frame(&mut changes, 1.3), "opening again");
        assert!(session.frame(&mut changes, 1.4), "opened again");
        assert!(!session.frame(&mut changes, 9.0));
        assert_eq!(changes.refused(), None);
    }

    #[test]
    fn without_a_feed_the_area_is_read_each_time_it_is_refused() {
        let session = Session1::new();
        session.refuse("no such command");
        session.refuse("no such command");
        let _feed = session.open();
        let mut changes = session.following();
        assert!(!session.frame(&mut changes, 0.0), "opening");
        assert!(session.frame(&mut changes, 0.1), "refused: read without it");
        assert!(changes.refused().is_some_and(|why| why.contains("no such command")), "{:?}", changes.refused());
        assert!(!session.frame(&mut changes, 0.5));
        assert!(!session.frame(&mut changes, 1.2), "opening again");
        assert!(session.frame(&mut changes, 1.3), "refused again");
        assert!(!session.frame(&mut changes, 2.4), "opening again");
        assert!(session.frame(&mut changes, 2.5), "open");
        assert_eq!(changes.refused(), None);
    }

    #[test]
    fn a_read_is_due_at_the_soonest_time_named() {
        let session = Session1::new();
        let _feed = session.open();
        let mut changes = session.following();
        assert!(!session.frame(&mut changes, 0.0), "opening");
        assert!(session.frame(&mut changes, 0.1));
        changes.read_within(&session.ctx, Duration::from_secs(5));
        changes.read_within(&session.ctx, Duration::from_secs(60));
        assert!(!session.frame(&mut changes, 4.9));
        assert!(session.frame(&mut changes, 5.1));
        assert!(!session.frame(&mut changes, 61.0), "that read named no time");
    }
}
