//! "Design my start page" (SCR-13): a script of the project to write it in, its tile, and the stage that plays it.

use crate::open;
use sw_api::Caller;
use sw_api_types::SessionId;
use sw_script_api::{ScriptId, ScriptUse, Scripts as _, Start as _, StartChoiceOwned};

/// What the script is called.
const DESIGN_NAME: &str = "My start page";

/// What the person picks on the start page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pick {
    /// Write one's own.
    Design,
    /// Use one's own.
    Own,
    /// Use the one that comes with the app.
    Shipped,
    /// Use none.
    Plain,
    /// Play the own page that stopped again.
    Again,
}

/// Uses the start page `picked` on this PC from now on. The text of one's own stays kept. Nothing for a pick that chooses none.
///
/// # Errors
///
/// Why it is not used, for the person.
pub async fn pick(api: &Caller, picked: Pick) -> Result<(), String> {
    let cx = api.cx();
    let page = match picked {
        Pick::Shipped => StartChoiceOwned::Shipped,
        Pick::Plain => StartChoiceOwned::Plain,
        Pick::Own => {
            let kept = api.scripts().start().get(&cx).await.map_err(|error| error.to_string())?;
            StartChoiceOwned::Own(kept.own.ok_or("you have none yet: design one first")?)
        }
        Pick::Design | Pick::Again => return Ok(()),
    };
    api.scripts().start().set(&cx, page).await.map_err(|error| error.to_string())
}

/// Makes a script of the project that holds `own`, the person's page, else a copy of the shipped one, and plays it on the stage.
/// A script made for the very text before is taken again.
///
/// # Errors
///
/// Why there is none, for the person.
pub async fn design(api: &Caller, own: Option<&str>) -> Result<ScriptId, String> {
    let text = own.unwrap_or(sw_script_ui::START_PAGE.text);
    let script = match made_before(api, text).await? {
        Some(script) => script,
        None => sw_script_ui::create_as(api, (DESIGN_NAME, ScriptUse::Program), text).await?,
    };
    let text = api.scripts().get(&api.cx(), script).await.map_err(|error| error.to_string())?.text.into_inner();
    sw_script_ui::try_out(api, text).await?;
    Ok(script)
}

/// The project's script that was made for `text`.
async fn made_before(api: &Caller, text: &str) -> Result<Option<ScriptId>, String> {
    let cx = api.cx();
    let all = api.scripts().list(&cx).await.map_err(|error| error.to_string())?;
    for info in all.iter().filter(|info| info.name.as_str().starts_with(DESIGN_NAME)) {
        let kept = api.scripts().get(&cx, info.script).await.map_err(|error| error.to_string())?;
        if kept.text.as_str().ends_with(text) {
            return Ok(Some(info.script));
        }
    }
    Ok(None)
}

/// Has the window of `session` open the tile of `script`, shown as a start page.
pub fn open_design(ctx: &egui::Context, session: SessionId, script: ScriptId) {
    sw_script_ui::design(ctx, session, script);
    open::open(ctx, session, script);
}
