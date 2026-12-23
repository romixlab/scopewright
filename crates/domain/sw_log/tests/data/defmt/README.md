# Frames defmt wrote

`frames.bin` is what the program below wrote with defmt 1.2.0, and `app.elf` is its `.defmt` section with the symbols.
The test `captured` reads one with the other.

To make them again, build the program for `x86_64-unknown-linux-gnu`:

- The linker script is defmt's `defmt.x` with `INSERT AFTER .comment;` before its `ASSERT`.
- The environment is `DEFMT_LOG=trace` and `RUSTFLAGS="-C relocation-model=static"`; the linker gets `-no-pie`.
- `objcopy --strip-debug --only-section=.defmt` cuts the program down to `app.elf`; its output is `frames.bin`.

```rust
use std::io::Write;
#[defmt::global_logger]
struct L;
static mut ENC: defmt::Encoder = defmt::Encoder::new();
fn w(b: &[u8]) { std::io::stdout().write_all(b).unwrap(); }
unsafe impl defmt::Logger for L {
    fn acquire() { unsafe { (*std::ptr::addr_of_mut!(ENC)).start_frame(w) } }
    unsafe fn flush() {}
    unsafe fn release() { unsafe { (*std::ptr::addr_of_mut!(ENC)).end_frame(w) } }
    unsafe fn write(b: &[u8]) { unsafe { (*std::ptr::addr_of_mut!(ENC)).write(b, w) } }
}
defmt::timestamp!("{=u32:us}", 1500);
#[defmt::panic_handler]
fn p() -> ! { std::process::exit(1) }
defmt::bitflags! { struct Flags: u16 { const A = 1; const B = 2; const C = 0x8000; } }
#[derive(defmt::Format)] struct S { x: u8, name: &'static str, list: [u16; 3], o: Option<i32> }
#[derive(defmt::Format)] enum E { A, B { s: S }, C(Result<u8, bool>) }
#[derive(Debug)] struct D(#[allow(dead_code)] f32);
struct M(u8); impl defmt::Format for M { fn format(&self, f: defmt::Formatter) { defmt::write!(f, "M|{=u8:#x}", self.0); defmt::write!(f, "+{}", self.0) } }
fn s() -> S { S { x: 7, name: "seven", list: [1, 2, 3], o: Some(-5) } }
fn main() {
    defmt::info!("hello {=u8} {=str}", 42, "world");
    defmt::warn!("list {} {:?} {=[u8]:#04x}", &[1u8, 2, 3][..], [s(), s()], &[1u8, 255][..]);
    defmt::error!("enums {} {} {}", E::A, E::B { s: s() }, E::C(Err(true)));
    defmt::debug!("flags {} {}", Flags::A | Flags::C, Flags::empty());
    defmt::trace!("own {} {}", [M(1), M(2)], defmt::Debug2Format(&D(1.5)));
    defmt::println!("bits {0=0..4:b} {0=9..14:b} {1=f32} {2=char} {3=usize} {4=bool}", 0x63d2u16, 0.1f32, 'é', 9usize, true);
    defmt::info!("istr {=istr} time {=u64:iso8601ms} ascii {=[u8]:a}", defmt::intern!("a|{b"), 1618910624804, &b"Hi\n"[..]);
    defmt::info!("tuple {} unit {} str {:?}", (1u8, -2i16), (), "q\"");
}
```
