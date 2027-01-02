//! An agent at a panel file (DEV-41): it writes, checks, opens, reads and uses one, and is asked as without the panel.

use crate::{Bench, params, text};
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Duration;
use sw_api::Scopewright as _;
use sw_api::sw_actors_api::Actors as _;
use sw_api_types::{AnswerOwned, ApprovalOwned};
use sw_fake_device::FakeMeter;
use sw_fake_supply::FakeSupply;
use sw_panel_files::allow::{single, wanted, whole};
use sw_panel_files::file::PanelFile;
use tokio::task::JoinHandle;
use wire_weaver::CallContext;
use wire_weaver::prelude::MaxLen;
use ww_si::{Count, Fixed};

/// Most looks for a question of the gate: the files are read on a thread that the paused clock does not wait for.
const LOOKS_MAX: usize = 5_000;

/// Longer than the same question stays refused after the person refused it once.
const REFUSED_FOR: Duration = Duration::from_secs(11);

/// A panel of the fake supply.
const SUPPLY: &str = r#"panel supply title="Bench supply" words=1 {
    uses {
        device psu api="sw_fake_device" help="The supply on the bench"
        setting timeline-fold-lanes help="Whether lanes start folded"
        setting agents-data-asks help="What agents ask before they read"
    }
    section output title="Output" {
        field set-v to="psu.output.voltage" label="Set voltage" max=(V)24 step=(mV)10 help="What the output holds"
        switch on to="psu.output.enabled" label="Output on"
    }
    reading v of="psu.output.measured_voltage" label="Voltage" digits=4
    reading i of="psu.output.measured_current" label="Current" warn-above=(A)2.5
    button restart does="psu.restart" label="Restart"
    button clear does="psu.output.clear_log" label="Clear the log" {
        off-when "psu.output.enabled" is=#true why="Switch the output off first"
    }
    switch fold to=timeline-fold-lanes label="Fold the lanes"
    reading asks of=agents-data-asks label="Questions"
}
"#;

/// Puts `content` into the project as the panel `name`, as an agent does.
async fn put(bench: &Bench, name: &str, content: &str) {
    let part = json!({
        "path": format!("files/panels/{name}.kdl"), "at": "0 B", "content": { "Text": content }, "is_last": true, "replace": true
    });
    let answer = bench.ok("execute", json!({ "path": "data.put_file", "args": { "part": part } })).await;
    assert!(answer["Err"].is_null(), "{answer}");
}

/// A bench with a supply as `psu` and its panel in the project.
async fn with_supply() -> (Bench, Arc<FakeSupply>) {
    let bench = Bench::new().await;
    bench.commands.set_widget_kinds(["panel-file".to_owned()]);
    let supply = Arc::new(FakeSupply::new());
    bench.commands.mount("psu", supply.clone()).expect("psu is a role");
    put(&bench, "supply", SUPPLY).await;
    (bench, supply)
}

/// Starts `call` of the agent, which the gate may hold.
fn started(bench: &Bench, call: Value) -> JoinHandle<String> {
    let peer = bench.client.peer().clone();
    tokio::spawn(async move { text(&peer.call_tool(params("execute", call)).await.expect("the tool answers")) })
}

/// The one question that a call of the agent waits for.
async fn asked(bench: &Bench) -> ApprovalOwned {
    for _look in 0..LOOKS_MAX {
        let mut pending = bench.pending().await;
        if let Some(approval) = pending.pop() {
            assert!(pending.is_empty(), "one question: {pending:?}");
            return approval;
        }
        tokio::time::sleep(Duration::from_millis(1)).await;
        std::thread::sleep(Duration::from_millis(1));
    }
    panic!("the call asks nobody");
}

async fn answer(bench: &Bench, approval: &ApprovalOwned, answer: AnswerOwned) {
    bench
        .served
        .actors()
        .answer(&CallContext::local(), approval.id, answer)
        .await
        .expect("the person answers");
}

fn refusal() -> AnswerOwned {
    AnswerOwned::Refuse { why: MaxLen::new("not now".to_owned()).expect("short") }
}

fn set(part: &str, value: &str) -> Value {
    json!({ "path": "panels.set", "args": { "name": "supply", "part": part, "value": value } })
}

fn press(part: &str) -> Value {
    json!({ "path": "panels.press", "args": { "name": "supply", "part": part } })
}

/// What `panels.read` tells of the part `id`.
async fn part(bench: &Bench, id: &str) -> Value {
    let shown = bench.ok("query", json!({ "path": "panels.read", "args": { "name": "supply" } })).await;
    let parts = shown["Ok"]["parts"].as_array().unwrap_or_else(|| panic!("{shown}"));
    parts.iter().find(|part| part["part"] == id).unwrap_or_else(|| panic!("no {id}: {shown}")).clone()
}

/// What `panels.check` tells of `panel`.
async fn checked(bench: &Bench, panel: Value) -> Value {
    let found = bench.ok("query", json!({ "path": "panels.check", "args": { "panel": panel } })).await;
    assert!(found["Ok"].is_object(), "{found}");
    found["Ok"].clone()
}

#[tokio::test(start_paused = true)]
async fn an_agent_writes_checks_opens_and_reads_a_panel() {
    let (bench, supply) = with_supply().await;
    supply.measure(Fixed::new(12_000), Fixed::new(3_000));

    let found = checked(&bench, json!({ "File": "supply" })).await;
    assert_eq!(found["faults"], json!([]));
    assert_eq!(found["devices"][0]["role"], "psu");
    let set_v = &found["parts"][0];
    assert_eq!((&set_v["part"], &set_v["names"]), (&json!("set-v"), &json!("psu.output.voltage")));
    assert_eq!((&set_v["line"], &set_v["finds"]), (&json!("8 line"), &json!("Fits")));

    let opened = bench.ok("execute", json!({ "path": "panels.open", "args": { "name": "supply" } })).await;
    assert_eq!(opened["Ok"]["widget"]["kind"], "panel-file", "{opened}");

    let set_v = part(&bench, "set-v").await;
    assert_eq!((&set_v["value"], &set_v["unit"], &set_v["off"]), (&json!("5.000"), &json!("V"), &Value::Null));
    assert!(set_v["takes"].as_str().is_some_and(|takes| takes.contains("up to 24")), "{set_v}");
    let current = part(&bench, "i").await;
    assert!(current["warning"].as_str().is_some_and(|why| why.contains("above")), "{current}");
    assert!(part(&bench, "v").await["value"].as_str().is_some_and(|value| value.starts_with("12.0")));
    assert!(bench.pending().await.is_empty(), "a look asks nobody");
}

/// A panel named items alone, so a field of a struct was told as missing.
#[tokio::test(start_paused = true)]
async fn an_agent_reads_a_field_of_a_value_that_is_a_struct() {
    let bench = Bench::new().await;
    bench.commands.mount("meter0", Arc::new(FakeMeter::new())).expect("meter0 is a role");
    let text = r#"panel supply title="Limits" words=1 {
    uses {
        device meter0 api="sw_fake_device" help="The meter on the bench"
    }
    reading over of="meter0.limits.over" label="Switches off above"
    reading gone of="meter0.limits.above" label="None"
}
"#;
    put(&bench, "supply", text).await;
    let found = checked(&bench, json!({ "File": "supply" })).await;
    assert_eq!(found["parts"][0]["finds"], "Fits", "{found}");
    assert_eq!(
        (&found["parts"][1]["finds"], &found["parts"][1]["why"]),
        (&json!("Missing"), &json!("limits has no field above"))
    );
    let over = part(&bench, "over").await;
    assert_eq!((&over["unit"], &over["off"]), (&json!("V"), &Value::Null), "{over}");
    let value: f64 = over["value"].as_str().and_then(|value| value.parse().ok()).unwrap_or_else(|| panic!("{over}"));
    assert!(value > 0.0, "{over}");
}

/// The question is the one that the same write without the panel asks: the item, its value and its effects.
#[tokio::test(start_paused = true)]
async fn a_set_value_asks_as_a_direct_write_does() {
    let (bench, supply) = with_supply().await;
    let direct = started(&bench, json!({ "path": "devices.psu.output.voltage", "value": "3.300 V" }));
    let of_direct = asked(&bench).await;
    answer(&bench, &of_direct, refusal()).await;
    direct.await.expect("the call's task");
    // the same question is not asked again right after a refusal
    tokio::time::advance(REFUSED_FOR).await;

    let by_panel = started(&bench, set("set-v", "3.3 V"));
    let of_panel = asked(&bench).await;
    assert_eq!(of_panel.path.as_str(), "devices.psu.output.voltage");
    assert_eq!(
        (&of_panel.path, &of_panel.args, &of_panel.effects, &of_panel.role, &of_panel.grants, &of_panel.once),
        (
            &of_direct.path,
            &of_direct.args,
            &of_direct.effects,
            &of_direct.role,
            &of_direct.grants,
            &of_direct.once
        ),
    );
    assert_eq!(supply.voltage(), Fixed::new(5_000), "nothing is written before the answer");
    answer(&bench, &of_panel, AnswerOwned::Once).await;
    let done = by_panel.await.expect("the call's task");
    assert!(done.contains("devices.psu.output.voltage") && done.contains("3.300 V"), "{done}");
    assert_eq!(supply.voltage(), Fixed::new(3_300));
}

#[tokio::test(start_paused = true)]
async fn a_refused_write_changes_nothing_and_says_so() {
    let (bench, supply) = with_supply().await;
    let call = started(&bench, set("on", "on"));
    answer(&bench, &asked(&bench).await, refusal()).await;
    let refused = call.await.expect("the call's task");
    assert!(refused.contains("not now"), "{refused}");
    assert!(!supply.is_enabled());
}

/// The permission is the person's, for their own clicks. An agent is asked for each call that destroys.
#[tokio::test(start_paused = true)]
async fn a_destructive_press_asks_although_the_person_allowed_the_panel() {
    let (bench, supply) = with_supply().await;
    let listed = json!({ "path": "panels.list" });
    let before = bench.ok("query", listed.clone()).await;
    assert_eq!(before["Ok"]["panels"][0]["permission"], "NotAllowed", "{before}");

    let mut file = PanelFile::default();
    file.take(SUPPLY.as_bytes());
    let wanted = wanted(file.panel().expect("a good panel"));
    let singles = wanted.iter().map(|one| single("supply", one));
    let allowed: Vec<String> = core::iter::once(whole("supply", &wanted)).chain(singles).collect();
    bench.commands.allow_panel(&allowed).await;
    let after = bench.ok("query", listed).await;
    assert_eq!(after["Ok"]["panels"][0]["permission"], "Allowed", "{after}");

    for cleared in 0..2_u32 {
        let call = started(&bench, press("clear"));
        let approval = asked(&bench).await;
        assert_eq!(approval.path.as_str(), "devices.psu.output.clear_log");
        assert_eq!(supply.clears(), Count::new(cleared), "nothing is lost before the answer");
        answer(&bench, &approval, AnswerOwned::Once).await;
        call.await.expect("the call's task");
        assert_eq!(supply.clears(), Count::new(cleared + 1));
    }
    let call = started(&bench, press("restart"));
    let approval = asked(&bench).await;
    assert_eq!(approval.path.as_str(), "devices.psu.restart");
    answer(&bench, &approval, refusal()).await;
    call.await.expect("the call's task");
    assert_eq!(supply.restarts(), Count::new(0));
}

#[tokio::test(start_paused = true)]
async fn a_part_that_is_off_or_a_wrong_value_asks_nobody() {
    let (bench, supply) = with_supply().await;
    let over = started(&bench, set("set-v", "30 V")).await.expect("the call's task");
    assert!(over.contains("24"), "{over}");
    let shows = started(&bench, set("v", "1 V")).await.expect("the call's task");
    assert!(shows.contains("sets nothing"), "{shows}");
    let unknown = started(&bench, press("fly")).await.expect("the call's task");
    assert!(unknown.contains("no part of that id") || unknown.contains("NoPart"), "{unknown}");

    let on = started(&bench, set("on", "on"));
    answer(&bench, &asked(&bench).await, AnswerOwned::Once).await;
    on.await.expect("the call's task");
    assert!(supply.is_enabled());
    assert_eq!(part(&bench, "clear").await["off"], "Switch the output off first");
    let off = started(&bench, press("clear")).await.expect("the call's task");
    assert!(off.contains("Switch the output off first"), "{off}");
    assert!(bench.pending().await.is_empty(), "nobody is asked for what cannot be done");
    assert_eq!(supply.clears(), Count::new(0));
}

#[tokio::test(start_paused = true)]
async fn a_setting_of_the_project_is_set_and_one_of_the_person_stays_blank() {
    let (bench, _supply) = with_supply().await;
    let was = part(&bench, "fold").await["value"].clone();
    let wanted = if was == "on" { "off" } else { "on" };
    let done = started(&bench, set("fold", wanted)).await.expect("the call's task");
    assert!(done.contains("settings/timeline.fold_lanes"), "{done}");
    assert_eq!(part(&bench, "fold").await["value"], wanted);

    let asks = part(&bench, "asks").await;
    assert_eq!(asks["value"], Value::Null, "a setting that only the person reaches shows nothing");
    assert!(asks["off"].is_string(), "{asks}");
}

#[tokio::test(start_paused = true)]
async fn a_check_tells_every_fault_and_what_is_missing() {
    let (bench, _supply) = with_supply().await;
    let faulty = SUPPLY
        .replace("button restart does=", "button restart dose=")
        .replace("reading v of=", "gauge v of=");
    let found = checked(&bench, json!({ "Text": faulty })).await;
    let lines: Vec<&Value> = found["faults"].as_array().expect("the faults").iter().map(|fault| &fault["line"]).collect();
    assert_eq!(lines, ["11 line", "13 line"], "{found}");

    let other = r#"panel other title="Other" words=1 {
    uses {
        device psu api="sw_fake_device" help="The supply"
        device load api="bench_load" help="No such device here"
    }
    reading power of="psu.output.power" label="Power"
    field volts to="psu.output.voltage" label="Volts" max=(A)2
    reading drawn of="load.current" label="Drawn"
    switch on to="psu.output.enabled" label="On"
}
"#;
    let found = checked(&bench, json!({ "Text": other })).await;
    let finds: Vec<&Value> = found["parts"].as_array().expect("the parts").iter().map(|part| &part["finds"]).collect();
    assert_eq!(finds, ["Missing", "Unfit", "NotConnected", "Fits"], "{found}");
    assert!(found["devices"][1]["why"].as_str().is_some_and(|why| why.contains("bench_load")), "{found}");
}

#[tokio::test(start_paused = true)]
async fn of_two_supplies_the_caller_chooses_one() {
    let (bench, supply) = with_supply().await;
    let other = Arc::new(FakeSupply::new());
    bench.commands.mount("left", other.clone()).expect("left is a role");
    let call = json!({ "path": "panels.set", "args": {
        "name": "supply", "part": "set-v", "value": "2 V", "devices": [{ "device": "psu", "role": "left" }]
    } });
    let call = started(&bench, call);
    let approval = asked(&bench).await;
    assert_eq!(approval.path.as_str(), "devices.left.output.voltage");
    answer(&bench, &approval, AnswerOwned::Once).await;
    call.await.expect("the call's task");
    assert_eq!((other.voltage(), supply.voltage()), (Fixed::new(2_000), Fixed::new(5_000)));
}

#[tokio::test(start_paused = true)]
async fn a_file_that_is_no_panel_is_listed_with_its_fault() {
    let (bench, _supply) = with_supply().await;
    put(&bench, "broken", "panel broken {").await;
    let listed = bench.ok("query", json!({ "path": "panels.list" })).await;
    let [broken, supply] = listed["Ok"]["panels"].as_array().expect("the panels").as_slice() else {
        panic!("two panels: {listed}")
    };
    assert_eq!((&broken["name"], &broken["title"]), (&json!("broken"), &Value::Null));
    assert!(broken["trouble"].as_str().is_some_and(|why| why.contains("line")), "{broken}");
    assert_eq!((&supply["name"], &supply["title"]), (&json!("supply"), &json!("Bench supply")));
    assert!(supply["sets"].to_string().contains("calls output.clear_log of psu"), "{supply}");
}

/// No command allows a panel its list: a new one of the area has to be looked at here.
#[test]
fn the_area_has_these_commands_alone() {
    let commands = sw_guide::Commands::of(&sw_commands::api(), |_| false);
    let mut names: Vec<&str> = commands.all().iter().filter_map(|command| command.path.strip_prefix("panels.")).collect();
    names.sort_unstable();
    assert_eq!(names, ["check", "list", "open", "press", "read", "set"]);
}
