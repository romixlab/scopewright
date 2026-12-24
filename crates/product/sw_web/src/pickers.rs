//! The browser's own file dialogs, and the files they let the page write: the File System Access API, which Chromium has
//! for pages from https or localhost. web-sys has it only behind an unstable flag, so its few calls are declared here.

use js_sys::{Array, JSON, Promise, Reflect, Uint8Array};
use sw_session_ui::{NoDialog, Saves};
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::JsFuture;
use web_sys::File;

#[wasm_bindgen]
extern "C" {
    /// The window, with its file dialogs.
    #[wasm_bindgen(extends = web_sys::Window)]
    type Window;

    #[wasm_bindgen(method, catch, js_name = showSaveFilePicker)]
    fn show_save_file_picker(this: &Window, options: &JsValue) -> Result<Promise, JsValue>;

    #[wasm_bindgen(method, catch, js_name = showOpenFilePicker)]
    fn show_open_file_picker(this: &Window, options: &JsValue) -> Result<Promise, JsValue>;

    /// A file the person chose, which the page may read and, as far as the person lets it, write.
    #[derive(Clone)]
    pub(crate) type Handle;

    #[wasm_bindgen(method, getter)]
    pub(crate) fn name(this: &Handle) -> String;

    #[wasm_bindgen(method, catch, js_name = getFile)]
    fn get_file(this: &Handle) -> Result<Promise, JsValue>;

    #[wasm_bindgen(method, catch, js_name = isSameEntry)]
    fn is_same_entry(this: &Handle, other: &Handle) -> Result<Promise, JsValue>;

    #[wasm_bindgen(method, catch, js_name = queryPermission)]
    fn query_permission(this: &Handle, mode: &JsValue) -> Result<Promise, JsValue>;

    #[wasm_bindgen(method, catch, js_name = requestPermission)]
    fn request_permission(this: &Handle, mode: &JsValue) -> Result<Promise, JsValue>;

    #[wasm_bindgen(method, catch, js_name = createWritable)]
    fn create_writable(this: &Handle) -> Result<Promise, JsValue>;

    /// The new content of a file, which takes the place of the old one when it is closed.
    type Writable;

    #[wasm_bindgen(method, catch)]
    fn write(this: &Writable, bytes: &Uint8Array) -> Result<Promise, JsValue>;

    #[wasm_bindgen(method, catch)]
    fn close(this: &Writable) -> Result<Promise, JsValue>;

    #[wasm_bindgen(method, catch)]
    fn abort(this: &Writable) -> Result<Promise, JsValue>;
}

/// The dialogs' options: project files only, so that the save dialog adds the extension.
const PROJECTS: &str = r#"{
    "types": [{ "description": "Scopewright project", "accept": { "application/octet-stream": [".wwt"] } }],
    "excludeAcceptAllOption": true
}"#;

/// The permission a save needs.
const TO_WRITE: &str = r#"{ "mode": "readwrite" }"#;

/// The name of the error of a dialog the person closed.
const CLOSED: &str = "AbortError";

/// How a save reaches the person's files in this page.
pub(crate) fn saves() -> Saves {
    match web_sys::window() {
        Some(window) if !window.is_secure_context() => Saves::Download(NoDialog::PlainHttp),
        Some(window) if has(&window, "showSaveFilePicker") => Saves::PageFile,
        _ => Saves::Download(NoDialog::Browser),
    }
}

/// Whether the browser opens a file with a handle to write it.
pub(crate) fn opens() -> bool {
    web_sys::window().is_some_and(|window| window.is_secure_context() && has(&window, "showOpenFilePicker"))
}

fn has(window: &web_sys::Window, function: &str) -> bool {
    Reflect::get(window, &function.into()).is_ok_and(|found| found.is_function())
}

fn window() -> Result<Window, JsValue> {
    web_sys::window().map(JsCast::unchecked_into).ok_or_else(|| "this is no page".into())
}

/// The file the person chooses in the save dialog, which suggests `name`; `None` when they close it.
pub(crate) async fn to_save(name: &str) -> Result<Option<Handle>, JsValue> {
    let options = JSON::parse(PROJECTS)?;
    Reflect::set(&options, &"suggestedName".into(), &name.into())?;
    let chosen = JsFuture::from(window()?.show_save_file_picker(&options)?).await;
    Ok(unless_closed(chosen)?.map(JsCast::unchecked_into))
}

/// The file the person picks in the open dialog; `None` when they close it.
pub(crate) async fn to_open() -> Result<Option<Handle>, JsValue> {
    let picked = JsFuture::from(window()?.show_open_file_picker(&JSON::parse(PROJECTS)?)?).await;
    let picked = unless_closed(picked)?.map(|picked| Array::from(&picked).get(0));
    Ok(picked.filter(JsValue::is_object).map(JsCast::unchecked_into))
}

/// What a dialog answered; `None` when the person closed it.
fn unless_closed(answer: Result<JsValue, JsValue>) -> Result<Option<JsValue>, JsValue> {
    match answer {
        Ok(answer) => Ok(Some(answer)),
        Err(error) if error.dyn_ref::<js_sys::Error>().is_some_and(|error| error.name() == CLOSED) => Ok(None),
        Err(error) => Err(error),
    }
}

/// The file behind `handle`, to read.
pub(crate) async fn file(handle: &Handle) -> Result<File, JsValue> {
    JsFuture::from(handle.get_file()?).await?.dyn_into()
}

/// Whether `a` and `b` are one file.
pub(crate) async fn same(a: &Handle, b: &Handle) -> Result<bool, JsValue> {
    Ok(JsFuture::from(a.is_same_entry(b)?).await?.is_truthy())
}

/// Whether the page may write to `handle` now; with `ask` the browser may ask the person.
pub(crate) async fn may_write(handle: &Handle, ask: bool) -> Result<bool, JsValue> {
    let mode = JSON::parse(TO_WRITE)?;
    let granted = |answer: JsValue| answer.as_string().as_deref() == Some("granted");
    if granted(JsFuture::from(handle.query_permission(&mode)?).await?) {
        return Ok(true);
    }
    Ok(ask && granted(JsFuture::from(handle.request_permission(&mode)?).await?))
}

/// Writes `bytes` as all of `handle`; the file keeps what it held when that fails.
pub(crate) async fn write(handle: &Handle, bytes: &[u8]) -> Result<(), JsValue> {
    let writable: Writable = JsFuture::from(handle.create_writable()?).await?.unchecked_into();
    let written = async {
        JsFuture::from(writable.write(&Uint8Array::from(bytes))?).await?;
        JsFuture::from(writable.close()?).await
    };
    if let Err(error) = written.await {
        // The write's own error is the one to tell; one that failed may have ended the stream already.
        if let Ok(dropped) = writable.abort() {
            JsFuture::from(dropped).await.ok();
        }
        return Err(error);
    }
    Ok(())
}
