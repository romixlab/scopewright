//! The areas and what the app tells of each.

use sw_guide::{AREAS, Ask, Door, Guide, TOPICS, WINDOW, topic};

/// Most bytes of an area, about 1,000 tokens, as of a topic.
const AREA_BYTES_MAX: usize = 4_000;

fn area(guide: Guide<'_>, name: &str) -> String {
    guide.answer(Ask::Area(name), Door::Tool).expect("an area")
}

#[test]
fn every_area_is_short_and_tells_each_of_its_abilities() {
    for one in AREAS {
        let told = area(Guide::APP, one.name);
        assert!(
            told.len() <= AREA_BYTES_MAX,
            "`{}`: {} bytes; cut the area in two or its lines shorter",
            one.name,
            told.len()
        );
        for ability in Guide::APP.abilities().iter().filter(|ability| ability.area == one.name) {
            assert!(told.contains(ability.can), "{} stands in `{}`", ability.feature, one.name);
        }
    }
}

#[test]
fn every_topic_is_there_and_in_an_area() {
    for one in AREAS {
        assert!(!one.topics.is_empty(), "`{}` has a topic", one.name);
        for name in one.topics {
            assert!(topic(name).is_some(), "`{}` sends to the topic `{name}`", one.name);
        }
    }
    for topic in TOPICS {
        let is_told = AREAS.iter().any(|area| area.topics.contains(&topic.name));
        assert!(is_told, "no area sends to the topic `{}`", topic.name);
    }
}

#[test]
fn what_only_a_hand_does_comes_last() {
    let one = sw_guide::Ability {
        feature: "TL-1",
        area: "views",
        can: "Drag a lane to another place.",
        reach: &[WINDOW],
        lacks: None,
        words: &[],
    };
    let both = sw_guide::Ability {
        feature: "TL-2",
        can: "Open a view beside a tile.",
        reach: &["layouts.open_widget#can-bus", WINDOW],
        lacks: Some("It opens no second window."),
        ..one
    };
    let told = area(Guide::new(&[one, both]), "views");
    let lines: Vec<&str> = told.lines().skip(2).collect();
    assert_eq!(
        lines,
        [
            "- Open a view beside a tile. `layouts.open_widget` (`can-bus`), in part by hand in the window. It opens no second window.",
            "- Window only: Drag a lane to another place.",
        ]
    );
}

#[test]
fn the_guide_lists_its_areas_and_topics() {
    for (door, call) in [(Door::Tool, "{\"area\":\"can\"}"), (Door::Shell, "scopewright guide --area can")] {
        let told = Guide::APP.answer(Ask::All, door).expect("told");
        assert!(told.contains(call), "{told}");
        for area in AREAS {
            assert!(told.contains(&format!("\n{}: {}", area.name, area.about)), "{told}");
        }
        for topic in TOPICS {
            assert!(told.contains(&format!("\n{}: {}", topic.name, topic.about)), "{told}");
        }
    }
}

#[test]
fn a_name_that_is_not_there_says_what_is() {
    let refused = |ask| Guide::APP.answer(ask, Door::Shell).expect_err("refused").to_string();
    let no_topic = refused(Ask::Topic("cooking"));
    assert!(no_topic.starts_with("no such topic; the topics are\n") && no_topic.contains("find: "), "{no_topic}");
    let an_area = refused(Ask::Topic("buses"));
    assert!(an_area.contains("is an area") && an_area.contains("scopewright guide --area buses"), "{an_area}");
    let no_area = refused(Ask::Area("cooking"));
    assert!(no_area.starts_with("no such area; the areas are\n") && no_area.contains("can: "), "{no_area}");
}
