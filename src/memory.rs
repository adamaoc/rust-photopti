//! Gives large blocks of memory straight back to macOS when they are freed.
//!
//! The standard allocator keeps them for reuse, which left the app holding
//! about 700 MB after a batch. Asking it to let go
//! (`malloc_zone_pressure_relief`) has no effect on macOS 26.

use std::alloc::{GlobalAlloc, Layout, System};
use std::ptr;

/// Photo buffers are far larger than this, and little else is.
const LARGE: usize = 1024 * 1024;
/// The smallest page size on any Mac. Mapped memory is aligned to at least this.
const PAGE: usize = 4096;

struct ReturnsLargeBlocks;

#[global_allocator]
static ALLOCATOR: ReturnsLargeBlocks = ReturnsLargeBlocks;

/// Depends only on the layout, so a block is always freed the way it was made.
fn is_mapped(layout: Layout) -> bool {
    layout.size() >= LARGE && layout.align() <= PAGE
}

// SAFETY: every block comes from `mmap` or the system allocator, chosen by its
// layout, and goes back to the same one. Mapped blocks are the size asked for,
// aligned to a page, zeroed, and private to this process. The default
// `realloc` goes through these methods, so it may cross the size limit.
unsafe impl GlobalAlloc for ReturnsLargeBlocks {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if !is_mapped(layout) {
            // SAFETY: the caller's promises are passed on unchanged.
            return unsafe { System.alloc(layout) };
        }
        // SAFETY: asks for new memory and touches none that exists.
        let block = unsafe {
            libc::mmap(
                ptr::null_mut(),
                layout.size(),
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_PRIVATE | libc::MAP_ANON,
                -1,
                0,
            )
        };
        if block == libc::MAP_FAILED { ptr::null_mut() } else { block.cast() }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        // SAFETY: the caller's promises are passed on. Mapped memory starts as zeros.
        unsafe { if is_mapped(layout) { self.alloc(layout) } else { System.alloc_zeroed(layout) } }
    }

    unsafe fn dealloc(&self, block: *mut u8, layout: Layout) {
        // SAFETY: the same layout made the block, so it came from the same place.
        unsafe {
            if is_mapped(layout) {
                libc::munmap(block.cast(), layout.size());
            } else {
                System.dealloc(block, layout);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_keep_their_contents_across_the_limit() {
        let mut bytes = vec![7u8; LARGE - 1];
        bytes.resize(LARGE * 3, 9);
        assert!(bytes[..LARGE - 1].iter().all(|byte| *byte == 7));
        assert!(bytes[LARGE - 1..].iter().all(|byte| *byte == 9));
        bytes.truncate(10);
        bytes.shrink_to_fit();
        assert_eq!(bytes, [7; 10]);
        assert!(vec![0u8; LARGE * 2].iter().all(|byte| *byte == 0));
    }
}
