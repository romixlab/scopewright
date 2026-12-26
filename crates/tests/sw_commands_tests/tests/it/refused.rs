//! Inputs that do not open for a recording: the others are recorded, and the answer names each one refused.

use crate::Bench;
use crate::record::{of_pw0, record, recorded};
use wire_weaver::call::ErrorKind;

/// The stream of each console that the tests record.
const CONSOLES: [&str; 2] = ["console[0].received", "console[1].received"];

/// A refused input used to end the call with the device's bare error, and nothing was recorded.
#[tokio::test(start_paused = true)]
async fn an_input_the_device_lacks_does_not_stop_the_others() {
    let bench = Bench::new();
    bench.device.consoles()[0].refuse(Some(ErrorKind::Unimplemented));
    let tape = record(&bench, of_pw0(&CONSOLES)).await.expect("the other one records");
    bench.device.consoles()[1].receive("mirror");
    assert_eq!(recorded(&bench, tape, 1).await.len(), 1, "one track, that of the input that opened");
}
