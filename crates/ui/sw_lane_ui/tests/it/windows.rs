//! Panels in two windows, and one nobody sees.

use crate::stand::{Stand, settle, window};
use eventfull_timeline::small::LaneState;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

#[test]
fn two_windows_follow_the_same_value() {
    let mut stand = Stand::new();
    stand.measure_eight();
    let mut windows = [window(&stand), window(&stand)];
    stand.measure(950);
    for h in &mut windows {
        settle(h);
        let newest = h.state().first().newest.as_ref().map(|newest| newest.tick);
        assert_eq!(newest, Some(stand.now()));
    }
}

#[test]
fn a_panel_taken_to_another_window_goes_on_there() {
    let mut stand = Stand::new();
    stand.measure_eight();
    let (mut from, mut to) = (window(&stand), window(&stand));
    let host = from.state_mut().hosts.remove(0);
    settle(&mut from);
    host.home().moved(&to.ctx);
    to.state_mut().hosts.push(host);
    drop(from);

    stand.measure(950);
    settle(&mut to);
    let shown: Vec<_> = to.state().shown.iter().map(|shown| shown.newest.as_ref().map(|newest| newest.tick)).collect();
    assert_eq!(shown, [Some(stand.now()); 2]);
    assert!(to.state().shown.iter().all(|shown| shown.state == LaneState::Live));
}

#[test]
fn a_hidden_panel_asks_for_no_frame() {
    let mut stand = Stand::new();
    stand.measure_eight();
    let mut h = window(&stand);
    h.state_mut().is_hidden = true;
    settle(&mut h);
    // the first value after the last frame may still wake the window, which finds the panel gone
    stand.measure(900);
    settle(&mut h);

    let woken = Arc::new(AtomicU64::new(0));
    let count = Arc::clone(&woken);
    h.ctx.set_request_repaint_callback(move |_| {
        count.fetch_add(1, Ordering::Relaxed);
    });
    stand.measure_eight();
    h.step();
    assert_eq!(woken.load(Ordering::Relaxed), 0);
}
