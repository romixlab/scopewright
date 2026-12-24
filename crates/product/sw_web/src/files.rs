//! Project files in the page: the browser's own file dialog to open one, a download to save one.

use exact_units::Millis;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use sw_commands::PageFiles;
use sw_session_ui::{PickKind, Picker};
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{Blob, File, HtmlAnchorElement, HtmlInputElement, Url};
use wire_weaver::call::BoxFuture;

/// Largest file the page reads: WebAssembly's 4 GiB hold its bytes and the store made of them.
const FILE_BYTES_MAX: f64 = 1_073_741_824.0;

/// Why a page asks for no sound file.
const NO_SOUND: &str = "The web build imports no sound files: the desktop app does";

/// The files the person picked and the app has not opened yet, each under its name.
#[derive(Default)]
pub(crate) struct Files(Mutex<HashMap<PathBuf, Arc<[u8]>>>);

impl Files {
    fn picked(&self) -> std::sync::MutexGuard<'_, HashMap<PathBuf, Arc<[u8]>>> {
        // A map stays whole when the page's one thread panicked elsewhere.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl PageFiles for Files {
    fn take(&self, name: &str) -> Option<Arc<[u8]>> {
        self.picked().remove(Path::new(name))
    }

    fn give(&self, name: &str, bytes: Vec<u8>) -> Result<(), String> {
        download(name, &bytes).map_err(|error| format!("the browser refused the download: {}", crate::page::text_of(&error)))
    }
}

/// Asks with the browser's file dialog, and keeps what was picked in the [Files].
pub(crate) struct Dialog(pub(crate) Arc<Files>);

impl Picker for Dialog {
    fn pick(&self, kind: PickKind, _from: Option<PathBuf>) -> BoxFuture<'static, Vec<PathBuf>> {
        let (answer, answered) = futures_channel::oneshot::channel();
        if kind == PickKind::Project {
            let files = Arc::clone(&self.0);
            // The page's objects stay on its thread, the answer may cross to any.
            // spirit-level: allow(U0001) the waiting panel holds the answer and is woken by it; a page has no threads
            spawn_local(async move {
                let picked = picked_file().await.unwrap_or_else(|error| {
                    log::error!("the picked file was not read: {}", crate::page::text_of(&error));
                    None
                });
                let path = picked.map(|(name, bytes)| {
                    let path = PathBuf::from(name);
                    files.picked().insert(path.clone(), bytes);
                    path
                });
                // A window closed meanwhile wants no answer.
                answer.send(path).ok();
            });
        }
        Box::pin(async move { answered.await.ok().flatten().into_iter().collect() })
    }

    /// The name suggested: the browser asks where a download goes, or puts it where its settings say.
    fn save(&self, suggested: PathBuf) -> BoxFuture<'static, Option<PathBuf>> {
        Box::pin(core::future::ready(Some(suggested)))
    }

    fn blocked(&self, kind: PickKind) -> Option<&'static str> {
        (kind == PickKind::Audio).then_some(NO_SOUND)
    }
}

/// The project file the person picks in the browser's dialog, its name and bytes; `None` when they close it.
async fn picked_file() -> Result<Option<(String, Arc<[u8]>)>, JsValue> {
    let input: HtmlInputElement = document()?.create_element("input")?.dyn_into()?;
    input.set_type("file");
    input.set_accept(".wwt");
    let closed = js_sys::Promise::new(&mut |resolve, _reject| {
        for event in ["change", "cancel"] {
            // A page that refuses a listener never answers, as a dialog left open.
            input.add_event_listener_with_callback(event, &resolve).ok();
        }
    });
    input.click();
    JsFuture::from(closed).await?;
    let Some(file) = input.files().and_then(|files| files.get(0)) else {
        return Ok(None);
    };
    Ok(Some((file.name(), bytes_of(&file).await?)))
}

async fn bytes_of(file: &File) -> Result<Arc<[u8]>, JsValue> {
    if file.size() > FILE_BYTES_MAX {
        return Err(format!("{} is larger than the 1 GiB a page reads", file.name()).into());
    }
    let buffer = JsFuture::from(file.array_buffer()).await?;
    Ok(js_sys::Uint8Array::new(&buffer).to_vec().into())
}

/// Hands `bytes` to the browser as the download `name`.
fn download(name: &str, bytes: &[u8]) -> Result<(), JsValue> {
    let parts = js_sys::Array::of1(&js_sys::Uint8Array::from(bytes));
    let blob = Blob::new_with_u8_array_sequence(&parts)?;
    let address = Url::create_object_url_with_blob(&blob)?;
    let link: HtmlAnchorElement = document()?.create_element("a")?.dyn_into()?;
    link.set_href(&address);
    link.set_download(name);
    link.click();
    // The browser reads the address after the click returns.
    let forget = Closure::once_into_js(move || Url::revoke_object_url(&address));
    window()?.set_timeout_with_callback_and_timeout_and_arguments_0(forget.unchecked_ref(), ADDRESS_KEPT.get())?;
    Ok(())
}

/// How long a download's address stays valid: the time a browser may take to ask where it goes.
const ADDRESS_KEPT: Millis<i32> = Millis::new(60_000);

fn window() -> Result<web_sys::Window, JsValue> {
    web_sys::window().ok_or_else(|| "this is no page".into())
}

fn document() -> Result<web_sys::Document, JsValue> {
    window()?.document().ok_or_else(|| "this page has no document".into())
}
