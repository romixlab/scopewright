//! Closing the app ends the scripts that run (SCR-1): each has its `on_end`, the ask about unsaved changes names it, and
//! what stays on is told while the window is still there.

use egui::ViewportCommand;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use futures_lite::future::block_on;
use std::sync::Arc;
use sw_api::Scopewright as _;
use sw_commands::Commands;
use sw_panel_testkit::Bench;
use sw_script_api::{CheckReportOwned, NewScriptOwned, ScriptRunId, ScriptRunOn, ScriptRunSpec, ScriptUse, Scripts as _};
use sw_script_rhai::Rhai;
use sw_session_ui::ASK_DISCARD;
use sw_settings::ScriptsSettings;
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;

use crate::keep::{asks, close_window, until, window_commands};
use crate::quit_ask::{answer, closes};
use crate::settled::TestSession;
use crate::ui::{Settled, app_on};

/// The heading over what stays on.
const STILL_ON_TITLE: &str = "Scripts left this on";
/// Its button that closes the app.
const STILL_ON_CLOSE: &str = "Close, leave it on";
/// Its button that keeps the app open.
const STILL_ON_STAY: &str = "Keep open";

/// Switches the plug of `pw0` on and leaves it so.
const LEAVE_ON: &str = r##"pw0.plug.vbus_mode = #{ ForceOn: #{ max_voltage: q("5.5 V") } };"##;

/// The app over a project with the script `power` of `text`, started, on a mock dongle under `pw0`.
fn started(text: &str) -> (TestSession, Bench, Harness<'static, Settled>, ScriptRunId) {
    let session = TestSession::new("roman", [1; 16]);
    let dongle = Bench::start();
    session.commands().mount("pw0", dongle.mock.api()).expect("pw0 is a role");
    let h = app_on(session.clone());
    // after the app, which gives the session its own language: one process per run
    session.commands().use_scripts(Arc::new(Rhai), ScriptsSettings::default());
    let (cx, served) = (CallContext::local(), session.served());
    let run = block_on(async {
        let script = NewScriptOwned {
            name: MaxLen::new("power".to_owned()).expect("a name"),
            used_as: ScriptUse::Program,
            text: MaxLen::new(text.to_owned()).expect("a text"),
        };
        let script = served.scripts().create(&cx, script).await?;
        let CheckReportOwned { revision, list, .. } = served.scripts().check(&cx, script).await?;
        served
            .scripts()
            .run(&cx, ScriptRunSpec { script, revision, on: ScriptRunOn::Session, seen: Some(list) })
            .await
    });
    (session, dongle, h, run.expect("it starts"))
}

/// The mode of the plug, as its debug text.
fn vbus(dongle: &Bench) -> String {
    dongle.mock.look(|state| format!("{:?}", state.plug_vbus_mode))
}

fn is_over(commands: &Commands, run: ScriptRunId) -> bool {
    let status = block_on(commands.clone().served().scripts().status(&CallContext::local(), run));
    status.expect("the run is listed").ended.is_some()
}

#[test]
fn a_script_that_runs_is_named_in_the_ask_and_switches_off_before_the_window_goes() {
    let text = format!("on_end(|| {{ pw0.plug.vbus_mode = \"ForceOff\"; }});\n{LEAVE_ON}\nsleep(q(\"1 h\"));");
    let (session, dongle, mut h, _) = started(&text);
    until(&mut h, "the plug is on", |_| vbus(&dongle).contains("ForceOn"));
    close_window(&mut h);
    asks(&mut h);
    until(&mut h, "the ask names it", |h| h.query_by_label_contains("power").is_some());
    assert!(vbus(&dongle).contains("ForceOn"), "nothing stops before the answer");
    answer(&mut h, ASK_DISCARD);
    closes(&mut h);
    assert!(vbus(&dongle).contains("ForceOff"), "its on_end ran: {}", vbus(&dongle));
    assert!(session.commands().running_scripts(None).is_empty());
    assert!(h.query_by_label(STILL_ON_TITLE).is_none(), "nothing stays on");
}

#[test]
fn what_a_script_left_on_is_told_before_the_window_goes() {
    let (session, dongle, mut h, run) = started(LEAVE_ON);
    until(&mut h, "the end of the script", |_| is_over(session.commands(), run));
    for (button, goes) in [(STILL_ON_STAY, false), (STILL_ON_CLOSE, true)] {
        close_window(&mut h);
        asks(&mut h);
        answer(&mut h, ASK_DISCARD);
        until(&mut h, "what stays on", |h| h.query_by_label(STILL_ON_TITLE).is_some());
        assert!(h.query_by_label_contains("devices.pw0.plug.vbus_mode").is_some(), "it says what");
        answer(&mut h, button);
        if goes {
            closes(&mut h);
        } else {
            until(&mut h, "the app goes on", |h| h.query_by_label(STILL_ON_TITLE).is_none());
            assert!(!window_commands(&h).contains(&ViewportCommand::Close), "the person switches it off first");
        }
    }
    assert!(vbus(&dongle).contains("ForceOn"), "the person left it on");
}
