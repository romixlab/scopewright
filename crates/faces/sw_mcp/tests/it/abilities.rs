//! What the guide says the app can do (AI-31) is reached as it says: each command is there and knows the variant named.

use crate::Bench;
use crate::guide::is_there;
use serde_json::json;
use sw_guide::Guide;

/// The commands whose variant is the kind of a view or a decoder, which only the app links in: its own test of the guide
/// holds those.
const LINKED: [&str; 2] = ["layouts.open_widget", "session.sources."];

#[tokio::test(start_paused = true)]
async fn every_command_of_an_ability_is_there() {
    let bench = Bench::new().await;
    let commands = Guide::APP
        .abilities()
        .iter()
        .flat_map(|ability| ability.reach.iter().map(move |reach| (ability.feature, *reach)));
    // the others are calls of a command line and `window`
    for (feature, reach) in commands.filter(|(_, reach)| reach.contains('.') && !reach.contains(' ')) {
        let (path, variant) = reach.split_once('#').map_or((reach, None), |(path, variant)| (path, Some(variant)));
        is_there(&bench, path).await;
        if let Some(variant) = variant.filter(|_| !LINKED.iter().any(|linked| path.starts_with(linked))) {
            let described = bench.ok("describe", json!({ "path": path, "full": true })).await.to_string();
            assert!(described.contains(&format!("\"{variant}\"")), "{feature}: `{path}` has no `{variant}`");
        }
    }
}
