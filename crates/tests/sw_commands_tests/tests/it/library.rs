//! The I2C lists of the library through the gate: saved per bus, read back, listed, deleted when emptied (I2C-1).

use crate::Bench;
use sw_api::Scopewright as _;
use sw_api::sw_api_types::{RoleOwned, SourceRefOwned};
use sw_library_api::{I2cListOwned, I2cTransactionKindOwned, I2cTransactionOwned, Library as _, LibraryError};
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;
use ww_si::Bytes;

fn text<const N: usize>(text: &str) -> MaxLen<String, N> {
    MaxLen::new(text.to_owned()).expect("short")
}

fn bus(path: &str) -> SourceRefOwned {
    SourceRefOwned { role: RoleOwned(text("pw0")), path: text(path) }
}

fn empty() -> I2cListOwned {
    I2cListOwned { transactions: MaxLen::default() }
}

/// A list of one write-read of register `0x75` of the chip at `0x68`.
fn who_am_i() -> I2cListOwned {
    let addr = sw_i2c::text::parse_address("0x68").expect("an address");
    let kind = I2cTransactionKindOwned::WriteRead {
        write: MaxLen::new(vec![0x75]).expect("short"),
        len: Bytes::new(1),
    };
    let transaction = I2cTransactionOwned { name: text("WHO_AM_I"), addr, kind };
    I2cListOwned { transactions: MaxLen::new(vec![transaction]).expect("short") }
}

#[tokio::test(start_paused = true)]
async fn a_list_is_saved_per_bus_and_deleted_when_emptied() {
    let bench = Bench::new();
    let library = bench.served.library();
    let cx = Bench::person();
    assert_eq!(library.i2c_list(&cx, bus("i2c[0]")).await.expect("readable"), empty(), "none saved");

    library.save_i2c_list(&cx, bus("i2c[0]"), who_am_i()).await.expect("saved");
    assert_eq!(library.i2c_list(&cx, bus("i2c[0]")).await.expect("readable"), who_am_i());
    assert_eq!(library.i2c_list(&cx, bus("i2c[1]")).await.expect("readable"), empty(), "per bus");
    assert_eq!(library.i2c_lists(&cx).await.expect("readable").into_inner(), [bus("i2c[0]")]);
    assert!(bench.root.path().join("library/i2c").is_dir(), "in the library's I2C folder");

    library.save_i2c_list(&cx, bus("i2c[0]"), empty()).await.expect("deleted");
    assert!(library.i2c_lists(&cx).await.expect("readable").is_empty(), "an empty list is no list");
}

#[tokio::test(start_paused = true)]
async fn a_bus_path_that_could_leave_the_folder_is_refused() {
    let bench = Bench::new();
    let library = bench.served.library();
    let refused = library.save_i2c_list(&Bench::person(), bus("../i2c[0]"), who_am_i()).await;
    assert!(matches!(refused, Err(CallError::Api(LibraryError::BadBus))), "{refused:?}");
}
