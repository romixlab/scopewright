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
    let reasons: Vec<&str> = refused.iter().map(|refused| refused.why.as_str()).collect();
    format!(
        "Scopewright did not start: this browser can draw it with neither WebGPU nor WebGL2. {} \
         Turn on hardware acceleration in the browser's settings, or open this page in another browser, then reload it.",
        reasons.join(" ")
    )
}
