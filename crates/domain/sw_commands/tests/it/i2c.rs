//! I2C calls through the session (I2C-2): whoever sends them, each lands on its bus's I2C track as one transaction,
//! told as a bus monitor tells it.

use crate::Bench;
use sw_api::Scopewright as _;
use sw_api_types::{RoleOwned, SessionTime, SourceRefOwned, TimeRange};
use sw_capture_api::{Capture as _, Detail, ItemFilterOwned, ItemQueryOwned, TrackFilterOwned, TrackKind};
use sw_library_api::{I2cTransactionKindOwned, I2cTransactionOwned};
use wire_weaver::by_path::ByPath as _;
use ww_api::prelude::MaxLen;
use ww_si::{Bytes, Nanos};

/// The item id of `i2c[]` in the fake's root.
const I2C_ITEM: u32 = 6;

/// Sends `kind` to the chip at `addr` on bus 0 of pw0, as the person; the call's own answer is not looked at.
async fn send(bench: &Bench, addr: &str, kind: I2cTransactionKindOwned) {
    let addr = sw_i2c::text::parse_address(addr).expect("an address");
    let transaction = I2cTransactionOwned { name: MaxLen::default(), addr, kind };
    let (method, args) = sw_i2c::call(&transaction).expect("a call");
    let model = bench.device.api().expect("the fake has a model");
    let path = sw_i2c::method_path(&model, &[I2C_ITEM, 0], method).expect("an I2C bus");
    let cx = Bench::person();
    let slot = bench.served.devices(&cx, bench.index).await.expect("pw0 is there");
    slot.call(&cx, &path, args).await.expect("the device answers");
}

/// Reads register 1 of the chip at 0x68 on bus 0, then two bytes of an address no chip has.
pub(crate) async fn two_calls(bench: &Bench) {
    bench.device.i2cs()[0].add_chip(0x68, &[0x00, 0x71]);
    let register = MaxLen::new(vec![0x01]).expect("short");
    send(bench, "0x68", I2cTransactionKindOwned::WriteRead { write: register, len: Bytes::new(1) }).await;
    send(bench, "0x50", I2cTransactionKindOwned::Read { len: Bytes::new(2) }).await;
}

#[tokio::test(start_paused = true)]
async fn each_bus_call_is_a_transaction_on_its_bus_track() {
    let bench = Bench::new();
    two_calls(&bench).await;

    let source = SourceRefOwned {
        role: RoleOwned(MaxLen::new("pw0".to_owned()).expect("short")),
        path: MaxLen::new("i2c[0]".to_owned()).expect("short"),
    };
    let filter = TrackFilterOwned { tape: None, source: Some(source), name: None };
    let page = bench.served.capture().tracks(&Bench::agent(), filter, None, 10).await.expect("listed");
    let [track] = page.tracks.into_inner().try_into().expect("one track for the bus");
    assert_eq!((track.name.as_str(), track.kind), ("I2C i2c[0]", TrackKind::Spans));

    let all = TimeRange::new(SessionTime::new(Nanos::new(0)), SessionTime::new(Nanos::new(i64::MAX))).expect("a range");
    let query = ItemQueryOwned {
        track: track.track,
        range: all,
        filter: ItemFilterOwned { types: MaxLen::default(), text: None, field: None },
        detail: Detail::Line,
        after: None,
        limit: 10,
    };
    let items = bench.served.capture().items(&Bench::agent(), query).await.expect("read");
    let lines: Vec<&str> = items.items.iter().map(|item| item.line.as_str()).collect();
    assert_eq!(lines, ["0x68 W 01 R 71", "0x50 R ×2: NACK on the address"]);
    assert_eq!(crate::defined::undefined(&bench), [""; 0], "every type is defined in its run");
}
