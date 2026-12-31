//! Memory that the kernel writes while this program reads it.

use std::io;
use std::os::fd::{AsRawFd as _, BorrowedFd};
use std::ptr::NonNull;
use std::sync::atomic::AtomicU32;

/// The ring of a socket in the memory of this program, until it is dropped.
///
/// It is given out as atomic words alone, so a write of the kernel's at any moment is no fault: a word is read as it was
/// before or after.
#[derive(Debug)]
pub(crate) struct Shared {
    start: NonNull<AtomicU32>,
    /// Its length in bytes: whole pages.
    len: usize,
}

impl Shared {
    /// Maps the ring of `socket`, which has `len` bytes.
    pub(crate) fn map(socket: BorrowedFd<'_>, len: usize) -> io::Result<Self> {
        let access = libc::PROT_READ | libc::PROT_WRITE;
        // SAFETY: the kernel chooses the place, as the address is null and MAP_FIXED is not set, so no memory of this program
        // is replaced. `socket` is open as it is borrowed. The kernel refuses a `len` that is not the ring's.
        #[expect(unsafe_code, reason = "no safe crate maps memory that another side writes")]
        let start = unsafe { libc::mmap(std::ptr::null_mut(), len, access, libc::MAP_SHARED, socket.as_raw_fd(), 0) };
        if start == libc::MAP_FAILED {
            return Err(io::Error::last_os_error());
        }
        let start = NonNull::new(start.cast()).ok_or_else(|| io::Error::other("the ring is at no address"))?;
        Ok(Self { start, len })
    }

    /// All of it, as words.
    pub(crate) fn words(&self) -> &[AtomicU32] {
        // SAFETY: `map` got `len` bytes at `start`, readable and writable, and only `drop` gives them back, which the borrow
        // of `self` keeps away. A page begins at a multiple of 4, and `len / 4` words end within `len`. Any bits are a valid
        // `AtomicU32`, and it allows writes from elsewhere while it is shared. The pages stay when the socket is closed.
        #[expect(unsafe_code, reason = "a mapping has no other way to become a slice")]
        unsafe {
            std::slice::from_raw_parts(self.start.as_ptr(), self.len / size_of::<AtomicU32>())
        }
    }
}

impl Drop for Shared {
    fn drop(&mut self) {
        // SAFETY: `start` and `len` are those of the one mapping that `map` made, and this is the only place that gives it
        // back. No slice of it is left, as each borrows `self`.
        #[expect(unsafe_code, reason = "what was mapped by hand is given back by hand")]
        let answer = unsafe { libc::munmap(self.start.as_ptr().cast(), self.len) };
        debug_assert_eq!(answer, 0, "a whole mapping can be given back");
    }
}
