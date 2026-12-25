//! The text of a link (AI-28): `sw:12/the-reset`, with the name so that the chip over it has room for that.

use sw_view_api::{LINK_PREFIX, LINK_TEXT_MAX, LinkId};
use ww_api::prelude::MaxLen;

/// The text of a link alone: `sw:12`.
pub(crate) fn short(link: LinkId) -> MaxLen<String, LINK_TEXT_MAX> {
    MaxLen::new(number(link)).expect("a prefix and at most ten digits")
}

/// The text of a link called `name`: `sw:12/the-reset`; of a name without a letter or a digit, its number alone.
pub(super) fn long(link: LinkId, name: &str) -> MaxLen<String, LINK_TEXT_MAX> {
    let mut text = number(link);
    let mut before = '/';
    for c in name.chars() {
        let is_kept = c.is_alphanumeric();
        // one dash for all that lies between two words, none at the end
        let more = c.len_utf8() + usize::from(!is_kept || before != '\0');
        if is_kept && text.len() + more > LINK_TEXT_MAX {
            break;
        }
        if !is_kept {
            before = if before == '/' { '/' } else { '-' };
            continue;
        }
        if before != '\0' {
            text.push(before);
        }
        text.push(c);
        before = '\0';
    }
    MaxLen::new(text).expect("cut to LINK_TEXT_MAX")
}

fn number(link: LinkId) -> String {
    format!("{LINK_PREFIX}{}", link.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_written_as_words_with_dashes() {
        let of = |name| long(LinkId(12), name).as_str().to_owned();
        assert_eq!(of("the reset"), "sw:12/the-reset");
        assert_eq!(of("  VBUS: off (2nd) "), "sw:12/VBUS-off-2nd");
        assert_eq!(of("a/b_c-d"), "sw:12/a-b-c-d");
        assert_eq!(of("Спад 3,3 В"), "sw:12/Спад-3-3-В");
        assert_eq!(of("→"), "sw:12", "nothing to read in it");
    }

    #[test]
    fn the_longest_name_fits() {
        let text = long(LinkId(1024), &"a".repeat(64));
        assert_eq!(text.as_str(), format!("sw:1024/{}", "a".repeat(64)));
        assert!(long(LinkId(u32::MAX), &"й".repeat(64)).len() <= LINK_TEXT_MAX);
    }
}
