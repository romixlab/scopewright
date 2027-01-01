//! The guide leaves out no command (AI-31): each that an agent may call is reached by a feature's `agents` block, by a
//! topic or by the start text, or stands here with the reason why no agent is told of it.

use std::collections::BTreeSet;
use sw_guide::{Commands, Guide, START, TOPICS};

/// Fewer than this many commands may stand in [UNTOLD].
const UNTOLD_BELOW: usize = 30;

/// Why a command is refused to an agent.
const PERSON: &str = "only a person may call it";
/// Why a command is no use to an agent.
const WINDOW: &str = "the window calls it to say what the person did there";

/// The commands and whole areas no text tells an agent of, each with the reason.
const UNTOLD: &[(&str, &str)] = &[
    ("actors.answer", PERSON),
    ("actors.grant", PERSON),
    ("actors.kept_grants", PERSON),
    ("actors.resume", PERSON),
    ("actors.set_policy", PERSON),
    ("actors.silence", PERSON),
    ("areas.give", PERSON),
    ("reports.issue", PERSON),
    ("reports.open", PERSON),
    ("reports.save", PERSON),
    ("reports.set", PERSON),
    ("scripts.clear_far_texts", PERSON),
    ("scripts.far_texts", PERSON),
    ("scripts.leave_on", PERSON),
    ("scripts.leave_unguarded", PERSON),
    ("scripts.start.set", PERSON),
    (
        "session.set_layout",
        "the timeline keeps its own layout with it; an agent arranges lanes and tiles by their commands",
    ),
    ("session.tab", "a window keeps a tab of its own with it; an agent names the project of each call"),
    ("share", PERSON),
    ("view.follow", PERSON),
    ("view.next", PERSON),
    ("view.pause_follow", WINDOW),
    ("view.set_play", WINDOW),
    ("view.take_over", WINDOW),
];

/// The commands of this version that are built.
fn built() -> Vec<String> {
    let is_refused = |path: &str| sw_commands::unbuilt().any(|unbuilt| unbuilt.path == path);
    let commands = Commands::of(&sw_commands::api(), is_refused);
    commands.all().iter().map(|command| command.path.clone()).collect()
}

/// Every place of the API that a text of the guide names: in backquotes in its prose, or as the path of a worked call.
fn named() -> impl Iterator<Item = &'static str> {
    let texts = || TOPICS.iter().map(|topic| topic.text).chain([START]);
    let in_prose = texts().flat_map(|text| text.split('`').skip(1).step_by(2));
    let in_calls = texts().flat_map(|text| text.split("\"path\":\"").skip(1).filter_map(|rest| rest.split('"').next()));
    in_prose.chain(in_calls)
}

/// The places an agent is told of. An area of one name, `session`, tells of no command in it.
fn told() -> BTreeSet<&'static str> {
    let reached = Guide::APP.abilities().iter().flat_map(|ability| ability.reach);
    let reached = reached.map(|reach| reach.split_once('#').map_or(*reach, |(path, _)| path));
    let is_place = |place: &&str| place.contains('.') && !place.contains(|letter: char| letter.is_whitespace() || letter == '/');
    reached.chain(named()).filter(is_place).collect()
}

/// The places that no text tells an agent of.
fn untold() -> BTreeSet<&'static str> {
    UNTOLD.iter().map(|(path, _)| *path).collect()
}

/// Whether `command` is one of `places` or lies in one.
fn is_in(places: &BTreeSet<&str>, command: &str) -> bool {
    let ends = command.match_indices('.').map(|(at, _)| at).chain([command.len()]);
    ends.filter_map(|end| command.get(..end)).any(|place| places.contains(place))
}

#[test]
fn an_agent_is_told_of_every_command_it_may_call() {
    let told = told();
    let left_out: Vec<String> = built().into_iter().filter(|command| !is_in(&told, command) && !is_in(&untold(), command)).collect();
    assert!(
        left_out.is_empty(),
        "no agent is told of these: name each in the `agents` block of its feature or in a topic, or give the reason \
         here: {left_out:#?}"
    );
}

#[test]
fn what_no_agent_is_told_of_is_little_and_has_a_reason() {
    let (told, built) = (told(), built());
    assert!(UNTOLD.len() < UNTOLD_BELOW, "{} exceptions", UNTOLD.len());
    for (path, why) in UNTOLD {
        assert!(!why.is_empty(), "`{path}` has a reason");
        assert!(
            built.iter().any(|command| is_in(&BTreeSet::from([*path]), command)),
            "`{path}` is a command or an area"
        );
        assert!(!is_in(&told, path), "`{path}` is told after all: take it from the list");
    }
    let paths: BTreeSet<&str> = UNTOLD.iter().map(|(path, _)| *path).collect();
    assert_eq!(paths.len(), UNTOLD.len(), "each stands there once");
}

/// A text that sends an agent to a command this version refuses costs it a call and the job.
#[test]
fn no_text_sends_to_a_command_that_is_not_built() {
    let named: BTreeSet<&str> = named().collect();
    let reached = Guide::APP.abilities().iter().flat_map(|ability| ability.reach);
    let all: BTreeSet<&str> = reached.copied().chain(named).collect();
    let unbuilt: Vec<&str> = sw_commands::unbuilt().map(|unbuilt| unbuilt.path).collect();
    assert!(!unbuilt.is_empty(), "this version marks what it lacks; without any, this test goes");
    for path in unbuilt {
        assert!(!all.contains(path), "`{path}` refuses every call in this version");
    }
}
