//! The session's sources: the streams of every device under a role.

use crate::Bench;
use std::sync::Arc;
use sw_api::Scopewright as _;
use sw_session_api::{MissingCause, RecordBlock, Session as _, SourceInfoOwned, SourceKind, Sources as _};
use wire_weaver::CallContext;
use wire_weaver::by_path::{ByPath, PathAnswer, PathOp, not_done};
use wire_weaver::call::{BoxFuture, Error, ItemStream};
use wire_weaver::slot::MountBackend;
use wire_weaver::ww_api::mount::MountPresenceOwned;
use ww_self::{ApiBundleOwned, ApiLevelOwned};

/// A connected device that describes its API as this, or not at all.
struct Mute(Option<Arc<ApiBundleOwned>>);

impl ByPath for Mute {
    fn api(&self) -> Option<Arc<ApiBundleOwned>> {
        self.0.clone()
    }

    fn request<'a>(&'a self, _: &'a CallContext, path: &'a [u32], op: PathOp) -> BoxFuture<'a, Result<PathAnswer, Error>> {
        Box::pin(core::future::ready(Err(not_done(&op, path))))
    }
}

impl MountBackend for Mute {
    fn presence(&self) -> MountPresenceOwned {
        sw_fake_device::FakePortwright::new().presence()
    }

    fn presence_changes(&self) -> ItemStream<MountPresenceOwned> {
        sw_fake_device::FakePortwright::new().presence_changes()
    }
}

fn described() -> Arc<ApiBundleOwned> {
    sw_fake_device::FakePortwright::new().api().expect("the fake describes itself")
}

pub(crate) async fn sources(bench: &Bench) -> Vec<SourceInfoOwned> {
    let cx = Bench::agent();
    bench.served.session().sources().list(&cx).await.expect("the sources are listed").into_inner()
}

#[tokio::test(start_paused = true)]
async fn sources_are_the_streams_of_each_role() {
    let bench = Bench::new();
    let listed = sources(&bench).await;
    let seen: Vec<_> = listed
        .iter()
        .map(|s| (s.source.role.0.as_str(), s.source.path.as_str(), s.kind, s.live, s.blocked))
        .collect();
    let expected = [
        ("pw0", "plug.current", SourceKind::Meter, true, None),
        ("pw0", "plug.port", SourceKind::Port, true, None),
        ("pw0", "ticks", SourceKind::Port, true, None),
        ("pw0", "console[0].received", SourceKind::Port, true, None),
        ("pw0", "console[0].level", SourceKind::Port, true, None),
        ("pw0", "console[0].bytes", SourceKind::Port, true, None),
        ("pw0", "console[1].received", SourceKind::Port, true, None),
        ("pw0", "console[1].level", SourceKind::Port, true, None),
        ("pw0", "console[1].bytes", SourceKind::Port, true, None),
        ("pw0", "i2c[0].slave_events", SourceKind::Port, true, Some(RecordBlock::Arguments)),
        ("pw0", "i2c[1].slave_events", SourceKind::Port, true, Some(RecordBlock::Arguments)),
        ("pw0", "uart[0].rx", SourceKind::Port, true, None),
        ("pw0", "uart[0].monitor", SourceKind::Port, true, Some(RecordBlock::Arguments)),
        ("pw0", "uart[1].rx", SourceKind::Port, true, None),
        ("pw0", "uart[1].monitor", SourceKind::Port, true, Some(RecordBlock::Arguments)),
    ];
    assert_eq!(
        seen, expected,
        "the plug, ticks, both consoles, both I2C buses and both UARTs, each stream with why it cannot be recorded"
    );
    assert_eq!(listed[3].name.as_str(), "pw0 console[0].received");

    bench
        .commands
        .mount("pw1", std::sync::Arc::new(sw_fake_device::FakePortwright::new()))
        .expect("pw1 is a role");
    assert_eq!(sources(&bench).await.len(), 2 * expected.len(), "a second device adds its own");

    bench.commands.unmount("pw0");
    let left = sources(&bench).await;
    assert!(left.iter().all(|s| s.source.role.0.as_str() == "pw1"), "a device taken out has no source: {left:?}");
}

#[tokio::test(start_paused = true)]
async fn a_batched_stream_is_a_source_that_records() {
    let bench = Bench::new();
    bench
        .commands
        .mount("nb0", std::sync::Arc::new(sw_fake_device::FakeNumbers::new()))
        .expect("nb0 is a role");
    let listed = sources(&bench).await;
    let seen: Vec<_> = listed
        .iter()
        .filter(|s| s.source.role.0.as_str() == "nb0")
        .map(|s| (s.source.path.as_str(), s.blocked))
        .collect();
    assert_eq!(
        seen,
        [("numbered", None), ("sampled", None), ("burst", None)],
        "the counted and the plain batched stream record as the counted one does; the sink is no source"
    );
}

/// A device without a source is told with why, so that an empty Record page can say it (P2482#24dec-1354).
#[tokio::test(start_paused = true)]
async fn what_the_list_lacks_is_told_with_why() {
    let bench = Bench::new();
    let missing = async || {
        let told = bench.served.session().sources().missing(&Bench::agent()).await.expect("it is told").into_inner();
        told.into_iter()
            .map(|m| (m.role.0.as_str().to_owned(), m.path.is_some(), m.cause))
            .collect::<Vec<_>>()
    };
    assert_eq!(missing().await, [], "every device tells its sources");
    let role = |name: &str, cause| (name.to_owned(), false, cause);

    bench.commands.mount("mute0", Arc::new(Mute(None))).expect("mute0 is a role");
    let empty = ApiBundleOwned {
        root: ApiLevelOwned { items: Vec::new(), ..described().root.clone() },
        ..(*described()).clone()
    };
    bench.commands.mount("plain0", Arc::new(Mute(Some(empty.into())))).expect("plain0 is a role");
    assert_eq!(missing().await, [role("mute0", MissingCause::Unread), role("plain0", MissingCause::Nothing)]);

    bench.commands.unmount("mute0");
    assert_eq!(missing().await, [role("mute0", MissingCause::NotConnected), role("plain0", MissingCause::Nothing)]);
}

/// A part of an API this app has no definition of is named, and the device's other sources stay (P2482#24dec-1354).
#[tokio::test(start_paused = true)]
async fn a_part_without_a_definition_is_named_and_the_rest_is_listed() {
    let bench = Bench::new();
    let holed = sw_fake_device::FakePortwright::with_model(|model| sw_fake_device::leave_out(model, "plug"));
    bench.commands.mount("holed0", Arc::new(holed)).expect("holed0 is a role");
    let listed = sources(&bench).await;
    let of = |role: &str| {
        listed
            .iter()
            .filter(|s| s.source.role.0.as_str() == role)
            .map(|s| s.source.path.as_str())
            .collect::<Vec<_>>()
    };
    let rest: Vec<_> = of("pw0").into_iter().filter(|path| !path.starts_with("plug.")).collect();
    assert_eq!(of("holed0"), rest);
    let missing = bench.served.session().sources().missing(&Bench::agent()).await.expect("it is told").into_inner();
    let [plug] = missing.as_slice() else {
        panic!("one part: {missing:?}")
    };
    assert_eq!((plug.role.0.as_str(), plug.path.as_ref().map(|path| path.as_str())), ("holed0", Some("plug")));
    assert_eq!(plug.cause, MissingCause::Undefined);
    assert!(plug.why.as_str().contains("acme_api::PlugApi"), "{}", plug.why.as_str());
}
