//! Links that are made up: they show what the test sets and note what reaches them.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use sw_api::sw_api_types::SessionId;
use sw_commands::{Look, NewShare, Onlooker, ShareReply, Sharer, Shown};
use sw_share_api::{
    GuestId, GuestPresence, GuestViewOwned, GuestWay, JoinId, JoinStateOwned, JoinViewOwned, LinkTextOwned, ShareError, ShareId,
    SharePhase, ShareStateOwned, ShareViewOwned,
};
use wire_weaver::call::{BoxFuture, CallError};
use ww_api::prelude::MaxLen;
use ww_si::{Bytes, Secs};

/// The text of every link.
pub const LINK: &str = "https://scopewright.vhrd.tech/s#cGxhbnRlZHNlY3JldA";

#[derive(Default)]
pub struct MadeUp {
    state: Mutex<(Vec<ShareViewOwned>, Vec<JoinViewOwned>)>,
    revision: AtomicU64,
    notes: Mutex<Vec<String>>,
}

impl MadeUp {
    /// Shows these links from now on.
    pub fn set(&self, shares: Vec<ShareViewOwned>, joins: Vec<JoinViewOwned>) {
        *self.state.lock().expect("whole") = (shares, joins);
        self.revision.fetch_add(1, Ordering::SeqCst);
    }

    /// What reached the links since the last call.
    pub fn take(&self) -> Vec<String> {
        core::mem::take(&mut *self.notes.lock().expect("whole"))
    }

    fn note(&self, what: String) {
        self.notes.lock().expect("whole").push(what);
    }
}

fn text<const MAX: usize>(text: &str) -> MaxLen<String, MAX> {
    MaxLen::new(text.to_owned()).expect("short")
}

pub fn guest(id: u32, name: &str, presence: GuestPresence) -> GuestViewOwned {
    GuestViewOwned {
        id: GuestId(id),
        name: text(name),
        key: text("a1b2c3d4"),
        presence,
        way: GuestWay::Direct,
        since: Secs::new(75),
        sent: Bytes::new(3_450_000),
    }
}

pub fn share(id: u32, phase: SharePhase, guests: Vec<GuestViewOwned>) -> ShareViewOwned {
    ShareViewOwned {
        id: ShareId(id),
        title: text("bench"),
        session: None,
        kept: false,
        together: true,
        phase,
        left: Some(Secs::new(14_340)),
        relay: Some(text("https://relay.example/")),
        guests: MaxLen::new(guests).expect("few"),
        sent: Bytes::new(3_450_000),
        turned_away: 2,
        trouble: None,
    }
}

pub fn join(id: u32, state: JoinStateOwned) -> JoinViewOwned {
    JoinViewOwned { id: JoinId(id), title: text("motor"), state, session: None }
}

impl Sharer for MadeUp {
    fn list(&self) -> ShareStateOwned {
        let (shares, joins) = self.state.lock().expect("whole").clone();
        ShareStateOwned {
            shares: MaxLen::new(shares).expect("few"),
            joins: MaxLen::new(joins).expect("few"),
            unavailable: None,
        }
    }

    fn revision(&self) -> u64 {
        1 + self.revision.load(Ordering::SeqCst)
    }

    fn start(&self, _share: NewShare) -> BoxFuture<'static, ShareReply<ShareId>> {
        self.note("start".to_owned());
        Box::pin(async { Ok(ShareId(1)) })
    }

    fn link(&self, _share: ShareId) -> ShareReply<LinkTextOwned> {
        Ok(LinkTextOwned(text(LINK)))
    }

    fn answer(&self, share: ShareId, guest: GuestId, yes: bool) -> ShareReply<()> {
        self.note(format!("answer {} {} {yes}", share.0, guest.0));
        Ok(())
    }

    fn end_guest(&self, share: ShareId, guest: GuestId) -> ShareReply<()> {
        self.note(format!("end_guest {} {}", share.0, guest.0));
        Ok(())
    }

    fn set_together(&self, share: ShareId, on: bool) -> ShareReply<()> {
        self.note(format!("set_together {} {on}", share.0));
        Ok(())
    }

    fn look(&self, _session: SessionId, _look: &Look) {}

    fn onlookers(&self, _session: SessionId) -> Vec<Onlooker> {
        Vec::new()
    }

    fn end(&self, share: ShareId) -> ShareReply<()> {
        self.note(format!("end {}", share.0));
        Ok(())
    }

    fn end_all(&self) {
        self.note("end_all".to_owned());
    }

    fn closed(&self, _session: SessionId) {}

    fn join(&self, _link: &LinkTextOwned, name: &str) -> ShareReply<JoinId> {
        self.note(format!("join {name}"));
        self.set(vec![], vec![join(1, JoinStateOwned::Connecting)]);
        Ok(JoinId(1))
    }

    fn shown(&self, join: JoinId) -> ShareReply<Shown> {
        self.note(format!("show {}", join.0));
        Err(CallError::Api(ShareError::NotReady))
    }

    fn opened(&self, _join: JoinId, _session: SessionId) -> bool {
        true
    }

    fn leave(&self, join: JoinId) -> ShareReply<Option<SessionId>> {
        self.note(format!("leave {}", join.0));
        Ok(None)
    }
}
