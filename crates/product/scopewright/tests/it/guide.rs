//! The guide for agents (AI-31) names every kind of view that is linked into the app.

#[test]
fn the_guide_names_every_kind_of_view() {
    let views = sw_api::guide::topic("views").expect("a topic").text;
    let missing: Vec<&str> = sw_panels::widget_kinds()
        .map(|known| known.kind)
        .filter(|kind| !views.contains(&format!("`{kind}`")))
        .collect();
    assert!(missing.is_empty(), "`guide/views.md` does not name {missing:?}");
}
