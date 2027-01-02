//! The pages have the app's colours.

use egui::Color32;
use std::collections::BTreeMap;
use ve_theme::{Palette, Tokens};

/// The colours of the style, `--NAME: #hex;`, in the part of `style` that starts with the first `:root`.
fn of_style(style: &str) -> BTreeMap<&str, &str> {
    let block = style.split_once(":root {").and_then(|(_, rest)| rest.split_once('}')).expect("the colours").0;
    let lines = block.lines().filter_map(|line| line.trim().strip_prefix("--")?.strip_suffix(';')?.split_once(": "));
    lines.collect()
}

fn of_app(colors: &Palette) -> BTreeMap<&'static str, String> {
    let hex = |color: Color32| format!("#{:02x}{:02x}{:02x}", color.r(), color.g(), color.b());
    BTreeMap::from([
        ("bg", hex(colors.bg)),
        ("surface", hex(colors.surface)),
        ("surface-raised", hex(colors.surface_raised)),
        ("line", hex(colors.line)),
        ("line-strong", hex(colors.line_strong)),
        ("text", hex(colors.text)),
        ("text-muted", hex(colors.text_muted)),
        ("red", hex(colors.red)),
        ("focus", hex(colors.focus)),
        ("good", hex(colors.good)),
        ("warn", hex(colors.warn)),
    ])
}

#[test]
fn light_and_dark_are_those_of_the_app() {
    let style = std::fs::read_to_string(crate::root().join("site/assets/site.css")).expect("the style");
    let (light, dark) = style.split_once("@media (prefers-color-scheme: dark)").expect("dark colours");
    for (part, tokens) in [(light, Tokens::light()), (dark, Tokens::dark())] {
        let wanted = of_app(&tokens.colors);
        let wanted: BTreeMap<&str, &str> = wanted.iter().map(|(name, hex)| (*name, hex.as_str())).collect();
        assert_eq!(of_style(part), wanted);
    }
}
