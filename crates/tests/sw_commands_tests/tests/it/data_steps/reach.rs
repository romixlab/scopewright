//! No command allows, adds or names the file of a module: a look at every command the app has.

use super::modules::{Does, HOSTILE, hostile};
use super::{OWN, agent, asked, bench_with, table, trying};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use ww_self::{ApiBundleOwned, ApiItemKindOwned, ApiLevelOwned, Effects};

/// The commands whose name or arguments speak of a module, each with what it does with one. A new one belongs here only when it neither allows a module, nor adds one, nor takes the path of one: the person alone does
/// that, in the Settings window.
const ON_MODULES: [(&str, &str); 11] = [
    ("data.call_module", "calls an entry of a module in use, once the gate let it"),
    ("data.import", "names an importer in use"),
    ("data.module_entries", "lists the menu entries of modules in use, and starts none"),
    ("data.module_called", "reads what such a call came to"),
    ("data.recipes.put", "keeps the names of steps in use"),
    ("data.recipes.run", "names steps in use"),
    ("data.recipes.run_each", "names steps in use"),
    ("data.recipes.try_recipe", "names steps in use"),
    ("data.steps.settings", "names a step or a reader in use"),
    ("data.steps.try_step", "names a step in use"),
    ("session.exports.modules", "lists the modules of exports"),
];

/// Words of a command that lets something in. None has one.
const LETS_IN: [&str; 5] = ["allow", "trust", "install", "enable", "permit"];

/// `schema` without what its docs say: the names and the types alone.
fn without_docs(schema: &mut Value) {
    match schema {
        Value::Object(fields) => {
            if fields.get("description").is_some_and(Value::is_string) {
                fields.remove("description");
            }
            fields.values_mut().for_each(without_docs);
        }
        Value::Array(items) => items.iter_mut().for_each(without_docs),
        _ => {}
    }
}

/// Each command below `level`: its path, the names and types of its arguments, its effects.
fn commands(model: &ApiBundleOwned, level: &ApiLevelOwned, at: &str, out: &mut Vec<(String, String, Effects)>) {
    for item in &level.items {
        let path = format!("{at}{}", item.ident);
        let args = match &item.kind {
            ApiItemKindOwned::Trait { .. } => {
                commands(model, item.get_as_level(model).expect("the app's own areas"), &format!("{path}."), out);
                continue;
            }
            ApiItemKindOwned::Method { args, .. } | ApiItemKindOwned::StreamFn { args, .. } => {
                let mut schema = ww_json::Codec::new(model).args_schema(args).expect("a schema");
                without_docs(&mut schema);
                schema.to_string().to_lowercase()
            }
            _ => String::new(),
        };
        out.push((path, args, item.effects()));
    }
}

#[test]
fn no_command_can_allow_a_module() {
    let model = sw_commands::api();
    let mut all = Vec::new();
    commands(&model, &model.root, "", &mut all);
    assert!(all.len() > 100, "every area is walked: {}", all.len());

    let speaks = |(path, args, _): &&(String, String, Effects)| path.contains("module") || args.contains("module");
    let on_modules: Vec<_> = all.iter().filter(speaks).collect();
    let found: BTreeSet<&str> = on_modules.iter().map(|(path, ..)| path.as_str()).collect();
    let known: BTreeSet<&str> = ON_MODULES.iter().map(|(path, _)| *path).collect();
    assert_eq!(found, known, "a command that speaks of modules belongs in ON_MODULES, once it was looked at");
    let writes: Vec<&str> = on_modules
        .iter()
        .filter(|(.., effects)| *effects != Effects::READ)
        .map(|(path, ..)| path.as_str())
        .collect();
    assert_eq!(
        writes,
        ["data.import", "data.recipes.put", "data.recipes.run", "data.recipes.run_each"],
        "these write to the project's data alone"
    );

    let lets_in = |path: &str| LETS_IN.iter().any(|word| path.contains(word));
    let letting: Vec<&str> = all.iter().map(|(path, ..)| path.as_str()).filter(|path| lets_in(path)).collect();
    assert!(letting.is_empty(), "these sound as if they let a module in: {letting:?}");
}

/// The skill goes into folders that steer the person's other agents, so the person alone installs it (AI-47): no command
/// speaks of it, by its name or by what it takes.
#[test]
fn no_command_can_install_the_skill_for_agents() {
    let model = sw_commands::api();
    let mut all = Vec::new();
    commands(&model, &model.root, "", &mut all);
    let speaks = |text: &str| text.contains("skill");
    let found = all.iter().filter(|(path, args, _)| speaks(&path.to_lowercase()) || speaks(args));
    let found: Vec<&str> = found.map(|(path, ..)| path.as_str()).collect();
    assert!(found.is_empty(), "a click or an answer at a terminal installs the skill, no command: {found:?}");
}

/// A program that waits cannot be named: the answer is that of a module that does not exist.
#[tokio::test(start_paused = true)]
async fn a_module_that_is_not_in_use_cannot_be_reached() {
    let bench = bench_with(Vec::new());
    let of = json!({"module": HOSTILE, "id": "pose"});
    let settings = agent(&bench, "settings", json!({"of": of, "from": null})).await;
    assert_eq!(settings, json!({"Err": "NoSuchStep"}));
    let tried = agent(&bench, "try_step", trying(HOSTILE, "pose", table(5), &Value::Null)).await;
    assert_eq!(tried, json!({"Err": "NoSuchStep"}));
}

/// An agent on another PC tries a program's step as one on this PC: asked about where the program has the network.
#[tokio::test(start_paused = true)]
async fn an_agent_of_another_pc_tries_the_step_of_a_program() {
    for has_network in [false, true] {
        let started = Arc::new(AtomicU32::new(0));
        let told = started.clone();
        let module = hostile(Does::Finds, move |_| {
            told.fetch_add(1, Ordering::Relaxed);
        });
        let bench = bench_with(vec![module.with_network(has_network)]);
        let far = crate::ended::far(&bench);
        let tried = async |args: Value| asked(bench.commands.clone(), far, "try_step", args).await;
        let person = async {
            if has_network {
                bench.approve_next().await;
            }
        };
        let (answer, ()) = tokio::join!(tried(trying(HOSTILE, "pose", table(5), &Value::Null)), person);
        let answer = answer.expect("it reaches the command");
        assert!(answer.get("Ok").is_some(), "network: {has_network}: {answer}");
        assert_eq!(started.load(Ordering::Relaxed), 1, "network: {has_network}");
        let own = tried(trying(OWN, "baseline", table(50), &Value::Null)).await.expect("it reaches the command");
        assert!(own["Ok"]["Made"].is_object(), "{own}");
    }
}
