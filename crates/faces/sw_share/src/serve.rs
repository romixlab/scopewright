//! What a guest's calls do: each is checked against who calls, how much it asks for and what is shared, before and after every
//! wait.

use crate::guests::{Key, LOOK_CALLS_MAX};
use crate::share::{Admission, Share, Standing};
use core::num::NonZeroUsize;
use core::time::Duration;
use exact_units::Bytes;
use std::sync::{Arc, Weak};
use sw_share_guest_api::{
    ByteRange, FILE_NAME_MAX, FileBytesOwned, FilesNowOwned, Generation, GuestError, KnockOwned, LookOwned, NAME_MAX, PeopleMark,
    PeopleNowOwned, RANGES_WIRE_MAX, Seen, TITLE_MAX,
};
use tokio::sync::OwnedSemaphorePermit;
use wire_weaver::call::{CallError, Error};
use wire_weaver::{CallContext, Peer};
use wire_weaver_client::in_process::TokioClock;
use wire_weaver_server::{Backend, Connection, Limits, Listener, Pumps, Server, Serves};
use ww_api::prelude::MaxLen;
use ww_iroh::Bounds;
use ww_si::Millis;

/// How long a knock waits for the person's answer before the guest asks again.
pub(crate) const KNOCK_WAIT: Duration = Duration::from_secs(10);
/// The longest wait for a change of the files.
pub(crate) const CHANGE_WAIT_MAX: Duration = Duration::from_secs(20);
/// How often the files are measured while a guest waits for a change.
const MEASURE_EVERY: Duration = Duration::from_millis(500);
/// How often a guest who waits for a look learns who came and left.
const PRESENCE_EVERY: Duration = Duration::from_secs(1);

type Reply<T> = Result<T, CallError<GuestError>>;

/// Serves the guests of `share` on `listener` until the link is let go.
pub(crate) async fn serve<L: Listener>(share: Weak<Share>, listener: L, bounds: Bounds, requests_max: NonZeroUsize) {
    let connections_max = bounds.streams_total_max();
    let calls_max = requests_max.get().saturating_add(LOOK_CALLS_MAX);
    let limits = Limits {
        connections_max,
        requests_max: connections_max.saturating_mul(calls_max),
        calls_max,
        pending_max: calls_max,
        ..Limits::default()
    };
    let make = move |connection: &Connection| Served {
        guest: GuestService { share: Weak::clone(&share) },
        pumps: connection.pumps.clone(),
    };
    let config = ww_device::LinkConfig::new(
        sw_share_guest_api::SHARE_GUEST_API_FULL_GID,
        sw_share_guest_api::SHARE_GUEST_API_WIRE_VERSION,
        api_server::api_hash(),
        api_server::image_facts(),
        ww_client_server::COMPACT_VERSION,
    );
    let server = Server::new(TokioClock::new()).limits(limits);
    let served = server.serve(config, listener, make, core::future::pending::<()>());
    if served.await.is_err() {
        crate::marks::failed("serve", std::io::ErrorKind::ConnectionAborted);
    }
}

/// The guest API of one share.
struct GuestService {
    share: Weak<Share>,
}

/// One connection's server.
struct Served {
    guest: GuestService,
    pumps: Pumps,
}

impl Serves for Served {
    type Service = GuestService;
    type Pumps = Pumps;

    fn service(&self) -> &GuestService {
        &self.guest
    }

    fn pumps(&self) -> &Pumps {
        &self.pumps
    }
}

impl Backend for Served {}

mod api_server {
    wire_weaver::ww_codegen!(
        sw_share_guest_api :: ShareGuestApi for super::Served,
        server = true,
        serve_trait = "sw_share_guest_api::ShareGuest",
    );
}

impl GuestService {
    /// The share, and the key the caller's connection proved.
    fn caller(&self, cx: &CallContext) -> Reply<(Arc<Share>, Key)> {
        let share = self.share.upgrade().ok_or(CallError::Api(GuestError::NotLetIn))?;
        match cx.peer {
            Peer::Key(key) => Ok((share, key.0)),
            _ => Err(Error::denied("the connection proved no key").into()),
        }
    }
}

/// One of the guest's requests that run at once.
fn request(admission: &Admission) -> Reply<OwnedSemaphorePermit> {
    Arc::clone(&admission.requests).try_acquire_owned().or(Err(CallError::Api(GuestError::Busy)))
}

/// One of the guest's calls about looks.
fn look_call(admission: &Admission) -> Reply<OwnedSemaphorePermit> {
    Arc::clone(&admission.look_calls).try_acquire_owned().or(Err(CallError::Api(GuestError::Busy)))
}

/// What `work` gives on the one thread that reads files for guests.
async fn on_disk<T: Send + 'static>(share: &Share, work: impl FnOnce() -> T + Send + 'static) -> Reply<T> {
    let turn = Arc::clone(&share.common.disk).acquire_owned().await;
    let turn = turn.map_err(|closed| Error::unavailable(closed.to_string()))?;
    let done = tokio::task::spawn_blocking(move || {
        // held by the work itself: a call given up does not let a second one start beside it
        let _turn = turn;
        work()
    });
    done.await.map_err(|failed| Error::internal(failed.to_string()).into())
}

/// Measures the files of `share` and gives what changed after `seen`, or how the list stands without a change.
async fn measured(share: &Arc<Share>, seen: Seen) -> Reply<(Option<FilesNowOwned>, FilesNowOwned)> {
    let mut files = Arc::clone(&share.files).lock_owned().await;
    let result = on_disk(share, move || {
        let measured = files.measure();
        (measured, files.since(seen), files.unchanged())
    });
    let (measured, changed, unchanged) = result.await?;
    match measured {
        Ok(()) => {
            share.set_trouble(None);
            Ok((changed, unchanged))
        }
        Err(error) => {
            share.set_trouble(Some(format!("The project's files cannot be read: {error}")));
            Err(CallError::Api(GuestError::Unreadable))
        }
    }
}

impl sw_share_guest_api::ShareGuest for GuestService {
    async fn knock(&self, cx: &CallContext, name: MaxLen<String, NAME_MAX>) -> Reply<KnockOwned> {
        let (share, key) = self.caller(cx)?;
        let mut news = share.news.subscribe();
        share.knock(&key, &name).map_err(CallError::Api)?;
        let mut waited = core::pin::pin!(tokio::time::sleep(KNOCK_WAIT));
        loop {
            match share.standing(&key) {
                Standing::In => {
                    let limits = share.admission(&key).map_err(CallError::Api)?.limits();
                    let title = MaxLen::new(crate::name::title(&share.title, TITLE_MAX)).expect("cut to TITLE_MAX");
                    return Ok(KnockOwned::Welcome { title, limits });
                }
                Standing::Out => return Err(CallError::Api(GuestError::NotLetIn)),
                Standing::Asks => {}
            }
            tokio::select! {
                told = news.changed() => told.map_err(|gone| Error::unavailable(gone.to_string()))?,
                () = &mut waited => return Ok(KnockOwned::Waits),
            }
        }
    }

    async fn files(&self, cx: &CallContext, seen: Seen, wait: Millis<u32>) -> Reply<FilesNowOwned> {
        let (share, key) = self.caller(cx)?;
        let _request = request(&share.admission(&key).map_err(CallError::Api)?)?;
        let until = tokio::time::Instant::now() + Duration::from_millis(u64::from(wait.get())).min(CHANGE_WAIT_MAX);
        loop {
            let (changed, unchanged) = measured(&share, seen).await?;
            // the person may have ended the guest meanwhile
            share.admission(&key).map_err(CallError::Api)?;
            if let Some(changed) = changed {
                return Ok(changed);
            }
            let next = tokio::time::Instant::now() + MEASURE_EVERY;
            if next > until {
                return Ok(unchanged);
            }
            tokio::time::sleep_until(next).await;
        }
    }

    async fn read(
        &self,
        cx: &CallContext,
        name: MaxLen<String, FILE_NAME_MAX>,
        generation: Generation,
        ranges: MaxLen<Vec<ByteRange>, RANGES_WIRE_MAX>,
    ) -> Reply<FileBytesOwned> {
        let (share, key) = self.caller(cx)?;
        let admission = share.admission(&key).map_err(CallError::Api)?;
        let _request = request(&admission)?;
        let readable = share
            .files
            .lock()
            .await
            .readable(&name, generation, ranges.to_vec(), &admission)
            .map_err(CallError::Api)?;
        let len = readable.len;
        {
            let turn = Arc::clone(&admission.turn).acquire_owned().await;
            let _turn = turn.map_err(|closed| Error::unavailable(closed.to_string()))?;
            let wait = share.common.upload.admit(share.common.time.now(), len, || share.common.carried());
            share.common.time.sleep(wait).await;
        }
        // the person may have ended the guest during the wait
        share.admission(&key).map_err(CallError::Api)?;
        let bytes = on_disk(&share, move || readable.read()).await?;
        let bytes = bytes.or(Err(CallError::Api(GuestError::Unreadable)))?;
        share.send(&key, Bytes::new(len.get())).map_err(CallError::Api)?;
        Ok(FileBytesOwned { bytes })
    }
    async fn look(&self, cx: &CallContext, look: LookOwned) -> Reply<()> {
        let (share, key) = self.caller(cx)?;
        let _call = look_call(&share.admission(&key).map_err(CallError::Api)?)?;
        share.look(&key, &look).map_err(CallError::Api)
    }

    async fn people(&self, cx: &CallContext, seen: PeopleMark, wait: Millis<u32>) -> Reply<PeopleNowOwned> {
        let (share, key) = self.caller(cx)?;
        let _call = look_call(&share.admission(&key).map_err(CallError::Api)?)?;
        share.may_hear(&key).map_err(CallError::Api)?;
        let until = tokio::time::Instant::now() + Duration::from_millis(u64::from(wait.get())).min(CHANGE_WAIT_MAX);
        let mut news = share.looks.subscribe();
        loop {
            // refused once the person ended the guest
            let people = share.people(&key).map_err(CallError::Api)?;
            let now = tokio::time::Instant::now();
            if people.mark != seen || now >= until {
                return Ok(people);
            }
            tokio::select! {
                told = news.changed() => told.map_err(|gone| Error::unavailable(gone.to_string()))?,
                () = tokio::time::sleep_until((now + PRESENCE_EVERY).min(until)) => {}
            }
        }
    }
}
