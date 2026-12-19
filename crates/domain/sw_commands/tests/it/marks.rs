//! What a call leaves in the app's own log: its check by the gate, its wait, the device call, the write of its act.

use crate::Bench;
use logweaver_marks::fakes::{Collect, Owned};
use logweaver_marks::{AsyncEnd, Drain, Filter, Level};
use std::time::Duration;

/// The marks named `name`, each as its arguments in the order they were set.
fn marks<'a>(log: &'a Collect, name: &str) -> Vec<Vec<&'a Owned>> {
    let ids: Vec<_> = log.callsites.iter().filter(|(_, site)| site.name() == name).map(|(id, _)| *id).collect();
    let of_name = log.marks.iter().filter(|mark| ids.contains(&mark.callsite));
    of_name.map(|mark| mark.args.iter().map(|(_, value)| value).collect()).collect()
}

/// The async spans named `name`, each as its arguments in the order they were set and how it ended.
fn spans<'a>(log: &'a Collect, name: &str) -> Vec<(Vec<&'a Owned>, AsyncEnd)> {
    let ids: Vec<_> = log.callsites.iter().filter(|(_, site)| site.name() == name).map(|(id, _)| *id).collect();
    log.marks
        .iter()
        .filter(|mark| ids.contains(&mark.callsite))
        .map(|mark| {
            let end = mark.async_end.expect("call.held and device.call are async spans");
            (mark.args.iter().map(|(_, value)| value).collect(), end)
        })
        .collect()
}

fn text(text: &str) -> Owned {
    Owned::Str(text.to_owned())
}

const CYCLE: &str = "devices.pw0.plug.vbus_cycle";

#[tokio::test(start_paused = true)]
async fn an_approved_call_is_logged_from_the_gate_to_the_tape() {
    logweaver_marks::set_filter(Filter::up_to(Level::Info));
    let bench = Bench::new();
    let call = bench.agent_cycles();
    bench.pending().await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    bench.approve_next().await;
    call.await.expect("the task ends").expect("the cycle runs");
    let mut log = Collect::default();
    Drain::new().drain(&mut log);

    let checks = marks(&log, "gate.check");
    assert!(checks.contains(&vec![&text(CYCLE), &text("hold")]), "{checks:?}");
    assert!(checks.contains(&vec![&text("actors.answer"), &text("allow")]), "{checks:?}");
    let held = spans(&log, "call.held");
    assert_eq!(held, [([&text(CYCLE), &text("approved")].to_vec(), AsyncEnd::Ended)]);
    let calls = spans(&log, "device.call");
    assert!(
        calls
            .iter()
            .any(|(args, end)| args.first() == Some(&&text(CYCLE)) && args.last() == Some(&&Owned::Bool(true)) && *end == AsyncEnd::Ended),
        "{calls:?}"
    );
    assert_eq!(marks(&log, "tape.record_act"), [[&text(CYCLE)]]);
    assert!(log.marks.iter().all(|mark| !mark.args_lost), "every argument fits its mark");
}

#[tokio::test(start_paused = true)]
async fn a_call_given_up_while_it_waits_is_logged_as_dropped() {
    logweaver_marks::set_filter(Filter::up_to(Level::Info));
    let bench = Bench::new();
    let call = bench.agent_cycles();
    bench.pending().await;
    call.abort();
    call.await.expect_err("the call was given up");
    let mut log = Collect::default();
    Drain::new().drain(&mut log);
    assert_eq!(spans(&log, "call.held"), [([&text(CYCLE)].to_vec(), AsyncEnd::Dropped)]);
    assert!(spans(&log, "device.call").is_empty(), "nothing reached the device");
}
