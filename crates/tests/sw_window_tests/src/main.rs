//! The program the tests find the examples beside: cargo tells a test where a program of its package is, never where
//! an example is. Run by hand, it says what the package is for.

fn main() {
    println!("sw_window_tests measures the app's OS windows: cargo nextest run -p sw_window_tests");
}
