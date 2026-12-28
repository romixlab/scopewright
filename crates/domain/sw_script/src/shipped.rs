//! The scripts that come with the app and play without a question: those of the demo's tour, and the one
//! that makes its data (SCR-13).
//!
//! A script is one of them by its exact text, wherever it lies and whatever it is called: they are part of the signed app. A
//! copy with one letter changed is a script like any other, and the person is asked before play starts it.

use crate::known::TextHash;
use std::sync::LazyLock;

/// A script that comes with the app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shipped {
    /// The name it gets in a project.
    pub name: &'static str,
    /// Its text.
    pub text: &'static str,
}

/// The view over the demo's word.
pub const TOUR_WORD: Shipped = Shipped { name: "tour word", text: include_str!("tour/word.rhai") };
/// The mark on the column the view dives into.
pub const TOUR_MARK: Shipped = Shipped { name: "tour mark", text: include_str!("tour/mark.rhai") };
/// The view over the demo's sound.
pub const TOUR_SOUND: Shipped = Shipped { name: "tour sound", text: include_str!("tour/sound.rhai") };
/// The view over the demo's PWM outputs.
pub const TOUR_PWM: Shipped = Shipped { name: "tour PWM", text: include_str!("tour/pwm.rhai") };
/// The XY view beside them.
pub const TOUR_XY: Shipped = Shipped { name: "tour XY view", text: include_str!("tour/xy.rhai") };
/// The view over the demo's CAN frames.
pub const TOUR_CAN: Shipped = Shipped { name: "tour CAN", text: include_str!("tour/can.rhai") };
/// The data of the demo: every track the tour shows, made and filled.
pub const DEMO_DATA: Shipped = Shipped {
    name: "demo data",
    text: concat!(
        include_str!("tour/data_begin.rhai"),
        include_str!("tour/shape.rhai"),
        include_str!("tour/data.rhai")
    ),
};
/// The start page that comes with the app (PLAT-56), as a script: the scenes of the start page's demo loop, made and shown within
/// the closed list of a start page. The person's own page begins as a copy of it.
///
/// It is not one of [SHIPPED]: it plays on the stage alone, and on the timeline it is a script like any other.
pub const START_PAGE: Shipped = Shipped {
    name: "start page",
    text: concat!(
        include_str!("tour/start_begin.rhai"),
        include_str!("tour/shape.rhai"),
        include_str!("tour/start.rhai")
    ),
};

/// Every script that comes with the app and plays without a question.
pub const SHIPPED: [Shipped; 7] = [TOUR_WORD, TOUR_MARK, TOUR_SOUND, TOUR_PWM, TOUR_XY, TOUR_CAN, DEMO_DATA];

/// What the shipped tour calls beside the commands of [UNASKED](crate::unasked::UNASKED): its own place on the timeline, and
/// a mark in its own project. A start page may call neither, and another script on the timeline asks for both.
pub const TOUR_ALSO: [&str; 2] = ["scripts.entries.here", "view.select"];

/// The hashes of the texts of [SHIPPED].
// spirit-level: allow(static-interior-mutability) computed once from constants, and never changed
static HASHES: LazyLock<[TextHash; SHIPPED.len()]> = LazyLock::new(|| SHIPPED.map(|script| TextHash::of(script.text)));

/// Whether `text` is that of a script that comes with the app, letter by letter.
#[must_use]
pub fn is_shipped(text: &str) -> bool {
    SHIPPED.iter().any(|script| script.text == text)
}

/// [is_shipped] for the text of `hash`.
#[must_use]
pub fn is_shipped_hash(hash: TextHash) -> bool {
    HASHES.contains(&hash)
}

#[cfg(test)]
mod tests {
    use super::{DEMO_DATA, SHIPPED, START_PAGE, TOUR_ALSO, TextHash, is_shipped, is_shipped_hash};
    use crate::known::Known;
    use crate::unasked::UNASKED;
    use std::collections::BTreeSet;
    use sw_items::project_script::{SCRIPT_NAME_MAX, SCRIPT_TEXT_MAX};

    #[test]
    fn a_text_with_one_letter_changed_is_not_shipped() {
        for script in SHIPPED {
            assert!(is_shipped(script.text) && is_shipped_hash(TextHash::of(script.text)), "{}", script.name);
            let changed = script.text.replacen("scopewright", "Scopewright", 1);
            assert_ne!(changed, script.text, "{}", script.name);
            for other in [changed, format!("{} ", script.text), script.text.trim_end().to_owned()] {
                assert!(!is_shipped(&other) && !is_shipped_hash(TextHash::of(&other)), "{}", script.name);
            }
        }
    }

    #[test]
    fn a_shipped_text_is_known_on_a_pc_that_never_ran_it() {
        let known = Known::default();
        assert!(SHIPPED.iter().all(|script| known.holds(script.text)));
        assert_eq!(known.to_text(), "", "nothing is written of it");
        assert!(!known.holds("print(1);"));
    }

    #[test]
    fn each_fits_a_project_under_a_name_of_its_own() {
        let names: BTreeSet<&str> = SHIPPED.iter().map(|script| script.name).collect();
        assert_eq!(names.len(), SHIPPED.len());
        for script in SHIPPED {
            assert!(script.name.len() <= SCRIPT_NAME_MAX && script.text.len() <= SCRIPT_TEXT_MAX, "{}", script.name);
        }
    }

    #[test]
    fn the_start_page_fits_a_project_and_asks_on_the_timeline() {
        assert!(START_PAGE.name.len() <= SCRIPT_NAME_MAX && START_PAGE.text.len() <= SCRIPT_TEXT_MAX);
        assert!(!is_shipped(START_PAGE.text));
        assert_eq!(
            crate::head::head(START_PAGE.text),
            crate::head::head(DEMO_DATA.text),
            "both name the version they are for"
        );
    }

    /// Another command here is a decision: the tour plays without a question.
    #[test]
    fn the_tour_calls_two_commands_a_start_page_may_not() {
        assert_eq!(TOUR_ALSO, ["scripts.entries.here", "view.select"]);
        assert!(TOUR_ALSO.iter().all(|name| !UNASKED.contains(name)));
    }
}
