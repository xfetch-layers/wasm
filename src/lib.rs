//! WebAssembly guest runtime and tooling for xfetch.
//!
//! This crate powers the `wasm` xfetch layer. It owns:
//!
//! - Pure data layers (`detect`, `manifest`, `policy`) that need no runtime
//!   and power inspection and capability resolution.
//! - The execution layer (`engine`, `host`, `runner`) built on wasmtime and
//!   wasmtime-wasi.
//! - Tooling (`install`, `inspect`, `prebuilt`) that wires artifacts into a
//!   destination directory and resolves prebuilt manifests.
//! - The private JSON runtime provider (`provider`) used by the xfetch core
//!   to drive the runtime out of process.
//!
//! The wire contract for component guests lives in `wit/xfetch-runtime.wit`
//! and is embedded as [`WIT`].

pub mod atomic_fs;
pub mod console;
pub mod detect;
pub mod engine;
pub mod hash;
pub mod host;
pub mod inspect;
pub mod install;
pub mod layer;
pub mod manifest;
pub mod net;
mod platform;
pub mod policy;
pub mod prebuilt;
pub mod provider;
pub mod runner;
pub mod subprocess;

pub use detect::is_wasm_file;
pub use runner::run_request;

/// Which contract the guest is being invoked for. Selects the component world
/// and shapes diagnostics.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuestKind {
    Plugin,
    Effect,
    Extension,
    Command,
    Layer,
}

impl GuestKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Plugin => "plugin",
            Self::Effect => "effect",
            Self::Extension => "extension",
            Self::Command => "command",
            Self::Layer => "layer",
        }
    }

    /// Parses a guest kind label; `None` when the label is unknown.
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "plugin" => Some(Self::Plugin),
            "effect" => Some(Self::Effect),
            "extension" => Some(Self::Extension),
            "command" => Some(Self::Command),
            "layer" => Some(Self::Layer),
            _ => None,
        }
    }

    /// Parses a guest kind label, falling back to [`GuestKind::Plugin`] like
    /// the historical `xfetch wasm run --kind` command.
    pub fn parse_or_plugin(value: &str) -> Self {
        Self::parse(value).unwrap_or(Self::Plugin)
    }
}

/// Embedded copy of the component protocol, printable with `xfetch wasm wit`.
///
/// The canonical file lives in the `xfetch-cli/api` repository
/// (`api/wit/xfetch-runtime.wit`); `cargo test` fails when the vendored copy
/// drifts from it in a multi-repo checkout.
pub const WIT: &str = include_str!("../wit/xfetch-runtime.wit");

#[cfg(test)]
mod tests;
