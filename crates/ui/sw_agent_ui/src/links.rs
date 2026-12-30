//! The project's links in an agent's text (AI-28): `sw:12` as a chip with the target's name.
//!
//! The chip's card says what the target is, its time and its lane. The chip and the target light up together, and a click
//! runs `view.show_link`, as the palette and an agent do. The agent writes the link's long text, `sw:12/the-reset`, which
//! keeps the room for the name.

#[cfg(not(target_arch = "wasm32"))]
use std::sync::{Arc, Mutex, PoisonError};
use sw_api::sw_api_types::{SessionId, TargetOwned, TimeRange};
use sw_api::sw_view_api::LinkId;
use sw_commands::Commands;
use sw_panels::{Api, Failed, Started, clock};
use ve_terminal::{Chip, LinkUse, Links, Target};
use ve_theme::icons::{Icon, ph};

/// Most lanes a card names; the number of the others follows.
const LANES_NAMED_MAX: usize = 3;

/// The links of every open project: a number leads into one of them.
pub(crate) struct ProjectLinks<'a> {
    /// The context the chips are drawn in, for what is under the pointer elsewhere.
    pub(crate) ctx: &'a egui::Context,
    pub(crate) commands: &'a Commands,
}

/// The clicks on their way to the session, and the last that failed.
#[derive(Default)]
struct Clicks {
    calls: Started<()>,
    last: Option<(SessionId, LinkId)>,
    /// Why the last click showed nothing, on its chip's card until the next click.
    failed: Option<String>,
}

/// Runs `with` on the clicks made in `ctx`, those answered taken in.
fn clicks<T>(ctx: &egui::Context, with: impl FnOnce(&mut Clicks) -> T) -> T {
    on_shared(ctx, |clicks| {
        if let Some(failure) = clicks.calls.poll().into_iter().find_map(Result::err) {
            clicks.failed = Some(failure.to_string());
        }
        with(clicks)
    })
}

/// Runs `with` on the clicks kept in `ctx`.
#[cfg(not(target_arch = "wasm32"))]
fn on_shared<T>(ctx: &egui::Context, with: impl FnOnce(&mut Clicks) -> T) -> T {
    let id = egui::Id::unique("sw_agent_ui::link_clicks");
    let shared = ctx.data_mut(|data| data.get_temp_mut_or_default::<Arc<Mutex<Clicks>>>(id).clone());
    let mut clicks = shared.lock().unwrap_or_else(PoisonError::into_inner);
    with(&mut clicks)
}

/// As the native one. A promise of the browser stays on its thread, so a context cannot keep it; the page has one of both.
#[cfg(target_arch = "wasm32")]
fn on_shared<T>(_ctx: &egui::Context, with: impl FnOnce(&mut Clicks) -> T) -> T {
    // spirit-level: allow(thread-local-state) a page has one thread and one context, and this function alone reaches it
    thread_local!(static CLICKS: core::cell::RefCell<Clicks> = core::cell::RefCell::default());
    CLICKS.with_borrow_mut(with)
}

/// The number in `target`: 12 for `12` and `12/a-name`.
fn number(target: &str) -> Option<LinkId> {
    target.split('/').next()?.parse().ok().map(LinkId)
}

/// What `target` is, in words.
fn what(target: &TargetOwned) -> String {
    match target {
        TargetOwned::Items { count, .. } => format!("{} items in a row", count.get()),
        TargetOwned::Source(source) => from(source.path.as_str(), source.role.0.as_str()),
        target => kind(target).to_owned(),
    }
}

/// The kind of `target`, of those whose kind says all.
fn kind(target: &TargetOwned) -> &'static str {
    match target {
        TargetOwned::Time(_) => "A moment",
        TargetOwned::Range(_) => "A span of time",
        TargetOwned::Item(_) => "One item",
        TargetOwned::Track(_) => "A whole lane",
        TargetOwned::Stretch { .. } => "A stretch of a lane",
        TargetOwned::Entry(_) => "A mark or a comment",
        TargetOwned::Area { .. } => "What the person drew around",
        TargetOwned::Shape(_) => "A shape on the timeline",
        _ => "A target of a newer version",
    }
}

/// The icon of the kind of `target`.
fn icon(target: &TargetOwned) -> Icon {
    let glyph = match target {
        TargetOwned::Time(_) => ph::CLOCK,
        TargetOwned::Range(_) | TargetOwned::Stretch { .. } => ph::ARROWS_HORIZONTAL,
        TargetOwned::Item(_) | TargetOwned::Items { .. } => ph::WAVEFORM,
        TargetOwned::Track(_) => ph::ROWS,
        TargetOwned::Entry(_) => ph::FLAG,
        TargetOwned::Area { .. } | TargetOwned::Shape(_) => ph::LASSO,
        TargetOwned::Source(_) => ph::PLUG,
        _ => ph::LINK_SIMPLE,
    };
    Icon::Glyph(glyph)
}

/// What `path` of the device `role` is, in words; an empty one is the device itself.
fn from(path: &str, role: &str) -> String {
    if path.is_empty() {
        format!("The device {role}")
    } else {
        format!("{path} of the device {role}")
    }
}

/// The card of a chip that leads to `target`, at `place`: what it is, its time, its lanes and what a click does.
fn card(target: &TargetOwned, place: Option<(TimeRange, Vec<String>)>, is_gone: bool) -> String {
    let mut lines = vec![what(target)];
    if is_gone {
        lines.push("Deleted: it is no longer in the project".to_owned());
        return lines.join("\n");
    }
    let is_moment = place.as_ref().is_some_and(|(range, _)| range.start == range.end);
    if let Some((range, lanes)) = place {
        let start = clock::text(range.start);
        lines.push(if range.start == range.end {
            format!("At {start}")
        } else {
            format!("From {start} to {}", clock::text(range.end))
        });
        let more = lanes.len().saturating_sub(LANES_NAMED_MAX);
        let named = lanes.iter().take(LANES_NAMED_MAX).map(String::as_str).collect::<Vec<_>>().join(", ");
        match (named.is_empty(), more) {
            (true, _) => {}
            (false, 0) => lines.push(format!("On {named}")),
            (false, 1) => lines.push(format!("On {named} and 1 other lane")),
            (false, more) => lines.push(format!("On {named} and {more} other lanes")),
        }
    }
    lines.push(match target {
        TargetOwned::Source(_) => "A click opens the device's view".to_owned(),
        _ if is_moment => "A click moves the playhead there".to_owned(),
        _ => "A click shows it in the timeline".to_owned(),
    });
    lines.join("\n")
}

impl Links for ProjectLinks<'_> {
    fn chip(&self, target: &str) -> Option<Chip> {
        let number = number(target)?;
        let session = self.commands.session_of_link(number)?;
        let shown = self.commands.link_card(session, number)?;
        let link = shown.link;
        if shown.is_looking {
            // the answer comes from another thread
            self.ctx.request_repaint();
        }
        let mut tooltip = card(&link.target, shown.place, link.is_gone);
        let failed = clicks(self.ctx, |clicks| {
            let of_this = clicks.last == Some((session, number));
            clicks.failed.clone().filter(|_| of_this)
        });
        if let Some(why) = failed {
            tooltip.push_str("\nNot shown: ");
            tooltip.push_str(&why);
        }
        Some(Chip {
            name: link.name.as_str().to_owned(),
            icon: Some(icon(&link.target)),
            tooltip,
            is_gone: link.is_gone,
            is_lit: !link.is_gone && sw_timeline_ui::is_pointed(self.ctx, self.commands, (session, &link.target)),
        })
    }
}

/// Whether `address` is a page for the browser: no other scheme is opened.
fn is_web(address: &str) -> bool {
    let scheme = address.split_once("://").map(|(scheme, _)| scheme);
    scheme.is_some_and(|scheme| scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https"))
}

/// Follows what the pointer does on one of `links`: a click opens a web page in the browser, and shows a target of the
/// project through `api`. The pointer over a chip lights its target. A target that is gone does nothing.
pub(crate) fn follow(links: &ProjectLinks<'_>, api: &Api, used: &LinkUse) {
    let target = match &used.target {
        Target::Web(address) => {
            if used.is_clicked && is_web(address) {
                links.ctx.open_url(egui::OpenUrl::new_tab(address));
            }
            return;
        }
        Target::App(target) => target,
    };
    let Some(number) = number(target) else { return };
    let Some(session) = links.commands.session_of_link(number) else {
        return;
    };
    let Some(shown) = links.commands.link_card(session, number).filter(|card| !card.link.is_gone) else {
        return;
    };
    let link = shown.link;
    sw_timeline_ui::point_at(links.ctx, links.commands, (session, &link.target));
    if used.is_clicked {
        clicks(links.ctx, |clicks| {
            clicks.last = Some((session, number));
            let commands = links.commands.clone();
            let show = move |caller: sw_api::Caller| async move {
                // the link's project, which need not be the one the window shows
                let cx = caller.cx();
                let project = commands.call_project(cx.connection, Some(session)).map_err(Failed::from)?;
                let cx = project.map_or(cx, |project| project.fixed(&cx));
                caller.view().show_link(&cx, number).await.map_err(Failed::from)
            };
            let started = clicks.calls.start(|| sw_panels::spawn(api, "view.show_link", show));
            clicks.failed = started.err().map(|full| full.to_string());
        });
    }
}

#[cfg(test)]
mod tests {
    use super::{card, is_web, number};
    use sw_api::sw_api_types::ww_si::Nanos;
    use sw_api::sw_api_types::{SessionTime, TargetOwned, TimeRange};
    use sw_api::sw_view_api::LinkId;

    fn at(ms: i64) -> SessionTime {
        SessionTime::new(Nanos::new(ms * 1_000_000))
    }

    #[test]
    fn a_link_is_read_with_and_without_its_name() {
        assert_eq!(number("12"), Some(LinkId(12)));
        assert_eq!(number("12/the-dip"), Some(LinkId(12)));
        assert_eq!(number("the-dip"), None);
    }

    #[test]
    fn a_card_says_what_the_target_is_its_time_and_its_lanes() {
        let range = TimeRange { start: at(12_630), end: at(12_640) };
        let lanes = ["VBUS", "Current", "CC1", "CC2"].map(str::to_owned).to_vec();
        let text = card(&TargetOwned::Range(range), Some((range, lanes)), false);
        let said =
            "A span of time\nFrom 00:00:12.630 to 00:00:12.640\nOn VBUS, Current, CC1 and 1 other lane\nA click shows it in the timeline";
        assert_eq!(text, said);
        let moment = TimeRange { start: at(5), end: at(5) };
        let text = card(&TargetOwned::Time(at(5)), Some((moment, Vec::new())), false);
        assert_eq!(text, "A moment\nAt 00:00:00.005\nA click moves the playhead there");
    }

    #[test]
    fn the_card_of_a_deleted_target_offers_no_click() {
        let text = card(&TargetOwned::Time(at(5)), None, true);
        assert!(text.contains("Deleted") && !text.contains("click"), "{text}");
    }

    #[test]
    fn only_web_pages_go_to_the_browser() {
        assert!(is_web("https://example.com") && is_web("HTTP://example.com"));
        for refused in [
            "file:///etc/passwd",
            "javascript://x",
            "mailto:a@example.com",
            "https:example.com",
            "",
        ] {
            assert!(!is_web(refused), "{refused}");
        }
    }
}
