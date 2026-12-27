//! The start of an agent on another PC (AI-32), off the UI's thread.

use super::{KEEPING, Known, Order, random, read};
use crate::running::Far;
use std::ffi::OsStr;
use std::fs::File;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::sync::PoisonError;
use sw_agent::{Agents, Command, Conversation, Here, Remote, ShellEnv, Token, Trip};

/// Most bytes read of the settings of `ssh`.
const CONFIG_BYTES_MAX: u64 = 1024 * 1024;

/// The program `ssh` of this PC.
pub(super) fn ssh(here: &Here, env: &ShellEnv) -> Result<PathBuf, String> {
    let named = here.programs.get("ssh").map(PathBuf::as_path);
    let found = sw_agent::find("ssh", env.path().map(OsStr::new), named);
    found.map_err(|_missing| "This PC has no ssh, which starts agents on other PCs: install OpenSSH".to_owned())
}

/// The hosts that `settings`, the person's of `ssh`, name; none when they cannot be read, as the person can type one.
fn hosts(settings: Option<&Path>) -> Vec<String> {
    let Some(file) = settings.and_then(|settings| File::open(settings).ok()) else {
        return Vec::new();
    };
    let mut text = Vec::new();
    match file.take(CONFIG_BYTES_MAX).read_to_end(&mut text) {
        Ok(_) => sw_agent::hosts(&String::from_utf8_lossy(&text)),
        Err(_) => Vec::new(),
    }
}

/// `known` with what this PC has for agents on others.
pub(super) fn known(known: Known, here: &Here, (env, agents): (&ShellEnv, &Agents)) -> Known {
    let door = || {
        agents
            .door()
            .and_then(|door| door.check())
            .map_err(|why| format!("No agent of another PC can connect: {why}"))
    };
    Known {
        hosts: hosts(agents.host().ssh_settings.as_deref()),
        remotes: here.remotes.clone(),
        closed: ssh(here, env).map(drop).and_then(|()| door()).err(),
        ..known
    }
}

/// Takes the agent `name` off this PC's `file`; what stands in the way.
pub(super) fn forget(file: Option<&Path>, name: &str) -> Option<String> {
    let file = file?;
    let _one_at_a_time = KEEPING.lock().unwrap_or_else(PoisonError::into_inner);
    let (mut here, unread) = read(Some(file));
    here.forget_remote(name);
    unread.or_else(|| here.write(file).err().map(|why| format!("{name} was not forgotten: {why}")))
}

/// The mark of the starts of `order`'s tile on other PCs, from what `here` has of the tile; a new one at its first start.
pub(super) fn run_of(order: &Order, here: &Here) -> Result<Token, String> {
    let kept = here.tiles.get(&order.tile).or(order.kept.as_ref());
    let run = kept.and_then(|kept| Token::parse(kept.run.as_deref()?));
    run.map_or_else(random, Ok)
}

/// The command that starts `remote` with `conversation` for the tile with `token`, whose starts there have the mark `run`; and the
/// way back into the app, which is open from here on.
///
/// # Errors
///
/// Why not, in words.
pub(super) fn command(
    remote: &Remote,
    (agents, here, env): (&Agents, &Here, &ShellEnv),
    ((conversation, token), run): ((&Conversation, &Token), &Token),
) -> Result<(Command, Far), String> {
    remote.check().map_err(|why| why.to_string())?;
    let ssh = ssh(here, env)?;
    let door = agents.door().and_then(|door| door.open()).map_err(|why| why.to_string())?;
    let mark = random()?;
    let trip = Trip {
        remote,
        ssh: &ssh,
        address: door.address,
        token,
        run,
        mark: &mark,
        conversation,
        greets: agents.host().greets,
    };
    let (command, handover) = sw_agent::remote_command(&trip).map_err(|why| why.to_string())?;
    Ok((command, Far { handover, _door: door }))
}
