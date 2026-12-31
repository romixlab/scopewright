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
use sw_session_ui::{Ask, PickKind, Picker, Saves};
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{
    Blob, File, HtmlAnchorElement, HtmlInputElement, ReadableStreamDefaultReader, RequestInit, RequestMode, RequestRedirect, Response, Url,
};
use wire_weaver::call::BoxFuture;

/// Largest file the page reads: WebAssembly's 4 GiB hold its bytes and the store made of them.
const FILE_BYTES_MAX: f64 = 1_073_741_824.0;

/// The same limit for a project of the page's own server.
const FETCH_BYTES_MAX: usize = 1 << 30;

/// Why a page asks for no sound file.
const NO_SOUND: &str = "The web build imports no sound files: the desktop app does";
/// Why a page asks for no network capture.
const NO_PACKETS: &str = "The web build imports no network captures: the desktop app does";

/// The person's files the page holds.
#[derive(Default)]
pub(crate) struct Files(Mutex<Held>);

#[derive(Default)]
struct Held {
    /// The files picked and not opened yet, each under its name.
    picked: HashMap<PathBuf, Picked>,
    /// The file chosen last that the page may write, by its name.
    chosen: Option<Chosen>,
    /// The file each session is written to.
    kept: HashMap<SessionId, Handle>,
}

/// A file the person picked to open.
struct Picked {
    name: String,
    bytes: Arc<[u8]>,
    /// To write it again, where the browser gives that.
    chosen: Option<Chosen>,
}

/// A file the person chose in a dialog of the browser.
struct Chosen {
    name: String,
    handle: Handle,
    /// The session that had the same file when it was chosen.
    holder: Option<SessionId>,
}

impl Held {
    fn chosen_as(&self, name: &str) -> Option<&Chosen> {
        self.chosen.as_ref().filter(|chosen| chosen.name == name)
    }
}

impl Files {
    fn held(&self) -> MutexGuard<'_, Held> {
        // The maps stay whole when the page's one thread panicked elsewhere.
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn handle(&self, file: PageFile<'_>) -> Option<Handle> {
        let held = self.held();
        match file {
            PageFile::Chosen(name) => held.chosen_as(name).map(|chosen| chosen.handle.clone()),
            PageFile::Kept(session) => held.kept.get(&session).cloned(),
        }
    }

    /// The file behind `handle`, just chosen, with the session that has it.
    async fn choice(&self, handle: Handle) -> Result<Chosen, JsValue> {
        let kept: Vec<(SessionId, Handle)> = self.held().kept.iter().map(|(session, kept)| (*session, kept.clone())).collect();
        let mut holder = None;
        for (session, kept) in kept {
            if pickers::same(&handle, &kept).await? {
                holder = Some(session);
                break;
            }
        }
        Ok(Chosen { name: handle.name(), handle, holder })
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
        held.chosen = picked.chosen;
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

    fn holder(&self, name: &str) -> Option<SessionId> {
        let held = self.held();
        // One closed since has let go of the file.
        held.chosen_as(name)?.holder.filter(|session| held.kept.contains_key(session))
    }

    fn keep(&self, session: SessionId, name: &str) {
        let mut held = self.held();
        if let Some(chosen) = held.chosen.take_if(|chosen| chosen.name == name) {
            held.kept.insert(session, chosen.handle);
        }
    }

    fn forget(&self, session: SessionId) {
        self.held().kept.remove(&session);
    }
}

/// Asks with the browser's file dialogs, and keeps what was picked in the [Files].
pub(crate) struct Dialog(pub(crate) Arc<Files>);

impl Picker for Dialog {
    fn pick(&self, ask: Ask, _from: Option<PathBuf>) -> BoxFuture<'static, Result<Vec<PathBuf>, String>> {
        let kind = ask.kind;
        if matches!(kind, PickKind::Audio | PickKind::Packets) {
            return Box::pin(core::future::ready(Ok(Vec::new())));
        }
        let files = Arc::clone(&self.0);
        let answered = on_page(async move {
            let picked = picked_file(&files, kind).await.unwrap_or_else(|error| {
                log::error!("the picked file was not read: {}", text_of(&error));
                None
            })?;
            let path = PathBuf::from(&picked.name);
            files.held().picked.insert(path.clone(), picked);
            Some(path)
        });
        Box::pin(async move { Ok(answered.await.flatten().into_iter().collect()) })
    }

    fn save(&self, suggested: PathBuf) -> BoxFuture<'static, Result<Option<PathBuf>, String>> {
        let files = Arc::clone(&self.0);
        let answered = on_page(async move {
            let chosen = pickers::to_save(&suggested.to_string_lossy()).await;
            let chosen = chosen.map_err(|error| format!("the browser did not open its save dialog: {}", text_of(&error)))?;
            let Some(handle) = chosen else { return Ok(None) };
            let chosen = files.choice(handle).await;
            let chosen = chosen.map_err(|error| format!("the browser did not tell the file from the open ones: {}", text_of(&error)))?;
            let path = PathBuf::from(&chosen.name);
            files.held().chosen = Some(chosen);
            Ok(Some(path))
        });
        Box::pin(async move { answered.await.unwrap_or(Ok(None)) })
    }

    fn saves(&self) -> Saves {
        pickers::saves()
    }

    fn blocked(&self, kind: PickKind) -> Option<&'static str> {
        match kind {
            PickKind::Audio => Some(NO_SOUND),
            PickKind::Packets => Some(NO_PACKETS),
            _ => None,
        }
    }
}

/// A project on the page's own server.
#[derive(Clone)]
pub(crate) struct OwnProject {
    /// Its whole address.
    pub(crate) address: String,
    /// Its file name.
    pub(crate) name: String,
}

/// Reads `project` from the page's own server into `files`, as if the person had picked it; its path there.
pub(crate) fn fetched(files: Arc<Files>, project: OwnProject) -> BoxFuture<'static, Result<PathBuf, String>> {
    let answered = on_page(async move {
        let OwnProject { address, name } = project;
        let read = bytes_at(&address).await;
        let bytes = read.map_err(|error| format!("{name} was not read from the page's server: {}", text_of(&error)))?;
        let path = PathBuf::from(&name);
        // its file is the server's: a save asks where
        files.held().picked.insert(path.clone(), Picked { name, bytes, chosen: None });
        Ok(path)
    });
    Box::pin(async move { answered.await.unwrap_or_else(|| Err("the page ended the read".to_owned())) })
}

/// What the page's own server answers at `address`. A redirect fails: it may lead to another server.
async fn answer_at(address: &str) -> Result<Response, JsValue> {
    let how = RequestInit::new();
    how.set_mode(RequestMode::SameOrigin);
    how.set_redirect(RequestRedirect::Error);
    let answer: Response = JsFuture::from(window()?.fetch_with_str_and_init(address, &how)).await?.dyn_into()?;
    if !answer.ok() {
        return Err(format!("it answered {}", answer.status()).into());
    }
    Ok(answer)
}

/// The next bytes that `reader` gives; `None` at the end.
async fn next_part(reader: &ReadableStreamDefaultReader) -> Result<Option<Vec<u8>>, JsValue> {
    let part = JsFuture::from(reader.read()).await?;
    if js_sys::Reflect::get(&part, &"done".into())?.is_truthy() {
        return Ok(None);
    }
    let part: js_sys::Uint8Array = js_sys::Reflect::get(&part, &"value".into())?.dyn_into()?;
    Ok(Some(part.to_vec()))
}

/// The bytes at `address` of the page's own server.
async fn bytes_at(address: &str) -> Result<Arc<[u8]>, JsValue> {
    let answer = answer_at(address).await?;
    let stream = answer.body().ok_or("it answered nothing")?;
    let reader: ReadableStreamDefaultReader = stream.get_reader().dyn_into()?;
    let mut bytes = Vec::new();
    while let Some(part) = next_part(&reader).await? {
        if bytes.len() + part.len() > FETCH_BYTES_MAX {
            // the rest is not wanted: the browser may end it whenever it likes
            drop(reader.cancel());
            return Err("it is larger than the 1 GiB a page reads".into());
        }
        bytes.extend_from_slice(&part);
    }
    Ok(bytes.into())
}

/// The file of `kind` the person picks in the browser's dialog; `None` when they close it. Only a project is written again,
/// so only one keeps its handle.
async fn picked_file(files: &Files, kind: PickKind) -> Result<Option<Picked>, JsValue> {
    let (file, chosen) = if kind == PickKind::Project && pickers::opens() {
        let Some(handle) = pickers::to_open().await? else { return Ok(None) };
        (pickers::file(&handle).await?, Some(files.choice(handle).await?))
    } else {
        let accepts = if kind == PickKind::Project { ".wwt" } else { "" };
        let Some(file) = file_of_input(accepts).await? else {
            return Ok(None);
        };
        (file, None)
    };
    let bytes = bytes_of(&file).await?;
    Ok(Some(Picked { name: file.name(), bytes, chosen }))
}

/// The file the person picks through a file input that offers the endings `accepts`, all where that is empty; `None` when
/// they close its dialog.
async fn file_of_input(accepts: &str) -> Result<Option<File>, JsValue> {
    let input: HtmlInputElement = document()?.create_element("input")?.dyn_into()?;
    input.set_type("file");
    input.set_accept(accepts);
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
