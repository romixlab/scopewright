//! The people at the other end of a link opened here (SHR-3): where this window looks goes to them, and where they look
//! comes back.
//!
//! One call tells and one asks, each again only once the one before is answered. So a slow link carries the newest look
//! and never a queue of old ones.

use crate::looks::{LOOK_EVERY, name_of, read, sent};
use crate::road::Road;
use crate::share::locked;
use core::time::Duration;
use std::sync::{Arc, Mutex};
use sw_commands::{LinkEnd, Look, Onlooker, OnlookerId};
use sw_share_api::JoinId;
use sw_share_guest_api::{PeopleMark, PeopleNowOwned};
use tokio::sync::watch;
use tokio::time::Instant;

/// How long one call waits for the others to move.
const WAIT: Duration = crate::serve::CHANGE_WAIT_MAX;
/// How long the other PC is left alone after a call failed.
const AGAIN_AFTER: Duration = Duration::from_secs(1);

/// Those at the other end of one link, and what they are told.
pub(crate) struct Company {
    join: JoinId,
    /// Where this PC's window looks.
    own: watch::Sender<Look>,
    /// Where the others look, with when that came.
    others: Mutex<Vec<(Onlooker, Instant)>>,
}

impl Company {
    pub(crate) fn new(join: JoinId) -> Self {
        Self {
            join,
            own: watch::Sender::new(Look::default()),
            others: Mutex::default(),
        }
    }

    /// This PC's window looks so now.
    pub(crate) fn look(&self, look: &Look) {
        self.own.send_if_modified(|own| {
            let is_new = own != look;
            if is_new {
                own.clone_from(look);
            }
            is_new
        });
    }

    /// The others, as they were told last.
    pub(crate) fn others(&self) -> Vec<Onlooker> {
        let others = locked(&self.others);
        let aged = others.iter().map(|(other, came)| Onlooker {
            still: other.still.saturating_add(came.elapsed()),
            ..other.clone()
        });
        aged.collect()
    }

    /// Nobody is there any more.
    fn clear(&self) {
        locked(&self.others).clear();
    }

    /// Tells and asks over `road` until the other PC lets this one look no more. `news` is told when somebody looked.
    pub(crate) async fn keep(self: Arc<Self>, road: Arc<Road>, news: Arc<dyn Fn() + Send + Sync>) {
        tokio::select! {
            () = self.tell(&road) => {}
            () = self.hear(&road, &*news) => {}
        }
        self.clear();
        news();
    }

    async fn tell(&self, road: &Road) {
        let mut own = self.own.subscribe();
        loop {
            let look = sent(&own.borrow_and_update());
            match road.look(look).await {
                Ok(()) => tokio::time::sleep(LOOK_EVERY).await,
                Err(_) if road.standing().is_over => return,
                Err(_) => {
                    // what it says by then goes out, whether it changed or not
                    tokio::time::sleep(AGAIN_AFTER).await;
                    continue;
                }
            }
            if own.changed().await.is_err() {
                return;
            }
        }
    }

    async fn hear(&self, road: &Road, news: &(dyn Fn() + Send + Sync)) {
        let mut seen = PeopleMark::default();
        loop {
            match road.people(seen, WAIT).await {
                Ok(now) => {
                    let is_new = now.mark != seen;
                    seen = now.mark;
                    self.take(&now);
                    if is_new {
                        news();
                    }
                    tokio::time::sleep(LOOK_EVERY).await;
                }
                Err(_) => {
                    self.clear();
                    news();
                    if road.standing().is_over {
                        return;
                    }
                    seen = PeopleMark::default();
                    tokio::time::sleep(AGAIN_AFTER).await;
                }
            }
        }
    }

    /// Takes the answer `now`: its names are checked, and a look that says no sense is none.
    fn take(&self, now: &PeopleNowOwned) {
        let came = Instant::now();
        let others = now.people.iter().map(|person| {
            let other = Onlooker {
                id: OnlookerId { link: LinkEnd::Opened(self.join), person: person.id },
                name: name_of(person.id, &person.name),
                still: Duration::from_millis(u64::from(person.still.get())),
                look: read(&person.look).unwrap_or_default(),
            };
            (other, came)
        });
        *locked(&self.others) = others.collect();
    }
}
