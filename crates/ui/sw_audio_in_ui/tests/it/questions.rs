//! What a card is asked that takes it from the recording of another project waits for the person's answer at the card (DEV-27).

use super::details::details;
use super::{Bench, ROLE, click, until, until_shown};
use egui::accesskit::Role;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use eventfull_audio_in::FakeEndpoint;
use futures_lite::future::block_on;
use sw_audio_in::Act;
use ww_api::prelude::MaxLen;

/// The key of the device bound to [ROLE].
fn bound(bench: &Bench) -> String {
    let devices = block_on(bench.api.hub().devices(&bench.api.cx())).expect("the hub runs").into_inner();
    let of_role = |role: &sw_api::sw_api_types::RoleOwned| role.0.as_str() == ROLE;
    let device = devices.into_iter().find(|device| device.role.as_ref().is_some_and(of_role));
    device.expect("the card has its role").key.0.into_inner()
}

#[test]
fn another_card_takes_the_place_of_one_that_another_project_records_only_after_a_yes() {
    let bench = Bench::new(FakeEndpoint::umc202hd());
    let card = bound(&bench);
    bench.act(Act::Record);
    let name = MaxLen::new("other".to_owned()).expect("short");
    block_on(bench.api.session().new(&bench.api.cx(), name)).expect("room for one more");

    let mut h = details(&bench, None);
    click(&mut h, "Use another device as this input…");
    let entry = h
        .get_all_by_role(Role::Button)
        .filter_map(|node| node.accesskit_node().label())
        .find(|label| label.starts_with("IN 2"));
    click(&mut h, &entry.expect("the other input is listed"));
    until_shown(&mut h, "Another project may record a device that this takes");
    assert_eq!(bound(&bench), card, "it waits");

    click(&mut h, "Cancel");
    until(&mut h, "the question goes", |h| h.query_by_label("Send it").is_none());
    assert_eq!(bound(&bench), card, "nothing changed");
}
