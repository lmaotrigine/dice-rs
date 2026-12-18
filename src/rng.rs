/// A trait for random number generators that can be used with the dice roller.
///
/// This trait allows this crate to be used independently of the `rand`
/// ecosystem, should you choose to do so.
pub trait RandomSource {
    /// Generate a random number in the given range (inclusive).
    fn randrange(&mut self, range: core::ops::RangeInclusive<u32>) -> u32;
}

#[cfg(feature = "rand_trait")]
impl<T: rand::RngExt> RandomSource for T {
    fn randrange(&mut self, range: core::ops::RangeInclusive<u32>) -> u32 {
        self.random_range(range)
    }
}

#[cfg(feature = "rand")]
mod rand_impl {
    #[cfg(any(feature = "pcg", feature = "xoshiro"))]
    mod __rngs {
        use crate::rng::RandomSource;
        use core::cell::RefCell;
        use rand::RngExt;
        use std::rc::Rc;

        #[cfg(feature = "xoshiro")]
        pub type RngImpl = rand_xoshiro::Xoshiro256PlusPlus;
        #[cfg(all(feature = "pcg", not(feature = "xoshiro")))]
        pub type RngImpl = rand_pcg::Pcg64Dxsm;
        thread_local! {
            pub static RNG: Rc<RefCell<RngImpl>> = Rc::new(RefCell::new(rand::make_rng()))
        }
        #[derive(Debug, Clone, Copy)]
        pub struct Random;
        impl RandomSource for Random {
            fn randrange(&mut self, range: core::ops::RangeInclusive<u32>) -> u32 {
                RNG.with(|rng| rng.borrow_mut().random_range(range))
            }
        }
    }

    #[cfg(any(feature = "pcg", feature = "xoshiro"))]
    pub type Rng = __rngs::Random;
    #[cfg(not(any(feature = "pcg", feature = "xoshiro")))]
    pub type Rng = rand::rngs::ThreadRng;

    #[cfg_attr(any(feature = "pcg", feature = "xoshiro"), expect(clippy::missing_const_for_fn))]
    pub fn rng() -> Rng {
        #[cfg(any(feature = "pcg", feature = "xoshiro"))]
        {
            __rngs::Random
        }
        #[cfg(not(any(feature = "pcg", feature = "xoshiro")))]
        {
            rand::rng()
        }
    }
}

#[cfg(feature = "rand")]
pub use rand_impl::{Rng, rng};
