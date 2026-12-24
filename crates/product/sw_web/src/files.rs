//! Project files in the page. Where the browser has the [pickers], a project is opened and saved with its dialogs, and the
//! page keeps the file's handle for the session, to write it again. Elsewhere a file input opens one and a download
//! saves one.

use crate::page::text_of;
use crate::pickers::{self, Handle};
use exact_units::Millis;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use sw_api_types::SessionId;
use sw_commands::{PageFile, PageFiles};
use sw_session_ui::{PickKind, Picker, Saves};
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{Blob, File, HtmlAnchorElement, HtmlInputElement, Url};
use wire_weaver::call::BoxFuture;

/// Largest file the page reads: WebAssembly's 4 GiB hold its bytes and the store made of them.
const FILE_BYTES_MAX: f64 = 1_073_741_824.0;

/// Why a page asks for no sound file.
const NO_SOUND: &str = "The web build imports no sound files: the desktop app does";

/// The person's files the page holds.
#[derive(Default)]
pub(crate) struct Files(Mutex<Held>);

#[derive(Default)]
struct Held {
    /// The files picked and not opened yet, each under its name.
    picked: HashMap<PathBuf, Picked>,
    /// The file chosen last that the page may write, by its name.
    chosen: Option<(String, Handle)>,
    /// The file each session is written to.
    kept: HashMap<SessionId, Handle>,
}

/// A file the person picked to open.
struct Picked {
    name: String,
    bytes: Arc<[u8]>,
    /// To write it again, where the browser gives that.
    handle: Option<Handle>,
}

impl Files {
    fn held(&self) -> MutexGuard<'_, Held> {
        // The maps stay whole when the page's one thread panicked elsewhere.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn handle(&self, file: PageFile<'_>) -> Option<Handle> {
        let held = self.held();
        match file {
            PageFile::Chosen(name) => held.chosen.as_ref().filter(|(chosen, _)| chosen == name).map(|(_, handle)| handle.clone()),
            PageFile::Kept(session) => held.kept.get(&session).cloned(),
        }
    }

    /// Runs `work` on the handle of `file` on the page's thread, for an answer that may cross to any.
    fn with_handle<F>(&self, file: PageFile<'_>, work: impl FnOnce(Handle) -> F) -> BoxFuture<'static, Result<(), String>>
    where
        F: Future<Output = Result<(), String>> + 'static,
    {
        let Some(handle) = self.handle(file) else {
            return Box::pin(core::future::ready(Err("the page no longer has the file: use Save as".to_owned())));
        };
        let answered = on_page(work(handle));
        Box::pin(async move { answered.await.unwrap_or_else(|| Err("the page ended the save".to_owned())) })
    }
}

/// Runs `work` on the page's thread, where the browser's objects stay. The answer may cross to any thread, and is
/// `None` when `work` never ended.
fn on_page<T: Send + 'static>(work: impl Future<Output = T> + 'static) -> BoxFuture<'static, Option<T>> {
    let (answer, answered) = futures_channel::oneshot::channel();
    // spirit-level: allow(U0001) the caller holds the answer and is woken by it; a page has no threads
    spawn_local(async move {
        // A window closed meanwhile wants no answer.
        answer.send(work.await).ok();
    });
    Box::pin(async move { answered.await.ok() })
}

impl PageFiles for Files {
    fn take(&self, name: &str) -> Option<Arc<[u8]>> {
        let mut held = self.held();
        let picked = held.picked.remove(Path::new(name))?;
        held.chosen = picked.handle.map(|handle| (picked.name, handle));
        Some(picked.bytes)
    }

    fn give(&self, name: &str, bytes: Vec<u8>) -> Result<(), String> {
        download(name, &bytes).map_err(|error| format!("the browser refused the download: {}", text_of(&error)))
    }

    fn writes(&self, file: PageFile<'_>) -> bool {
        self.handle(file).is_some()
    }

    fn allow(&self, file: PageFile<'_>, ask: bool) -> BoxFuture<'static, Result<(), String>> {
        self.with_handle(file, async move |handle| match pickers::may_write(&handle, ask).await {
            Ok(true) => Ok(()),
            Ok(false) => Err(format!("the browser does not let the page write {}: allow it, or use Save as", handle.name())),
            Err(error) => Err(format!("the browser refused to write {}: {}", handle.name(), text_of(&error))),
        })
    }

    fn write(&self, file: PageFile<'_>, bytes: Vec<u8>) -> BoxFuture<'static, Result<(), String>> {
        self.with_handle(file, async move |handle| {
            let written = pickers::write(&handle, &bytes).await;
            written.map_err(|error| format!("the browser did not write {}: {}", handle.name(), text_of(&error)))
        })
    }

    fn keep(&self, session: SessionId, name: &str) {
        let mut held = self.held();
        if let Some((_, handle)) = held.chosen.take_if(|(chosen, _)| chosen == name) {
            held.kept.insert(session, handle);
        }
    }

    fn forget(&self, session: SessionId) {
        self.held().kept.remove(&session);
    }
}

/// Asks with the browser's file dialogs, and keeps what was picked in the [Files].
pub(crate) struct Dialog(pub(crate) Arc<Files>);

impl Picker for Dialog {
    fn pick(&self, kind: PickKind, _from: Option<PathBuf>) -> BoxFuture<'static, Vec<PathBuf>> {
        if kind != PickKind::Project {
            return Box::pin(core::future::ready(Vec::new()));
        }
        let files = Arc::clone(&self.0);
        let answered = on_page(async move {
            let picked = picked_file().await.unwrap_or_else(|error| {
                log::error!("the picked file was not read: {}", text_of(&error));
                None
            })?;
            let path = PathBuf::from(&picked.name);
            files.held().picked.insert(path.clone(), picked);
            Some(path)
        });
        Box::pin(async move { answered.await.flatten().into_iter().collect() })
    }

    fn save(&self, suggested: PathBuf) -> BoxFuture<'static, Result<Option<PathBuf>, String>> {
        let files = Arc::clone(&self.0);
        let answered = on_page(async move {
            let chosen = pickers::to_save(&suggested.to_string_lossy()).await;
            let chosen = chosen.map_err(|error| format!("the browser did not open its save dialog: {}", text_of(&error)))?;
            Ok(chosen.map(|handle| {
                let name = handle.name();
                files.held().chosen = Some((name.clone(), handle));
                PathBuf::from(name)
            }))
        });
        Box::pin(async move { answered.await.unwrap_or(Ok(None)) })
    }

    fn saves(&self) -> Saves {
        pickers::saves()
    }

    fn blocked(&self, kind: PickKind) -> Option<&'static str> {
        (kind == PickKind::Audio).then_some(NO_SOUND)
    }
}

/// The project file the person picks in the browser's dialog; `None` when they close it.
async fn picked_file() -> Result<Option<Picked>, JsValue> {
    let (file, handle) = if pickers::opens() {
        let Some(handle) = pickers::to_open().await? else { return Ok(None) };
        (pickers::file(&handle).await?, Some(handle))
    } else {
        let Some(file) = file_of_input().await? else { return Ok(None) };
        (file, None)
    };
    let bytes = bytes_of(&file).await?;
    Ok(Some(Picked { name: file.name(), bytes, handle }))
}

/// The file the person picks through a file input; `None` when they close its dialog.
async fn file_of_input() -> Result<Option<File>, JsValue> {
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
    Ok(input.files().and_then(|files| files.get(0)))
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
