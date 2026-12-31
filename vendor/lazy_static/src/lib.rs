//! The `lazy_static!` macro Symphonia (Plume Music's decoder) asks for, on the standard library's `LazyLock`.
//! The value lives on the heap: kept inside the static, Symphonia's tables would add 0.6 MB of zeroes to the program
//! (PLUME.md).

#[doc(hidden)]
pub use std::boxed::Box;
use std::{ops::Deref, sync::LazyLock};

/// A value made at its first use, once, and never freed.
pub struct Lazy<T>(LazyLock<Box<T>>);

impl<T> Lazy<T> {
    pub const fn new(make: fn() -> Box<T>) -> Lazy<T> {
        Lazy(LazyLock::new(make))
    }
}

impl<T> Deref for Lazy<T> {
    type Target = T;
    #[inline(always)]
    fn deref(&self) -> &T {
        &self.0
    }
}

/// `lazy_static! { [pub] static ref NAME: TYPE = VALUE; … }`
#[macro_export]
macro_rules! lazy_static {
    ($($(#[$attr:meta])* $vis:vis static ref $name:ident : $type:ty = $value:expr;)*) => {
        $($(#[$attr])* $vis static $name: $crate::Lazy<$type> = $crate::Lazy::new(|| $crate::Box::new($value));)*
    };
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    static MADE: AtomicUsize = AtomicUsize::new(0);

    lazy_static! {
        /// As Symphonia writes them: a comment, one that is public, one that needs another.
        static ref TABLE: [f32; 8207] = {
            MADE.fetch_add(1, Ordering::Relaxed);
            let mut t = [0f32; 8207];
            for (i, x) in t.iter_mut().enumerate() {
                *x = i as f32;
            }
            t
        };
        pub static ref LAST: f32 = TABLE[8206];
    }

    #[test]
    fn made_once_by_the_first_who_asks() {
        assert_eq!(MADE.load(Ordering::Relaxed), 0);
        std::thread::scope(|s| {
            for _ in 0..8 {
                s.spawn(|| assert_eq!(*LAST, 8206.0));
            }
        });
        let all: &[f32; 8207] = &TABLE;
        assert_eq!((all[3], TABLE.len(), MADE.load(Ordering::Relaxed)), (3.0, 8207, 1));
    }

    #[test]
    fn the_static_holds_no_table() {
        assert!(size_of_val(&TABLE) <= 32, "{}", size_of_val(&TABLE));
    }
}
