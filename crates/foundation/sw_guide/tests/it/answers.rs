//! The search: what the words of a job lead to.

use sw_guide::{Ability, Ask, Command, Commands, Door, FOUND_MAX, Guide, TOPICS};

/// What an area besides `can` offers, made for these tests.
const OTHERS: &[Ability] = &[
    Ability {
        feature: "TL-900",
        area: "analyse",
        can: "Keep the events whose field is in a range as a lane of their own.",
        reach: &["session.analyses.start#Filter"],
        lacks: None,
        words: &["filter"],
    },
    Ability {
        feature: "TL-901",
        area: "views",
        can: "Drag a lane to another place.",
        reach: &["window"],
        lacks: None,
        words: &["order"],
    },
    Ability {
        feature: "FILE-900",
        area: "sound",
        can: "Open a sound file on the timeline.",
        reach: &["session.tapes.open_file"],
        lacks: None,
        words: &["wav", "flac"],
    },
];

/// The abilities of the area `can` as its feature files say them, and the made ones.
fn abilities() -> Vec<Ability> {
    let can = Guide::APP
        .abilities()
        .iter()
        .filter(|ability| ability.area == "can" && ability.feature.starts_with("CAN-"));
    can.chain(OTHERS).copied().collect()
}

fn commands() -> Commands {
    let command = |(path, about): (&str, &str)| Command { path: path.to_owned(), about: about.to_owned() };
    let all = [
        ("session.can.send", "Sends a frame once on a bus."),
        ("session.can.sending", "The frames on a timer, the oldest first."),
        ("session.history.undo", "Takes back the caller's last own step."),
        ("updates.pause", "Holds the download."),
    ];
    Commands::from(all.map(command).to_vec())
}

fn found(job: &str) -> String {
    Guide::new(&abilities()).answer(Ask::Find(job, &commands()), Door::Tool).expect("a search answers")
}

#[test]
fn a_filter_of_a_can_bus_is_found_first() {
    let told = found("filter a CAN bus by id");
    let lines: Vec<&str> = told.lines().collect();
    assert_eq!(lines[0], "can", "{told}");
    assert!(
        lines[1].contains("identifiers in a range") && lines[1].contains("`session.analyses.start` (`Filter`)"),
        "{told}"
    );
    let at = |part: &str| told.find(part).unwrap_or_else(|| panic!("no {part}: {told}"));
    assert!(at("`capture.record`, `capture.items`") < at("\nanalyse\n"), "reading by identifier: {told}");
    assert!(at("filters and sorts that table") < at("\nanalyse\n"), "what only a hand does: {told}");
    assert!(at("\nanalyse\n") < at("- Keep the events whose field"), "{told}");
    assert!(told.contains("Worked calls: topics `can`, `analyses`"), "{told}");
    assert!(told.ends_with("All of an area: `{\"area\":\"can\"}`."), "{told}");
    assert!(!told.contains("sound file") && !told.contains("Drag a lane"), "{told}");
}

#[test]
fn a_command_that_no_line_names_is_found_too() {
    let told = found("undo my last step");
    assert!(told.contains("commands\n- `session.history.undo`: Takes back"), "{told}");
    let sent = found("send a frame");
    assert!(sent.contains("`session.can.send`, `session.can.send_every`"), "{sent}");
    assert!(!sent.contains("- `session.can.send`:"), "a line names it already: {sent}");
}

#[test]
fn an_unknown_word_is_said_to_be_unknown() {
    let told = found("export for GTKWave");
    assert!(told.contains("`session.exports`") && told.contains("Found nowhere: `gtkwave`."), "{told}");
    let nothing = found("gtkwave");
    assert!(
        nothing.starts_with("Found nothing for `gtkwave`. Say that you found nothing; never guess"),
        "{nothing}"
    );
    assert!(nothing.contains("`buses`") && nothing.contains("{\"area\":\"can\"}"), "{nothing}");
}

#[test]
fn a_question_without_a_word_of_a_job_asks_for_one() {
    for job in ["", "can it do this?", "?!"] {
        assert!(found(job).starts_with("Say what the job is"), "{job}: {}", found(job));
    }
}

#[test]
fn an_answer_stays_short() {
    let long = "x".repeat(10_000);
    let many = "frames bus identifier filter log sound lane open send record export timeline undo ".repeat(200);
    let whole: String = Guide::APP.abilities().iter().map(|ability| format!("{} ", ability.can)).collect();
    let topics: Vec<&str> = TOPICS.iter().map(|topic| topic.about).collect();
    for job in [long.as_str(), &many, &whole].into_iter().chain(topics) {
        for guide in [Guide::APP, Guide::new(&abilities())] {
            let told = guide.answer(Ask::Find(job, &commands()), Door::Shell).expect("a search answers");
            let start: String = job.chars().take(40).collect();
            assert!(told.len() <= FOUND_MAX, "{start}: {} bytes", told.len());
            assert!(told.lines().filter(|line| line.starts_with("- ")).count() <= 8, "{start}: {told}");
        }
    }
}

#[test]
fn the_same_words_give_the_same_answer() {
    assert_eq!(found("Filtering of CAN buses by ids"), found("filter a CAN bus by id"));
}
