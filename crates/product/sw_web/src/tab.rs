//! What the browser's tab shows of a device's page: the app's name and icon, with the page's own title after them. The
//! app's own site has both in its page.

use crate::page::text_of;
use wasm_bindgen::prelude::*;
use web_sys::{Document, Element};

/// Names the tab of `document` after the app and gives it the app's icon, but on the app's own `site`.
pub(crate) fn name(document: &Document, site: bool) {
    if !site {
        // The app runs as well without its icon.
        named(document).unwrap_or_else(|error| log::warn!("the tab has no icon: {}", text_of(&error)));
    }
}

/// "Scopewright · B135" on the page titled "B135"; the icon comes last, the title is set when the browser refuses it.
fn named(document: &Document) -> Result<(), JsValue> {
    let app = scopewright::DISPLAY_NAME;
    let page = document.title();
    document.set_title(&if page.is_empty() {
        app.to_owned()
    } else {
        format!("{app} · {page}")
    });
    let icon = icon(document)?;
    icon.set_attribute("type", "image/png")?;
    icon.set_attribute("href", &icon_url()?)
}

/// The page's icon link; a new one when it has none.
fn icon(document: &Document) -> Result<Element, JsValue> {
    if let Some(icon) = document.query_selector("link[rel~=icon]")? {
        return Ok(icon);
    }
    let icon = document.create_element("link")?;
    icon.set_attribute("rel", "icon")?;
    document.head().ok_or("this page has no head")?.append_child(&icon)?;
    Ok(icon)
}

/// The icon as an address of its own: a device's page has no such file, and its policy allows `data:` pictures.
fn icon_url() -> Result<String, JsValue> {
    let window = web_sys::window().ok_or("this is no page")?;
    let bytes: String = scopewright::ICON_PNG.iter().copied().map(char::from).collect();
    Ok(format!("data:image/png;base64,{}", window.btoa(&bytes)?))
}
