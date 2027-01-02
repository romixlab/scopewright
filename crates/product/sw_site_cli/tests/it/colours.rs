//! The pages have the ground, the ink and the red of the app. Their other colours are those of vhrd.tech.

use egui::Color32;
use std::collections::BTreeMap;
use ve_theme::{Palette, Tokens};

/// The values `--NAME: VALUE;` of the first block of `style` that starts with `selector`.
fn of_style<'a>(style: &'a str, selector: &str) -> BTreeMap<&'a str, &'a str> {
    let (_, rest) = style.split_once(&format!("{selector} {{")).expect("the block");
    let (block, _) = rest.split_once('}').expect("its end");
    let lines = block.lines().filter_map(|line| line.trim().strip_prefix("--")?.strip_suffix(';')?.split_once(": "));
    lines.collect()
}

fn of_app(colors: &Palette) -> [(&'static str, String); 4] {
    let hex = |color: Color32| format!("#{:02x}{:02x}{:02x}", color.r(), color.g(), color.b());
    [
        ("bg", hex(colors.bg)),
        ("off", hex(colors.surface)),
        ("ink", hex(colors.text)),
        ("red", hex(colors.red)),
    ]
}

#[test]
fn light_and_dark_are_those_of_the_app() {
    let style = crate::sources().styles["tokens.css"].clone();
    let dark = of_style(&style, ":root[data-theme=\"dark\"]");
    for (values, tokens) in [(of_style(&style, ":root"), Tokens::light()), (dark.clone(), Tokens::dark())] {
        for (name, wanted) in of_app(&tokens.colors) {
            assert_eq!(values[name], wanted, "{name}");
        }
    }
    let of_system = of_style(&style, ":root:not([data-theme=\"light\"])");
    assert_eq!(dark, of_system, "dark by choice and dark by the system look the same");
}
