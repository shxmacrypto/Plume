// Copyright 2016 lazy-static.rs Developers
//
// Licensed under the Apache License, Version 2.0, <LICENSE-APACHE or
// https://apache.org/licenses/LICENSE-2.0> or the MIT license <LICENSE-MIT or
// https://opensource.org/licenses/MIT>, at your option. This file may not be
// copied, modified, or distributed except according to those terms.

extern crate core;
extern crate std;

use self::std::cell::Cell;
use self::std::prelude::v1::*;
use self::std::ptr;
use self::std::sync::Once;
#[allow(deprecated)]
pub use self::std::sync::ONCE_INIT;

// Plume: the value lives on the heap (a leaked Box), not inside the static. Upstream keeps it in a
// `Cell<MaybeUninit<T>>` next to the `Once`; since the `Once` does not start as all zeroes, the whole
// static went to the executable's .data section at full size (Symphonia's decoder tables: about 0.6 MB
// of zeroes in Plume Music's exe). A pointer costs 8 bytes there. See vendor/lazy_static/PLUME.md.
#[allow(dead_code)] // Used in macros
pub struct Lazy<T: Sync>(Cell<*const T>, Once);

impl<T: Sync> Lazy<T> {
    #[allow(deprecated)]
    pub const INIT: Self = Lazy(Cell::new(ptr::null()), ONCE_INIT);

    #[inline(always)]
    pub fn get<F>(&'static self, f: F) -> &'static T
    where
        F: FnOnce() -> T,
    {
        self.1.call_once(|| {
            // never freed, like the value of any static
            self.0.set(Box::into_raw(Box::new(f())));
        });

        // `self.0` points to the initialized value by this point
        // The `Once` will catch and propagate panics
        unsafe { &*self.0.get() }
    }
}

unsafe impl<T: Sync> Sync for Lazy<T> {}

#[macro_export]
#[doc(hidden)]
macro_rules! __lazy_static_create {
    ($NAME:ident, $T:ty) => {
        static $NAME: $crate::lazy::Lazy<$T> = $crate::lazy::Lazy::INIT;
    };
}
