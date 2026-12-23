//! The project's links in an agent's text (AI-28): `sw:12` as a chip with the target's name.

use sw_api::sw_api_types::SessionId;
use sw_api::sw_view_api::LinkId;
use sw_commands::Commands;
use sw_panels::Api;
use ve_terminal::{Chip, LinkUse, Links, Target};

/// The links of session `session`.
pub(crate) struct ProjectLinks<'a> {
    pub(crate) commands: &'a Commands,
    pub(crate) session: SessionId,
}

/// The number in `target`: 12 for `12` and `12/a-name`.
fn number(target: &str) -> Option<LinkId> {
    target.split('/').next()?.parse().ok().map(LinkId)
}

impl Links for ProjectLinks<'_> {
    fn chip(&self, target: &str) -> Option<Chip> {
        let link = self.commands.link_of(self.session, number(target)?)?;
        // TODO(AI-28): what the target is, its time and its lane; lit while the target is under the pointer elsewhere.
        Some(Chip {
            name: link.name.as_str().to_owned(),
            tooltip: "Shows it in the project".to_owned(),
            is_gone: link.is_gone,
            is_lit: false,
        })
    }
}

/// Follows what the pointer does on a link: a web page is opened, a target of the project shown through `api` on a click
/// and lit up under the pointer.
pub(crate) fn follow(ctx: &egui::Context, _api: &Api, used: &LinkUse) {
    match &used.target {
        Target::Web(address) if used.is_clicked => ctx.open_url(egui::OpenUrl::new_tab(address)),
        // TODO(AI-28): `view.show_link` on a click, the target lit while the pointer is over the chip.
        Target::Web(_) | Target::App(_) => {}
    }
}

#[cfg(test)]
mod tests {
    use super::number;
    use sw_api::sw_view_api::LinkId;

    #[test]
    fn a_link_is_read_with_and_without_its_name() {
        assert_eq!(number("12"), Some(LinkId(12)));
        assert_eq!(number("12/the-dip"), Some(LinkId(12)));
        assert_eq!(number("the-dip"), None);
    }
}
