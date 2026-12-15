//! The memory allocator of Plume Passwords: Windows' own, except that every block is wiped (zeros) before it goes
//! back. Secrets pass through many short-lived buffers that no `zeroize` call reaches: a Vec that grows while the
//! vault is written as JSON (each step leaves the old copy behind), the JSON reader's scratch buffer (passwords and
//! notes with a quote, a backslash or a line break go through it), the cells of an imported CSV file, a field replaced
//! while editing. Without this, freed memory keeps them until something else is written there, where a crash dump,
//! the page file or another read of this process's memory finds them.
//!
//! In tests, while `freed_with` runs, each block given back on that thread is searched for a marker text (after
//! the wipe), to prove that nothing is left.

use std::alloc::{GlobalAlloc, Layout, System};
#[cfg(test)]
use std::cell::Cell;

pub struct Plume;

#[global_allocator]
static ALLOC: Plume = Plume;

#[cfg(test)]
thread_local! {
    static MARK: Cell<Option<&'static [u8]>> = const { Cell::new(None) };
    static FOUND: Cell<usize> = const { Cell::new(0) };
}

/// A block about to go back to Windows: wiped first.
unsafe fn give_back(p: *mut u8, size: usize) {
    unsafe {
        wipe(p, size);
        checked(p, size);
    }
}

unsafe fn wipe(p: *mut u8, size: usize) {
    unsafe { std::ptr::write_bytes(p, 0, size) };
    // the zeros must really be written, even though nothing reads them before the block is freed
    std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
    std::hint::black_box(p);
}

/// Tests: does the block still hold the marker?
unsafe fn checked(p: *mut u8, size: usize) {
    #[cfg(test)]
    {
        let mark = MARK.try_with(Cell::get).ok().flatten();
        if let Some(m) = mark
            && size >= m.len()
            && unsafe { std::slice::from_raw_parts(p, size) }.windows(m.len()).any(|w| w == m)
        {
            let _ = FOUND.try_with(|f| f.set(f.get() + 1));
        }
    }
    #[cfg(not(test))]
    let _ = (p, size);
}

unsafe impl GlobalAlloc for Plume {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        unsafe { System.alloc(l) }
    }

    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        unsafe { System.alloc_zeroed(l) }
    }

    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        unsafe {
            give_back(p, l.size());
            System.dealloc(p, l)
        }
    }

    /// A new block, the bytes copied, the old block wiped and given back (Windows' own realloc may move the bytes and
    /// free the old block as it is).
    unsafe fn realloc(&self, p: *mut u8, l: Layout, new_size: usize) -> *mut u8 {
        unsafe {
            let new = System.alloc(Layout::from_size_align_unchecked(new_size, l.align()));
            if !new.is_null() {
                std::ptr::copy_nonoverlapping(p, new, l.size().min(new_size));
                give_back(p, l.size());
                System.dealloc(p, l);
            }
            new
        }
    }
}

/// Runs `f`, and counts the blocks freed meanwhile on this thread that still held `mark`.
#[cfg(test)]
pub fn freed_with<R>(mark: &'static str, f: impl FnOnce() -> R) -> (R, usize) {
    FOUND.with(|c| c.set(0));
    MARK.with(|c| c.set(Some(mark.as_bytes())));
    let r = f();
    MARK.with(|c| c.set(None));
    (r, FOUND.with(Cell::get))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_check_sees_a_marker_and_giving_back_wipes_it() {
        let mut held = *b"x check-marker-91 x";
        let ((), n) = freed_with("check-marker-91", || unsafe { checked(held.as_mut_ptr(), held.len()) });
        assert_eq!(n, 1, "the check itself works");
        let ((), n) = freed_with("check-marker-92", || unsafe { checked(held.as_mut_ptr(), held.len()) });
        assert_eq!(n, 0);
        let ((), n) = freed_with("check-marker-91", || unsafe { give_back(held.as_mut_ptr(), held.len()) });
        assert_eq!((n, held), (0, [0u8; 19]));
        // a String that grows, then is dropped: none of its copies is left
        let ((), n) = freed_with("check-marker-93", || {
            let mut s = String::from("check-marker-93");
            for _ in 0..10 {
                s += "more text to make it grow";
            }
            drop(s);
        });
        assert_eq!(n, 0);
    }
}
