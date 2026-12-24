//! The app in the page: its canvas, its wgpu backend and what the page says when the app cannot run.

use crate::files::{Dialog, Files};
use scopewright::{App, Drawing, Layered};
use std::sync::Arc;
use ve_gpu::web::Choice;
use wasm_bindgen::prelude::*;
use web_sys::{Document, Element, HtmlCanvasElement, HtmlElement};

/// The key of the page's address that names the device.
const DEVICE_KEY: &str = "device";

/// The key of the page's address that opens the demo.
const DEMO_KEY: &str = "demo";

/// What the app's own site carries in its head: a page without it is a device's.
const SITE_MARK: &str = "meta[name=scopewright][content=site]";

/// The id of the text that stands over the page once the app failed.
const FAILED_ID: &str = "scopewright-failed";

/// Starts the app over the page. A start that fails says why on the page.
#[wasm_bindgen(start)]
fn start() {
    let console = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic| {
        failed(&format!("Scopewright stopped: {panic}. Reload the page to start it again."));
        console(panic);
    }));
    eframe::WebLogger::init(log::LevelFilter::Warn).ok();
    // spirit-level: allow(U0001) the start of the app itself: there is no wrapper yet, and a failure shows on the page
    wasm_bindgen_futures::spawn_local(async {
        if let Err(error) = run().await {
            failed(&format!("Scopewright did not start: {}", text_of(&error)));
        }
    });
}

/// What the page's address asks for, and what the browser keeps for it.
struct Asked {
    device: Result<Option<String>, String>,
    demo: bool,
    forced: Option<Choice>,
    setting: Choice,
}

impl Asked {
    fn of(document: &Document) -> Result<Self, JsValue> {
        let location = document.location().ok_or("this page has no address")?;
        let (query, host) = (location.search()?, location.host()?);
        let site = document.query_selector(SITE_MARK)?.is_some();
        let keys = web_sys::UrlSearchParams::new_with_str(&query)?;
        Ok(Self {
            device: crate::device(keys.get(DEVICE_KEY).as_deref(), &host, site).map_err(|error| error.to_string()),
            demo: keys.has(DEMO_KEY),
            forced: Choice::from_query(&query),
            setting: kept_choice(),
        })
    }
}

async fn run() -> Result<(), JsValue> {
    let window = web_sys::window().ok_or("this is no page")?;
    let document = window.document().ok_or("this page has no document")?;
    let asked = Asked::of(&document)?;
    let options = eframe::WebOptions {
        wgpu_options: ve_gpu::web::configuration(asked.forced.unwrap_or(asked.setting)),
        ..eframe::WebOptions::default()
    };
    let canvas = canvas_over(&document)?;
    eframe::WebRunner::new().start(canvas, options, Box::new(move |cc| app(cc, asked))).await
}

/// The app with what the page asks for open in it.
fn app(cc: &eframe::CreationContext<'_>, asked: Asked) -> AppCreated {
    let build = scopewright::build_info();
    if let Some(render_state) = &cc.wgpu_render_state {
        // For the tests of the page, and for a report of a drawing fault.
        let in_use = ve_gpu::web::in_use(render_state);
        canvas_attribute("data-renderer", in_use);
        App::show_drawing(
            &cc.egui_ctx,
            Drawing {
                in_use,
                setting: asked.setting,
                forced: asked.forced.is_some(),
                keep: Box::new(keep_choice),
            },
        );
    }
    let layered = Layered::defaults(sw_settings::tool(build.version));
    let mut app = App::new(cc, None, build, layered, None)?;
    let files = Arc::new(Files::default());
    ask_before_close(app.use_page(Arc::new(Dialog(Arc::clone(&files))), files));
    match asked.device {
        Ok(Some(url)) => app.open_device_at(&cc.egui_ctx, &url, Arc::new(wasm_bindgen_futures::spawn_local), |opened| {
            if let Err(error) = opened {
                log::warn!("the page's device did not open: {error}");
            }
            // For the tests of the page, as the renderer is.
            canvas_attribute("data-device", opened.err().unwrap_or("open"));
        }),
        Ok(None) => {}
        Err(error) => app.warn(format!("No device was opened: {error}")),
    }
    if asked.demo {
        app.open_demo();
    }
    Ok(Box::new(app))
}

/// What eframe takes from the function that makes the app.
type AppCreated = Result<Box<dyn eframe::App>, Box<dyn std::error::Error + Send + Sync>>;

/// The key of the browser's storage that keeps the renderer setting.
const RENDERER_KEY: &str = "scopewright.renderer";

/// The storage the browser keeps for the page's address.
fn storage() -> Result<web_sys::Storage, JsValue> {
    let window = web_sys::window().ok_or("this is no page")?;
    window.local_storage()?.ok_or_else(|| "this page has no storage".into())
}

/// The renderer setting as kept; `Auto` when none is, or the browser keeps nothing for this page.
fn kept_choice() -> Choice {
    let word = storage().and_then(|storage| storage.get_item(RENDERER_KEY)).ok().flatten();
    word.and_then(|word| Choice::from_word(&word)).unwrap_or_default()
}

fn keep_choice(choice: Choice) -> Result<(), String> {
    let kept = storage().and_then(|storage| storage.set_item(RENDERER_KEY, choice.word()));
    kept.map_err(|error| format!("The browser did not keep the setting: {}", text_of(&error)))
}

/// Has the browser ask before the page closes while `unsaved` says yes: what is not saved lives in the page alone.
fn ask_before_close(unsaved: impl Fn() -> bool + 'static) {
    let ask = Closure::<dyn Fn(web_sys::Event)>::new(move |closing: web_sys::Event| {
        if unsaved() {
            closing.prevent_default();
        }
    });
    let window = web_sys::window();
    let listens = window.map(|window| window.add_event_listener_with_callback("beforeunload", ask.as_ref().unchecked_ref()));
    if !matches!(listens, Some(Ok(()))) {
        log::warn!("the page closes without a question about unsaved changes");
    }
    // The page calls it for as long as it is open.
    ask.forget();
}

/// A canvas over the whole page.
fn canvas_over(document: &Document) -> Result<HtmlCanvasElement, JsValue> {
    let canvas: HtmlCanvasElement = document.create_element("canvas")?.dyn_into()?;
    canvas.set_id(CANVAS_ID);
    cover(&canvas)?;
    document.body().ok_or("this page has no body")?.append_child(&canvas)?;
    Ok(canvas)
}

/// The app's canvas.
const CANVAS_ID: &str = "scopewright";

fn canvas_attribute(name: &str, value: &str) {
    let canvas = web_sys::window().and_then(|w| w.document()).and_then(|d| d.get_element_by_id(CANVAS_ID));
    if let Some(canvas) = canvas {
        // A page that refuses its own attribute loses a word for the tests alone.
        canvas.set_attribute(name, value).ok();
    }
}

/// Lays `element` over the whole page. Styles are set one by one: a device's page allows no style from elsewhere.
fn cover(element: &HtmlElement) -> Result<(), JsValue> {
    for (name, value) in [("position", "fixed"), ("inset", "0"), ("width", "100%"), ("height", "100%")] {
        element.style().set_property(name, value)?;
    }
    Ok(())
}

/// Puts `text` over the page, in place of the canvas.
fn failed(text: &str) {
    let Some(document) = web_sys::window().and_then(|window| window.document()) else {
        return;
    };
    if document.get_element_by_id(FAILED_ID).is_some() {
        return; // the first failure is the cause
    }
    // The page may be what failed: then the console alone has the text.
    write_over(&document, text).unwrap_or_else(|error| log::error!("{text} ({})", text_of(&error)));
}

fn write_over(document: &Document, text: &str) -> Result<(), JsValue> {
    let note: HtmlElement = document.create_element("p")?.dyn_into()?;
    note.set_id(FAILED_ID);
    cover(&note)?;
    for (name, value) in [
        ("margin", "0"),
        ("padding", "2em"),
        ("box-sizing", "border-box"),
        ("background", "Canvas"),
        ("color", "CanvasText"),
    ] {
        note.style().set_property(name, value)?;
    }
    note.set_text_content(Some(text));
    document.get_element_by_id(CANVAS_ID).as_ref().map(Element::remove);
    document.body().ok_or("this page has no body")?.append_child(&note)?;
    Ok(())
}

/// What a JavaScript error says.
pub(crate) fn text_of(error: &JsValue) -> String {
    error.as_string().unwrap_or_else(|| format!("{error:?}"))
}
