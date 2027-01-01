//! Which of wgpu's two web backends the page starts with (PLAT-6): the one asked for or kept, else the other one.

use scopewright::Refused;
use ve_gpu::web::Choice;

/// The backends to start with for `wanted`, best first: a choice says which comes first, never that the other is out.
pub(crate) fn order(wanted: Choice) -> [Choice; 2] {
    match wanted {
        Choice::Auto | Choice::WebGpu => [Choice::WebGpu, Choice::WebGl],
        Choice::WebGl => [Choice::WebGl, Choice::WebGpu],
    }
}

/// What the page says when it can draw with none of the backends, each with its reason in `refused`.
pub(crate) fn neither(refused: &[Refused]) -> String {
    let reasons: Vec<String> = refused.iter().map(|refused| format!("{}: {}", refused.name(), refused.why)).collect();
    format!(
        "Scopewright did not start. It draws with the graphics card, and here it can use neither WebGPU nor WebGL2, the two ways \
         a browser gives a page to it. {} Turn on hardware acceleration in the browser's settings, then reload this page. Or open \
         it in a current Chrome, Edge, Firefox or Safari: each of them has WebGL2.",
        reasons.join(" ")
    )
}
