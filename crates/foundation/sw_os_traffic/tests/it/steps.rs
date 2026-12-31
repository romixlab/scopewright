//! Runs the steps of a filter as the kernel does, as far as filters here have them.

use sw_os_traffic::FilterStep;

/// A packet as the kernel sees it.
pub struct Packet {
    /// The kind of what the frame carries.
    pub kind: u16,
    /// What it carries.
    pub net: Vec<u8>,
}

/// Whether `steps` keep `packet`. A load past its end drops it, as in the kernel.
///
/// # Panics
///
/// The program has a step that the kernel would refuse, jumps past its end, or does not end.
pub fn keeps(steps: &[FilterStep], packet: &Packet) -> bool {
    let load = |at: u32, size: usize| {
        if at == 0xffff_f000 {
            return Some(u32::from(packet.kind));
        }
        let from = at.checked_sub(0xfff0_0000).expect("a place in what the frame carries") as usize;
        let bytes = packet.net.get(from..from + size)?;
        Some(bytes.iter().fold(0, |number, byte| number << 8 | u32::from(*byte)))
    };
    let (mut number, mut index, mut at) = (0_u32, 0_u32, 0_usize);
    loop {
        let step = steps.get(at).expect("the program ends before its last step");
        at += 1;
        let loaded = match step.code {
            0x20 => load(step.value, 4),
            0x28 => load(step.value, 2),
            0x30 => load(step.value, 1),
            0x48 => load(step.value.wrapping_add(index), 2),
            0x54 => Some(number & step.value),
            0x64 => Some(number << step.value),
            0x06 => return step.value > 0,
            code => {
                let is_so = match code {
                    0x07 => {
                        index = number;
                        continue;
                    }
                    0x05 => {
                        at += step.value as usize;
                        continue;
                    }
                    0x15 => number == step.value,
                    0x35 => number >= step.value,
                    _ => panic!("a step of a kind that filters do not have: {step:?}"),
                };
                at += usize::from(if is_so { step.jump_true } else { step.jump_false });
                continue;
            }
        };
        let Some(loaded) = loaded else { return false };
        number = loaded;
    }
}
