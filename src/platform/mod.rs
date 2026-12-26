//! Target-specific implementations behind small facades.
//!
//! Only this module tree selects code by target `cfg`; the rest of the crate
//! calls the target-agnostic `fs`, `host`, `install`, `policy` and `process`
//! facades without platform conditionals.

pub(crate) mod fs;
pub(crate) mod host;
pub(crate) mod install;
pub(crate) mod policy;
pub(crate) mod process;

#[cfg(not(windows))]
mod shared;
#[cfg(unix)]
pub(crate) mod unix;
#[cfg(windows)]
mod windows;
