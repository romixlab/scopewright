//! The widget each page always holds.

use crate::pages::Page;
use ve_app::prelude::Widget;
use ve_app::{Layout, ShellOptions};

/// The widget a page always holds ([Page::is_anchored]).
pub(crate) struct Anchor {
    /// Whether a widget is it.
    pub(crate) is: fn(&dyn Widget) -> bool,
    /// A new one.
    pub(crate) new: fn() -> Box<dyn Widget>,
}

/// The widget `page` always holds: the timeline on the Timeline page, the list of the project's data on the
/// Data page, the device list on the Devices page.
pub(crate) fn anchor(page: Page) -> Option<Anchor> {
    match page {
        Page::Timeline => Some(Anchor {
            is: sw_timeline_ui::is_timeline,
            new: || Box::new(sw_timeline_ui::TimelinePanel::default()),
        }),
        Page::Devices => Some(Anchor {
            is: sw_devices_ui::is_devices,
            new: || Box::new(sw_devices_ui::DevicesWidget::default()),
        }),
        Page::Data => Some(Anchor {
            is: sw_data_ui::is_data,
            new: || Box::new(sw_data_ui::DataWidget::default()),
        }),
        Page::Captures => None,
    }
}

/// `options` with each page's anchor as its first layout.
pub(crate) fn anchored(options: ShellOptions) -> ShellOptions {
    Page::ALL.into_iter().fold(options, |options, page| match anchor(page) {
        Some(Anchor { new, .. }) => options.page_layout(page.key(), move || Layout::Widget(new())),
        None => options,
    })
}
