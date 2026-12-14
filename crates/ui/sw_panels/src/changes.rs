//! When a panel that follows the session reads its area again: once the change feed tells of a change it shows, and
//! at a time the panel names, for what ends without a change.

use crate::Api;
use egui::Context;
use std::task::Poll;
use std::time::Duration;
use sw_api::sw_session_api::{Change, ChangeKind};
use ve_basics::calls::{Trigger, waker};
use wire_weaver::CallContext;
use wire_weaver::call::{BoxFuture, ItemStream};
use wire_weaver::stream::Positioned;
use ww_si::units::Item;
use ww_si::{Count, Millis};

/// How long after the feed ended or was refused it is opened again.
const REOPEN: Millis<u32> = Millis::new(1_000);

/// Most items of the feed taken in one frame; the rest wait for the next one.
const ITEMS_PER_FRAME_MAX: Count<Item, u32> = Count::new(1_024);

/// The feed's stream, or why it was refused.
pub(crate) type Opened = Result<ItemStream<Positioned<Change>>, String>;

/// Opens the feed from now on.
pub(crate) type Open = Box<dyn Fn() -> BoxFuture<'static, Opened> + Send>;

/// The `session.changes` of `api`, called as the person at the window.
pub(crate) fn opener(api: Api) -> Open {
    Box::new(move || {
        let api = api.clone();
        Box::pin(async move {
            let opened = api.session().changes(&CallContext::local(), None).await;
            let ((), changes) = opened.map_err(|e| e.to_string())?.map_err(|e| e.to_string())?;
            Ok(changes)
        })
    })
}

/// Where the panel stands with the feed.
enum Link {
    /// Opened again at this time of the window's clock.
    Closed(Millis<u64>),
    Opening(BoxFuture<'static, Opened>),
    Following(ItemStream<Positioned<Change>>),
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

    /// Takes what the feed has, opening it when it is time to.
    fn follow(&mut self, ctx: &Context, now: Millis<u64>) {
        let waker = waker(ctx);
        let mut cx = std::task::Context::from_waker(&waker);
        for _ in 0..ITEMS_PER_FRAME_MAX.get() {
            match &mut self.link {
                Link::Closed(until) if now < *until => return ctx.request_repaint_after(until.saturating_sub(now).into()),
                Link::Closed(_) => self.link = Link::Opening((self.open)()),
                Link::Opening(opening) => {
                    let Poll::Ready(opened) = opening.as_mut().poll(&mut cx) else {
                        return;
                    };
                    // Read after the feed is open, so no change falls between the two; unread without a feed too.
                    self.changed = true;
                    (self.link, self.refused) = match opened {
                        Ok(changes) => (Link::Following(changes), None),
                        Err(why) => (closed(now), Some(why)),
                    };
                }
                Link::Following(changes) => match changes.as_mut().poll_next(&mut cx) {
                    Poll::Pending => return,
                    Poll::Ready(Some(Ok(item))) => self.changed |= is_shown(&item, self.shows),
                    // Another reader took its place, or the session's side of it is gone.
                    Poll::Ready(Some(Err(_)) | None) => self.link = closed(now),
                },
            }
        }
        ctx.request_repaint();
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
fn window_time(ctx: &Context) -> Millis<u64> {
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
    use futures_lite::stream;
    use std::sync::{Arc, Mutex};
    use sw_api::sw_api_types::SessionId;
    use sw_api::sw_session_api::Revision;
    use wire_weaver::call::{Error, item_stream};
    use wire_weaver::stream::Session;
    use ww_si::Seq;

    /// A change of the actors.
    const ACTORS: ChangeKind = ChangeKind::Actors;

    /// The feeds a test hands out, in order: one per opening, each with the items it has.
    type Feeds = Arc<Mutex<Vec<Opened>>>;

    /// Follows the actors over `feeds`.
    fn following(feeds: &Feeds) -> Changes {
        let feeds = feeds.clone();
        let open = move || -> BoxFuture<'static, Opened> {
            let opened = feeds.lock().expect("no test panicked with it").remove(0);
            Box::pin(std::future::ready(opened))
        };
        Changes::new(Box::new(open), |what| matches!(what, ChangeKind::Actors))
    }

    fn item(what: ChangeKind) -> Result<Positioned<Change>, Error> {
        let rev = Revision { session: SessionId(1), seq: Seq::new(0) };
        Ok(Positioned::item(0, Change { rev, what }))
    }

    /// A feed that has the next of `kinds` each time it is polled dry, then ends unless it `stays` open.
    fn feed(kinds: Vec<Vec<ChangeKind>>, stays: bool) -> Opened {
        let mut frames = kinds.into_iter();
        let mut now: Vec<ChangeKind> = Vec::new();
        let mut opened = false;
        Ok(item_stream(stream::poll_fn(move |_| {
            if !opened {
                opened = true;
                return Poll::Ready(Some(Ok(Positioned::Session(Session::new(1, 0)))));
            }
            if !now.is_empty() {
                return Poll::Ready(Some(item(now.remove(0))));
            }
            match frames.next() {
                Some(next) => {
                    now = next;
                    Poll::Pending
                }
                None if stays => Poll::Pending,
                None => Poll::Ready(None),
            }
        })))
    }

    fn feeds(opened: impl IntoIterator<Item = Opened>) -> Feeds {
        Arc::new(Mutex::new(opened.into_iter().collect()))
    }

    /// Whether a frame at `at` seconds starts a read; it ends at once.
    fn frame(ctx: &Context, changes: &mut Changes, at: f64) -> bool {
        let start = start(ctx, changes, at);
        if start {
            changes.done(ctx);
        }
        start
    }

    /// Whether a frame at `at` seconds starts a read, which goes on.
    fn start(ctx: &Context, changes: &mut Changes, at: f64) -> bool {
        let mut start = false;
        let input = egui::RawInput { time: Some(at), ..egui::RawInput::default() };
        let mut shown = ctx.run_ui(input, |ui| start = changes.start(ui.ctx()));
        shown.textures_delta.clear();
        start
    }

    #[test]
    fn a_read_is_due_at_first_and_for_each_change_shown_alone() {
        let ctx = Context::default();
        let kinds = vec![
            vec![],
            vec![ChangeKind::View, ChangeKind::Tapes],
            vec![ACTORS, ACTORS],
            vec![ChangeKind::Gap],
        ];
        let mut changes = following(&feeds([feed(kinds, true)]));
        assert!(frame(&ctx, &mut changes, 0.0), "the first frame reads");
        assert!(!frame(&ctx, &mut changes, 100.0), "nothing changed, however long ago the read was");
        assert!(!frame(&ctx, &mut changes, 100.1), "nothing the panel shows");
        assert!(frame(&ctx, &mut changes, 100.2), "the actors, one read for both");
        assert!(frame(&ctx, &mut changes, 100.3), "changes were missed");
        assert!(!frame(&ctx, &mut changes, 200.0));
    }

    #[test]
    fn a_change_during_a_read_is_read_after_it() {
        let ctx = Context::default();
        let mut changes = following(&feeds([feed(vec![vec![], vec![ACTORS]], true)]));
        assert!(start(&ctx, &mut changes, 0.0));
        assert!(!start(&ctx, &mut changes, 0.1), "one read at a time");
        assert!(!start(&ctx, &mut changes, 0.2), "one read at a time");
        changes.done(&ctx);
        assert!(start(&ctx, &mut changes, 0.3), "what the first read may have missed");
    }

    #[test]
    fn a_feed_that_ends_is_opened_again_and_the_area_read() {
        let ctx = Context::default();
        let mut changes = following(&feeds([feed(vec![vec![]], false), feed(vec![], true)]));
        assert!(frame(&ctx, &mut changes, 0.0));
        assert!(!frame(&ctx, &mut changes, 0.1), "it ended");
        assert!(!frame(&ctx, &mut changes, 1.0), "no hurry: readers that replace each other must not spin");
        assert!(frame(&ctx, &mut changes, 1.2), "opened again");
        assert!(!frame(&ctx, &mut changes, 9.0));
        assert_eq!(changes.refused(), None);
    }

    #[test]
    fn without_a_feed_the_area_is_read_each_time_it_is_asked_for() {
        let ctx = Context::default();
        let no = || Err("no such command".to_owned());
        let mut changes = following(&feeds([no(), no(), feed(vec![], true)]));
        assert!(frame(&ctx, &mut changes, 0.0));
        assert_eq!(changes.refused(), Some("no such command"));
        assert!(!frame(&ctx, &mut changes, 0.5));
        assert!(frame(&ctx, &mut changes, 1.1), "refused again");
        assert!(frame(&ctx, &mut changes, 2.2), "open");
        assert_eq!(changes.refused(), None);
    }

    #[test]
    fn a_read_is_due_at_the_soonest_time_named() {
        let ctx = Context::default();
        let mut changes = following(&feeds([feed(vec![], true)]));
        assert!(frame(&ctx, &mut changes, 0.0));
        changes.read_within(&ctx, Duration::from_secs(5));
        changes.read_within(&ctx, Duration::from_secs(60));
        assert!(!frame(&ctx, &mut changes, 4.9));
        assert!(frame(&ctx, &mut changes, 5.0));
        assert!(!frame(&ctx, &mut changes, 61.0), "that read named no time");
    }
}
