//! What must hold for any arguments: the fuzz target `capture_request` and the replay of its corpus share it.

use sw_os_traffic::{Request, SOURCES_MAX, STEPS_MAX};

/// Reads `data`, a line for each argument, as a request. It says whether it is one.
pub fn check(data: &[u8]) -> bool {
    let args = String::from_utf8_lossy(data);
    let Ok(request) = Request::from_args(args.lines().map(Into::into)) else {
        return false;
    };
    assert!((1..=SOURCES_MAX).contains(&request.sources.len()), "{request:?}");
    assert!(request.filter.as_ref().is_none_or(|steps| (1..=STEPS_MAX).contains(&steps.len())), "{request:?}");
    let again = Request::from_args(request.to_args().into_iter().map(Into::into));
    assert_eq!(again, Ok(request), "it is written as it was read");
    true
}
