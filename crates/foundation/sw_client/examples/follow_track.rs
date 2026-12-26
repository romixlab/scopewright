//! Follows a track of a running Scopewright: prints how many items it holds as it grows, until the recording or the app ends.
//!
//! ```sh
//! cargo run -p sw_client --example follow_track -- "pw0 current" "motor bench"
//! ```
//!
//! The first argument is a part of the track's name, the second the project, which may be left out.

use futures_util::StreamExt as _;
use std::io::Write as _;
use sw_api::sw_capture_api::TrackFilterOwned;
use sw_client::{Options, connect};
use wire_weaver::prelude::MaxLen;
use ww_si::Millis;

/// How often the count is told while the track grows.
const EVERY: Millis<u32> = Millis::new(200);

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut arguments = std::env::args().skip(1);
    let name = arguments.next().ok_or("name the track to follow, or a part of its name")?;
    let mut options = Options::new("follow_track").version(env!("CARGO_PKG_VERSION"));
    if let Some(project) = arguments.next() {
        options = options.project(&project);
    }
    let app = connect(&options).await?;
    let mut out = std::io::stdout();
    writeln!(out, "connected to window {} of Scopewright {}", app.window(), app.app_version())?;

    let filter = TrackFilterOwned { tape: None, source: None, name: Some(MaxLen::new(name)?) };
    let page = app.capture().tracks(&app.cx(), filter, None, 1).await?;
    let track = page.tracks.first().ok_or("no track has that name")?;
    writeln!(out, "following {}", track.name.as_str())?;
    let ((), mut ticks) = app.capture().live(&app.cx(), MaxLen::new(vec![track.track])?, EVERY).await??;
    while let Some(tick) = ticks.next().await {
        writeln!(out, "{} items", tick?.items.get())?;
    }
    let how = if app.is_connected() {
        "the recording ended"
    } else {
        "Scopewright closed"
    };
    writeln!(out, "{how}")?;
    Ok(())
}
