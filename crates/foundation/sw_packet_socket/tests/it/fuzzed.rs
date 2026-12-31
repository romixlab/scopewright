//! What must hold for any bytes as a block of the ring: the fuzz target `capture_ring` and the replay of its corpus share it.

use sw_packet_socket::{Broken, Frames};

/// Bytes the kernel tells of a block, and of a packet in it.
const BLOCK_HEAD: usize = 48;
const FRAME_HEAD: usize = 68;

/// Reads `block` to its end, and says how many packets it had, or what is wrong with it.
///
/// # Panics
///
/// When a packet has bytes outside the block or those of another, or one comes behind a broken one: what the fuzzer looks for.
pub fn check(block: &[u8]) -> Result<usize, Broken> {
    let mut frames = Frames::new(block)?;
    let bytes = block.as_ptr_range();
    let mut free = bytes.start.addr() + BLOCK_HEAD;
    let mut count = 0;
    for frame in frames.by_ref() {
        let frame = match frame {
            Ok(frame) => frame,
            Err(broken) => {
                assert!(frames.next().is_none(), "nothing comes behind what is broken");
                return Err(broken);
            }
        };
        let place = frame.data.as_ptr_range();
        assert!(place.start.addr() >= free + FRAME_HEAD, "its bytes stand behind its own head");
        assert!(place.end <= bytes.end, "its bytes end within the block");
        assert!(frame.at.get() > 0, "it has a time");
        free = place.end.addr();
        count += 1;
    }
    assert!(count * FRAME_HEAD <= block.len(), "no more packets than there is room for");
    Ok(count)
}
