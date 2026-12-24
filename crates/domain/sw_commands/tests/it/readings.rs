//! The commands of an input (REC-16, REC-17, REC-19), each through the gate.

use crate::Bench;
use sw_api::Scopewright as _;
use sw_api_types::{RoleOwned, SourceRefOwned};
use sw_session_api::{InputBlock, InputFormat, InputRate, Inputs as _, Session as _, SessionError, WhenBack};
use wire_weaver::call::{CallError, ErrorKind};
use ww_api::prelude::MaxLen;
use ww_si::Millis;

/// The time between two readings, and the time of one.
const EVERY: Millis<u32> = Millis::new(100);

/// A source of the fake Portwright under pw0.
fn current() -> SourceRefOwned {
    SourceRefOwned {
        role: RoleOwned(MaxLen::new("pw0".to_owned()).expect("short")),
        path: MaxLen::new("plug.current".to_owned()).expect("short"),
    }
}

/// `answer` says that this build does not do it.
fn unavailable<T>(answer: Result<T, CallError<SessionError>>) {
    match answer {
        Err(CallError::Unavailable(_)) => {}
        Err(error) => panic!("refused otherwise: {error}"),
        Ok(_) => panic!("it is served: test what it does"),
    }
}

#[tokio::test(start_paused = true)]
async fn what_is_not_served_yet_says_unavailable() {
    let bench = Bench::new();
    let (session, cx) = (bench.served.session(), Bench::person());
    let inputs = session.inputs();
    unavailable(inputs.list(&cx).await);

    let every = MaxLen::new(vec![current()]).expect("one source");
    match inputs.readings(&cx, every, EVERY, false).await {
        Err(error) => assert_eq!(error.kind(), ErrorKind::Unavailable, "{error}"),
        Ok(_) => panic!("it is served: test what it does"),
    }
    unavailable(inputs.reading(&cx, current(), EVERY).await);
    let format = InputFormat {
        rate: InputRate::new(48_000_000),
        bits: None,
        block: InputBlock::Default,
    };
    unavailable(inputs.set_format(&cx, current(), format).await);
    unavailable(inputs.when_back(&cx, current(), WhenBack::Wait).await);
}
