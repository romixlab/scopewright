//! A part taken out of the text of a panel.
//!
//! Its words go, with all that stands in it. A comment beside or above it stays, and so does its device in `uses`. What comes
//! out is read again: it has to be the panel from before without the part.

use crate::add::close_of;
use crate::edit::{Edit, EditError, applied, end_of, is_same, panel_of, part};
use core::ops::Range;
use kdl::KdlNode;
use ww_panel::{NodeIndex, PanelOwned};
use ww_panel_kdl::{Origin, read};

/// The text of the panel `text` without the part `id` and what stands in it.
///
/// ```
/// use sw_panel_files::remove::without_part;
///
/// let text = "panel p title=\"P\" words=1 {\n    text a says=\"A\" // the first\n    text b says=\"B\"\n}\n";
/// assert_eq!(without_part(text, "b")?, text.replace("    text b says=\"B\"\n", ""));
/// assert_eq!(without_part(text, "a")?, text.replace("text a says=\"A\" ", ""));
/// # Ok::<(), sw_panel_files::edit::EditError>(())
/// ```
///
/// # Errors
///
/// [EditError] when the text is no panel or has no such part.
pub fn without_part(text: &str, id: &str) -> Result<String, EditError> {
    let (panel, document) = panel_of(text)?;
    let no_part = || EditError::NoPart(id.to_owned());
    let wanted = less(&panel, id).ok_or_else(no_part)?;
    let node = part(&document, id).ok_or_else(no_part)?;
    let at = bytes_of(text, node).ok_or(EditError::Form)?;
    let without = applied(text, vec![Edit { at, text: String::new() }]);
    let written = read(&without, Origin::Program).map_err(EditError::Panel)?;
    is_same(&written, &wanted)?.then_some(without).ok_or(EditError::Form)
}

/// `panel` without the node `id` and those in it; `None` where there is none. What only they used stays in the lists.
pub(crate) fn less(panel: &PanelOwned, id: &str) -> Option<PanelOwned> {
    let mut nodes = Vec::new();
    // the new number of each node that stays; a container comes before what stands in it
    let mut numbers: Vec<Option<NodeIndex>> = Vec::new();
    for node in &panel.nodes {
        let parent = node.parent.map(|parent| numbers.get(usize::from(parent.get())).copied().flatten());
        let is_kept = node.id != id && parent != Some(None);
        numbers.push(if is_kept {
            Some(NodeIndex::new(u16::try_from(nodes.len()).ok()?))
        } else {
            None
        });
        if is_kept {
            let mut node = node.clone();
            node.parent = parent.flatten();
            nodes.push(node);
        }
    }
    (nodes.len() < panel.nodes.len()).then(|| PanelOwned { nodes, ..panel.clone() })
}

/// The bytes of `node`: with its line where nothing else stands on it, and with the `;` after it.
fn bytes_of(text: &str, node: &KdlNode) -> Option<Range<usize>> {
    let start = node.span().offset();
    let end = past_end(text, written_end(text, node)?)?;
    let past = past_spaces(text, end)?;
    let after = text.get(past..)?;
    if after.is_empty() {
        return Some(start..end);
    }
    let line = text.get(..start)?.rfind('\n').map_or(0, |at| at + 1);
    let is_first = text.get(line..start)?.trim().is_empty();
    let newline = ["\r\n", "\n"].into_iter().find(|newline| after.starts_with(newline));
    // else what follows on the line moves up to where the part stood
    Some(newline.filter(|_| is_first).map_or(start..past, |newline| line..past + newline.len()))
}

/// Past the `;` that ends a node whose words end at `end`, where it has one.
fn past_end(text: &str, end: usize) -> Option<usize> {
    let past = past_spaces(text, end)?;
    Some(if text.get(past..)?.starts_with(';') { past + 1 } else { end })
}

/// Where the words of `node` end: after its brace, or after its last property.
fn written_end(text: &str, node: &KdlNode) -> Option<usize> {
    if node.children().is_some() {
        return close_of(text, node).map(|brace| brace + 1);
    }
    node.entries().last().map(end_of)
}

/// The first byte from `at` on that is no space.
fn past_spaces(text: &str, at: usize) -> Option<usize> {
    let rest = text.get(at..)?;
    Some(at + rest.len() - rest.trim_start_matches([' ', '\t']).len())
}

#[cfg(test)]
mod tests {
    use super::without_part;
    use crate::edit::EditError;

    const PANEL: &str = r#"// bench 3
panel supply title="Bench" words=1 {
    uses {
        device psu api="bench_supply"
    }
    // the values
    grid g columns=12 {
        reading v of="psu.output.voltage" label="Voltage" column=1 row=1 // at the clamps
        /* kept */
        section s title="More" column=1 row=2 {
            text t says="a } in a text" // goes with the section
            text u says="Below" \
                label="on two lines"
        }
        text a says="A" column=2 row=1; text b says="B" column=3 row=1
    }
}
"#;

    #[test]
    fn a_part_goes_with_its_words_alone() {
        let without = without_part(PANEL, "v").expect("it is there");
        assert_eq!(without, PANEL.replace(r#"reading v of="psu.output.voltage" label="Voltage" column=1 row=1 "#, ""));
        assert!(without.contains("        // at the clamps\n"), "its comment stays");
        assert!(without.contains("device psu"), "the device stays for the next part");
        let without = without_part(PANEL, "a").expect("it is there");
        assert_eq!(without, PANEL.replace(r#"text a says="A" column=2 row=1; "#, ""));
        let without = without_part(PANEL, "b").expect("it is there");
        assert_eq!(without, PANEL.replace(r#"text b says="B" column=3 row=1"#, ""));
    }

    #[test]
    fn a_group_goes_with_all_in_it() {
        let without = without_part(PANEL, "s").expect("it is there");
        let (start, end) = (PANEL.find("        section s").expect("there"), PANEL.find("        text a").expect("there"));
        assert_eq!(without, format!("{}{}", &PANEL[..start], &PANEL[end..]));
        let inner = without_part(PANEL, "u").expect("it is there");
        assert!(!inner.contains("on two lines") && inner.contains("a } in a text"), "{inner}");
    }

    #[test]
    fn the_last_part_leaves_an_empty_panel_and_an_unknown_one_is_refused() {
        let without = without_part(PANEL, "g").expect("it is there");
        assert!(without.contains("// the values\n}"), "{without}");
        assert!(matches!(without_part(PANEL, "psu"), Err(EditError::NoPart(_))), "a device is no part");
    }
}
