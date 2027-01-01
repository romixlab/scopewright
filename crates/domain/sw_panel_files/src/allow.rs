//! What a panel may set and call, for the person to allow once.
//!
//! A panel comes with its project, from anyone. So it sets nothing before the person saw this list and allowed it. The
//! permission covers the panel's name and exactly this list: a panel that wants something else asks again. It grants
//! nothing else, and each call still passes the gate and its questions.

use crate::bind::{Bound, binding, bound, is_control};
use ww_panel::{KindOwned, PanelOwned, UseKindOwned};

/// One thing that a panel sets or calls.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Wanted {
    /// A property or a method of a device.
    Item {
        /// The name the panel has for the device.
        device: String,
        /// The crate of its API.
        api: String,
        /// The path of names to the item.
        path: String,
        /// It is called, not set.
        is_call: bool,
    },
    /// A setting of the project.
    Setting(&'static str),
}

impl Wanted {
    /// The line that tells it: `sets output.voltage of psu (ww_power_supply)`.
    pub fn line(&self) -> String {
        match self {
            Self::Item { device, api, path, is_call } => {
                let act = if *is_call { "calls" } else { "sets" };
                format!("{act} {path} of {device} ({api})")
            }
            Self::Setting(key) => format!("sets the project setting {key}"),
        }
    }
}

/// All that `panel` may set and call, sorted, each once.
pub fn wanted(panel: &PanelOwned) -> Vec<Wanted> {
    let controls = panel.nodes.iter().filter(|node| is_control(&node.kind));
    let mut all: Vec<Wanted> = controls.filter_map(|node| of_control(panel, &node.kind)).collect();
    all.sort_unstable();
    all.dedup();
    all
}

fn of_control(panel: &PanelOwned, kind: &KindOwned) -> Option<Wanted> {
    match bound(panel, binding(kind)?) {
        Bound::Item { device, path } => {
            let entry = panel.uses.get(usize::from(device.get()))?;
            let UseKindOwned::Device { api } = &entry.kind else {
                return None;
            };
            Some(Wanted::Item {
                device: entry.id.clone(),
                api: api.clone(),
                path: path.to_owned(),
                is_call: matches!(kind, KindOwned::Button { .. }),
            })
        }
        Bound::Setting(key) => Some(Wanted::Setting(key)),
        Bound::Nothing(_) => None,
    }
}

/// What a permission of the panel `name` for all of `wanted` is kept under.
pub fn whole(name: &str, wanted: &[Wanted]) -> String {
    let mut part = format!("panel\0{name}");
    for line in wanted.iter().map(Wanted::line) {
        part.push('\0');
        part.push_str(&line);
    }
    part
}

/// What a permission of the panel `name` for `one` is kept under, which tells what is new in a changed list.
pub fn single(name: &str, one: &Wanted) -> String {
    format!("panel item\0{name}\0{}", one.line())
}

#[cfg(test)]
mod tests {
    use super::{Wanted, wanted, whole};
    use crate::file::PanelFile;

    fn list(body: &str) -> Vec<Wanted> {
        let text = format!(
            "panel p title=\"P\" words=1 {{\n uses {{\n device psu api=\"bench_supply\"\n setting timeline-fold-lanes help=\"Folds\"\n }}\n{body}\n}}\n"
        );
        let mut file = PanelFile::default();
        file.take(text.as_bytes());
        wanted(file.panel().unwrap_or_else(|| panic!("{:?}", file.trouble())))
    }

    #[test]
    fn the_list_names_each_thing_that_is_set_or_called_once() {
        let all = list(
            "field a label=\"P\" to=\"psu.output.voltage\"\nslider b label=\"P\" to=\"psu.output.voltage\"\nbutton c label=\"P\" does=\"psu.restart\"\n\
             switch d label=\"P\" to=timeline-fold-lanes\nreading e of=\"psu.output.current\" label=\"P\"",
        );
        let lines: Vec<String> = all.iter().map(Wanted::line).collect();
        assert_eq!(
            lines,
            [
                "sets output.voltage of psu (bench_supply)",
                "calls restart of psu (bench_supply)",
                "sets the project setting timeline.fold_lanes",
            ]
        );
    }

    #[test]
    fn a_new_label_keeps_the_permission_and_a_new_item_does_not() {
        let one = list("field a label=\"P\" to=\"psu.output.voltage\"");
        let named = list("field other to=\"psu.output.voltage\" label=\"Voltage\"");
        let more = list("field a label=\"P\" to=\"psu.output.voltage\"\nbutton c label=\"P\" does=\"psu.restart\"");
        assert_eq!(whole("p", &one), whole("p", &named));
        assert_ne!(whole("p", &one), whole("p", &more));
        assert_ne!(whole("p", &one), whole("q", &one), "a permission is for one panel");
    }
}
