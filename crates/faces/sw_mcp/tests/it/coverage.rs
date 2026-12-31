//! What the guide says of the commands holds for the commands there are (AI-31).

use std::collections::BTreeSet;
use sw_guide::{Guide, START, TOPICS};

/// Every place of the API that a text of the guide names: in backquotes in its prose, or as the path of a worked call.
fn named() -> impl Iterator<Item = &'static str> {
    let texts = || TOPICS.iter().map(|topic| topic.text).chain([START]);
    let in_prose = texts().flat_map(|text| text.split('`').skip(1).step_by(2));
    let in_calls = texts().flat_map(|text| text.split("\"path\":\"").skip(1).filter_map(|rest| rest.split('"').next()));
    in_prose.chain(in_calls)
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
