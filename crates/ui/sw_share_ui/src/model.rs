//! The commands the panel sends and what they answer: each through the gate, as the person at the window.

use core::fmt::Display;
use sw_api::Caller;
use sw_panels::Failed;
use sw_share_api::{GuestId, JoinId, LinkLife, LinkTextOwned, NAME_MAX, Share as _, ShareId, ShareStateOwned};
use ww_api::prelude::MaxLen;

/// A command of the panel.
#[derive(Debug)]
pub(crate) enum Act {
    /// Makes a link that lives this long, kept past the app or not.
    Start(LinkLife, bool),
    /// Puts the text of the link on the clipboard.
    Copy(ShareId),
    /// Lets a guest look, or not.
    Answer(ShareId, GuestId, bool),
    /// Ends a guest.
    EndGuest(ShareId, GuestId),
    /// Lets the guests of a link see each other, or not.
    Together(ShareId, bool),
    /// Ends a link.
    End(ShareId),
    /// Ends every link.
    EndAll,
    /// Asks another PC to let this one look, under a name.
    Join(LinkTextOwned, MaxLen<String, NAME_MAX>),
    /// Shows the project of another PC.
    Show(JoinId),
    /// Leaves it.
    Leave(JoinId),
}

/// What a finished call gives the panel.
pub(crate) enum Done {
    /// The links.
    Read(ShareStateOwned),
    /// A command ran; what it came to, in words.
    Did(String),
    /// The text of a link, for the clipboard.
    Link(LinkTextOwned),
    /// This link of another PC is asked for.
    Joined(JoinId),
}

/// Reads the links.
pub(crate) async fn read(api: Caller) -> Result<Done, Failed> {
    Ok(Done::Read(api.share().list(&api.cx()).await?))
}

/// The failure of a command, said with what was not done.
fn not<E: Display>(what: &'static str) -> impl FnOnce(E) -> Failed {
    move |error| Failed::new(format!("{what}: {error}"))
}

/// What `answer` comes to: the words `did`, or `failed` with its cause.
fn said<T, E: Display>(answer: Result<T, E>, did: &'static str, failed: &'static str) -> Result<Done, Failed> {
    answer.map(|_| Done::Did(did.to_owned())).map_err(not(failed))
}

/// What the person told a guest.
const fn answered(yes: bool) -> &'static str {
    if yes { "The guest is let in" } else { "The guest is refused" }
}

/// What the person set for the guests of a link.
const fn together(on: bool) -> &'static str {
    if on {
        "The guests see each other"
    } else {
        "The guests no longer see each other"
    }
}

/// Runs `act`.
pub(crate) async fn run(api: Caller, act: Act) -> Result<Done, Failed> {
    let (cx, area) = (api.cx(), api.share());
    match act {
        Act::Start(life, kept) => {
            let did = "The link is made. Copy it and give it to whom you want to let look";
            said(area.start(&cx, life, kept).await, did, "No link was made")
        }
        Act::Copy(share) => area.link(&cx, share).await.map(Done::Link).map_err(not("The link was not copied")),
        Act::Answer(share, guest, yes) => said(area.answer(&cx, share, guest, yes).await, answered(yes), "The guest got no answer"),
        Act::EndGuest(share, guest) => said(area.end_guest(&cx, share, guest).await, "The guest is ended", "The guest was not ended"),
        Act::Together(share, on) => said(area.set_together(&cx, share, on).await, together(on), "The link was not changed"),
        Act::End(share) => said(area.end(&cx, share).await, "The link is ended", "The link was not ended"),
        Act::EndAll => said(area.end_all(&cx).await, "Every link is ended", "The links were not ended"),
        Act::Join(link, name) => area.join(&cx, link, name).await.map(Done::Joined).map_err(not("The link was not opened")),
        Act::Show(join) => said(area.show(&cx, join).await, "The project of the other PC is open", "The project was not opened"),
        Act::Leave(join) => said(area.leave(&cx, join).await, "The link is left", "The link was not left"),
    }
}
