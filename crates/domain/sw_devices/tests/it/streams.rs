//! The streams found by walking a device's API.

use std::sync::Arc;
use sw_devices::{Blocked, DeviceStream, ELEMENTS_MAX, ElementKey, Feed, StreamsError, device_streams};
use sw_fake_device::{CONSOLE_NAMES, ConsoleNameOwned, FakeMeter, FakePortwright};
use wire_weaver::by_path::{ByPath, PathAnswer, PathOp};
use wire_weaver::call::{BoxFuture, Error};
use wire_weaver::ww_api::prelude::{SerializeShrinkWrapOwned as _, UNib32};
use wire_weaver::{CallContext, ValidIndicesOwned};
use ww_self::ApiBundleOwned;

/// The fake device with its answers changed.
struct Changed {
    inner: FakePortwright,
    api: Option<ApiBundleOwned>,
    /// What each array answers as its elements, instead of the device's own.
    elements: Option<ValidIndicesOwned>,
}

impl Changed {
    fn new() -> Self {
        let inner = FakePortwright::new();
        let api = inner.api().map(|api| (*api).clone());
        Self { inner, api, elements: None }
    }
}

impl ByPath for Changed {
    fn api(&self) -> Option<Arc<ApiBundleOwned>> {
        self.api.clone().map(Arc::new)
    }

    fn request<'a>(&'a self, cx: &'a CallContext, path: &'a [u32], op: PathOp) -> BoxFuture<'a, Result<PathAnswer, Error>> {
        match (&self.elements, &op) {
            (Some(elements), PathOp::Read) => {
                let bytes = elements.to_ww_bytes_owned().expect("indices encode");
                Box::pin(async move { Ok(PathAnswer::Bytes(bytes)) })
            }
            _ => self.inner.request(cx, path, op),
        }
    }
}

fn stream(name: &str, path: &[u32], blocked: Option<Blocked>) -> DeviceStream {
    DeviceStream {
        name: name.to_owned(),
        path: path.to_vec(),
        keys: Vec::new(),
        feed: Feed::Stream,
        series: false,
        blocked,
    }
}

/// `stream`, keyed by `name`'s console: `console[]` is keyed by [ConsoleNameOwned].
fn keyed_stream(name: &str, path: &[u32], console: &str) -> DeviceStream {
    let key = ConsoleNameOwned(console.to_owned()).to_ww_bytes_owned().expect("a short name encodes");
    DeviceStream {
        keys: vec![ElementKey { at: 1, key }],
        ..stream(name, path, None)
    }
}

#[tokio::test]
async fn each_stream_has_its_name_its_path_and_why_it_is_blocked() {
    let found = device_streams(&FakePortwright::new(), &CallContext::local())
        .await
        .expect("the fake describes itself");
    let expected = [
        DeviceStream { series: true, ..stream("plug.current", &[0, 2], None) },
        stream("plug.port", &[0, 3], None),
        stream("ticks", &[2], None),
        keyed_stream("console[0].received", &[4, 0, 0], CONSOLE_NAMES[0]),
        keyed_stream("console[0].level", &[4, 0, 1], CONSOLE_NAMES[0]),
        keyed_stream("console[0].bytes", &[4, 0, 2], CONSOLE_NAMES[0]),
        keyed_stream("console[1].received", &[4, 1, 0], CONSOLE_NAMES[1]),
        keyed_stream("console[1].level", &[4, 1, 1], CONSOLE_NAMES[1]),
        keyed_stream("console[1].bytes", &[4, 1, 2], CONSOLE_NAMES[1]),
        stream("i2c[0].slave_events", &[6, 0, 11], Some(Blocked::Arguments)),
        stream("i2c[1].slave_events", &[6, 1, 11], Some(Blocked::Arguments)),
        stream("uart[0].rx", &[7, 0, 0], None),
        stream("uart[0].monitor", &[7, 0, 7], Some(Blocked::Arguments)),
        stream("uart[1].rx", &[7, 1, 0], None),
        stream("uart[1].monitor", &[7, 1, 7], Some(Blocked::Arguments)),
    ];
    assert_eq!(found.streams, expected);
}

#[tokio::test]
async fn a_keyed_array_names_its_elements() {
    let found = device_streams(&FakePortwright::new(), &CallContext::local())
        .await
        .expect("the fake describes itself");
    let keys: Vec<_> = found
        .streams
        .iter()
        .filter(|stream| stream.name == "console[0].received" || stream.name == "console[1].received")
        .flat_map(|stream| stream.keys.iter())
        .collect();
    let expected: Vec<_> = CONSOLE_NAMES
        .iter()
        .map(|name| ConsoleNameOwned((*name).to_owned()).to_ww_bytes_owned().expect("a short name encodes"))
        .collect();
    assert_eq!(keys.iter().map(|key| key.key.clone()).collect::<Vec<_>>(), expected, "{keys:?}");
    assert!(keys.iter().all(|key| key.at == 1), "the key stands where the console's own index does: {keys:?}");
}

#[tokio::test]
async fn without_a_stable_wire_line_no_stream_records() {
    let mut device = Changed::new();
    device.api.as_mut().expect("the fake's API").wire = None;
    let found = device_streams(&device, &CallContext::local()).await.expect("the streams are still listed");
    assert!(found.streams.iter().all(|s| s.blocked == Some(Blocked::WireLine)), "{:?}", found.streams);
}

#[tokio::test]
async fn a_device_without_introspection_has_no_list() {
    let mut device = Changed::new();
    device.api = None;
    let refused = device_streams(&device, &CallContext::local()).await;
    assert!(matches!(refused, Err(StreamsError::NoApi)), "{refused:?}");
}

#[tokio::test]
async fn an_array_past_the_limit_is_an_error_not_a_cut_list() {
    let mut device = Changed::new();
    let max = u32::try_from(ELEMENTS_MAX).expect("the limit fits u32");
    device.elements = Some(ValidIndicesOwned::Range(UNib32(0)..UNib32(max + 1)));
    let refused = device_streams(&device, &CallContext::local()).await;
    assert!(matches!(refused, Err(StreamsError::TooLarge { max: ELEMENTS_MAX, .. })), "{refused:?}");
}

#[tokio::test]
async fn a_batched_stream_records() {
    let device = sw_fake_device::FakeNumbers::new();
    let found = device_streams(&device, &CallContext::local()).await.expect("the streams are listed");
    let expected = [
        stream("numbered", &[0], None),
        stream("sampled", &[2], None),
        stream("burst", &[3], None),
    ];
    assert_eq!(found.streams, expected, "batched streams are recorded entry by entry, nothing blocks them");
}

/// Every property a host observes is listed at its own path: a number as a series, any other value as a state.
#[tokio::test]
async fn observable_properties_are_listed_with_the_streams() {
    let found = device_streams(&FakeMeter::new(), &CallContext::local()).await.expect("the fake describes itself");
    let seen: Vec<_> = found.streams.iter().map(|s| (s.name.as_str(), s.path.as_slice(), s.feed, s.series)).collect();
    let (plain, sampled) = (Feed::Property { batched: false }, Feed::Property { batched: true });
    let expected: [(&str, &[u32], Feed, bool); 6] = [
        ("rail[0].voltage", &[0, 0, 0], plain, true),
        ("rail[0].current", &[0, 0, 1], sampled, true),
        ("rail[1].voltage", &[0, 1, 0], plain, true),
        ("rail[1].current", &[0, 1, 1], sampled, true),
        ("supply", &[1], plain, false),
        ("limits", &[2], plain, false),
    ];
    assert_eq!(seen, expected, "`number`, which is only read, is no source");
}
