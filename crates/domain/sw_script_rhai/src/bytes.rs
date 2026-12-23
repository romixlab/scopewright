//! The functions over runs of bytes and texts, from [sw_script::bytes].

use rhai::{Array, Blob, Engine, INT};

/// Gives `engine` the functions over bytes.
pub fn register(engine: &mut Engine) {
    engine.register_fn("xor", |bytes: &mut Blob| INT::from(sw_script::bytes::xor(bytes)));
    engine.register_fn("xor", |text: &str| INT::from(sw_script::bytes::xor(text.as_bytes())));
    engine.register_fn("take_lines", |rest: &mut Blob| -> Array {
        sw_script::bytes::take_lines(rest).into_iter().map(Into::into).collect()
    });
}
