//! The streams found by walking a device's API.

use std::sync::{Arc, Mutex};
use sw_devices::{Blocked, DeviceStream, ELEMENTS_MAX, ElementKey, Feed, PROPERTIES_MAX, StreamsError, device_streams};
use sw_fake_device::{CONSOLE_NAMES, ConsoleNameOwned, FakeMeter, FakePortwright};
use wire_weaver::by_path::{ByPath, PathAnswer, PathOp};
use wire_weaver::call::{BoxFuture, Error, ErrorKind};
use wire_weaver::ww_api::prelude::{SerializeShrinkWrapOwned as _, UNib32};
use wire_weaver::{CallContext, ValidIndicesOwned};
use ww_self::{ApiBundleOwned, ApiItemKindOwned, TypeOwned};

/// The fake device with its answers changed.
struct Changed {
    inner: FakePortwright,
    api: Option<ApiBundleOwned>,
    /// What each array answers as its elements, instead of the device's own.
    elements: Option<ValidIndicesOwned>,
    /// The reads that still fail, and how.
    failing: Mutex<(usize, fn() -> Error)>,
}

impl Changed {
    fn new() -> Self {
        let inner = FakePortwright::new();
        let api = inner.api().map(|api| (*api).clone());
        Self {
            inner,
            api,
            elements: None,
            failing: Mutex::new((0, || Error::unavailable("gone"))),
        }
    }
}

impl ByPath for Changed {
    fn api(&self) -> Option<Arc<ApiBundleOwned>> {
        self.api.clone().map(Arc::new)
    }

    fn request<'a>(&'a self, cx: &'a CallContext, path: &'a [u32], op: PathOp) -> BoxFuture<'a, Result<PathAnswer, Error>> {
        if matches!(op, PathOp::Read) {
            let mut failing = self.failing.lock().expect("no test panicked with it");
            if failing.0 > 0 {
                failing.0 -= 1;
                return Box::pin(core::future::ready(Err(failing.1())));
            }
        }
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
        arguments: Vec::new(),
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
async fn an_array_past_the_limit_is_a_gap_not_a_cut_list() {
    let mut device = Changed::new();
    let max = u32::try_from(ELEMENTS_MAX).expect("the limit fits u32");
    device.elements = Some(ValidIndicesOwned::Range(UNib32(0)..UNib32(max + 1)));
    let found = device_streams(&device, &CallContext::local()).await.expect("the rest is listed");
    assert!(found.streams.iter().all(|s| !s.name.contains('[')), "{:?}", found.streams);
    let console = found.gaps.iter().find(|gap| gap.name == "console").expect("the array is told as missing");
    assert!(matches!(console.why, StreamsError::TooLarge { max: ELEMENTS_MAX, .. }), "{console:?}");
}

/// The page of a board is busy for seconds while the app starts, so an answer comes too late (P2482#24dec-1354).
#[tokio::test]
async fn a_late_answer_about_an_array_is_asked_for_again() {
    let device = Changed::new();
    let all = device_streams(&device, &CallContext::local()).await.expect("the streams are listed").streams;
    *device.failing.lock().expect("free") = (2, || Error::from_kind(ErrorKind::DeadlineExceeded));
    let found = device_streams(&device, &CallContext::local()).await.expect("the streams are listed");
    assert_eq!(found.streams, all);
    assert!(found.gaps.is_empty(), "{:?}", found.gaps);
}

#[tokio::test]
async fn an_array_that_does_not_answer_hides_no_other_stream() {
    let device = Changed::new();
    *device.failing.lock().expect("free") = (1, || Error::unavailable("gone"));
    let found = device_streams(&device, &CallContext::local()).await.expect("the rest is listed");
    assert!(found.streams.iter().any(|s| s.name == "ticks"), "{:?}", found.streams);
    assert!(
        matches!(found.gaps.as_slice(), [gap] if matches!(gap.why, StreamsError::Device(_))),
        "{:?}",
        found.gaps
    );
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

/// Properties past their bound are left out and counted; the streams are all there.
#[tokio::test]
async fn too_many_properties_hide_no_stream() {
    let mut device = Changed::new();
    let streams = device_streams(&device, &CallContext::local()).await.expect("the fake describes itself").streams;
    let meter = FakeMeter::new().api().expect("the fake describes itself");
    let mut property = meter.root.items.iter().find(|item| item.ident == "supply").expect("the meter's supply").clone();
    if let ApiItemKindOwned::Property { ty, .. } = &mut property.kind {
        *ty = TypeOwned::Bool;
    }
    let root = &mut device.api.as_mut().expect("the fake's API").root;
    for n in 0..PROPERTIES_MAX as u32 + 3 {
        property.id = UNib32(1_000 + n);
        property.ident = format!("flag_{n}");
        root.items.push(property.clone());
    }
    property.id = UNib32(5_000);
    property.ident = "long".repeat(200);
    root.items.push(property);

    let found = device_streams(&device, &CallContext::local()).await.expect("the streams are still listed");
    let (properties, others): (Vec<_>, Vec<_>) = found.streams.into_iter().partition(|s| matches!(s.feed, Feed::Property { .. }));
    assert_eq!(others, streams);
    assert_eq!(properties.len(), PROPERTIES_MAX);
    assert_eq!(found.left_out.get(), 4, "three past the bound, one with a path too long");
}

#[tokio::test]
async fn a_part_without_a_definition_hides_no_other_stream() {
    let mut device = Changed::new();
    sw_fake_device::leave_out(device.api.as_mut().expect("the fake's API"), "plug");
    let found = device_streams(&device, &CallContext::local()).await.expect("the rest is listed");
    let whole = device_streams(&FakePortwright::new(), &CallContext::local()).await.expect("every stream");
    let rest: Vec<_> = whole.streams.into_iter().filter(|s| !s.name.starts_with("plug.")).collect();
    assert_eq!(found.streams, rest);
    let [gap] = found.gaps.as_slice() else {
        panic!("one gap: {:?}", found.gaps)
    };
    assert_eq!(gap.name, "plug");
    assert!(
        matches!(&gap.why, StreamsError::Undefined(hole) if hole.named == "acme_api::PlugApi of acme_api 0.3.1"),
        "{:?}",
        gap.why
    );
}
