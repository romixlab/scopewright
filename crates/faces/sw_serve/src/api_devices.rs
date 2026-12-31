//! The devices of the command API for a program (SCR-3): what `mounts!(devices)` leaves to its server.
//!
//! A request below `devices.<role>` goes through the gate and to the device beside the connection, so one that waits for the
//! person holds up no other. Calls, reads and writes are served; a device's streams, sinks and observed values are refused
//! with a text that says so.
//!
//! A request names the API it was built for, and the slot refuses it once another one is there. One that names none, of a
//! program built before that, is refused where the device's API has a tag: which one it was built for is never guessed.

use crate::api_server::{ApiServer, api_impl};
use core::future::pending;
use std::collections::HashMap;
use std::sync::Arc;
use sw_api::Scopewright as _;
use sw_commands::Served;
use tokio::task::{AbortHandle, Id, JoinError, JoinSet};
use wire_weaver::by_path::PathOp;
use wire_weaver::call::Error;
use wire_weaver::prelude::{GetResult, RpcResult, SerializeShrinkWrapOwned as _, UNib32};
use wire_weaver::slot::MountChanged;
use wire_weaver::{CallContext, CommonError, Context, EventOut, EventWriter, Failure, MessageSink, Route, ValidIndicesOwned, forward};
use wire_weaver_client::ww_client_server::mount::{MountAnswer, MountRequest};
use wire_weaver_client::ww_client_server::path_op::slot_failure_error;
use wire_weaver_client::ww_client_server::{Error as WireError, ErrorKind, RequestKind, ResourceIndex, StreamSideband, util};
use wire_weaver_server::{PumpId, Serves as _};
use ww_api::mount::{MountNameOwned, MountPresenceOwned};
use ww_keyed::KeyEvent;

/// Most requests of one program to devices that run at once.
const REQUESTS_MAX: usize = 16;

/// Most bytes of a device's model in one event.
const MODEL_CHUNK_MAX: usize = 4096;

/// The pump of the stream `devices_keys`. The generated pumps have numbers of their own, none of which is one of these two.
const KEYS_PUMP: u64 = u64::MAX;

/// The pumps that watch a device's presence, by its index.
const PRESENCE_PUMP: u64 = u64::MAX - 1;

/// Where errors of this file say they come from; the generated server numbers its own from 1.
const ERROR_SITE: u32 = 60_000;

/// Refuses what is not served of a device.
const NOT_SERVED: &str = "a program outside the app calls, reads and writes a device; its streams are recorded and read as tracks";

/// Refuses a request that does not say which API of the device it was built for.
const NAMES_NO_API: &str = "this program does not say which API of the device its request was built for: build it with a newer wire_weaver";

/// What a device answered.
enum Answered {
    /// The bytes of a call's or a read's value; none for one without.
    Value(Vec<u8>),
    /// Its model, asked for by introspection; empty when it has none.
    Model(Vec<u8>),
}

/// Where the answer to a request goes.
#[derive(Clone, Copy)]
struct Asked {
    /// 0 when no answer is expected.
    // spirit-level: allow(exact-units-plain-number) the request's number, a plain u32 in wire_weaver's CallContext and events
    seq: u32,
    route: Route,
}

/// The answer to one request.
struct Done {
    asked: Asked,
    how: Result<Answered, Refused>,
}

/// Why a request has no value.
enum Refused {
    /// The gate or the device said no.
    Failed(Failure),
    /// This program has as many requests running as it may.
    TooMany,
    /// It is of a kind that is not served.
    NotServed,
    /// Its bytes are no request.
    Unreadable,
}

impl Refused {
    /// As the program is told it.
    fn error(&self) -> WireError<'_> {
        let kind = match self {
            Self::Failed(failure) if names_no_api(failure) => ErrorKind::UserStr(NAMES_NO_API),
            Self::Failed(failure) => return slot_failure_error(ERROR_SITE, failure),
            Self::TooMany => ErrorKind::Overloaded,
            Self::NotServed => ErrorKind::UserStr(NOT_SERVED),
            Self::Unreadable => ErrorKind::ArgsDesFailed,
        };
        WireError::new(ERROR_SITE, kind)
    }
}

/// Whether the slot refused a request that names no API, where the device's has a tag.
fn names_no_api(failure: &Failure) -> bool {
    MountChanged::of(failure.error()).is_some_and(|changed| changed.built_for.is_none() && changed.now.is_some())
}

/// What a request wants of its device, of what is served.
enum Wanted {
    /// This of the item at the path.
    Item(Vec<u32>, PathOp),
    /// The device's model.
    Model,
}

impl Wanted {
    /// What `request` wants, with the API it names; the reason for one that is not served.
    fn of(request: &MountRequest<'_, '_>) -> Result<Self, Refused> {
        let path: Vec<u32> = request.path.iter().map(|id| id.get().0).collect();
        if path.is_empty() && matches!(request.request.kind, RequestKind::Introspect) {
            return Ok(Self::Model);
        }
        match request.path_op() {
            Ok(Some(op)) if matches!(op.innermost(), PathOp::Call(_) | PathOp::Read | PathOp::Write(_)) => Ok(Self::Item(path, op)),
            Ok(_) => Err(Refused::NotServed),
            Err(_undecodable) => Err(Refused::Unreadable),
        }
    }

    /// Asks the device at `index` for it, through the gate, as `cx`.
    async fn answered(self, served: &Served, cx: &CallContext, index: ResourceIndex) -> Result<Answered, Error> {
        let slot = served.devices(cx, index.get().0).await?;
        match self {
            Self::Item(path, op) => slot.enter(cx, &path, op).await?.into_bytes().map(Answered::Value),
            Self::Model => match slot.api(cx).await? {
                Some(model) => model.to_ww_bytes_owned().map(Answered::Model).map_err(Error::internal),
                None => Ok(Answered::Model(Vec::new())),
            },
        }
    }
}

/// The requests of one program to devices, each in a task of its own that ends with the connection.
pub(crate) struct Requests {
    served: Arc<Served>,
    running: JoinSet<Result<Answered, Error>>,
    asked: HashMap<Id, (Asked, AbortHandle)>,
    done: Vec<Done>,
}

impl Requests {
    pub(crate) fn new(served: Arc<Served>) -> Self {
        Self {
            served,
            running: JoinSet::new(),
            asked: HashMap::new(),
            done: Vec::new(),
        }
    }

    /// Starts `request` to the device at `index`, made as `cx`.
    fn start(&mut self, cx: CallContext, index: ResourceIndex, request: &MountRequest<'_, '_>) {
        let asked = Asked { seq: cx.seq, route: Route::reply_to(&cx) };
        let wanted = match Wanted::of(request) {
            Ok(wanted) => wanted,
            Err(why) => return self.done.push(Done { asked, how: Err(why) }),
        };
        if self.running.len() >= REQUESTS_MAX {
            return self.done.push(Done { asked, how: Err(Refused::TooMany) });
        }
        let served = self.served.clone();
        let task = self.running.spawn(async move { wanted.answered(&served, &cx, index).await });
        self.asked.insert(task.id(), (asked, task));
    }

    /// Waits until there is something to [answer](Self::answer). Cancel-safe.
    pub(crate) async fn wait(&mut self) {
        if !self.done.is_empty() {
            return;
        }
        loop {
            match self.running.join_next_with_id().await {
                Some(ended) => {
                    if self.took(ended) {
                        return;
                    }
                }
                None => pending::<()>().await,
            }
        }
    }

    /// Keeps the answer of the task that `ended`; `false` for one the program cancelled.
    fn took(&mut self, ended: Result<(Id, Result<Answered, Error>), JoinError>) -> bool {
        let (id, how) = match ended {
            Ok((id, how)) => (id, how),
            Err(error) if error.is_cancelled() => {
                self.asked.remove(&error.id());
                return false;
            }
            Err(error) => (error.id(), Err(Error::internal(error))),
        };
        let Some((asked, _)) = self.asked.remove(&id) else { return false };
        self.done.push(Done {
            asked,
            how: how.map_err(|error| Refused::Failed(Failure::from(error))),
        });
        true
    }

    /// Ends the request `seq`, whose answer the program does not want any more; what it asked the person is withdrawn.
    // spirit-level: allow(exact-units-plain-number) the request's number, a plain u32 in wire_weaver_server's Backend
    pub(crate) fn cancel(&mut self, seq: u32) {
        for (asked, task) in self.asked.values() {
            if asked.seq == seq {
                task.abort();
            }
        }
        self.done.retain(|done| done.asked.seq != seq);
    }

    /// Sends the answers that are there.
    pub(crate) async fn answer(&mut self, out: &mut EventWriter<'_, impl MessageSink>) {
        while let Some(ended) = self.running.try_join_next_with_id() {
            self.took(ended);
        }
        for Done { asked, how } in core::mem::take(&mut self.done) {
            let Asked { seq, route } = asked;
            if seq == 0 {
                continue;
            }
            let sent = match &how {
                Ok(Answered::Value(value)) => {
                    out.send_reply_with(route, |scratch| util::ser_value_event(scratch, seq, value).map(<[u8]>::len))
                        .await
                }
                Ok(Answered::Model(model)) => send_model(out, asked, model).await,
                Err(why) => {
                    let error = why.error();
                    out.send_reply_with(route, |scratch| util::ser_err_event(scratch, seq, error.clone()).map(<[u8]>::len))
                        .await
                }
            };
            if sent.is_err() {
                let error = WireError::new(ERROR_SITE, ErrorKind::ResponseSerFailed);
                // A program that is gone hears nothing; one whose answer was too long hears that.
                let _gone = out
                    .send_reply_with(route, |scratch| util::ser_err_event(scratch, seq, error.clone()).map(<[u8]>::len))
                    .await;
            }
        }
    }
}

/// Sends `model` as introspection data goes out: its bytes in pieces under the request's number, then the end.
async fn send_model(
    out: &mut EventWriter<'_, impl MessageSink>,
    Asked { seq, route }: Asked,
    model: &[u8],
) -> Result<(), wire_weaver::SendError> {
    for piece in model.chunks(MODEL_CHUNK_MAX) {
        out.send_reply_with(route, |scratch| util::ser_stream_data_bytes_event(scratch, seq, &[], piece).map(<[u8]>::len))
            .await?;
    }
    out.send_reply_with(route, |scratch| {
        util::ser_stream_sideband_event(scratch, seq, &[], StreamSideband::Close).map(<[u8]>::len)
    })
    .await
}

/// The handlers the generated server calls for the devices.
impl ApiServer {
    pub(crate) async fn valid_indices_root_devices(&self, cx: &CallContext) -> Result<ValidIndicesOwned, Failure> {
        self.served.devices_valid_indices(cx).await.map_err(Failure::from)
    }

    pub(crate) async fn devices_index_of(&self, cx: &mut Context<'_, impl EventOut>, key: MountNameOwned) -> RpcResult<Option<UNib32>> {
        let index = self.served.devices_index_of(cx.call(), key).await;
        forward::call(index.map(|index| index.map(UNib32)))
    }

    pub(crate) async fn get_devices_key(
        &self,
        cx: &mut Context<'_, impl EventOut>,
        [index]: [ResourceIndex; 1],
    ) -> GetResult<MountNameOwned, CommonError<'_>> {
        forward::read(self.served.devices_key(cx.call(), index.get().0).await)
    }

    /// Opens the stream of the roles that come and go.
    pub(crate) async fn devices_keys(&mut self, cx: &mut Context<'_, impl EventOut>) -> RpcResult<()> {
        let items = match self.served.devices_keys(cx.call()).await {
            Ok(items) => items,
            Err(error) => return RpcResult::Failed(Failure::from(error)),
        };
        let items = forward::until_error_map(items, |event| match event {
            KeyEvent::Added { index, key } => KeyEvent::Added { index: UNib32(index), key },
            KeyEvent::Removed { index } => KeyEvent::Removed { index: UNib32(index) },
            KeyEvent::Unknown(other) => KeyEvent::Unknown(other),
        });
        let item = |event: &KeyEvent<UNib32, MountNameOwned>, buf: &mut [u8]| {
            api_impl::stream_data_ser().devices_keys(event, buf).map(<[u8]>::len)
        };
        let end = |buf: &mut [u8]| api_impl::stream_data_ser().devices_keys_sideband(StreamSideband::Close, buf).map(<[u8]>::len);
        self.pumps().add_ending(PumpId::new(KEYS_PUMP), items, item, Some(end));
        RpcResult::Ready(())
    }

    pub(crate) async fn close_devices_keys(&mut self, _cx: &mut Context<'_, impl EventOut>) {
        self.pumps().remove(PumpId::new(KEYS_PUMP));
    }

    pub(crate) async fn sideband_devices_keys(
        &mut self,
        _cx: &mut Context<'_, impl EventOut>,
        _sideband: StreamSideband,
    ) -> Option<StreamSideband> {
        None
    }

    /// Reads whether a device is there, and watches it from then on for a program that observes it.
    pub(crate) async fn get_devices_presence(
        &self,
        cx: &mut Context<'_, impl EventOut>,
        [index]: [ResourceIndex; 1],
    ) -> GetResult<MountPresenceOwned, CommonError<'_>> {
        let index = index.get().0;
        // An update is read outside any request, so the caller is written in here too.
        let cx = self.caller.context(cx.call());
        let read = async {
            let slot = self.served.devices(&cx, index).await?;
            // Watched before it is read, so no change between the two is missed.
            self.pumps().watch(PumpId::indexed(PRESENCE_PUMP, &[index]), slot.presence_changes(&cx).await?);
            slot.presence(&cx).await
        };
        forward::read(read.await)
    }

    /// Marks the devices whose presence changed, for the next update. It takes every change there is: the API has no other
    /// observed value.
    pub(crate) fn note_presence(&mut self) {
        for changed in self.pumps().take_changed() {
            if let (PRESENCE_PUMP, &[index]) = (changed.id(), changed.indices()) {
                self.mark_changed_devices_presence([ResourceIndex::new(UNib32(index))]);
            }
        }
    }

    pub(crate) async fn devices_request(
        &mut self,
        cx: &mut Context<'_, impl EventOut>,
        [index]: [ResourceIndex; 1],
        request: MountRequest<'_, '_>,
    ) -> MountAnswer<'_> {
        self.requests.start(*cx.call(), index, &request);
        MountAnswer::Forwarded
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wire_weaver::ww_version::{ApiHashOwned, ApiHashPairOwned};
    use ww_api::mount::ApiTag;

    /// The tag of an API whose hash has `byte` in each byte.
    fn tag(byte: u8) -> Option<ApiTag> {
        let hash = ApiHashOwned { hash: vec![byte; 8] };
        ApiTag::of_owned(&ApiHashPairOwned { with_docs: hash.clone(), no_docs: hash })
    }

    fn refused(built_for: Option<ApiTag>, now: Option<ApiTag>) -> Refused {
        Refused::Failed(Error::from(MountChanged::new(built_for, now)).into())
    }

    #[test]
    fn a_program_that_names_no_api_is_told_to_update() {
        let refused = refused(None, tag(1));
        assert!(matches!(refused.error().kind(), ErrorKind::UserStr(NAMES_NO_API)));
        assert!(NAMES_NO_API.contains("build it with a newer wire_weaver"), "{NAMES_NO_API}");
    }

    #[test]
    fn a_program_that_names_another_api_is_told_that_it_changed() {
        for now in [tag(2), None] {
            let refused = refused(tag(1), now);
            assert!(matches!(refused.error().kind(), ErrorKind::MountChanged));
        }
    }
}
