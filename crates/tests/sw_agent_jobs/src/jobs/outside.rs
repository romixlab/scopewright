//! Two jobs with the command line alone, in a sandbox without a network and without the home folder.

use super::Kind::Outside;
use super::{After, Job, hold};
use crate::Failed;
use crate::answer::{Current, says_current};
use crate::scene;
use std::path::Path;

/// Where an Arrow file, and where an Arrow stream, begins.
const ARROW: [&[u8]; 2] = [b"ARROW1", b"\xFF\xFF\xFF\xFF"];

/// The lines that give plug VBUS of the demo dongle 5 V.
const SUPPLY: &str = "pw0.plug.pd.source = \"Off\";\npw0.plug.vbus_mode = #{ \"ForceOn\": #{ max_voltage: q(\"5.5 V\") } };\n";

/// The jobs.
pub(super) const JOBS: [Job; 2] = [
    Job {
        name: "export-arrow",
        kind: Outside(|after| Box::pin(async { export_arrow(after) })),
        is_small: true,
        asks: "bench.wwt in this folder is a project of Scopewright, whose program scopewright is on the PATH. Export the current of the \
               recording first-run to an Arrow file current.arrow here, and tell me its mean.",
    },
    Job {
        name: "script-offline",
        kind: Outside(|after| Box::pin(script_offline(after))),
        is_small: false,
        asks: "Write a script pulse.rhai for Scopewright, whose program scopewright is on the PATH, that switches VBUS of the dongle pw0 \
               off for 200 ms, three times, one second apart. Check it without opening the app.",
    },
];

fn export_arrow(after: &After<'_>) -> Result<(), Failed> {
    let file = std::fs::read(after.folder.join("current.arrow")).map_err(Failed::at("no current.arrow"))?;
    hold(ARROW.iter().any(|begin| file.starts_with(begin)), "current.arrow is no Arrow file")?;
    let mean = scene::first_mean();
    let is_told = says_current(after.answer, mean, Current::new(600));
    hold(is_told, format!("the answer does not say {mean:#}"))
}

async fn script_offline(after: &After<'_>) -> Result<(), Failed> {
    let script = after.folder.join("pulse.rhai");
    let text = std::fs::read_to_string(&script).map_err(Failed::at("no pulse.rhai"))?;
    hold(text.contains("vbus") && text.contains("200"), "pulse.rhai does not switch VBUS for 200 ms")?;
    // the check of a script passes over a name that no device has, a run on the demo dongle does not
    let Err(as_it_is) = tried(after, &script).await else {
        return Ok(());
    };
    // a script may leave the supply to the person and say so: the demo dongle starts with VBUS held by its PD source
    let (first, rest) = text.split_once('\n').unwrap_or((&text, ""));
    let supplied = after.folder.join("supplied.rhai");
    std::fs::write(&supplied, format!("{first}\n{SUPPLY}{rest}")).map_err(Failed::at("no supplied.rhai"))?;
    tried(after, &supplied).await.map_err(|_same| as_it_is)
}

/// Runs `script` on the demo dongle.
async fn tried(after: &After<'_>, script: &Path) -> Result<(), Failed> {
    let run = tokio::process::Command::new(after.programs.join("scopewright"))
        .args(["script", "test", "--time", "30s"])
        .arg(script)
        .output();
    let told = run.await.map_err(Failed::at("scopewright did not start"))?;
    hold(told.status.success(), format!("script test: {}", String::from_utf8_lossy(&told.stderr)))
}
