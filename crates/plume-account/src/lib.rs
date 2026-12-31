//! The Plume account, client side. An app keeps its data as small records whose fields each carry a stamp; what changed
//! goes to the person's own rows as a batch, and what the other devices sent is merged. The protocol, call by call, is
//! `services/account/PROTOCOL.md`; its reference and its test vectors are next to it.
//!
//! Nothing here talks to the network by itself: the app gives the way to ask (`client::Net`), and calls when it wants.

pub mod batch;
pub mod client;
pub mod merge;
pub mod music;
pub mod order;
pub mod store;
pub mod text;

/// `N` random bytes from Windows.
pub fn random<const N: usize>() -> [u8; N] {
    use windows::Win32::Security::Cryptography::{BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom};
    let mut b = [0u8; N];
    // (Windows documents no failure for the system's own generator; a predictable secret would be worse than stopping)
    unsafe { BCryptGenRandom(None, &mut b, BCRYPT_USE_SYSTEM_PREFERRED_RNG).ok().expect("random numbers") };
    b
}

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}
