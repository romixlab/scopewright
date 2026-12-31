//! The guide for agents (AI-31) names every kind of view that is linked into the app.

#[test]
fn the_guide_names_every_kind_of_view() {
    let views = sw_guide::topic("views").expect("a topic").text;
    let missing: Vec<&str> = sw_panels::widget_kinds()
        .map(|known| known.kind)
        .filter(|kind| !views.contains(&format!("`{kind}`")))
        .collect();
    assert!(missing.is_empty(), "`guide/views.md` does not name {missing:?}");
}

/// The view or the decoder that an ability names after a command is one the app has.
#[test]
fn the_guide_names_views_and_decoders_that_are_there() {
    let kinds: Vec<&str> = sw_panels::widget_kinds().map(|known| known.kind).collect();
    let decoders: Vec<String> = sw_decode::decoders().iter().map(|kind| kind.about.id.clone().into_owned()).collect();
    for ability in sw_guide::Guide::APP.abilities() {
        for (path, variant) in ability.reach.iter().filter_map(|reach| reach.split_once('#')) {
            let is_there = match path {
                "layouts.open_widget" => kinds.contains(&variant),
                path if path.starts_with("session.sources.") => decoders.iter().any(|id| id == variant),
                _ => true,
            };
            assert!(is_there, "{}: `{path}` has no `{variant}`", ability.feature);
        }
    }
}
