//! Which API a request into a device was built for: another one there now refuses it, before the person is asked and
//! before the device sees it, and a request that names its API is judged as the same request without the name.

use crate::{Bench, threshold_actuates};
use std::sync::Arc;
use sw_api::{DeviceChanged, Scopewright as _, ScopewrightByPath};
use sw_fake_device::{FakePortwright, Hashed};
use sw_script::{Api, Args, Call, Op, Value};
use sw_tree::Device;
use wire_weaver::CallContext;
use wire_weaver::by_path::{ByPath, PathAnswer, PathOp, encode};
use wire_weaver::call::{Error, ErrorKind};
use wire_weaver::slot::MountChanged;
use wire_weaver::ww_api::mount::{ApiTag, MountPresenceOwned};

/// The role of the device.
const ROLE: &str = "pw1";
/// The ids of `bank[0].threshold` in its API.
const THRESHOLD: [u32; 3] = [1, 0, 1];
/// A threshold the device takes.
const SET: u16 = 700;

type Swapped = Hashed<FakePortwright>;

/// A device as [ROLE] on a bench, whose threshold actuates and whose API has a hash.
struct Scene {
    bench: Bench,
    device: Arc<Swapped>,
    inner: Arc<FakePortwright>,
    index: u32,
}

impl Scene {
    fn new() -> Self {
        let bench = Bench::new();
        let inner = Arc::new(FakePortwright::with_model(threshold_actuates));
        let device = Arc::new(Hashed::new(inner.clone(), 1));
        let index = bench.commands.mount(ROLE, device.clone()).expect("a role");
        Self { bench, device, inner, index }
    }

    /// Writes [SET] to the threshold by its path from the root of the command API, for the API with `tag`.
    fn writes(&self, cx: CallContext, tag: Option<ApiTag>) -> tokio::task::JoinHandle<Result<PathAnswer, Error>> {
        let root = ScopewrightByPath::new(self.bench.commands.clone().served()).with_api(sw_commands::api());
        let api = sw_commands::api();
        let devices = api.root.items.iter().find(|item| item.ident == "devices").expect("the devices").id.0;
        let path = [&[devices, self.index, ww_self::mount::API][..], &THRESHOLD].concat();
        let write = PathOp::Write(encode(&SET).expect("a u16"));
        let op = match tag {
            Some(tag) => write.in_mount(tag),
            None => write,
        };
        tokio::spawn(async move { root.request(&cx, &path, op).await })
    }

    /// Whether a request for the threshold reached the device: the session reads other items of it by itself.
    fn is_reached(&self) -> bool {
        self.device.asked().iter().any(|path| path == &THRESHOLD)
    }

    fn threshold(&self) -> Option<u16> {
        self.inner.bank_threshold(0)
    }
}

/// The change `refused` tells of.
fn changed(refused: &Result<PathAnswer, Error>) -> &MountChanged {
    let error = refused.as_ref().expect_err("it is refused");
    MountChanged::of(error).unwrap_or_else(|| panic!("another reason: {error}"))
}

#[tokio::test(start_paused = true)]
async fn a_request_built_for_another_api_never_reaches_the_device() {
    let scene = Scene::new();
    let before = scene.device.tag();
    scene.device.becomes(2);
    // the agent's write would wait for the person if the gate were asked first
    for cx in [Bench::person(), Bench::agent()] {
        let refused = scene.writes(cx, before).await.expect("the task ends");
        assert_eq!((changed(&refused).built_for, changed(&refused).now), (before, scene.device.tag()));
    }
    assert!(!scene.is_reached(), "the device saw nothing");
    assert_eq!(scene.threshold(), Some(0));
}

#[tokio::test(start_paused = true)]
async fn a_request_that_names_no_api_is_refused_where_the_api_has_a_tag() {
    let scene = Scene::new();
    let refused = scene.writes(Bench::person(), None).await.expect("the task ends");
    assert_eq!((changed(&refused).built_for, changed(&refused).now), (None, scene.device.tag()));
    assert!(!scene.is_reached(), "the device saw nothing");
}

#[tokio::test(start_paused = true)]
async fn a_write_that_names_its_api_asks_the_person_as_a_write_does() {
    let scene = Scene::new();
    let written = scene.writes(Bench::agent(), scene.device.tag());
    let approval = scene.bench.pending().await.remove(0);
    assert_eq!(approval.path.as_str(), "devices.pw1.bank[0].threshold");
    assert_eq!(scene.threshold(), Some(0), "it waits");
    scene.bench.approve_next().await;
    written.await.expect("the task ends").expect("approved");
    assert_eq!(scene.threshold(), Some(SET));
    let acts = scene.bench.acts().await;
    assert_eq!(acts.last().expect("the write is an act").path.as_str(), "devices.pw1.bank[0].threshold");
}

#[tokio::test(start_paused = true)]
async fn a_presence_counts_each_load() {
    let scene = Scene::new();
    let cx = Bench::person();
    let load = async || {
        let slot = scene.bench.served.devices(&cx, scene.index).await.expect("served");
        match slot.presence(&cx).await.expect("readable") {
            MountPresenceOwned::Up { load, .. } => load.expect("clients name an API only where loads are counted"),
            other => panic!("not mounted: {other:?}"),
        }
    };
    let first = load().await;
    // the same firmware again
    scene.bench.commands.mount(ROLE, scene.device.clone()).expect("a role");
    assert_ne!(load().await, first);
}

#[tokio::test(start_paused = true)]
async fn a_panel_that_finds_other_firmware_is_told_and_reads_it_anew() {
    let scene = Scene::new();
    let caller = scene.bench.commands.caller();
    let reach = || Device::reach(caller.clone(), ROLE.to_owned());
    let old = reach().await.expect("readable").expect("connected");
    scene.device.becomes(2);

    let refused = old.set("bank[0].threshold", &SET).await.expect_err("it was built for the old firmware");
    assert_eq!(refused.to_string(), "the device or its firmware changed since this was read: read it again");
    assert!(DeviceChanged::is_in(&refused));
    assert_eq!(refused.kind(), ErrorKind::Unavailable);
    assert!(!old.is_current().await);
    assert_eq!(scene.threshold(), Some(0), "nothing was written");

    let new = reach().await.expect("readable").expect("connected");
    assert!(!new.is_same_api(&old) && new.is_current().await);
    new.write::<_, sw_fake_device::FakeError>("bank[0].threshold", &SET)
        .await
        .expect("the device takes it");
    assert_eq!(scene.threshold(), Some(SET));
}

#[tokio::test(start_paused = true)]
async fn a_scripts_call_for_other_firmware_is_refused_and_a_new_table_reaches_it() {
    let scene = Scene::new();
    let root = ScopewrightByPath::new(scene.bench.commands.clone().served()).with_api(sw_commands::api());
    let api = Api::new(Arc::new(root), scene.bench.commands.caller());
    let old = api.table().await.expect("readable");
    scene.device.becomes(2);

    let write = Call {
        path: "devices.pw1.bank[0].threshold".to_owned(),
        op: Op::Write(Value::Integer(SET.into())),
    };
    let refused = api.call(&old, &write).await.expect_err("it was built for the old firmware");
    assert_eq!(refused.to_string(), "the device or its firmware changed since this was read: read it again");
    let not_open = api.open(&old, "devices.pw1.ticks", &Args::None).await.err().expect("nor does a stream open");
    assert!(not_open.to_string().contains("read it again"), "{not_open}");
    assert!(!scene.is_reached(), "the device saw nothing");

    let new = api.table().await.expect("readable");
    api.call(&new, &write).await.expect("the device takes it");
    assert_eq!(scene.threshold(), Some(SET));
}
