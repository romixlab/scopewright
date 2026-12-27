use super::rack::{Rack, on};
use egui::vec2;
use portwright_api::Ampere;
use std::time::{Duration, Instant};
use sw_panel_testkit::{shows, until};
use ww_si::Millis;

#[test]
#[ignore]
fn cost_of_a_frame() {
    let mut rack = Rack::empty();
    for n in 0..20 {
        rack.add(on(Ampere::milli(100 + n)));
    }
    let mut h = rack.open(vec2(1_310.0, 900.0));
    until(&mut h, "every dongle", |h| shows(h, "20 live"));
    let (mut took, mut cpu) = (Vec::new(), Vec::new());
    for frame in 0..2_600_i32 {
        let begin = Instant::now();
        for (n, mock) in (0_i32..).zip(&rack.mocks) {
            mock.with(move |state| state.reading.current = Ampere::milli(100 + (frame * 37 + n * 13) % 300));
        }
        rack.advance(Millis::new(16));
        std::thread::sleep(Duration::from_millis(16).saturating_sub(begin.elapsed()));
        let (at, busy) = (Instant::now(), on_cpu());
        h.step();
        if frame >= 600 {
            took.push(at.elapsed().as_secs_f64() * 1e3);
            cpu.push(on_cpu() - busy);
        }
    }
    for part in cpu.chunks(200) { print!("{:.1} ", part.iter().sum::<f64>() / 200.0); }
    println!("RESULT by 200 frames");
    for (what, mut took) in [("wall", took), ("cpu", cpu)] {
        took.sort_by(f64::total_cmp);
        let mean = took.iter().sum::<f64>() / took.len() as f64;
        println!("RESULT {what} mean {mean:.2} p50 {:.2} p95 {:.2} p99 {:.2} max {:.2} ms", took[1000], took[1900], took[1980], took[1999]);
    }
}

fn on_cpu() -> f64 {
    let said = std::fs::read_to_string("/proc/thread-self/schedstat").expect("linux");
    said.split(' ').next().and_then(|ns| ns.parse::<f64>().ok()).expect("a number") / 1e6
}
