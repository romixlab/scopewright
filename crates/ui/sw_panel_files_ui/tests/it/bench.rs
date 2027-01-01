//! The fake bench supply, the project with its panel, and the tile on it.

use egui::vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use futures_lite::future::block_on;
use std::sync::Arc;
use sw_api::Scopewright as _;
use sw_api::sw_api_types::DataPathOwned;
use sw_api::sw_data_api::{Data as _, NewPartOwned, PartContentOwned};
use sw_fake_supply::FakeSupply;
use sw_panel_files_ui::PanelFileWidget;
use sw_panel_testkit::{Bench, Opened, shows, until};
use wire_weaver::CallContext;
use ww_api::prelude::MaxLen;
use ww_si::Bytes;

pub(crate) type Window = Harness<'static, Opened>;

/// Where the panel lies among the entries of the project.
pub(crate) const PATH: &str = "files/panels/supply.kdl";

/// A panel of a bench supply with a part of each kind that one value or call fills.
pub(crate) const SUPPLY: &str = r#"panel supply title="Bench supply" words=1 {
    uses {
        device psu api="sw_fake_device" help="The supply on the bench"
    }
    section output title="Output" {
        field set-v to="psu.output.voltage" label="Set voltage" max=(V)24 step=(mV)10 help="What the output holds"
        switch on to="psu.output.enabled" label="Output on"
    }
    section now title="Now" {
        reading v of="psu.output.measured_voltage" label="Voltage" digits=4
        reading i of="psu.output.measured_current" label="Current" warn-above=(A)2.5
        chart trend of="psu.output.measured_voltage" span=(s)30 label="Course"
    }
    section service title="Service" {
        button restart does="psu.restart" label="Restart"
        button clear does="psu.output.clear_log" label="Clear the log" {
            off-when "psu.output.enabled" is=#true why="Switch the output off first"
        }
    }
}
"#;

/// Puts `text` into the project at `path`, over what lies there.
pub(crate) fn put(bench: &Bench, path: &str, text: &str) {
    let part = NewPartOwned {
        path: DataPathOwned(MaxLen::new(path.to_owned()).expect("a short path")),
        at: Bytes::new(0),
        content: PartContentOwned::Bytes(MaxLen::new(text.as_bytes().to_vec()).expect("one part")),
        is_last: true,
        replace: true,
        whole: Some(Bytes::new(text.len() as u64)),
    };
    block_on(bench.commands.clone().served().data().put_file(&CallContext::local(), part)).expect("put in");
}

/// A session with a supply under `role` and the panel `text` in its project.
pub(crate) fn with_supply(role: &str, text: &str) -> (Bench, Arc<FakeSupply>) {
    let bench = Bench::start();
    let supply = Arc::new(FakeSupply::new());
    bench.commands.mount(role, Arc::clone(&supply) as _).expect("the role is free");
    put(&bench, PATH, text);
    (bench, supply)
}

/// The tile of the panel.
pub(crate) fn open(bench: &Bench) -> Window {
    let path = DataPathOwned(MaxLen::new(PATH.to_owned()).expect("a short path"));
    bench.show(Box::new(PanelFileWidget::of(&path)), vec2(480.0, 900.0))
}

/// The tile of the panel, high enough to show a small one under the list of parts.
pub(crate) fn open_high(bench: &Bench) -> Window {
    let path = DataPathOwned(MaxLen::new(PATH.to_owned()).expect("a short path"));
    bench.show(Box::new(PanelFileWidget::of(&path)), vec2(520.0, 1_500.0))
}

/// `text` without its one line that holds `what`.
pub(crate) fn without_line(text: &str, what: &str) -> String {
    assert_eq!(text.matches(what).count(), 1, "one line holds {what}: {text}");
    text.split_inclusive('\n').filter(|line| !line.contains(what)).collect()
}

/// The tile of the panel, allowed what it sets, with the values of the supply.
pub(crate) fn open_allowed(bench: &Bench) -> Window {
    let mut h = open(bench);
    until(&mut h, "the values", |h| shows(h, "Set voltage: 5.000"));
    allow(&mut h);
    h
}

/// Allows the panel what its list says.
pub(crate) fn allow(h: &mut Window) {
    h.get_by_label("Allow this panel").click_accesskit();
    until(h, "the permission", |h| h.query_by_label("Allow this panel").is_none());
}

/// Types `text` in place of what the field `label` holds and presses Enter.
pub(crate) fn enter(h: &mut Window, label: &str, text: &str) {
    h.get_by_label(label).focus();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.run_steps(2);
    h.get_by_label(label).type_text(text);
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
}

/// Whether the widget `label` cannot be used.
pub(crate) fn is_off(h: &Harness<'_, Opened>, label: &str) -> bool {
    h.get_by_label(label).accesskit_node().is_disabled()
}
