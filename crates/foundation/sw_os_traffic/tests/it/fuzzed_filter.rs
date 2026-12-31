//! What must hold for any text of a filter: the fuzz target `capture_filter` and the replay of its corpus share it.

use sw_os_traffic::{FilterStep, STEPS_MAX, filter};

/// The step that ends a program.
const END: u16 = 0x06;

/// Reads `data` as a filter. It says whether it is one.
pub fn check(data: &[u8]) -> bool {
    let text = String::from_utf8_lossy(data);
    let steps = match filter(&text) {
        Ok(Some(steps)) => steps,
        Ok(None) => return false,
        Err(error) => {
            assert!(u64::from(error.at.get()) <= text.len() as u64, "{error:?}");
            return false;
        }
    };
    assert!((1..=STEPS_MAX).contains(&steps.len()), "{} steps", steps.len());
    // the kernel takes a program only so: each jump goes on within it, and its last step ends it
    let over = |step: &FilterStep| match step.code {
        END => 0,
        0x05 => step.value as usize + 1,
        _ => usize::from(step.jump_true.max(step.jump_false)) + 1,
    };
    assert!(steps.iter().enumerate().all(|(at, step)| at + over(step) < steps.len()), "a jump past the end");
    assert_eq!(steps.last().map(|step| step.code), Some(END));
    true
}
