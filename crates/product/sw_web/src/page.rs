//! The app in the page: its canvas, its wgpu backend and what the page says when the app cannot run.

use crate::files::{Dialog, Files, OwnProject, fetched};
use crate::{BadProject, PROJECT_ADDRESS_MAX, Parts, renderer, tab};
use scopewright::{App, DemoKind, Drawing, Layered, Refused};
use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use ve_gpu::web::Choice;
use ve_native::{AppError, WindowApp, WindowCx};
use wasm_bindgen::prelude::*;
use web_sys::{Document, Element, HtmlCanvasElement, HtmlElement};

/// The key of the page's address that names the device.
const DEVICE_KEY: &str = "device";

/// The key of the page's address that opens a demo: the scenes, or the robot arm where [crate::is_robot_demo] says so.
const DEMO_KEY: &str = "demo";

/// The key of the page's address that names a project of the page's own server.
const PROJECT_KEY: &str = "project";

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
            failed(&error);
        }
    });
}

/// What the page's address asks for, and what the browser keeps for it.
#[derive(Clone)]
struct Asked {
    device: Result<Option<String>, String>,
    demo: Option<DemoKind>,
    /// The link to a place, good or bad: the app says what is wrong with it.
    place: Option<String>,
    /// The project of the page's own server, or why it is not read.
    project: Option<Result<OwnProject, String>>,
    /// The page is the app's own site, not a board's.
    site: bool,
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
            demo: keys.get(DEMO_KEY).map(|name| {
                if crate::is_robot_demo(&name) {
                    DemoKind::RobotArm
                } else {
                    DemoKind::Scenes
                }
            }),
            place: crate::place(&location.hash()?).map(str::to_owned),
            project: keys.get(PROJECT_KEY).map(|asked| own_project(&asked, &location).map_err(|error| error.to_string())),
            site,
            forced: Choice::from_query(&query),
            setting: kept_choice(),
        })
    }
}

/// The project `asked` for with `?project=`, when it lies on the server of the page at `location`.
fn own_project(asked: &str, location: &web_sys::Location) -> Result<OwnProject, BadProject> {
    if asked.len() > PROJECT_ADDRESS_MAX {
        return Err(BadProject::TooLong);
    }
    let no_address = |error: JsValue| BadProject::NoAddress(text_of(&error));
    let (page, origin) = (location.href().map_err(no_address)?, location.origin().map_err(no_address)?);
    let whole = web_sys::Url::new_with_base(asked, &page).map_err(no_address)?;
    let path = js_sys::decode_uri_component(&whole.pathname()).map_err(no_address)?;
    let name = crate::project(
        Parts {
            protocol: &whole.protocol(),
            origin: &whole.origin(),
            path: &String::from(path),
        },
        &origin,
    )?;
    Ok(OwnProject { address: whole.href(), name })
}

/// Runs the app with the first backend that starts; the error is what the page then says.
async fn run() -> Result<(), String> {
    let did_not = |error: JsValue| format!("Scopewright did not start: {}", text_of(&error));
    let document = web_sys::window().and_then(|window| window.document());
    let document = document.ok_or("Scopewright did not start: this is no page")?;
    let asked = Asked::of(&document).map_err(did_not)?;
    tab::name(&document, asked.site);
    let mut unusable = not_offered(&document).await;
    let runner = eframe::WebRunner::new();
    for backend in renderer::order(asked.forced.unwrap_or(asked.setting)) {
        if unusable.iter().any(|refused| refused.backend == backend) {
            continue;
        }
        // A canvas keeps the first interface it was drawn with, so each start has a canvas of its own.
        let canvas = canvas_over(&document).map_err(did_not)?;
        let options = eframe::WebOptions {
            wgpu_options: ve_gpu::web::configuration(backend),
            ..eframe::WebOptions::default()
        };
        let reached = Rc::new(Cell::new(false));
        let (reaches, asked, refused) = (Rc::clone(&reached), asked.clone(), unusable.clone());
        let create = ve_native::app_creator(move |cx| {
            reaches.set(true);
            app(cx, asked, refused)
        });
        match runner.start(canvas.clone(), options, create).await {
            Ok(()) => return Ok(()),
            // The backend works: the app itself did not start, and would not with the other one.
            Err(error) if reached.get() => return Err(did_not(error)),
            Err(error) => {
                canvas.remove();
                let why = format!("The browser offers it, but it did not start: {}.", text_of(&error));
                unusable.push(Refused { backend, why, failed: true });
            }
        }
    }
    Err(renderer::neither(&unusable))
}

/// The backends the browser does not offer to this page, each with the reason.
async fn not_offered(document: &Document) -> Vec<Refused> {
    let mut refused = Vec::new();
    for backend in renderer::order(Choice::Auto) {
        if let Err(why) = offered(document, backend).await {
            refused.push(Refused { backend, why, failed: false });
        }
    }
    refused
}

/// Whether the browser offers `backend` to this page; the error says why not, in a full sentence.
async fn offered(document: &Document, backend: Choice) -> Result<(), String> {
    if backend == Choice::WebGl {
        let canvas = document
            .create_element("canvas")
            .ok()
            .and_then(|canvas| canvas.dyn_into::<HtmlCanvasElement>().ok());
        return match canvas.map(|canvas| canvas.get_context("webgl2")) {
            Some(Ok(Some(_))) => Ok(()),
            _ => Err("This browser has no WebGL2 now: it is too old, or its hardware acceleration is off.".to_owned()),
        };
    }
    let window = web_sys::window().ok_or("This is no page.")?;
    if !window.is_secure_context() {
        return Err("Browsers offer WebGPU only to pages from https or localhost, and this page came over plain http.".to_owned());
    }
    let gpu = js_sys::Reflect::get(&window.navigator(), &"gpu".into());
    if gpu.is_ok_and(|gpu| gpu.is_undefined() || gpu.is_null()) {
        return Err("This browser has no WebGPU.".to_owned());
    }
    if eframe::egui_wgpu::wgpu::util::is_browser_webgpu_supported().await {
        Ok(())
    } else {
        Err("This browser has WebGPU, but found no graphics card it can use for it.".to_owned())
    }
}

/// The app with what the page asks for open in it.
fn app(cc: &WindowCx<'_>, asked: Asked, refused: Vec<Refused>) -> Result<Box<dyn WindowApp>, AppError> {
    let build = scopewright::build_info();
    let layered = Layered::defaults(sw_settings::tool(build.version));
    let options = move || scopewright::options_saving(build.clone(), crate::pickers::saves());
    let mut app = App::with_options(cc, None, options, layered, None)?;
    tell_drawing(&mut app, cc, &asked, refused);
    let files = Arc::new(Files::default());
    ask_before_close(app.use_page(Arc::new(Dialog(Arc::clone(&files))), Arc::clone(&files) as Arc<dyn sw_commands::PageFiles>));
    if !asked.site {
        app.keep_to_page_device(&cc.egui_ctx);
    }
    open_device(&mut app, cc, asked.device);
    if let Some(which) = asked.demo {
        app.open_demo(which);
    }
    match asked.project {
        Some(Ok(project)) => app.open_fetched(fetched(files, project)),
        Some(Err(why)) => app.warn(format!("The project of the page's address was not opened: {why}")),
        None => {}
    }
    if let Some(place) = asked.place {
        app.open_link(&place);
    }
    Ok(Box::new(app))
}

/// Tells `app` what it is drawn with, which the page `asked` for, and what the browser `refused` for it.
fn tell_drawing(app: &mut App, cc: &WindowCx<'_>, asked: &Asked, refused: Vec<Refused>) {
    let Some(render_state) = &cc.render_state else { return };
    // For the tests of the page, and for a report of a drawing fault.
    let in_use = ve_gpu::web::in_use(render_state);
    canvas_attribute("data-renderer", in_use);
    app.show_drawing(
        &cc.egui_ctx,
        Drawing {
            in_use,
            setting: asked.setting,
            forced: asked.forced,
            refused,
            keep: Box::new(keep_choice),
        },
    );
}

/// Opens the `device` the page names in `app`, or says there why its address is none.
fn open_device(app: &mut App, cc: &WindowCx<'_>, device: Result<Option<String>, String>) {
    match device {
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
}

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
    if let Some(error) = error.dyn_ref::<js_sys::Error>() {
        return String::from(error.message());
    }
    error.as_string().unwrap_or_else(|| format!("{error:?}"))
}
