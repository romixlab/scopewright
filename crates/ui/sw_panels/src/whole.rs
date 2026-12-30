//! What a call sends, all of it, for the person who answers whether it may run (AI-3): the first lines, and the rest
//! under a fold that scrolls. A character that does not show, or that turns the text around it, is written out as its
//! number. A call of which some is not shown can only be refused.

use core::ops::Range;
use egui::cache::{ComputerMut, FrameCache};
use egui::{Id, Label, RichText, ScrollArea, TextStyle, TextWrapMode, Ui};
use std::sync::{Arc, OnceLock};
use sw_api::sw_api_types::{ApprovalOwned, KeepsOwned};
use ve_theme::props::notice;
use ve_theme::{Tip, Tone};
use ww_si::Bytes;

/// The lines shown above the fold.
const FIRST_LINES: usize = 3;

/// The height the lines under the fold take at most; more scroll.
const REST_HEIGHT_MAX_POINTS: f32 = 160.0;

/// Why a call that writes a file of instructions asks.
const FOLLOWED: &str = "an agent started in this folder will follow this file";

/// Why `approval` cannot be approved: some of what it sends is not shown. `None` when all of it is.
pub fn refusal_only(approval: &ApprovalOwned) -> Option<String> {
    not_whole(approval.args_hidden)
}

/// Why no grant can be made with the answer to `approval`; `None` when one can.
pub fn no_grant(approval: &ApprovalOwned) -> Option<String> {
    let why = if approval.reads.is_some() {
        "It reads a file outside the app's folders for an agent on another PC: allow this file once, or the reading of files always"
    } else if approval.once {
        "It changes what all projects share: one yes lets the agent do so until its program ends, and no grant is needed"
    } else {
        "It asks each time: no grant covers a call that may cut a recording, open or delete a project, delete a tape, \
         or write a file that agents follow"
    };
    refusal_only(approval).or_else(|| approval.grants.is_none().then(|| why.to_owned()))
}

/// Why the answer to `approval` cannot be kept on this PC; `None` when it can.
pub fn no_always(approval: &ApprovalOwned) -> Option<String> {
    // a yes to reading a file is kept, though no grant for the session covers it
    let no_grant = if approval.reads.is_some() {
        refusal_only(approval)
    } else {
        no_grant(approval)
    };
    no_grant.or_else(|| match &approval.keeps {
        KeepsOwned::For { .. } => None,
        KeepsOwned::Not { why } => Some(why.to_string()),
        KeepsOwned::Unknown(_) => Some("This build does not know whether it can be kept".to_owned()),
    })
}

/// The answer that lets the call of `approval` run, and what it says of the calls after it.
pub fn approve(approval: &ApprovalOwned) -> (&'static str, &'static str) {
    if approval.once {
        (
            "Approve until it ends",
            "Runs this call. Calls like it run unasked, in every project, until the agent's program ends",
        )
    } else if approval.reads.is_some() {
        ("Approve once", "Runs this call only and lets it read this one file; the next one asks again")
    } else {
        ("Approve once", "Runs this call only; the next one like it asks again")
    }
}

/// The project the call of `approval` is for, in words.
pub fn project_of(approval: &ApprovalOwned) -> String {
    match approval.session {
        _ if approval.once => "in every project".to_owned(),
        None => "for no project".to_owned(),
        Some(_) => format!("in {}", shown(approval.project.as_str())),
    }
}

/// Why a call with `hidden` of its arguments not shown cannot be approved; `None` with nothing hidden.
pub fn not_whole(hidden: Bytes<u32>) -> Option<String> {
    let hidden = hidden.get();
    (hidden != 0).then(|| format!("{hidden} bytes of this call are too much to show here, so it can only be refused"))
}

/// Draws what `approval` asks in words, then `text`, what it sends, whole: its first lines, the rest under a fold; then how much of the call is not
/// in it, if any is not.
pub fn whole(ui: &mut Ui, approval: &ApprovalOwned, text: &str) {
    ui.push_id(("sw_panels::whole", approval.id.0), |ui| {
        if !approval.says.is_empty() {
            ui.label(format!("It {}", shown(&approval.says)));
        }
        if !text.is_empty() {
            lines(ui, text);
        }
        for file in approval.instructions.iter() {
            notice(ui, Tone::Warn, format!("Writes {}: {FOLLOWED}", shown(&file.0)));
        }
        if let Some(file) = &approval.reads {
            let pc = approval.runs_on.as_ref().map_or_else(|| "another PC".to_owned(), |pc| shown_name(pc));
            notice(ui, Tone::Warn, format!("Reads {} of this PC for an agent on {pc}", shown(file)));
        }
        if let Some(why) = refusal_only(approval) {
            notice(ui, Tone::Crit, why);
        }
    });
}

fn lines(ui: &mut Ui, text: &str) {
    let width_points = ui.available_width() - ui.spacing().scroll.allocated_width();
    let rows = rows(ui, text, width_points);
    let line = |ui: &mut Ui, row: &Range<usize>| {
        let shown = shown(text.get(row.clone()).unwrap_or_default());
        let label = Label::new(RichText::new(shown).monospace()).wrap_mode(TextWrapMode::Extend);
        Tip::new("Arguments").text("What the command is called with, as JSON").show(ui.add(label));
    };
    let (first, rest) = rows.split_at(rows.len().min(FIRST_LINES));
    for row in first {
        line(ui, row);
    }
    if rest.is_empty() {
        return;
    }
    let header = format!("Lines {} to {}, {} bytes in all", first.len() + 1, rows.len(), text.len());
    let (fold, _) = ve_basics::fold_rest(ui, "rest", header, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let height_points = ui.text_style_height(&TextStyle::Monospace);
        let scroll = ScrollArea::vertical().max_height(REST_HEIGHT_MAX_POINTS).auto_shrink([false, true]);
        scroll.show_rows(ui, height_points, rest.len(), |ui, seen| {
            rest.get(seen).unwrap_or_default().iter().for_each(|row| line(ui, row));
        });
    });
    Tip::new("The rest of the arguments")
        .text("All that this call sends. Read it before you approve")
        .show(fold);
}

/// The lines of one text, found once and kept while it is drawn.
type Rows = Arc<OnceLock<Vec<Range<usize>>>>;

/// Gives an empty place for the lines: they are found outside the lock of egui's memory.
#[derive(Default)]
struct Place;

impl<K> ComputerMut<K, Rows> for Place {
    fn compute(&mut self, _: K) -> Rows {
        Rows::default()
    }
}

/// Where `text` breaks into lines at most `width_points` wide.
fn rows(ui: &Ui, text: &str, width_points: f32) -> Vec<Range<usize>> {
    let font = TextStyle::Monospace.resolve(ui.style());
    // The width of a digit is in the key: another font breaks the text elsewhere.
    let digit_points = ui.fonts_mut(|fonts| fonts.glyph_width(&font, '0'));
    let key: (Id, usize, u32, u32) = (ui.scope_id(), text.len(), width_points.to_bits(), digit_points.to_bits());
    let place = ui.memory_mut(|memory| memory.caches.cache::<FrameCache<Rows, Place>>().get(key).clone());
    let found = place.get_or_init(|| ui.fonts_mut(|fonts| broken(text, width_points, |c| fonts.glyph_width(&font, c))));
    found.clone()
}

/// Breaks `text` into lines at most `width_points` wide, at least one character each; `width_of` measures a character.
fn broken(text: &str, width_points: f32, mut width_of: impl FnMut(char) -> f32) -> Vec<Range<usize>> {
    let (mut rows, mut start, mut used) = (Vec::new(), 0, 0.0);
    let digit = width_of('0');
    for (at, c) in text.char_indices() {
        let width = match written_out(c) {
            Some(number) => number.chars().map(|_| digit).sum(),
            None if c.is_ascii() => digit,
            None => width_of(c),
        };
        if at > start && used + width > width_points {
            rows.push(start..at);
            (start, used) = (at, 0.0);
        }
        used += width;
    }
    rows.push(start..text.len());
    rows
}

/// `text` with every character that would not show written out.
pub fn shown(text: &str) -> String {
    let mut shown = String::with_capacity(text.len());
    for c in text.chars() {
        match written_out(c) {
            Some(number) => shown.push_str(&number),
            None => shown.push(c),
        }
    }
    shown
}

/// The most characters of a name a question shows.
const NAME_SHOWN_MAX: usize = 64;

/// A name from a project or an agent on one line of a question: what would not show is written out, and what is longer
/// than a line ends with `…`.
pub fn shown_name(name: &str) -> String {
    let mut line = String::new();
    let mut left = NAME_SHOWN_MAX;
    for c in name.chars() {
        let text = written_out(c).unwrap_or_else(|| c.to_string());
        let Some(after) = left.checked_sub(text.chars().count()) else {
            line.push('…');
            break;
        };
        left = after;
        line.push_str(&text);
    }
    line
}

/// The number of `c` as text, such as `\u{202e}`, when `c` does not show or changes how what stands around it reads.
fn written_out(c: char) -> Option<String> {
    if c.is_ascii_graphic() || c == ' ' {
        return None;
    }
    let is_hidden = c.is_control() || sw_api::sw_api_types::is_hidden(c) || c.is_whitespace();
    is_hidden.then(|| c.escape_unicode().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_byte_is_in_one_line_and_no_line_is_too_wide() {
        let text = "{\"a\":\"höhe 高さ\"}".repeat(40);
        let rows = broken(&text, 10.0, |c| if c.is_ascii() { 1.0 } else { 2.0 });
        let joined: String = rows.iter().map(|row| text.get(row.clone()).expect("at characters")).collect();
        assert_eq!(joined, text);
        assert!(rows.len() > 1 && rows.iter().all(|row| row.len() <= 15), "{rows:?}");
    }

    #[test]
    fn what_does_not_show_is_written_out() {
        assert_eq!(shown("a\u{202e}b\u{200b}c\nd e\u{e0041}"), r"a\u{202e}b\u{200b}c\u{a}d e\u{e0041}");
        assert_eq!(shown("höhe 高さ"), "höhe 高さ");
    }

    #[test]
    fn a_name_stays_on_one_line_of_its_question() {
        assert_eq!(shown_name("Bench 2"), "Bench 2");
        assert_eq!(shown_name("a\n\u{202e}b"), r"a\u{a}\u{202e}b");
        let whole = "h".repeat(NAME_SHOWN_MAX);
        assert_eq!(shown_name(&whole), whole);
        assert_eq!(shown_name(&format!("{whole}h")), format!("{whole}…"));
        let cut = shown_name(&"\n".repeat(NAME_SHOWN_MAX));
        assert!(cut.chars().count() <= NAME_SHOWN_MAX && cut.ends_with(r"\u{a}…"), "no number is cut in two: {cut}");
    }

    #[test]
    fn a_cut_call_says_how_much_is_missing() {
        assert_eq!(not_whole(Bytes::new(0)), None);
        assert!(not_whole(Bytes::new(77)).expect("a reason").starts_with("77 bytes"));
    }
}
