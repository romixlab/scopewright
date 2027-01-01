//! The priority of a thread that computes.

/// How nice such a thread is, from 0, as every thread starts, to 19: at 10 it gets about a tenth of a core that a thread
/// of normal priority wants too, and all of one that is free.
#[cfg(any(target_os = "linux", target_os = "android"))]
const NICE: i32 = 10;

/// The priority of such a thread on macOS, from 0 to 1; a thread starts at 0.5.
#[cfg(target_os = "macos")]
const PRIORITY: f64 = 0.25;

/// Lowers the priority of the calling thread, for good: no thread may raise it again without a right.
///
/// On Linux, Android and macOS alone. Windows has a call for it, but no safe one, so a thread keeps its priority there.
/// Where the system refuses, such as for a thread that is lower already, it stays as it is.
pub fn lower_priority() {
    // without a process it is the calling thread: Linux keeps a nice value per thread
    #[cfg(any(target_os = "linux", target_os = "android"))]
    rustix::process::setpriority_process(None, NICE).ok();
    #[cfg(target_os = "macos")]
    let _is_set = objc2_foundation::NSThread::setThreadPriority_class(PRIORITY);
}
