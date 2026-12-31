//! What an agent asks the person about data (DATA-9).

use super::{AGENT, ARGS, BENCH, at, bench, refusal};
use crate::data::{DataCall, DataFrom, DataReason, DataRules, asks, is_decided, is_settled, makers, question};
use crate::{Actors, Call, Connection, Device, Refusal, Rights, Ruling, Trust, default_policy};
use sw_api_types::{ActorKind, ActorMatch, Decision, DeviceMatchOwned, Effects, PolicyOwned, RuleOwned};
use ww_api::prelude::MaxLen;

const NOTHING: DataRules = DataRules { remove: false, take_out: false, read_file: false };
const REMOVE: DataRules = DataRules { remove: true, ..NOTHING };
const TAKE_OUT: DataRules = DataRules { take_out: true, ..NOTHING };
const READ_FILE: DataRules = DataRules { read_file: true, ..NOTHING };
const ALL: DataRules = DataRules { remove: true, take_out: true, read_file: true };

/// Every command of the area, and which of the rules `remove`, `take_out` and `read_file` make it ask when it takes the
/// place of something a person put in.
const COMMANDS: [(&str, [bool; 3]); 43] = [
    ("list", [false, false, false]),
    ("describe", [false, false, false]),
    ("rows", [false, false, false]),
    ("cells", [false, false, false]),
    ("read_file", [false, false, true]),
    ("search_files", [false, false, true]),
    ("found_in_files", [false, false, false]),
    ("create", [true, false, false]),
    ("append", [false, false, false]),
    ("finish", [false, false, false]),
    ("put_file", [true, false, false]),
    ("set", [true, false, false]),
    ("remove", [true, false, false]),
    ("derive", [true, false, false]),
    ("preview_import", [true, false, true]),
    ("import", [true, false, true]),
    ("open", [false, false, true]),
    ("plot", [false, false, false]),
    ("versions", [false, false, false]),
    ("go_back", [true, false, false]),
    ("take_out", [true, true, false]),
    ("keep_on_pc", [true, true, false]),
    ("take_from_pc", [true, false, false]),
    ("bring_in_old", [true, false, false]),
    ("places", [false, false, false]),
    ("attach", [false, false, false]),
    ("detach", [false, false, false]),
    ("settings", [false, false, false]),
    ("set_setting", [true, false, false]),
    ("open_outside", [false, false, false]),
    ("recipes.get", [false, false, false]),
    ("recipes.put", [true, false, false]),
    ("recipes.try_recipe", [false, false, false]),
    ("recipes.run", [true, false, false]),
    ("recipes.run_each", [true, false, false]),
    ("recipes.tried", [false, false, false]),
    ("importers", [false, false, false]),
    ("module_entries", [false, false, false]),
    ("call_module", [false, false, false]),
    ("module_called", [false, false, false]),
    ("recipes.made", [false, false, false]),
    ("rename_on_pc", [false, false, false]),
    ("remove_on_pc", [false, false, false]),
];

/// The call `command` in the place of what `made_by` put in.
fn call<'a>(command: &'a str, made_by: &'a [ActorKind]) -> DataCall<'a> {
    DataCall { command, made_by, from: DataFrom::Unknown }
}

const PERSONS: &[ActorKind] = &[ActorKind::Person];

#[test]
fn nothing_asks_by_default() {
    assert_eq!(DataRules::default(), NOTHING);
    for (command, _) in COMMANDS {
        assert_eq!(asks(call(command, PERSONS), DataRules::default(), ActorKind::Agent), None, "{command}");
    }
}

#[test]
fn each_command_asks_under_the_rules_that_name_what_it_does() {
    for (command, asked) in COMMANDS {
        assert!(is_decided(command), "{command} has its line in the rules");
        let alone = [
            (REMOVE, DataReason::RemovesAPersons),
            (TAKE_OUT, DataReason::TakesOut),
            (READ_FILE, DataReason::ReadsAFile),
        ];
        for ((rules, reason), is_asked) in alone.into_iter().zip(asked) {
            let expected = is_asked.then_some(reason);
            assert_eq!(asks(call(command, PERSONS), rules, ActorKind::Agent), expected, "{command} under {rules:?}");
        }
    }
}

#[test]
fn two_rules_together_ask_for_what_either_names() {
    let either = DataRules { remove: true, read_file: true, ..NOTHING };
    let asked = |command| asks(call(command, PERSONS), either, ActorKind::Agent);
    assert_eq!(asked("remove"), Some(DataReason::RemovesAPersons));
    assert_eq!(asked("read_file"), Some(DataReason::ReadsAFile));
    assert_eq!(asks(call("take_out", &[]), either, ActorKind::Agent), None);
    let own = asks(call("keep_on_pc", &[ActorKind::Agent]), ALL, ActorKind::Agent);
    assert_eq!(own, Some(DataReason::TakesOut), "its own entry is no person's");
    let persons = asks(call("keep_on_pc", PERSONS), ALL, ActorKind::Agent);
    assert_eq!(persons, Some(DataReason::RemovesAPersons), "the loss is named first");
}

#[test]
fn a_command_nobody_decided_on_asks_under_any_rule() {
    assert!(!is_decided("later"));
    assert_eq!(asks(call("later", &[]), NOTHING, ActorKind::Agent), None);
    for (rules, reason) in [
        (REMOVE, DataReason::RemovesAPersons),
        (TAKE_OUT, DataReason::TakesOut),
        (READ_FILE, DataReason::ReadsAFile),
    ] {
        assert_eq!(asks(call("later", &[]), rules, ActorKind::Agent), Some(reason));
    }
    assert!(!is_settled("later"), "the policy asks about it");
}

#[test]
fn only_what_a_person_put_in_asks_before_it_goes() {
    let removes = |made_by: &[ActorKind]| asks(call("remove", made_by), REMOVE, ActorKind::Agent);
    assert_eq!(removes(&[]), None, "nothing is there");
    assert_eq!(removes(&[ActorKind::Agent, ActorKind::Tool]), None);
    assert_eq!(removes(&[ActorKind::Agent, ActorKind::Person]), Some(DataReason::RemovesAPersons), "one of several");
}

#[test]
fn an_entry_of_an_unknown_maker_counts_as_a_persons() {
    assert!(makers([]).is_empty());
    let made_by = makers([Some(ActorKind::Agent), None, Some(ActorKind::Agent), Some(ActorKind::Person)]);
    assert_eq!(made_by, [ActorKind::Agent, ActorKind::Person], "each kind once");
    assert!(asks(call("set", &makers([None])), REMOVE, ActorKind::Agent).is_some());
}

#[test]
fn a_tool_is_asked_as_an_agent_and_a_person_never() {
    for (command, _) in COMMANDS {
        for made_by in [PERSONS, &[]] {
            for rules in [NOTHING, REMOVE, TAKE_OUT, READ_FILE, ALL] {
                let call = call(command, made_by);
                assert_eq!(asks(call, rules, ActorKind::Tool), asks(call, rules, ActorKind::Agent), "{command}");
                assert_eq!(asks(call, rules, ActorKind::Person), None, "{command}");
            }
        }
    }
}

#[test]
fn a_pasted_text_is_no_read_of_a_file() {
    for command in ["import", "preview_import"] {
        let from = |from| DataCall { from, ..call(command, &[]) };
        for read in [DataFrom::Unknown, DataFrom::Disk, DataFrom::Kept] {
            assert_eq!(asks(from(read), READ_FILE, ActorKind::Agent), Some(DataReason::ReadsAFile), "{command} {read:?}");
        }
        assert_eq!(asks(from(DataFrom::Text), READ_FILE, ActorKind::Agent), None, "{command}");
    }
    let opened = |from| asks(DataCall { from, ..call("open", &[]) }, READ_FILE, ActorKind::Agent);
    assert_eq!(opened(DataFrom::Kept), Some(DataReason::ReadsAFile), "a picture of the tile shows it");
    assert_eq!(opened(DataFrom::NoFile), None, "a table");
    let read = DataCall { from: DataFrom::Text, ..call("read_file", &[]) };
    assert!(asks(read, READ_FILE, ActorKind::Agent).is_some(), "it reads a file whatever is said");
}

#[test]
fn the_setting_stands_in_for_the_policy_only_where_a_call_writes_to_this_pc() {
    let settled: Vec<&str> = COMMANDS.into_iter().map(|(command, _)| command).filter(|command| is_settled(command)).collect();
    assert_eq!(settled, ["take_out", "keep_on_pc"]);
}

#[test]
fn a_question_says_what_happens_to_which_entry() {
    let removes = |command, entries: &[&str]| question(DataReason::RemovesAPersons, command, entries);
    assert_eq!(removes("remove", &["data/efficiency"]), "wants to remove \"efficiency\", which you put in");
    let several = ["data/sweeps/gain", "files/setup.jpg", "scripts/burn-in"];
    assert_eq!(removes("remove", &several), "wants to remove \"sweeps/gain\" and 2 more, which you put in");
    assert_eq!(
        removes("set", &["settings/timeline.fold_lanes"]),
        "wants to change \"timeline.fold_lanes\", which you put in"
    );
    assert_eq!(removes("import", &["data/gain"]), "wants to replace \"gain\", which you put in");
    assert_eq!(
        removes("go_back", &["data/gain"]),
        "wants to put an older version in the place of \"gain\", which you put in"
    );
    let gain: &[&str] = &["data/gain"];
    assert_eq!(question(DataReason::TakesOut, "take_out", gain), "wants to write \"gain\" to this PC's disk");
    assert_eq!(
        question(DataReason::TakesOut, "keep_on_pc", gain),
        "wants to keep \"gain\" on this PC, for every project"
    );
    let notes: &[&str] = &["files/notes.md"];
    assert_eq!(question(DataReason::ReadsAFile, "read_file", notes), "wants to read the file \"notes.md\"");
    assert_eq!(
        question(DataReason::ReadsAFile, "import", &["/lab/run.csv"]),
        "wants to read the file \"/lab/run.csv\""
    );
    assert_eq!(
        question(DataReason::ReadsAFile, "search_files", &["files/logs"]),
        "wants to search the text of the files in \"logs\""
    );
    assert_eq!(question(DataReason::ReadsAFile, "search_files", &[]), "wants to search the text of every file");
    assert_eq!(
        question(DataReason::TakesOut, "take_out", &[]),
        "wants to write an entry it does not name to this PC's disk"
    );
}

#[test]
fn a_strangers_name_cannot_hide_its_ending_or_fill_the_question() {
    let asked = |path: &str| question(DataReason::ReadsAFile, "read_file", &[path]);
    assert_eq!(asked("files/a\u{202e}gpj.exe"), "wants to read the file \"a\\u{202e}gpj.exe\"");
    assert_eq!(asked("files/a\nAllowed"), "wants to read the file \"a\\u{a}Allowed\"", "it stays on one line");
    let quote = "files/x\" to a safe place, \"y";
    assert_eq!(
        asked(quote),
        "wants to read the file \"x\\u{22} to a safe place, \\u{22}y\"",
        "its quotes end no name"
    );
    let long = format!("files/{}.jpg.exe", "ä".repeat(400));
    let expected = format!("wants to read the file \"{}…{}.jpg.exe\"", "ä".repeat(32), "ä".repeat(23));
    assert_eq!(asked(&long), expected, "64 characters, with both ends");
    let fits = format!("files/{}", "x".repeat(64));
    assert_eq!(asked(&fits), format!("wants to read the file \"{}\"", "x".repeat(64)));
}

/// A call of `connection` that takes data out and that the person's setting lets go on, with `effects`.
fn settled(connection: Connection, effects: Effects) -> Call<'static> {
    Call {
        connection,
        device: Device::App,
        path: "data.take_out",
        args: &ARGS,
        project: Some(BENCH),
        once: false,
        effects,
        rights: Rights::Settled(Effects::PERSIST),
        instructions: &[],
        reads: None,
        says: "",
    }
}

/// Puts a rule of the person's own, `decision` before an agent persists, in front of the built-in ones.
fn write_rule(actors: &Actors, decision: Decision) {
    let own = RuleOwned {
        actor: ActorMatch::Kind(ActorKind::Agent),
        device: DeviceMatchOwned::Any,
        effects: Effects::PERSIST,
        decision,
    };
    let rules = core::iter::once(own).chain(default_policy().rules.into_inner()).collect();
    let policy = PolicyOwned { rules: MaxLen::new(rules).expect("few rules") };
    actors.set_policy(Connection::LOCAL, policy).expect("the person sets it");
}

#[test]
fn a_settled_call_persists_without_a_question() {
    let actors = bench();
    assert!(matches!(actors.rule(&settled(AGENT, Effects::PERSIST), at(1)), Ruling::Allow { .. }));
    let ordinary = Call { rights: Rights::Policy, ..settled(AGENT, Effects::PERSIST) };
    assert!(matches!(actors.rule(&ordinary, at(1)), Ruling::Held { .. }), "any other call asks as before");
}

#[test]
fn a_rule_the_person_wrote_holds_for_a_settled_call() {
    let actors = bench();
    write_rule(&actors, Decision::Ask);
    assert!(matches!(actors.rule(&settled(AGENT, Effects::PERSIST), at(1)), Ruling::Held { .. }));
    let actors = bench();
    write_rule(&actors, Decision::Refuse);
    let refused = refusal(actors.rule(&settled(AGENT, Effects::PERSIST), at(1)));
    assert_eq!(refused, Refusal::Policy { effects: Effects::PERSIST });
}

#[test]
fn a_settled_call_asks_for_every_other_effect() {
    for beside in [Effects::DESTRUCTIVE, Effects::OUTBOUND, Effects::ACTUATE] {
        let actors = bench();
        let ruling = actors.rule(&settled(AGENT, Effects::PERSIST.union(beside)), at(1));
        assert!(matches!(ruling, Ruling::Held { .. }), "{beside:?}: {ruling:?}");
    }
    let effects = Effects::PERSIST.union(Effects::PERMANENT);
    assert_eq!(refusal(bench().rule(&settled(AGENT, effects), at(1))), Refusal::Policy { effects });
}

#[test]
fn a_settled_call_asks_for_every_effect_that_is_not_settled() {
    let runs = |rights, effects| {
        let call = Call { rights, ..settled(AGENT, effects) };
        matches!(bench().rule(&call, at(1)), Ruling::Allow { .. })
    };
    for effects in [Effects::PERSIST, Effects::ACTUATE, Effects::OUTBOUND] {
        assert!(runs(Rights::Settled(effects), effects), "{effects:?}");
        assert!(
            !runs(Rights::Settled(effects), effects | Effects::DESTRUCTIVE),
            "{effects:?} that also loses something"
        );
        assert!(!runs(Rights::Settled(Effects::NONE), effects), "{effects:?} that nothing settles");
    }
    assert!(!runs(Rights::Settled(Effects::PERSIST), Effects::OUTBOUND), "one effect settles no other");
}

#[test]
fn a_settled_call_over_a_file_of_instructions_asks() {
    let files = ["/notes/CLAUDE.md".to_owned()];
    let call = Call { instructions: &files, ..settled(AGENT, Effects::PERSIST) };
    assert!(matches!(bench().rule(&call, at(1)), Ruling::Held { .. }));
}

#[test]
fn a_script_is_asked_about_data_as_before() {
    const SCRIPT: Connection = Connection(40);
    for (starter, trust) in [
        (AGENT, Trust::Asks),
        (AGENT, Trust::Every),
        (Connection::LOCAL, Trust::Asks),
        (Connection::LOCAL, Trust::Every),
    ] {
        let actors = bench();
        actors.join_script(SCRIPT, starter, ("sweep", trust), at(1)).expect("the script joins");
        let runs = |rights| {
            let call = Call { rights, ..settled(SCRIPT, Effects::PERSIST) };
            matches!(actors.rule(&call, at(2)), Ruling::Allow { .. })
        };
        assert_eq!(runs(Rights::Settled(Effects::PERSIST)), runs(Rights::Policy), "{starter:?}");
        assert!(!runs(Rights::Asks), "{starter:?}");
    }
    let actors = bench();
    write_rule(&actors, Decision::Refuse);
    actors.join_script(SCRIPT, AGENT, ("sweep", Trust::Every), at(1)).expect("the script joins");
    let refused = refusal(actors.rule(&settled(SCRIPT, Effects::PERSIST), at(2)));
    assert_eq!(refused, Refusal::Policy { effects: Effects::PERSIST }, "never more than its agent");
}
