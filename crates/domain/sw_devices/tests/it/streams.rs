//! The streams found by walking a device's API.

use std::sync::Arc;
use sw_devices::{Blocked, DeviceStream, ELEMENTS_MAX, StreamsError, device_streams};
use sw_fake_device::FakePortwright;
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
        series: false,
        blocked,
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
        stream("console[0].received", &[4, 0, 0], None),
        stream("console[0].level", &[4, 0, 1], None),
        stream("console[0].bytes", &[4, 0, 2], Some(Blocked::Positioned)),
        stream("console[1].received", &[4, 1, 0], None),
        stream("console[1].level", &[4, 1, 1], None),
        stream("console[1].bytes", &[4, 1, 2], Some(Blocked::Positioned)),
        stream("i2c[0].slave_events", &[5, 0, 11], Some(Blocked::Positioned)),
        stream("i2c[1].slave_events", &[5, 1, 11], Some(Blocked::Positioned)),
        stream("uart[0].rx", &[6, 0, 0], Some(Blocked::Positioned)),
        stream("uart[0].monitor", &[6, 0, 7], Some(Blocked::Positioned)),
        stream("uart[1].rx", &[6, 1, 0], Some(Blocked::Positioned)),
        stream("uart[1].monitor", &[6, 1, 7], Some(Blocked::Positioned)),
    ];
    assert_eq!(found.streams, expected);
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
