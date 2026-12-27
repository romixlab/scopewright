//! A device's stream opened once for all who read it (DEV-37), against the fake's `uart[0].rx`, which a second open
//! ends as on a real device.

use futures_lite::StreamExt as _;
use futures_lite::future::poll_once;
use futures_lite::stream;
use std::sync::Arc;
use sw_devices::{SHARED_ITEMS_MAX, SharedStreams, device_streams};
use sw_fake_device::{FakePortwright, FakeUart};
use wire_weaver::CallContext;
use wire_weaver::by_path::{ByPath, PathAnswer, PathOp};
use wire_weaver::call::{BoxFuture, Error, ErrorKind, ItemStream, item_stream};
use wire_weaver::slot::MountBackend;
use wire_weaver::stream::{Cause, Cursor, Positioned, Run, Session};
use wire_weaver::ww_api::mount::MountPresenceOwned;
use ww_self::ApiBundleOwned;
use ww_uart::Second;

type Items = ItemStream<Positioned<Vec<u8>>>;

/// The session the fake's `rx` is in.
const SESSION: u32 = 1;

/// A fake dongle behind [SharedStreams], and the path of its `uart[0].rx`.
struct Bench {
    fake: Arc<FakePortwright>,
    shared: SharedStreams,
    rx: Vec<u32>,
}

impl Bench {
    async fn new() -> Self {
        let fake = Arc::new(FakePortwright::new());
        let rx = path_of(&fake, "uart[0].rx").await;
        Self { shared: SharedStreams::new(fake.clone()), fake, rx }
    }

    fn uart(&self) -> &FakeUart {
        &self.fake.uarts()[0]
    }

    async fn ask(&self, op: PathOp) -> Result<Items, Error> {
        self.shared.request(&CallContext::local(), &self.rx, op).await?.into_positioned()
    }

    async fn open(&self) -> Items {
        self.ask(PathOp::Open(Vec::new())).await.expect("the port's rx opens")
    }

    /// Receives `bytes`; the time does not matter here.
    fn receive(&self, bytes: &[u8]) {
        self.uart().receive(Second::milli(1u16), bytes);
    }
}

async fn path_of(device: &FakePortwright, name: &str) -> Vec<u32> {
    let found = device_streams(device, &CallContext::local()).await.expect("the fake describes itself");
    found.streams.into_iter().find(|stream| stream.name == name).expect("the fake has it").path
}

/// What `items` has now, without a wait, each in few words.
async fn come(items: &mut Items) -> Vec<String> {
    let mut come = Vec::new();
    while let Some(next) = poll_once(items.next()).await {
        let Some(item) = next else {
            come.push("end".to_owned());
            break;
        };
        come.push(match item.expect("no error") {
            Positioned::Session(session) => format!("session {} from {}", session.session, session.live_from),
            Positioned::Item { pos, units, .. } => format!("{units} at {pos}"),
            Positioned::Gap { at, units, cause, .. } => format!("{units} lost at {at}: {cause:?}"),
            Positioned::BackfillDone => "backfill done".to_owned(),
            Positioned::Disconnected => "disconnected".to_owned(),
            other => format!("{other:?}"),
        });
    }
    come
}

#[tokio::test]
async fn two_readers_get_every_byte_of_one_stream() {
    let bench = Bench::new().await;
    let (mut first, mut second) = (bench.open().await, bench.open().await);
    assert_eq!(bench.uart().rx_opens(), 1, "the device's stream is opened once");
    bench.receive(b"boot");
    bench.receive(b"ok");
    let all = ["session 1 from 0", "4 at 0", "2 at 4"];
    assert_eq!(come(&mut first).await, all);
    assert_eq!(come(&mut second).await, all);

    drop(first);
    bench.receive(b"on");
    assert_eq!(come(&mut second).await, ["2 at 6"], "the other goes on");
    drop(second);
    assert!(!bench.uart().is_rx_open(), "the last one closed it");
    drop(bench.open().await);
    assert_eq!(bench.uart().rx_opens(), 2, "one who comes later opens it again");
}

#[tokio::test]
async fn one_who_comes_later_starts_at_the_next_item() {
    let bench = Bench::new().await;
    let mut first = bench.open().await;
    bench.receive(b"boot");
    assert_eq!(come(&mut first).await, ["session 1 from 0", "4 at 0"]);
    let mut second = bench.open().await;
    bench.receive(b"ok");
    assert_eq!(come(&mut second).await, ["session 1 from 4", "2 at 4"]);
    assert_eq!(come(&mut first).await, ["2 at 4"]);
}

#[tokio::test]
async fn a_resume_goes_on_from_its_cursor_and_ends_nobodys_stream() {
    let bench = Bench::new().await;
    let mut first = bench.open().await;
    bench.receive(b"boot");
    bench.receive(b"ok");
    assert_eq!(come(&mut first).await.len(), 3, "a session and two chunks");
    let mut resumed = bench.ask(PathOp::Resume(Cursor { session: SESSION, pos: 4 })).await.expect("resumed");
    bench.receive(b"on");
    assert_eq!(come(&mut resumed).await, ["session 1 from 4", "2 at 4", "2 at 6"]);
    assert_eq!(come(&mut first).await, ["2 at 6"]);
    let other = bench.ask(PathOp::Resume(Cursor { session: SESSION + 1, pos: 4 })).await;
    assert_eq!(
        come(&mut other.expect("resumed")).await,
        ["session 1 from 8"],
        "a session that ended is not resumed"
    );
    assert_eq!(bench.uart().rx_opens(), 1);
}

#[tokio::test]
async fn a_refused_open_says_why_to_each_and_the_next_one_opens() {
    let bench = Bench::new().await;
    bench.uart().refuse_rx_once();
    let error = bench.ask(PathOp::Open(Vec::new())).await.err().expect("refused");
    assert_eq!(error.kind(), ErrorKind::Common);
    assert!(error.common_error().is_some(), "{error}");
    assert!(error.to_string().contains("the test refuses this open"), "{error}");
    assert_eq!(come(&mut bench.open().await).await, ["session 1 from 0"]);
}

#[tokio::test]
async fn an_item_the_device_lacks_stays_unimplemented() {
    let lacking = SharedStreams::new(Arc::new(Lacking(FakePortwright::new())));
    let path = path_of(&FakePortwright::new(), "uart[0].rx").await;
    let error = lacking
        .request(&CallContext::local(), &path, PathOp::Open(Vec::new()))
        .await
        .err()
        .expect("not there");
    assert_eq!(error.kind(), ErrorKind::Unimplemented);
}

#[tokio::test]
async fn an_end_is_told_to_every_reader_and_the_next_open_starts_anew() {
    let bench = Bench::new().await;
    let (mut first, mut second) = (bench.open().await, bench.open().await);
    bench.uart().end_rx();
    assert_eq!(come(&mut first).await.last().map(String::as_str), Some("end"));
    let mut again = bench.open().await;
    assert_eq!(come(&mut again).await, ["session 1 from 0"], "the ended one is not shared");
    assert_eq!(come(&mut second).await.last().map(String::as_str), Some("end"));
}

/// An open that was given up before the device answered leaves the others waiting for the same one.
#[tokio::test]
async fn an_open_given_up_leaves_the_others_theirs() {
    let bench = Bench::new().await;
    let cx = CallContext::local();
    let given_up = bench.shared.request(&cx, &bench.rx, PathOp::Open(Vec::new()));
    let mut second = bench.open().await;
    drop(given_up);
    bench.receive(b"boot");
    assert_eq!(come(&mut second).await, ["session 1 from 0", "4 at 0"]);
}

#[tokio::test]
async fn a_reader_far_behind_is_told_what_it_missed() {
    let count = SHARED_ITEMS_MAX.get() + 10;
    let flood = SharedStreams::new(Arc::new(Flood { model: FakePortwright::new(), count }));
    let path = path_of(&FakePortwright::new(), "uart[0].rx").await;
    let open = || async {
        let answer = flood.request(&CallContext::local(), &path, PathOp::Open(Vec::new())).await;
        answer.and_then(PathAnswer::into_positioned).expect("opened")
    };
    let (mut quick, mut slow, mut unread) = (open().await, open().await, open().await);
    let first = poll_once(slow.next()).await.flatten().expect("the first item came").expect("no error");
    assert!(matches!(first, Positioned::Session(_)), "a session comes first");
    let all = come(&mut quick).await;
    assert_eq!(all.len(), usize::try_from(count).expect("fits") + 1, "a session and every item");
    assert_eq!(come(&mut slow).await, [format!("{count} lost at 0: {:?}", Cause::Host)]);
    let start = format!("session 1 from {count}");
    assert_eq!(come(&mut unread).await, [start], "one that read nothing yet starts at the newest");
}

/// A dongle whose firmware leaves out what is asked for.
struct Lacking(FakePortwright);

/// A dongle whose `rx` gives `count` items at once, then nothing.
struct Flood {
    model: FakePortwright,
    count: u64,
}

/// `$device` as a mounted device with the model of its field `$model`, and `$answer` to every request.
macro_rules! answers {
    ($device:ident, $model:tt, |$this:ident| $answer:expr) => {
        impl ByPath for $device {
            fn api(&self) -> Option<Arc<ApiBundleOwned>> {
                self.$model.api()
            }

            fn request<'a>(&'a self, _cx: &'a CallContext, _path: &'a [u32], _op: PathOp) -> BoxFuture<'a, Result<PathAnswer, Error>> {
                let $this = self;
                Box::pin(core::future::ready($answer))
            }
        }

        impl MountBackend for $device {
            fn presence(&self) -> MountPresenceOwned {
                self.$model.presence()
            }

            fn presence_changes(&self) -> ItemStream<MountPresenceOwned> {
                self.$model.presence_changes()
            }
        }
    };
}

answers!(Lacking, 0, |_this| Err(ErrorKind::Unimplemented.into()));
answers!(Flood, model, |this| {
    let session = Positioned::Session(Session::new(SESSION, 0));
    let item = |pos| Positioned::Item {
        pos,
        units: 1,
        t: None,
        clock_epoch: None,
        run: Run::Live,
        value: Vec::new(),
    };
    let items = stream::iter((0..this.count).map(item)).chain(stream::pending());
    Ok(PathAnswer::Positioned {
        opened: Vec::new(),
        items: item_stream(stream::once(session).chain(items).map(Ok)),
    })
});
