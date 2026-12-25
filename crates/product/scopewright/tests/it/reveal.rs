//! A widget asked to the front by a command (AI-28): its tab, its page and its project come forward.

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use futures_lite::future::block_on;
use scopewright::pages::Page;
use sw_api::Scopewright as _;
use sw_api::sw_api_types::{RoleOwned, SourceRefOwned, WidgetRefOwned, WidgetSourceOwned};
use sw_api::sw_layouts_api::Layouts as _;
use sw_api::sw_session_api::Session as _;
use sw_panels::Opener;
use ve_app::prelude::Widget;
use wire_weaver::CallContext;
use wire_weaver::prelude::MaxLen;

use crate::keep::{until, with_data};
use crate::settled::TestSession;
use crate::tabs::current;
use crate::ui::{Settled, app_on};

/// Opens the API view of the device connected as `role`, as an agent does.
fn open(session: &TestSession, role: &str) -> WidgetRefOwned {
    let source = SourceRefOwned {
        role: RoleOwned(MaxLen::new(role.to_owned()).expect("short")),
        path: MaxLen::new(String::new()).expect("empty"),
    };
    let kind = MaxLen::new(sw_panels::DEVICE_API.to_owned()).expect("short");
    let layouts = session.served().layouts();
    block_on(layouts.open_widget(&CallContext::local(), kind, Some(WidgetSourceOwned::Device(source)), None, None, None))
        .expect("a known kind")
        .widget
}

/// Asks for `widget` at the front, as an agent does.
fn reveal(session: &TestSession, widget: WidgetRefOwned) {
    block_on(session.served().layouts().reveal(&CallContext::local(), widget)).expect("it is open");
}

/// Whether the view of the device `role` is drawn: its tab is the active one of its tile, on the page shown.
fn shows(h: &Harness<'static, Settled>, role: &str) -> bool {
    h.query_by_label(&format!("No device connected as {role}, waiting")).is_some()
}

#[test]
fn a_widget_comes_to_the_front_of_its_tile_and_its_page() {
    let session = TestSession::new("roman", [1; 16]);
    let mut h = app_on(session.clone());
    let first = open(&session, "pw0");
    open(&session, "pw1");
    until(&mut h, "the second is in front", |h| shows(h, "pw1") && !shows(h, "pw0"));
    h.state_mut().app_mut().show_page(Page::Devices);
    h.run_steps(4);

    reveal(&session, first);
    until(&mut h, "the first is in front", |h| shows(h, "pw0") && !shows(h, "pw1"));
    assert_eq!(h.state().app().page(), Page::Timeline);
}

/// The person closed one of two tiles that show the same; the layout still has both (PLAT-9).
#[test]
fn a_closed_widget_does_not_bring_its_twin_to_the_front() {
    let session = TestSession::new("roman", [1; 16]);
    let mut h = app_on(session.clone());
    let closed = open(&session, "pw0");
    until(&mut h, "the first is open", |h| shows(h, "pw0"));
    let place = |widget: &dyn Widget| core::ptr::from_ref(widget).cast::<()>().addr();
    let first = h
        .state()
        .app()
        .shell()
        .widgets()
        .filter(|tile| Opener::is_shown_as(&closed, *tile))
        .map(place)
        .next();
    let first = first.expect("it is open");
    let twin = open(&session, "pw0");
    open(&session, "pw1");
    until(&mut h, "the last is in front", |h| shows(h, "pw1") && !shows(h, "pw0"));
    h.state_mut().app_mut().shell_mut().retain(move |widget, _| place(widget) != first);
    h.run_steps(4);

    reveal(&session, closed);
    until(&mut h, "it is said to be closed", |h| {
        h.query_by_label_contains("No tile shows the device-api asked for").is_some()
    });
    assert!(shows(&h, "pw1") && !shows(&h, "pw0"), "the other one stays behind");
    reveal(&session, twin);
    until(&mut h, "the other one is in front", |h| shows(h, "pw0") && !shows(h, "pw1"));
}

#[test]
fn a_widget_of_another_project_brings_its_project_along() {
    let session = TestSession::new("roman", [1; 16]);
    let mut h = app_on(session.clone());
    // a new project takes the place of one that holds nothing
    with_data(&session);
    let bench = current(&session);
    let view = open(&session, "pw1");
    until(&mut h, "the view is open", |h| shows(h, "pw1"));
    let name = MaxLen::new("notes".to_owned()).expect("short");
    let notes = block_on(session.served().session().new(&CallContext::local(), name)).expect("a new session");
    until(&mut h, "the new project is in front", |h| h.state().app().shell().owner() == notes.to_string());
    h.run_steps(4);
    assert!(!shows(&h, "pw1"), "it stays on the desk of its project");

    reveal(&session, view);
    until(&mut h, "the view is back", |h| shows(h, "pw1"));
    assert_eq!(current(&session), bench, "the window is on its project");
}
