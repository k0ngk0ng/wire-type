#![cfg_attr(windows, allow(non_snake_case))]

#[cfg(windows)]
mod candidate_window;

#[cfg(windows)]
mod diagnostics;

#[cfg(windows)]
mod registration;

#[cfg(windows)]
mod runtime;

#[cfg(windows)]
mod tsf;

#[cfg(windows)]
pub use tsf::*;

#[cfg(not(windows))]
pub fn windows_target_required() -> &'static str {
    "wiretype-windows must be built for a Windows target"
}
