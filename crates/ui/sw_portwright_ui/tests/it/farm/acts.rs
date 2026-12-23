//! The buttons for all dongles or the picked ones: the question before, and what became of each after it.

use super::rack::{Rack, click, has, is_off, on, pick, point, told, wait};
use egui::Key;
use egui_kittest::kittest::Queryable as _;
use portwright_api::{Ampere, PowerError, VbusState};
use sw_panel_testkit::{shows, until};
use ww_si::Millis;

#[test]
fn a_cut_of_several_asks_first_and_names_each() {
    let rack = Rack::of(3);
    let mut h = rack.live(None);
    rack.until(&mut h, "the button", |h| has(h, "Cut 3"));
    click(&mut h, "Cut 3");
    h.step();
    assert!(has(&h, "Cut 3 dongles?"));
    for index in 0..3 {
        assert_eq!(told(&h, index), [""], "the question names it by its role and its serial number");
        assert!(rack.is_on(index), "nothing is sent before the answer");
    }
    click(&mut h, "Cut");
    rack.until(&mut h, "the end", |h| shows(h, "Cut: 3 of 3 dongles done"));
    for index in 0..3 {
        assert!(!rack.is_on(index));
        assert_eq!(told(&h, index), ["done"]);
    }
}

#[test]
fn escape_enter_and_cancel_send_nothing() {
    let rack = Rack::of(2);
    let mut h = rack.live(None);
    rack.until(&mut h, "the button", |h| has(h, "Cycle 2"));
    for answer in [Some(Key::Escape), Some(Key::Enter), None] {
        click(&mut h, "Cycle 2");
        h.run_steps(2);
        assert!(has(&h, "Cycle 2 dongles?"));
        match answer {
            Some(key) => h.key_press(key),
            None => h.get_by_label("Cancel").click(),
        }
        h.run_steps(3);
        assert!(!has(&h, "Cycle 2 dongles?"), "{answer:?} closes the question");
    }
    assert_eq!((rack.cycles(0), rack.cycles(1)), (0, 0));
}

#[test]
fn one_that_refuses_is_told_with_its_reason() {
    let rack = Rack::of(3);
    rack.mocks[1].answer("plug.vbus_cycle", &Err::<VbusState, _>(PowerError::CycleRunning));
    let mut h = rack.live(None);
    rack.until(&mut h, "the button", |h| has(h, "Cycle 3"));
    click(&mut h, "Cycle 3");
    click(&mut h, "Cycle");
    rack.until(&mut h, "the end", |h| shows(h, "Cycle: 2 of 3 dongles done"));
    assert_eq!(
        (told(&h, 0), told(&h, 1), told(&h, 2)),
        (vec!["done".into()], vec!["failed".into()], vec!["done".into()])
    );
    assert!(shows(&h, "A power cycle is running"), "the dongle's reason shows");
    assert_eq!((rack.cycles(0), rack.cycles(2)), (1, 1));
    click(&mut h, "Close");
    h.step();
    assert!(told(&h, 1).is_empty());
}

#[test]
fn a_cut_is_done_only_once_the_dongle_says_so() {
    let rack = Rack::of(2);
    let mut h = rack.live(None);
    rack.until(&mut h, "the button", |h| has(h, "Cut 2"));
    click(&mut h, "Cut 2");
    click(&mut h, "Cut");
    // the clock of the dongle stands still from here on: it takes the request and tells no change
    until(&mut h, "the answer", |_| !rack.is_on(0));
    h.run_steps(20);
    assert_eq!((told(&h, 0), told(&h, 1)), (vec!["asked".into()], vec!["waits".into()]));
    assert!(rack.is_on(1), "the next one waits for the first");
    wait(&mut h, Millis::new(3_500));
    until(&mut h, "the end of its time", |h| told(h, 0) == ["failed"]);
    assert!(shows(&h, "says that its plug is still on"));
    until(&mut h, "the next one", |_| !rack.is_on(1));
    rack.mocks[1].advance(Millis::new(100));
    until(&mut h, "the end", |h| shows(h, "Cut: 1 of 2 dongles done"));
    assert_eq!(told(&h, 1), ["done"]);
}

#[test]
fn the_question_keeps_its_dongles_while_others_come_and_go() {
    let mut rack = Rack::of(3);
    let mut h = rack.live(None);
    rack.until(&mut h, "the button", |h| has(h, "Cut 3"));
    click(&mut h, "Cut 3");
    h.step();
    rack.unplug(1);
    rack.add(on(Ampere::milli(100)));
    rack.until(&mut h, "both changes", |h| told(h, 1) == ["left"] && shows(h, "pw3: live"));
    assert!(told(&h, 3).is_empty(), "the new one is not part of the question");
    click(&mut h, "Cut");
    rack.until(&mut h, "the end", |h| shows(h, "Cut: 2 of 3 dongles done"));
    assert_eq!(told(&h, 1), ["left"]);
    assert!(rack.is_on(3), "nobody was asked about it");
    assert!(!rack.is_on(0) && !rack.is_on(2));
}

#[test]
fn the_buttons_reach_the_picked_ones() {
    let rack = Rack::of(3);
    let mut h = rack.live(None);
    for name in ["pw0", "pw2"] {
        pick(&mut h, name);
    }
    rack.until(&mut h, "the picked ones", |h| has(h, "2 picked") && has(h, "Cut 2"));
    click(&mut h, "Cut 2");
    h.step();
    assert!(told(&h, 1).is_empty(), "only the picked ones are named");
    click(&mut h, "Cut");
    rack.until(&mut h, "the end", |h| shows(h, "Cut: 2 of 2 dongles done"));
    assert_eq!([0, 1, 2].map(|index| rack.is_on(index)), [false, true, false]);
}

#[test]
fn one_picked_dongle_is_cycled_at_once() {
    let rack = Rack::of(2);
    let mut h = rack.live(None);
    pick(&mut h, "pw1");
    rack.until(&mut h, "the button", |h| has(h, "Cycle 1"));
    click(&mut h, "Cycle 1");
    rack.until(&mut h, "the cycle", |_| rack.cycles(1) == 1);
    assert!(!shows(&h, "Cycle 1 dongle?"));
    assert_eq!(rack.cycles(0), 0);
}

#[test]
fn one_dongle_that_is_not_picked_or_not_shown_is_asked_about() {
    for (is_picked, filter) in [(false, None), (false, Some("trouble")), (true, Some("trouble"))] {
        for (act, button, title) in [("Cut", "Cut 1", "Cut 1 dongle?"), ("Cycle", "Cycle 1", "Cycle 1 dongle?")] {
            let rack = Rack::of(1);
            let mut h = rack.live(None);
            if is_picked {
                pick(&mut h, "pw0");
            }
            if let Some(filter) = filter {
                click(&mut h, filter);
            }
            rack.until(&mut h, "the button", |h| has(h, button) && has(h, "1 picked") == is_picked);
            click(&mut h, button);
            h.run_steps(3);
            assert!(has(&h, title), "{act}, picked: {is_picked}, filter: {filter:?}");
            assert_eq!(told(&h, 0), [""], "the question names it");
            assert_eq!((rack.is_on(0), rack.cycles(0)), (true, 0), "nothing is sent before the answer");
            click(&mut h, act);
            rack.until(&mut h, "the end", |h| told(h, 0) == ["done"]);
            assert_eq!((rack.is_on(0), rack.cycles(0)), if act == "Cut" { (false, 0) } else { (true, 1) });
        }
    }
}

#[test]
fn a_button_that_reaches_none_says_why() {
    let mut rack = Rack::empty();
    rack.add(sw_mock_portwright::mock::MockState::default());
    let mut h = rack.live(None);
    rack.until(&mut h, "the switch", |h| shows(h, "VBUS of pw0") && !is_off(h, "VBUS of pw0"));
    for label in ["Cut 0", "Cycle 0", "Update 0"] {
        assert!(is_off(&h, label), "{label}");
    }
    let at = h.get_by_label("Cut 0").rect().center();
    point(&mut h, at);
    assert!(shows(&h, "None of them is on and can be switched."));
}
