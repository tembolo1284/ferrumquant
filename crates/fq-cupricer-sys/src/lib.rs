//! The only crate allowed to call the native cuPricer ABI.
//! No native library is linked unless the `native` feature is enabled.
#![allow(unsafe_code)] // Deliberately confined to this FFI ownership boundary.

#[cfg(feature = "native")]
mod native;

#[cfg(feature = "native")]
pub use native::*;
