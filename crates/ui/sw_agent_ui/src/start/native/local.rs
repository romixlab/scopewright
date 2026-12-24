//! The start of a program on this PC, off the UI's thread.

use super::super::folder::{Folder, choose, made};
use super::{Order, env, program};
use std::path::PathBuf;
use sw_agent::{Agents, Command, Conversation, Here, Launch, Token};

/// The command that starts `order` on this PC, and its folder.
///
/// # Errors
///
/// Why not, in words.
pub(super) fn command(
    order: &Order,
    (agents, here): (&Agents, &Here),
    (conversation, token): (&Conversation, &Token),
) -> Result<(Command, Folder), String> {
    let host = agents.host();
    let preset = order.choice.preset;
    let named = preset.program().and_then(|program| order.given.as_ref().or_else(|| here.programs.get(program)));
    let (program, typed) = program(preset, (&order.typed, named.map(PathBuf::as_path)), env())?;
    let kept = here.tiles.get(&order.tile).or(order.kept.as_ref());
    let folder = choose((&order.folder, order.from), (&order.project, here), (kept, order.choice.resumes))?;
    made(&folder.path, host.projects.as_deref())?;
    let app = host.app.as_deref().ok_or("the app's own program is not known")?;
    let command = sw_agent::command(&Launch {
        preset,
        program: &program,
        typed: &typed,
        app,
        window: host.window,
        token,
        conversation,
        greets: host.greets,
    });
    Ok((command, folder))
}
